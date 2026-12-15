//! 下载页：任务列表 + 详情面板。
//!
//! 响应式规则由 [`gpui::container_query`] 按内容区的**实际宽度**决定，而不是窗口宽度——
//! 这样活动栏展开 / 收起、设置页切换都不会让布局失准。
//!
//! | 内容区宽度 | 布局 |
//! |---|---|
//! | ≥ 1000px | 列表 + 详情并排 |
//! | < 1000px | 只显示列表；选中条目时详情以浮层形式盖在右侧 |
//! | < 640px | 隐藏「进度」列，只保留缩略图 / 文件名 / 状态 |

use gpui::{
    container_query, div, img, prelude::*, uniform_list, App, ImageSource, ObjectFit, Window,
};

use crate::app::{close_selects, Inputs};
use crate::bridge;
use crate::components::feedback::{badge, empty_state, progress_bar, BadgeTone};
use crate::components::{chip, Button, ButtonKind, ButtonSize};
use crate::icons::{icon, Icon};
use crate::images::ImageStore;
use crate::state::{AppState, StatusFilter, TaskEntry};
use crate::theme::{GlassLevel, Theme};

/// 并排显示详情面板的最小宽度。
const WIDE_BREAKPOINT: f32 = 1000.0;
/// 显示「进度」列的最小宽度。
const PROGRESS_BREAKPOINT: f32 = 640.0;

/// 渲染下载页。
pub fn render(inputs: &Inputs, theme: &Theme, _cx: &mut App) -> impl gpui::IntoElement {
    let _ = inputs;
    let theme = theme.clone();
    container_query(move |size, window, cx| {
        let theme = &theme;
        let wide = size.width.as_f32() >= WIDE_BREAKPOINT;
        let show_progress = size.width.as_f32() >= PROGRESS_BREAKPOINT;
        let has_selection = cx.global::<AppState>().selected_entry().is_some();

        if wide || !has_selection {
            let mut row = div().flex().gap(theme.space.md).size_full().min_h_0();
            row = row.child(list_panel(theme, show_progress, window, cx));
            if wide && has_selection {
                row = row.child(detail_panel(theme, cx));
            }
            row.into_any_element()
        } else {
            // 窄窗口：列表铺满，详情作为浮层盖在右侧。
            div()
                .relative()
                .size_full()
                .min_h_0()
                .child(list_panel(theme, show_progress, window, cx))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .bottom_0()
                        .w(gpui::px(340.0))
                        .child(detail_panel(theme, cx)),
                )
                .into_any_element()
        }
    })
}

