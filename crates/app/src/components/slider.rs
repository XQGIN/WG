//! 滑块。
//!
//! 轨道自身的边界通过一个不可见的 [`gpui::canvas`] 在布局阶段记录下来，
//! 鼠标事件据此把窗口坐标换算成比例——这样滑块不依赖任何外部布局信息，
//! 放在任何容器里都能正确响应。

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, App, Bounds, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Stateful, Window,
};

use crate::theme::Theme;

/// 数值滑块。
///
/// - `value` / `min` / `max`：当前值与取值范围。
/// - `on_change`：值变化时回调，参数是钳制后的新值。
#[must_use]
pub fn slider(
    id: impl Into<ElementId>,
    theme: &Theme,
    value: f32,
    min: f32,
    max: f32,
    disabled: bool,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let span = (max - min).max(f32::EPSILON);
    let ratio = ((value - min) / span).clamp(0.0, 1.0);
    let track_h = gpui::px(4.0);
    let knob = gpui::px((14.0 * theme.density_factor()).round());

    // 轨道边界：由 canvas 在 prepaint 阶段写入。
    let bounds_cell: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));

    let record = bounds_cell.clone();
    let probe = canvas(
        move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| record.set(bounds),
        |_bounds, _state, _window, _cx| {},
    )
    .absolute()
    .inset_0();

    let mut root = div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .w_full()
        // 命中区比视觉轨道高，拖拽时指针不易滑出。
        .h(gpui::px((22.0 * theme.density_factor()).round()))
        .child(probe)
        .child(
            div()
                .relative()
                .w_full()
                .h(track_h)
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
                        .bg(if disabled {
                            theme.text.tertiary
                        } else {
                            theme.accent
                        }),
                ),
        )
        .child(
            div()
                .absolute()
                .top(gpui::px(0.0))
                .left(gpui::relative(ratio))
                .ml(gpui::px(-knob.as_f32() / 2.0))
                .size(knob)
                .rounded_full()
                .bg(gpui::white())
                .border_1()
                .border_color(if disabled {
                    theme.text.tertiary
                } else {
                    theme.accent
                })
                .shadow(vec![crate::theme::shadow(
                    1.0,
                    4.0,
                    gpui::hsla(0.0, 0.0, 0.0, 0.30),
                )]),
        );

    if disabled {
        return root.opacity(theme.disabled_opacity()).cursor_not_allowed();
    }

    let emit = {
        let cell = bounds_cell.clone();
        let on_change = Rc::new(on_change);
        move |position: gpui::Point<Pixels>, window: &mut Window, cx: &mut App| {
            let bounds = cell.get();
            let width = bounds.size.width.as_f32();
            if width <= 0.0 {
                return;
            }
            let raw = (position.x.as_f32() - bounds.origin.x.as_f32()) / width;
            let clamped = raw.clamp(0.0, 1.0);
            (on_change)(min + clamped * span, window, cx);
        }
    };

    let emit_down = emit.clone();
    let emit_move = emit;
    root = root
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                emit_down(event.position, window, cx);
            },
        )
        .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                emit_move(event.position, window, cx);
            }
        });

    root
}
