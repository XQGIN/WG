//! 开关与复选框。

use gpui::{div, prelude::*, App, ClickEvent, ElementId, Stateful, Window};

use crate::theme::Theme;

/// 拨动开关。状态由调用方持有。
#[must_use]
pub fn switch(
    id: impl Into<ElementId>,
    theme: &Theme,
    checked: bool,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let track = gpui::px((34.0 * theme.density_factor()).round());
    let knob = gpui::px((16.0 * theme.density_factor()).round());
    let track_bg = if checked { theme.accent } else { theme.sunken };
    // 悬停叠在轨道底色上，不替换（替换会让未选中的开关在悬停时丢掉凹陷底色）。
    let track_hover = crate::theme::layer(
        track_bg,
        if checked {
            gpui::white().opacity(0.14)
        } else {
            theme.hover()
        },
    );

    let mut root = div()
        .id(id)
        .relative()
        .w(track)
        .h(gpui::px((22.0 * theme.density_factor()).round()))
        .rounded(theme.radius.pill)
        .border_1()
        .border_color(if checked {
            theme.accent.opacity(0.9)
        } else {
            theme.hairline
        })
        .bg(track_bg)
        .child(
            div()
                .absolute()
                .top(gpui::px(2.0))
                .left(if checked {
                    gpui::px(track.as_f32() - knob.as_f32() - 4.0)
                } else {
                    gpui::px(2.0)
                })
                .size(knob)
                .rounded_full()
                .bg(gpui::white())
                .shadow(vec![crate::theme::shadow(
                    1.0,
                    3.0,
                    gpui::hsla(0.0, 0.0, 0.0, 0.28),
                )]),
        );

    if disabled {
        return root.opacity(theme.disabled_opacity()).cursor_not_allowed();
    }

    root = root
        .cursor_pointer()
        .hover(move |style| style.bg(track_hover))
        .on_click(on_click);
    root
}