/// 任务列表面板。
fn list_panel(theme: &Theme, show_progress: bool, _window: &mut Window, cx: &mut App) -> gpui::Div {
    let (counts, filter, visible, running) = {
        let state = cx.global::<AppState>();
        (
            state.status_counts(),
            state.status_filter,
            state.visible_indices(),
            state.running,
        )
    };

    let mut header = div()
        .flex()
        .items_center()
        .gap(theme.space.xs)
        .pb(theme.space.sm);

    for (index, item) in StatusFilter::ALL.into_iter().enumerate() {
        let count = match item {
            StatusFilter::All => counts.0,
            StatusFilter::Done => counts.1,
            StatusFilter::Failed => counts.2,
        };
        header = header.child(chip(
            ("status-filter", index),
            theme,
            format!("{} {}", cx.global::<AppState>().t(item.i18n_key()), count),
            filter == item,
            None,
            move |_event, _window, cx| {
                cx.global_mut::<AppState>().status_filter = item;
                cx.global_mut::<AppState>().selected = None;
            },
        ));
    }

    let panel = crate::glass::surface(theme, GlassLevel::Panel, theme.radius.lg)
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .p(theme.space.md)
        .child(header);

    if visible.is_empty() {
        // 任务还没开始落盘时（正在获取壁纸列表）给出明确反馈，而不是「暂无内容」——
        // 后者会让人误以为什么都没发生。
        let (icon_kind, title, hint) = if running {
            (
                Icon::Search,
                cx.global::<AppState>().t("list.loading_title"),
                cx.global::<AppState>().t("list.loading_hint"),
            )
        } else {
            (
                Icon::Download,
                cx.global::<AppState>().t("empty_state.empty_title"),
                cx.global::<AppState>().t("empty_state.hint"),
            )
        };
        return panel.child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(empty_state(theme, icon_kind, title, hint)),
        );
    }

    // 列头
    let mut columns = div()
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .px(theme.space.sm)
        .pb(theme.space.xs)
        .text_size(theme.font.xs)
        .text_color(theme.text.tertiary)
        .child(div().w(gpui::px(44.0)).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(cx.global::<AppState>().t("list.col_name")),
        );
    if show_progress {
        columns = columns.child(
            div()
                .w(gpui::px(140.0))
                .flex_none()
                .child(cx.global::<AppState>().t("list.col_progress")),
        );
    }
    columns = columns.child(
        div()
            .w(gpui::px(72.0))
            .flex_none()
            .text_align(gpui::TextAlign::Right)
            .child(cx.global::<AppState>().t("list.col_status")),
    );

    let count = visible.len();
    let list_theme = theme.clone();

    panel
        .child(columns)
        .child(crate::glass::divider(theme))
        .child(
            div().flex_1().min_h_0().child(
                uniform_list("task-list", count, move |range, _window, cx| {
                    // 先把这一帧要画的数据取成 owned，再逐行构建元素：
                    // 构建行需要 `&mut App`（加载缩略图），不能与状态读取的借用共存。
                    let snapshot: Vec<(usize, TaskEntry, bool)> = {
                        let state = cx.global::<AppState>();
                        let visible = state.visible_indices();
                        let selected = state.selected;
                        range
                            .filter_map(|row| {
                                let index = *visible.get(row)?;
                                let entry = state.tasks.get(index)?.clone();
                                Some((row, entry, selected == Some(row)))
                            })
                            .collect()
                    };
                    snapshot
                        .into_iter()
                        .map(|(row, entry, is_selected)| {
                            task_row(&list_theme, row, &entry, is_selected, show_progress, cx)
                        })
                        .collect::<Vec<_>>()
                })
                .w_full()
                .h_full(),
            ),
        )
        .child(div().h(gpui::px(0.0)).w_full())
}

/// 任务行。
fn task_row(
    theme: &Theme,
    row: usize,
    entry: &TaskEntry,
    selected: bool,
    show_progress: bool,
    cx: &mut App,
) -> gpui::AnyElement {
    let thumb_size = gpui::px((44.0 * theme.density_factor()).round());
    let image = entry
        .cache_path
        .as_ref()
        .and_then(|path| ImageStore::get_or_load(path, cx));

    let thumb = div()
        .size(thumb_size)
        .flex_none()
        .rounded(theme.radius.md)
        .overflow_hidden()
        .bg(theme.sunken)
        .border_1()
        .border_color(theme.hairline)
        .flex()
        .items_center()
        .justify_center()
        .child(match image {
            Some(image) => img(ImageSource::Render(image))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => icon(
                if entry.failed {
                    Icon::Alert
                } else {
                    Icon::Image
                },
                theme.font.lg,
                if entry.failed {
                    theme.semantic.danger
                } else {
                    theme.text.tertiary
                },
                1.5,
            )
            .into_any_element(),
        });

    // 悬停叠在行底色上（`theme::layer`）：选中行悬停时保留选中色，不再整行替换。
    let row_base = if selected {
        theme.selected()
    } else {
        gpui::transparent_black()
    };
    let row_hover = crate::theme::layer(
        row_base,
        if selected {
            theme.selected()
        } else {
            theme.hover()
        },
    );

    let mut row_el = div()
        .id(("task-row", row))
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .w_full()
        .h(gpui::px((56.0 * theme.density_factor()).round()))
        .px(theme.space.sm)
        .rounded(theme.radius.md)
        .bg(row_base)
        .cursor_pointer()
        .hover(move |style| style.bg(row_hover))
        .on_click(move |_event, _window, cx| {
            close_selects(cx);
            let state = cx.global_mut::<AppState>();
            state.selected = Some(row);
        })
        .child(thumb)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme.space.xxs)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme.font.md)
                        .text_color(theme.text.primary)
                        .child(entry.filename.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme.font.xs)
                        .text_color(theme.text.tertiary)
                        .child(entry.size_text()),
                ),
        );

    if show_progress {
        row_el = row_el.child(div().w(gpui::px(140.0)).flex_none().child(progress_bar(
            theme,
            if entry.failed { 0.0 } else { 1.0 },
            if entry.failed {
                BadgeTone::Danger
            } else {
                BadgeTone::Success
            },
            4.0,
        )));
    }

    row_el
        .child(
            div()
                .w(gpui::px(72.0))
                .flex_none()
                .flex()
                .justify_end()
                .child(badge(
                    theme,
                    cx.global::<AppState>().t(if entry.failed {
                        "list.status_failed"
                    } else {
                        "list.status_done"
                    }),
                    if entry.failed {
                        BadgeTone::Danger
                    } else {
                        BadgeTone::Success
                    },
                    false,
                )),
        )
        .into_any_element()
}

