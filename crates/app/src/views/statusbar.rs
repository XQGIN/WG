//! 状态栏：进度、状态文本与统计徽标。

use gpui::{div, prelude::*, App};

use crate::components::feedback::{badge, progress_bar, BadgeTone};
use crate::state::AppState;
use crate::theme::{GlassLevel, Theme};
use wallhaven_core::events::RunPhase;

/// 状态栏高度。
pub fn height(theme: &Theme) -> gpui::Pixels {
    gpui::px((34.0 * theme.density_factor()).round())
}

/// 渲染状态栏。
pub fn render(theme: &Theme, cx: &mut App) -> impl gpui::IntoElement {
    let (phase, progress, detail, error, stats, toast) = {
        let state = cx.global::<AppState>();
        (
            state.phase,
            state.progress,
            state.status_detail.clone(),
            state.error.clone(),
            state.stats,
            state.toast.clone(),
        )
    };

    let status_text = match (&error, &toast) {
        (Some(err), _) => err.clone(),
        (None, Some(toast)) => toast.clone(),
        (None, None) => {
            if detail.is_empty() {
                cx.global::<AppState>().t(phase.i18n_key())
            } else {
                detail
            }
        }
    };
    let tone = phase_tone(phase, error.is_some());

    let mut bar = crate::glass::surface(theme, GlassLevel::Chrome, gpui::px(0.))
        .flex()
        .items_center()
        .gap(theme.space.md)
        .w_full()
        .h(height(theme))
        .px(theme.space.md);

    bar = bar.child(
        div()
            .w(gpui::px(180.0))
            .flex_none()
            .child(progress_bar(theme, progress, tone, 4.0)),
    );

    bar = bar.child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(theme.font.sm)
            .text_color(if error.is_some() {
                theme.semantic.danger
            } else {
                theme.text.secondary
            })
            .child(status_text),
    );

    bar.child(
        div()
            .flex()
            .items_center()
            .gap(theme.space.xs)
            .child(badge(
                theme,
                format!(
                    "{} {}",
                    cx.global::<AppState>().t("stats.total"),
                    stats.total
                ),
                BadgeTone::Neutral,
                false,
            ))
            .child(badge(
                theme,
                format!(
                    "{} {}",
                    cx.global::<AppState>().t("stats.downloaded"),
                    stats.downloaded
                ),
                BadgeTone::Success,
                false,
            ))
            .child(badge(
                theme,
                format!(
                    "{} {}",
                    cx.global::<AppState>().t("stats.skipped"),
                    stats.skipped
                ),
                BadgeTone::Warning,
                false,
            ))
            .child(badge(
                theme,
                format!(
                    "{} {}",
                    cx.global::<AppState>().t("stats.failed"),
                    stats.failed
                ),
                BadgeTone::Danger,
                false,
            )),
    )
}

/// 阶段对应的徽标色调。
fn phase_tone(phase: RunPhase, has_error: bool) -> BadgeTone {
    if has_error {
        return BadgeTone::Danger;
    }
    match phase {
        RunPhase::Completed => BadgeTone::Success,
        RunPhase::PartialFailure => BadgeTone::Warning,
        RunPhase::Cancelled | RunPhase::Pausing => BadgeTone::Neutral,
        RunPhase::RateLimited => BadgeTone::Warning,
        _ => BadgeTone::Accent,
    }
}
