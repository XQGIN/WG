//! 活动栏：路由入口。
//!
//! 只放两个路由（下载 / 设置）。筛选与下载配置不在这里——它们收进「新建下载」对话框，
//! 这样活动栏在窄窗口下也不会挤占内容区。

use gpui::{div, prelude::*, App};

use crate::bridge;
use crate::components::chip::nav_item;
use crate::icons::{icon, Icon};
use crate::state::{AppState, Route};
use crate::theme::{GlassLevel, Theme};

/// 活动栏宽度。
pub fn width(theme: &Theme) -> gpui::Pixels {
    gpui::px((188.0 * theme.density_factor()).round())
}

/// 渲染活动栏。
pub fn render(theme: &Theme, cx: &mut App) -> impl gpui::IntoElement {
    let (route, counts, running) = {
        let state = cx.global::<AppState>();
        (state.route, state.status_counts(), state.running)
    };

    let mut bar = crate::glass::surface(theme, GlassLevel::Chrome, gpui::px(0.))
        .flex()
        .flex_col()
        .gap(theme.space.xs)
        .w(width(theme))
        .h_full()
        .p(theme.space.sm);

    bar = bar.child(
        div()
            .text_size(theme.font.xs)
            .text_color(theme.text.tertiary)
            .px(theme.space.sm)
            .pb(theme.space.xxs)
            .child(cx.global::<AppState>().t("list.section_status")),
    );

    bar = bar.child(nav_item(
        "rail-downloads",
        theme,
        Icon::Download,
        cx.global::<AppState>().t("list.title"),
        route == Route::Downloads,
        Some(counts.0.to_string().into()),
        |_event, _window, cx| bridge::goto_downloads(cx),
    ));

    bar = bar.child(nav_item(
        "rail-settings",
        theme,
        Icon::Sliders,
        cx.global::<AppState>().t("settings.title"),
        route == Route::Settings,
        None,
        |_event, _window, cx| {
            if cx.global::<AppState>().route != Route::Settings {
                bridge::open_settings(cx);
            }
        },
    ));

    bar = bar.child(nav_item(
        "rail-about",
        theme,
        Icon::Alert,
        cx.global::<AppState>().t("about.title"),
        route == Route::About,
        None,
        |_event, _window, cx| bridge::open_about(cx),
    ));

    // 运行指示：下载进行中在活动栏底部给一个脉动点，缩到窄窗口时也能看出状态。
    bar = bar.child(div().flex_1());
    if running {
        bar = bar.child(
            div()
                .flex()
                .items_center()
                .gap(theme.space.xs)
                .px(theme.space.sm)
                .py(theme.space.xs)
                .rounded(theme.radius.md)
                .bg(theme.selected())
                .child(icon(Icon::Dot, gpui::px(10.0), theme.accent, 1.0))
                .child(
                    div()
                        .text_size(theme.font.xs)
                        .text_color(theme.text.secondary)
                        .child(cx.global::<AppState>().t("status.phase.downloading")),
                ),
        );
    }

    bar.child(
        div()
            .flex()
            .items_center()
            .gap(theme.space.xs)
            .px(theme.space.sm)
            .pt(theme.space.xs)
            .text_size(theme.font.xs)
            .text_color(theme.text.tertiary)
            .child(icon(Icon::Palette, theme.font.xs, theme.text.tertiary, 1.6))
            .child(format!("Wallhaven Go v{}", env!("CARGO_PKG_VERSION"))),
    )
}
