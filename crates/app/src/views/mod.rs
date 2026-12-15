//! 视图模块。
//!
//! 每个视图都是「给定主题与上下文，返回元素」的纯函数，不持有状态——状态全部在
//! [`crate::state::AppState`] 里。这样调整布局只需要改一个文件，不会牵动状态逻辑。

pub mod about;
pub mod dialog;
pub mod downloads;
pub mod rail;
pub mod settings;
pub mod statusbar;
pub mod titlebar;

use gpui::{div, prelude::*, Div};

use crate::theme::Theme;

/// 表单里的一行：标签 + 控件 + 可选说明。
#[must_use]
pub fn field_row(
    theme: &Theme,
    label: impl Into<gpui::SharedString>,
    description: Option<gpui::SharedString>,
    control: impl IntoElement,
) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .gap(theme.space.md)
        .w_full()
        .min_h(gpui::px((34.0 * theme.density_factor()).round()))
        .child(
            div()
                .w(gpui::px(200.0))
                .flex_none()
                .flex()
                .flex_col()
                .gap(theme.space.xxs)
                .child(
                    div()
                        .text_size(theme.font.md)
                        .text_color(theme.text.primary)
                        .child(label.into()),
                ),
        )
        .child(div().flex_1().min_w_0().child(control));

    if let Some(description) = description {
        row = row.child(
            div()
                .flex_none()
                .max_w(gpui::px(260.0))
                .text_size(theme.font.xs)
                .text_color(theme.text.tertiary)
                .child(description),
        );
    }
    row
}

/// 分组标题。
#[must_use]
pub fn section_title(theme: &Theme, title: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(theme.font.lg)
        .text_color(theme.text.primary)
        .pb(theme.space.xs)
        .child(title.into())
}

/// 分组说明。
#[must_use]
pub fn section_hint(theme: &Theme, hint: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(theme.font.xs)
        .text_color(theme.text.tertiary)
        .pb(theme.space.sm)
        .child(hint.into())
}
