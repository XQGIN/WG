//! 顶栏：标识、路由标题、搜索框、工具按钮与窗口控制。
//!
//! 窗口使用自定义标题栏（`TitlebarOptions::appears_transparent`），因此拖动区、
//! 最小化 / 最大化 / 关闭都要自己画。拖动区用 `on_mouse_down` 触发
//! [`gpui::Window::start_window_move`]；按钮上要 `stop_propagation`，
//! 否则点击按钮会被当成拖动窗口。

use gpui::{div, prelude::*, App, MouseButton, Window};

use crate::app::Inputs;
use crate::bridge;
use crate::components::feedback::BadgeTone;
use crate::components::{badge, Button, ButtonKind, ButtonSize};
use crate::icons::{icon, Icon};
use crate::state::{AppState, Route};
use crate::theme::{GlassLevel, Theme};
use wallhaven_core::events::RunPhase;

/// 顶栏高度。
pub fn height(theme: &Theme) -> gpui::Pixels {
    gpui::px((44.0 * theme.density_factor()).round())
}

/// 渲染顶栏。
pub fn render(
    inputs: &Inputs,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> impl gpui::IntoElement {
    let (route, running, phase, dark) = {
        let state = cx.global::<AppState>();
        (
            state.route,
            state.running,
            state.phase,
            state.themed_config().general.theme == wallhaven_core::ThemeMode::Dark,
        )
    };

    let title = match route {
        Route::Downloads => cx.global::<AppState>().t("list.title"),
        Route::Settings => cx.global::<AppState>().t("settings.title"),
        Route::About => cx.global::<AppState>().t("about.title"),
    };

    let mut bar = crate::glass::surface(theme, GlassLevel::Chrome, gpui::px(0.))
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .w_full()
        .h(height(theme))
        .px(theme.space.sm)
        .child(
            drag_area(theme).child(logo(theme)).child(
                div()
                    .text_size(theme.font.md)
                    .text_color(theme.text.secondary)
                    .child(title),
            ),
        );

    // 状态徽标：仅在非空闲时出现，避免空闲态顶栏出现无信息量的标签。
    if phase != RunPhase::Idle {
        bar = bar.child(badge(
            theme,
            cx.global::<AppState>().t(phase.i18n_key()),
            if running {
                BadgeTone::Accent
            } else {
                BadgeTone::Neutral
            },
            false,
        ));
    }

    bar = bar.child(drag_area(theme).flex_1().min_w_0());
    if route == Route::Downloads {
        bar = bar.child(
            div()
                .w(gpui::px(320.0))
                .max_w_full()
                .flex()
                .items_center()
                .gap(theme.space.xs)
                .child(icon(Icon::Search, theme.font.md, theme.text.tertiary, 1.7))
                .child(div().flex_1().min_w_0().child(inputs.search.clone())),
        );
    }
    bar = bar.child(div().flex_1().min_w_0());

    bar = bar
        .child(
            Button::new("tb-new")
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Sm)
                .icon(Icon::Plus)
                .label(cx.global::<AppState>().t("action.new_download"))
                .disabled(running)
                .render(theme, |_event, _window, cx| {
                    close_all_selects(cx);
                    bridge::open_dialog(cx);
                }),
        )
        .child(
            Button::new("tb-stop")
                .kind(ButtonKind::Danger)
                .size(ButtonSize::Sm)
                .icon(Icon::Stop)
                .label(cx.global::<AppState>().t("download.stop"))
                .disabled(!running)
                .render(theme, |_event, _window, cx| bridge::stop(cx)),
        )
        .child(
            Button::new("tb-theme")
                .kind(ButtonKind::Ghost)
                .size(ButtonSize::Sm)
                .icon(if dark { Icon::Sun } else { Icon::Moon })
                .render(theme, |_event, _window, cx| bridge::toggle_theme(cx)),
        )
        .child(
            Button::new("tb-settings")
                .kind(ButtonKind::Ghost)
                .size(ButtonSize::Sm)
                .icon(Icon::Sliders)
                .active(route == Route::Settings)
                .render(theme, |_event, _window, cx| {
                    if cx.global::<AppState>().route == Route::Settings {
                        bridge::leave_settings(cx);
                    } else {
                        bridge::open_settings(cx);
                    }
                }),
        );

    bar.child(window_controls(theme, window))
}

fn close_all_selects(cx: &mut App) {
    crate::app::close_selects(cx);
}

/// 可拖动窗口的空白区域。
///
/// 只把拖动绑定在空白处，而不是整条顶栏——顶栏上的按钮若被拖动区的
/// `on_mouse_down` 捕获，会进入系统的模态移动循环，鼠标抬起事件被吞掉，
/// 点击就永远不会触发。
fn drag_area(theme: &Theme) -> gpui::Div {
    let _ = theme;
    div()
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .h_full()
        .on_mouse_down(MouseButton::Left, |_event, window, _cx| {
            window.start_window_move();
        })
}

/// 应用标识：内嵌图标（与旧 Python 工程同一图案），解码失败时回退渐变底 + WG 字样。
fn logo(theme: &Theme) -> gpui::Div {
    let size = gpui::px((26.0 * theme.density_factor()).round());
    crate::images::brand_mark(theme, size, theme.radius.md)
}

/// 窗口控制按钮。
fn window_controls(theme: &Theme, window: &mut Window) -> gpui::Div {
    let maximized = window.is_maximized();
    let btn = |id: &'static str, kind: Icon, danger: bool| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(gpui::px(34.0))
            .h(gpui::px(28.0))
            .rounded(theme.radius.sm)
            .cursor_pointer()
            .hover(move |style| {
                style.bg(if danger {
                    theme.semantic.danger.opacity(0.85)
                } else {
                    theme.hover()
                })
            })
            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(icon(kind, gpui::px(14.0), theme.text.secondary, 1.6))
    };

    div()
        .flex()
        .items_center()
        .gap(gpui::px(2.0))
        .ml(theme.space.xs)
        .child(
            btn("wc-min", Icon::Minimize, false).on_click(|_event, window, _cx| {
                window.minimize_window();
            }),
        )
        .child(
            btn(
                "wc-max",
                if maximized {
                    Icon::Restore
                } else {
                    Icon::Maximize
                },
                false,
            )
            .on_click(|_event, window, _cx| {
                window.zoom_window();
            }),
        )
        .child(
            btn("wc-close", Icon::Close, true).on_click(|_event, window, cx| {
                // 开启「关闭时最小化到托盘」时只藏窗口，不退出（见 `bridge::close_to_tray`）。
                if !crate::bridge::close_to_tray(cx) {
                    window.remove_window();
                }
            }),
        )
}
