//! 反馈类组件：徽标、进度条、状态点。

use gpui::{div, prelude::*, Hsla, SharedString};

use crate::theme::Theme;

/// 徽标色调。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    /// 中性。
    Neutral,
    /// 强调。
    Accent,
    /// 成功。
    Success,
    /// 警告。
    Warning,
    /// 危险。
    Danger,
}

impl BadgeTone {
    fn color(self, theme: &Theme) -> Hsla {
        match self {
            Self::Neutral => theme.text.secondary,
            Self::Accent => theme.accent,
            Self::Success => theme.semantic.success,
            Self::Warning => theme.semantic.warning,
            Self::Danger => theme.semantic.danger,
        }
    }
}

/// 徽标。宽度自适应内容，不加前置圆点（圆点与文字基线难以对齐）。
#[must_use]
pub fn badge(
    theme: &Theme,
    label: impl Into<SharedString>,
    tone: BadgeTone,
    filled: bool,
) -> gpui::Div {
    let color = tone.color(theme);
    let (bg, fg, border) = if filled {
        (color, theme.text.on_accent, color)
    } else {
        (
            color.opacity(if theme.dark { 0.22 } else { 0.14 }),
            if theme.dark {
                color
            } else {
                theme.text.primary
            },
            color.opacity(0.4),
        )
    };

    div()
        .flex()
        .items_center()
        .justify_center()
        .h(gpui::px((20.0 * theme.density_factor()).round()))
        .px(theme.space.sm)
        .rounded(theme.radius.pill)
        .border_1()
        .border_color(border)
        .bg(bg)
        .child(
            div()
                .text_size(theme.font.xs)
                .text_color(fg)
                .child(label.into()),
        )
}

/// 进度条。`ratio` 自动钳制到 0.0–1.0。
#[must_use]
pub fn progress_bar(theme: &Theme, ratio: f32, tone: BadgeTone, height: f32) -> gpui::Div {
    let ratio = ratio.clamp(0.0, 1.0);
    let color = tone.color(theme);

    div()
        .relative()
        .w_full()
        .h(gpui::px(height))
        .rounded(theme.radius.pill)
        .bg(theme.sunken)
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .w(gpui::relative(ratio))
                .rounded(theme.radius.pill)
                .bg(color),
        )
}

/// 空状态：图标 + 标题 + 说明 + 可选操作。
#[must_use]
pub fn empty_state(
    theme: &Theme,
    icon_kind: crate::icons::Icon,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme.space.sm)
        .p(theme.space.xl)
        .child(crate::icons::icon(
            icon_kind,
            gpui::px(40.0),
            theme.text.tertiary,
            1.4,
        ))
        .child(
            div()
                .text_size(theme.font.lg)
                .text_color(theme.text.primary)
                .child(title.into()),
        )
        .child(
            div()
                .max_w(gpui::px(360.0))
                .text_size(theme.font.sm)
                .text_color(theme.text.tertiary)
                .text_center()
                .child(description.into()),
        )
}
