//! 「新建下载」对话框：筛选与下载配置。
//!
//! 这些控件原先挤在主界面左侧栏里，会遮挡任务列表；收进对话框后主界面只保留
//! 任务列表与详情，视觉重心更清晰。

use gpui::{div, prelude::*, App};

use crate::app::{close_selects, toggle_select, Inputs};
use crate::bridge;
use crate::components::feedback::BadgeTone;
use crate::components::select::{select, SelectItem, SelectProps};
use crate::components::{chip, radio_chip, Button, ButtonKind, ButtonSize};
use crate::icons::{icon, Icon};
use crate::state::{AppState, COLOR_ORDER, RESOLUTION_PRESETS, SORTING_ORDER};
use crate::theme::{GlassLevel, Theme};
use crate::views::{field_row, section_title};

use wallhaven_core::model::bits::{CategorySet, PuritySet};
use wallhaven_core::model::enums::{DownloadMode, TopRange};

/// 渲染对话框。
pub fn render(inputs: &Inputs, theme: &Theme, cx: &mut App) -> impl gpui::IntoElement {
    let (draft, open_select, reason, running, start_error, count_error) = {
        let state = cx.global::<AppState>();
        (
            state.draft.clone(),
            state.open_select,
            bridge::start_block_reason(state),
            state.running,
            bridge::page_field_error(state, &state.draft.start_page, true),
            bridge::page_field_error(state, &state.draft.page_count, false),
        )
    };

    let t = |key: &'static str| cx.global::<AppState>().t(key);

    // —— 模式 ——
    let modes = [
        (DownloadMode::Latest, "download.mode_latest"),
        (DownloadMode::Category, "download.mode_category"),
        (DownloadMode::Search, "download.mode_search"),
    ];
    let mut mode_row = div().flex().gap(theme.space.xs);
    for (index, (mode, key)) in modes.into_iter().enumerate() {
        mode_row = mode_row.child(radio_chip(
            ("dl-mode", index),
            theme,
            t(key),
            draft.mode == mode,
            move |_event, _window, cx| {
                cx.global_mut::<AppState>().draft.mode = mode;
            },
        ));
    }

    // —— 类别 / 纯度 ——
    let categories = [
        (CategorySet::GENERAL, "category.general", None),
        (CategorySet::ANIME, "category.anime", None),
        (CategorySet::PEOPLE, "category.people", None),
    ];
    let mut cat_row = div().flex().gap(theme.space.xs);
    for (index, (flag, key, tint)) in categories.into_iter().enumerate() {
        cat_row = cat_row.child(chip(
            ("dl-cat", index),
            theme,
            t(key),
            draft.categories.has(flag),
            tint,
            move |_event, _window, cx| bridge::toggle_category(cx, flag),
        ));
    }

    let purity = [
        (PuritySet::SFW, "purity.sfw", Some(theme.semantic.success)),
        (
            PuritySet::SKETCHY,
            "purity.sketchy",
            Some(theme.semantic.warning),
        ),
        (PuritySet::NSFW, "purity.nsfw", Some(theme.semantic.danger)),
    ];
    let mut purity_row = div().flex().gap(theme.space.xs);
    for (index, (flag, key, tint)) in purity.into_iter().enumerate() {
        purity_row = purity_row.child(chip(
            ("dl-purity", index),
            theme,
            t(key),
            draft.purity.has(flag),
            tint,
            move |_event, _window, cx| bridge::toggle_purity(cx, flag),
        ));
    }

    // —— 下拉 ——
    let sorting_items: Vec<SelectItem> = SORTING_ORDER
        .iter()
        .map(|s| SelectItem::text(t(sorting_key(*s))))
        .collect();
    let top_range_items: Vec<SelectItem> = TopRange::ALL
        .iter()
        .map(|r| SelectItem::text(r.as_str().to_string()))
        .collect();

    let mut resolution_items: Vec<SelectItem> = vec![SelectItem::text(t("filter.any"))];
    resolution_items.extend(
        RESOLUTION_PRESETS
            .iter()
            .map(|p| SelectItem::text((*p).to_string())),
    );
    resolution_items.push(SelectItem::text(t("filter.custom")));

    let ratio_items: Vec<SelectItem> = vec![
        SelectItem::text(t("ratio.all")),
        SelectItem::text(t("ratio.landscape")),
        SelectItem::text(t("ratio.portrait")),
        SelectItem::text(t("ratio.square")),
        SelectItem::text(t("ratio.custom")),
    ];

    let mut color_items: Vec<SelectItem> = vec![SelectItem::text(t("filter.any"))];
    color_items.extend(COLOR_ORDER.iter().map(|hex| {
        SelectItem::swatch(
            format!("#{hex}"),
            crate::theme::hex_color(&format!("#{hex}"), theme.accent),
        )
    }));

    let sorting_open = open_select == Some("sorting");
    let top_range_open = open_select == Some("top-range");
    let resolution_open = open_select == Some("resolution");
    let ratio_open = open_select == Some("ratio");
    let color_open = open_select == Some("color");

    // —— 组装 ——
    let mut body = div()
        .flex()
        .flex_col()
        .gap(theme.space.sm)
        .child(section_title(theme, t("download.settings_title")))
        .child(field_row(theme, t("download.method"), None, mode_row))
        .child(field_row(
            theme,
            t("search.keyword"),
            None,
            div().w_full().child(inputs.keyword.clone()),
        ))
        .child(field_row(theme, t("category.label"), None, cat_row))
        .child(field_row(theme, t("purity.label"), None, purity_row));

    body = body.child(field_row(
        theme,
        t("sorting.label"),
        None,
        div()
            .flex()
            .items_center()
            .gap(theme.space.xs)
            .child(
                div().flex_1().min_w_0().child(select(
                    SelectProps::new("dl-sorting", &sorting_items)
                        .selected(draft.sorting_index)
                        .open(sorting_open),
                    theme,
                    |_event, _window, cx| toggle_select("sorting", cx),
                    |index, _window, cx| {
                        let state = cx.global_mut::<AppState>();
                        state.draft.sorting_index = index;
                        state.open_select = None;
                    },
                    |_window, cx| close_selects(cx),
                )),
            )
            .child(
                div().flex_none().w(gpui::px(112.0)).child(
                    Button::new("dl-order")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .label(t(if draft.order_asc {
                            "filter.order_asc"
                        } else {
                            "filter.order_desc"
                        }))
                        .render(theme, |_event, _window, cx| {
                            let state = cx.global_mut::<AppState>();
                            state.draft.order_asc = !state.draft.order_asc;
                        }),
                ),
            ),
    ));

    if draft.shows_top_range() {
        body = body.child(field_row(
            theme,
            t("filter.top_range"),
            None,
            select(
                SelectProps::new("dl-top-range", &top_range_items)
                    .selected(draft.top_range_index)
                    .open(top_range_open),
                theme,
                |_event, _window, cx| toggle_select("top-range", cx),
                |index, _window, cx| {
                    let state = cx.global_mut::<AppState>();
                    state.draft.top_range_index = index;
                    state.open_select = None;
                },
                |_window, cx| close_selects(cx),
            ),
        ));
    }

    body = body.child(field_row(
        theme,
        t("filter.resolution"),
        None,
        div()
            .flex()
            .items_center()
            .gap(theme.space.xs)
            .child(
                div().flex_1().min_w_0().child(select(
                    SelectProps::new("dl-resolution", &resolution_items)
                        .selected(draft.resolution_index)
                        .open(resolution_open),
                    theme,
                    |_event, _window, cx| toggle_select("resolution", cx),
                    |index, _window, cx| {
                        let state = cx.global_mut::<AppState>();
                        state.draft.resolution_index = index;
                        state.open_select = None;
                    },
                    |_window, cx| close_selects(cx),
                )),
            )
            .when(draft.resolution_index > RESOLUTION_PRESETS.len(), |this| {
                this.child(
                    div()
                        .flex_none()
                        .w(gpui::px(160.0))
                        .child(inputs.custom_resolution.clone()),
                )
            }),
    ));

    body = body.child(field_row(
        theme,
        t("filter.ratio"),
        None,
        div()
            .flex()
            .items_center()
            .gap(theme.space.xs)
            .child(
                div().flex_1().min_w_0().child(select(
                    SelectProps::new("dl-ratio", &ratio_items)
                        .selected(draft.ratio_index)
                        .open(ratio_open),
                    theme,
                    |_event, _window, cx| toggle_select("ratio", cx),
                    |index, _window, cx| {
                        let state = cx.global_mut::<AppState>();
                        state.draft.ratio_index = index;
                        state.open_select = None;
                    },
                    |_window, cx| close_selects(cx),
                )),
            )
            .when(draft.ratio_index == 4, |this| {
                this.child(
                    div()
                        .flex_none()
                        .w(gpui::px(160.0))
                        .child(inputs.custom_ratio.clone()),
                )
            }),
    ));

    body = body.child(field_row(
        theme,
        t("filter.color"),
        None,
        select(
            SelectProps::new("dl-color", &color_items)
                .selected(draft.color_index)
                .open(color_open),
            theme,
            |_event, _window, cx| toggle_select("color", cx),
            |index, _window, cx| {
                let state = cx.global_mut::<AppState>();
                state.draft.color_index = index;
                state.open_select = None;
            },
            |_window, cx| close_selects(cx),
        ),
    ));

    body = body.child(
        div()
            .flex()
            .items_center()
            .gap(theme.space.md)
            .child(div().flex_1().child(field_row(
                theme,
                t("download.start_page"),
                None,
                page_field(theme, inputs.start_page.clone(), &start_error),
            )))
            .child(div().flex_1().child(field_row(
                theme,
                t("download.page_count"),
                None,
                page_field(theme, inputs.page_count.clone(), &count_error),
            ))),
    );

    body = body.child(field_row(
        theme,
        t("download.dir"),
        None,
        div()
            .flex()
            .items_center()
            .gap(theme.space.xs)
            .child(div().flex_1().min_w_0().child(inputs.download_dir.clone()))
            .child(
                Button::new("dl-browse")
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Sm)
                    .icon(Icon::Folder)
                    .label(t("download.browse"))
                    .render(theme, |_event, _window, cx| bridge::browse_download_dir(cx)),
            ),
    ));

    // NSFW 确认
    if draft.purity.has(PuritySet::NSFW) && !draft.nsfw_confirmed {
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(theme.space.sm)
                .p(theme.space.sm)
                .rounded(theme.radius.md)
                .bg(theme.semantic.danger.opacity(0.12))
                .border_1()
                .border_color(theme.semantic.danger.opacity(0.35))
                .child(icon(Icon::Alert, theme.font.md, theme.semantic.danger, 1.8))
                .child(
                    div()
                        .flex_1()
                        .text_size(theme.font.sm)
                        .text_color(theme.text.primary)
                        .child(t("filter.nsfw_confirm")),
                )
                .child(
                    Button::new("dl-nsfw-confirm")
                        .kind(ButtonKind::Danger)
                        .size(ButtonSize::Sm)
                        .label(t("message.confirm"))
                        .render(theme, |_event, _window, cx| bridge::confirm_nsfw(cx)),
                ),
        );
    }

    // 底部：阻断原因 + 按钮
    let footer = div()
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .pt(theme.space.sm)
        .child(div().flex_1().min_w_0().child(if reason.is_empty() {
            div()
                .text_size(theme.font.xs)
                .text_color(theme.text.tertiary)
                .child(t("app.ready"))
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(theme.space.xs)
                .child(icon(
                    Icon::Alert,
                    theme.font.sm,
                    theme.semantic.warning,
                    1.8,
                ))
                .child(
                    div()
                        .min_w_0()
                        .text_size(theme.font.xs)
                        .text_color(theme.semantic.warning)
                        .child(reason.clone()),
                )
                .into_any_element()
        }))
        .child(
            Button::new("dl-cancel")
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Md)
                .label(t("settings.cancel"))
                .render(theme, |_event, _window, cx| bridge::close_dialog(cx)),
        )
        .child(
            Button::new("dl-start")
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Lg)
                .icon(Icon::Download)
                .label(t("download.start"))
                .disabled(!reason.is_empty() || running)
                .render(theme, |_event, _window, cx| bridge::start(cx)),
        );

    let panel = crate::glass::surface(theme, GlassLevel::Overlay, theme.radius.xl)
        .flex()
        .flex_col()
        .w(gpui::px(720.0))
        .max_h_full()
        .p(theme.space.lg)
        .child(
            div()
                .id("dl-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(body),
        )
        .child(crate::glass::divider(theme))
        .child(footer);

    div()
        .id("dl-overlay")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(theme.space.xl)
        // 遮罩：压暗背景并拦截点击，点击遮罩即关闭。
        .bg(gpui::hsla(0.62, 0.3, 0.02, 0.45))
        .on_click(|_event, _window, cx| {
            close_selects(cx);
            bridge::close_dialog(cx);
        })
        .child(
            div()
                .on_mouse_down(gpui::MouseButton::Left, |_event, _window, cx| {
                    cx.stop_propagation();
                })
                .child(panel),
        )
}

/// 页码输入框 + 内联错误文案。
fn page_field(
    theme: &Theme,
    input: gpui::Entity<crate::components::TextInput>,
    error: &str,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(theme.space.xxs)
        .child(input)
        .when(!error.is_empty(), |this| {
            this.child(
                div()
                    .text_size(theme.font.xs)
                    .text_color(theme.semantic.danger)
                    .child(error.to_string()),
            )
        })
}

/// 排序枚举的本地化键。
fn sorting_key(sorting: wallhaven_core::model::enums::Sorting) -> &'static str {
    use wallhaven_core::model::enums::Sorting;
    match sorting {
        Sorting::Relevance => "sorting.relevance",
        Sorting::Random => "sorting.random",
        Sorting::DateAdded => "sorting.date_added",
        Sorting::Views => "sorting.views",
        Sorting::Favorites => "sorting.favorites",
        Sorting::Toplist => "sorting.toplist",
        Sorting::Hot => "sorting.hot",
    }
}

/// 徽标色调的便捷引用，保持与其它视图一致的导入风格。
#[allow(dead_code)]
fn tone() -> BadgeTone {
    BadgeTone::Neutral
}
