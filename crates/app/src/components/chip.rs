//! Chip：紧凑的多选 / 单选开关。
//!
//! 与按钮的区别：chip 表达「已选中 / 未选中」两种稳定状态，而不是一次性动作。
//! 状态由调用方持有，点击只负责回调——这样同一组 chip 的互斥/多选语义不会散落在组件里。

use gpui::{div, prelude::*, App, ClickEvent, ElementId, Hsla, SharedString, Stateful, Window};

use crate::icons::{icon, Icon};
use crate::theme::Theme;

/// 多选 chip。`tint` 为语义色（如纯度的绿/黄/红），`None` 表示使用强调色。
#[must_use]
pub fn chip(
    id: impl Into<ElementId>,
    theme: &Theme,
    label: impl Into<SharedString>,
    selected: bool,
    tint: Option<Hsla>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let tint = tint.unwrap_or(theme.accent);
    let (bg, border, fg) = if selected {
        (
            tint.opacity(if theme.dark { 0.30 } else { 0.18 }),
            tint.opacity(0.75),
            if theme.dark {
                tint.opacity(1.0)
            } else {
                theme.text.primary
            },
        )
    } else {
        let material = theme.glass(crate::theme::GlassLevel::Card);
        (material.fill, material.rim, theme.text.secondary)
    };

    // 悬停 / 按下叠在原底色上（`theme::layer`），不替换：替换会让未选中的 chip
    // 在悬停时丢掉玻璃底色。
    let hover_bg = crate::theme::layer(
        bg,
        if selected {
            tint.opacity(0.14)
        } else {
            theme.hover()
        },
    );
    let pressed_bg = crate::theme::layer(bg, theme.pressed());
    let hover_border = crate::theme::layer(border, theme.text.primary.opacity(0.10));

    div()
        .id(id)
        .flex()
        .items_center()
        .gap(theme.space.xs)
        .h(gpui::px((26.0 * theme.density_factor()).round()))
        .px(theme.space.sm)
        .rounded(theme.radius.pill)
        .border_1()
        .border_color(border)
        .bg(bg)
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg).border_color(hover_border))
        .active(move |style| style.bg(pressed_bg))
        .on_click(on_click)
        .child(div().size(gpui::px(6.0)).rounded_full().bg(if selected {
            tint
        } else {
            theme.text.tertiary.opacity(0.5)
        }))
        .child(
            div()
                .text_size(theme.font.sm)
                .text_color(fg)
                .child(label.into()),
        )
}

/// 单选 chip。选中态不自行切换，由调用方在回调里改状态。
#[must_use]
pub fn radio_chip(
    id: impl Into<ElementId>,
    theme: &Theme,
    label: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let (bg, border, fg) = if selected {
        (theme.selected(), theme.accent_soft(), theme.text.primary)
    } else {
        let material = theme.glass(crate::theme::GlassLevel::Card);
        (material.fill, material.rim, theme.text.secondary)
    };
    let hover_bg = crate::theme::layer(
        bg,
        if selected {
            theme.selected()
        } else {
            theme.hover()
        },
    );
    let pressed_bg = crate::theme::layer(bg, theme.pressed());
    let hover_border = crate::theme::layer(border, theme.text.primary.opacity(0.10));

    div()
        .id(id)
        .flex()
        .items_center()
        .h(gpui::px((26.0 * theme.density_factor()).round()))
        .px(theme.space.sm)
        .rounded(theme.radius.md)
        .border_1()
        .border_color(border)
        .bg(bg)
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg).border_color(hover_border))
        .active(move |style| style.bg(pressed_bg))
        .on_click(on_click)
        .child(
            div()
                .text_size(theme.font.sm)
                .text_color(fg)
                .child(label.into()),
        )
}

/// 带前置图标的导航条目（活动栏 / 设置分组）。
#[must_use]
pub fn nav_item(
    id: impl Into<ElementId>,
    theme: &Theme,
    icon_kind: Icon,
    label: impl Into<SharedString>,
    selected: bool,
    trailing: Option<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let fg = if selected {
        theme.text.primary
    } else {
        theme.text.secondary
    };

    let base = if selected {
        theme.selected()
    } else {
        gpui::transparent_black()
    };
    let hover_bg = crate::theme::layer(
        base,
        if selected {
            theme.selected()
        } else {
            theme.hover()
        },
    );
    let pressed_bg = crate::theme::layer(base, theme.pressed());

    let mut row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .w_full()
        .h(gpui::px((30.0 * theme.density_factor()).round()))
        .px(theme.space.sm)
        .rounded(theme.radius.md)
        .bg(base)
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .active(move |style| style.bg(pressed_bg))
        .on_click(on_click)
        .child(icon(
            icon_kind,
            theme.font.md,
            if selected { theme.accent } else { fg },
            1.7,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(theme.font.md)
                .text_color(fg)
                .child(label.into()),
        );

    if let Some(trailing) = trailing {
        row = row.child(
            div()
                .text_size(theme.font.xs)
                .text_color(theme.text.tertiary)
                .child(trailing),
        );
    }
    row
}
