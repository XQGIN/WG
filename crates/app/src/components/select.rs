//! 下拉选择。
//!
//! 展开态由调用方持有（`open`），展开层用 `deferred(anchored(..))` 画在所有兄弟节点之上，
//! 并通过 `on_mouse_down_out` 在点击外部时收起——这是 GPUI 官方弹层示例的做法，
//! 不需要额外的全局遮罩。

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    anchored, deferred, div, prelude::*, Anchor, App, ClickEvent, ElementId, SharedString,
    Stateful, Window,
};

use crate::icons::{icon, Icon};
use crate::theme::{GlassLevel, Theme};

/// 下拉中的一项。
#[derive(Debug, Clone)]
pub struct SelectItem {
    /// 显示文本。
    pub label: SharedString,
    /// 左侧色块（颜色下拉用）。
    pub swatch: Option<gpui::Hsla>,
}

impl SelectItem {
    /// 纯文本项。
    #[must_use]
    pub fn text(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            swatch: None,
        }
    }

    /// 带色块的项。
    #[must_use]
    pub fn swatch(label: impl Into<SharedString>, swatch: gpui::Hsla) -> Self {
        Self {
            label: label.into(),
            swatch: Some(swatch),
        }
    }
}

/// 下拉的数据部分。
///
/// 把「状态」与「回调」分开：状态放在这个结构里（构造后即固定），
/// 回调作为 [`select`] 的参数传入，调用点读起来是「渲染什么」与「点了之后做什么」两段。
pub struct SelectProps<'a> {
    id: ElementId,
    items: &'a [SelectItem],
    selected: usize,
    open: bool,
}

impl<'a> SelectProps<'a> {
    /// 新建。`id` 必须全局唯一。
    #[must_use]
    pub fn new(id: impl Into<ElementId>, items: &'a [SelectItem]) -> Self {
        Self {
            id: id.into(),
            items,
            selected: 0,
            open: false,
        }
    }

    /// 当前选中项下标。
    #[must_use]
    pub fn selected(mut self, selected: usize) -> Self {
        self.selected = selected;
        self
    }

    /// 是否展开。
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

/// 下拉选择。
///
/// - `on_toggle`：点击触发器。
/// - `on_select`：选中某一项，参数为下标。
/// - `on_close`：点击展开层外部时收起。
#[must_use]
pub fn select(
    props: SelectProps<'_>,
    theme: &Theme,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let SelectProps {
        id,
        items,
        selected,
        open,
    } = props;
    let height = gpui::px((30.0 * theme.density_factor()).round());
    let current = items.get(selected);
    let _material = theme.glass(GlassLevel::Card);

    let mut trigger_content = div()
        .flex()
        .items_center()
        .gap(theme.space.xs)
        .min_w_0()
        .flex_1();
    if let Some(swatch) = current.and_then(|i| i.swatch) {
        trigger_content = trigger_content.child(
            div()
                .size(gpui::px(12.0))
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(theme.hairline)
                .bg(swatch),
        );
    }
    trigger_content = trigger_content.child(
        div()
            .min_w_0()
            .truncate()
            .text_size(theme.font.md)
            .text_color(theme.text.primary)
            .child(
                current
                    .map(|i| i.label.clone())
                    .unwrap_or_else(|| SharedString::from("—")),
            ),
    );

    let trigger_bg = theme.sunken;
    let trigger_hover = crate::theme::layer(trigger_bg, theme.hover());

    let mut root = div()
        .id(id.clone())
        .relative()
        .flex()
        .items_center()
        .gap(theme.space.xs)
        .h(height)
        .px(theme.space.sm)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(if open {
            theme.accent_soft()
        } else {
            theme.hairline
        })
        .bg(trigger_bg)
        .child(trigger_content)
        .child(icon(
            if open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            },
            theme.font.sm,
            theme.text.tertiary,
            1.8,
        ));

    root = root
        .cursor_pointer()
        .hover(move |style| style.bg(trigger_hover))
        .on_click(on_toggle);

    if open {
        let on_select = Rc::new(on_select);
        let list_id = ElementId::NamedChild(Arc::new(id.clone()), SharedString::from("list"));
        let mut list = div()
            .id(list_id)
            .flex()
            .flex_col()
            .min_w(gpui::px(180.0))
            .max_h(gpui::px(280.0))
            .overflow_y_scroll()
            .p(theme.space.xxs);

        for (index, item) in items.iter().enumerate() {
            let is_selected = index == selected;
            let row_base = if is_selected {
                theme.selected()
            } else {
                gpui::transparent_black()
            };
            let row_hover = crate::theme::layer(
                row_base,
                if is_selected {
                    theme.selected()
                } else {
                    theme.hover()
                },
            );
            let mut row = div()
                .id(ElementId::NamedChild(
                    Arc::new(id.clone()),
                    SharedString::from(format!("opt-{index}")),
                ))
                .flex()
                .items_center()
                .gap(theme.space.xs)
                .h(gpui::px((26.0 * theme.density_factor()).round()))
                .px(theme.space.sm)
                .rounded(theme.radius.sm)
                .bg(row_base)
                .cursor_pointer()
                .hover(move |style| style.bg(row_hover))
                .child(
                    div()
                        .w(gpui::px(14.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(is_selected, |this| {
                            this.child(icon(Icon::Check, theme.font.xs, theme.accent, 2.4))
                        }),
                );

            if let Some(swatch) = item.swatch {
                row = row.child(
                    div()
                        .size(gpui::px(12.0))
                        .rounded(theme.radius.sm)
                        .border_1()
                        .border_color(theme.hairline)
                        .bg(swatch),
                );
            }

            row = row.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(theme.font.md)
                    .text_color(if is_selected {
                        theme.text.primary
                    } else {
                        theme.text.secondary
                    })
                    .child(item.label.clone()),
            );

            let on_select = on_select.clone();
            list = list.child(row.on_click(move |_event, window, cx| on_select(index, window, cx)));
        }

        let popover = crate::glass::surface(theme, GlassLevel::Overlay, theme.radius.md)
            .child(list)
            .on_mouse_down_out(move |_event, window, cx| on_close(window, cx));

        root = root.child(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .snap_to_window_with_margin(gpui::px(8.0))
                    .child(popover),
            )
            .priority(10),
        );
    }

    root
}