/// 详情面板。
fn detail_panel(theme: &Theme, cx: &mut App) -> gpui::Div {
    let entry = cx.global::<AppState>().selected_entry().cloned();

    let mut panel = crate::glass::surface(theme, GlassLevel::Panel, theme.radius.lg)
        .flex()
        .flex_col()
        .gap(theme.space.md)
        .w(gpui::px(340.0))
        .h_full()
        .p(theme.space.md);

    let Some(entry) = entry else {
        return panel.child(div().flex_1().flex().items_center().justify_center().child(
            empty_state(
                theme,
                Icon::Image,
                cx.global::<AppState>().t("detail.title"),
                cx.global::<AppState>().t("empty_state.hint"),
            ),
        ));
    };

    let image = entry
        .cache_path
        .as_ref()
        .and_then(|path| ImageStore::get_or_load(path, cx));

    panel = panel
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme.font.lg)
                        .text_color(theme.text.primary)
                        .child(entry.filename.clone()),
                )
                .child(
                    Button::new("detail-close")
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::Sm)
                        .icon(Icon::Close)
                        .render(theme, |_event, _window, cx| {
                            cx.global_mut::<AppState>().selected = None;
                        }),
                ),
        )
        .child(
            div()
                .w_full()
                .h(gpui::px(180.0))
                .rounded(theme.radius.md)
                .overflow_hidden()
                .bg(theme.sunken)
                .border_1()
                .border_color(theme.hairline)
                .flex()
                .items_center()
                .justify_center()
                .child(match image {
                    Some(image) => img(ImageSource::Render(image))
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .into_any_element(),
                    None => icon(Icon::Image, gpui::px(36.0), theme.text.tertiary, 1.4)
                        .into_any_element(),
                }),
        );

    let info = |label: String, value: String| {
        div()
            .flex()
            .items_start()
            .gap(theme.space.sm)
            .py(theme.space.xxs)
            .child(
                div()
                    .w(gpui::px(72.0))
                    .flex_none()
                    .text_size(theme.font.xs)
                    .text_color(theme.text.tertiary)
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(theme.font.sm)
                    .text_color(theme.text.primary)
                    .child(value),
            )
    };

    let state = cx.global::<AppState>();
    panel = panel
        .child(
            div()
                .flex()
                .flex_col()
                .child(info(
                    state.t("detail.status"),
                    state.t(if entry.failed {
                        "list.status_failed"
                    } else {
                        "list.status_done"
                    }),
                ))
                .child(info(state.t("detail.size"), entry.size_text()))
                .child(info(
                    state.t("detail.category"),
                    entry.category.clone().unwrap_or_else(|| "-".into()),
                ))
                .child(info(
                    state.t("detail.purity"),
                    entry.purity.clone().unwrap_or_else(|| "-".into()),
                ))
                .child(info(
                    state.t("detail.path"),
                    entry.source_path.to_string_lossy().into_owned(),
                ))
                .child(info(state.t("detail.url"), entry.url.clone())),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .gap(theme.space.sm)
                .child(
                    Button::new("detail-open")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .icon(Icon::Folder)
                        .label(cx.global::<AppState>().t("detail.open_folder"))
                        .render(theme, |_event, _window, cx| {
                            bridge::open_selected_folder(cx)
                        }),
                )
                .child(
                    Button::new("detail-copy")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .icon(Icon::Link)
                        .label(cx.global::<AppState>().t("detail.copy_url"))
                        .render(theme, |_event, _window, cx| bridge::copy_selected_url(cx)),
                ),
        );

    panel
}
