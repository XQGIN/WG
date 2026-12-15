//! 关于页。
//!
//! 结构参考 FluxDown 的 `crates/settings/src/sections/about.rs`：它不是一张居中的卡片，
//! 而是**与设置页同构的分区列表**——每个分区有标题，每一行左侧是名称、右侧是控件或链接按钮。
//!
//! 本页的分区：
//!
//! 1. 版本：当前版本 + 「复制诊断信息」
//! 2. 项目：项目主页 / 问题反馈 / Wallhaven API
//! 3. 运行环境：系统、配置目录、下载目录、代理模式、日志级别
//! 4. 开源致谢：所用第三方库
//!
//! 「复制诊断信息」把排查问题最常用的字段一次性写进剪贴板，回报问题时直接粘贴即可。

use gpui::{div, prelude::*, App, SharedString};

use crate::components::{Button, ButtonKind, ButtonSize};
use crate::icons::{icon, Icon};
use crate::state::AppState;
use crate::theme::{GlassLevel, Theme};

/// 项目主页。
pub const PROJECT_URL: &str = "https://github.com/XQGIN/WG";
/// 问题反馈。
pub const ISSUES_URL: &str = "https://github.com/XQGIN/WG/issues";
/// Wallhaven 官网（API 文档与壁纸来源）。
pub const WALLHAVEN_URL: &str = "https://wallhaven.cc";

/// 开源致谢：第三方库与其主页。
const CREDITS: &[(&str, &str, &str)] = &[
    (
        "GPUI",
        "Zed 编辑器的 GPU 加速 UI 框架",
        "https://github.com/zed-industries/zed",
    ),
    (
        "reqwest",
        "HTTP 客户端",
        "https://github.com/seanmonstar/reqwest",
    ),
    ("tokio", "异步运行时", "https://github.com/tokio-rs/tokio"),
    ("image", "图片解码", "https://github.com/image-rs/image"),
    ("arboard", "剪贴板", "https://github.com/1Password/arboard"),
    ("rfd", "原生文件对话框", "https://github.com/PolyMeilex/rfd"),
];

/// 渲染关于页。
pub fn render(theme: &Theme, cx: &mut App) -> impl gpui::IntoElement {
    let t = |key: &'static str| cx.global::<AppState>().t(key);

    div()
        .id("about-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(theme.space.xxl)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.space.lg)
                .max_w(gpui::px(760.0))
                .mx_auto()
                .child(header(theme, cx))
                .child(version_section(theme, cx, &t))
                .child(project_section(theme, cx, &t))
                .child(runtime_section(theme, cx, &t))
                .child(credits_section(theme, cx, &t)),
        )
}

/// 顶部标识：图标 + 名称 + 简介。
fn header(theme: &Theme, cx: &App) -> gpui::Div {
    let logo = gpui::px((52.0 * theme.density_factor()).round());
    div()
        .flex()
        .items_center()
        .gap(theme.space.md)
        .child(crate::images::brand_mark(theme, logo, theme.radius.lg))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.space.xxs)
                .child(
                    div()
                        .text_size(theme.font.xxl)
                        .text_color(theme.text.primary)
                        .child("Wallhaven Go"),
                )
                .child(
                    div()
                        .text_size(theme.font.sm)
                        .text_color(theme.text.tertiary)
                        .child(cx.global::<AppState>().t("about.description")),
                ),
        )
}

/// 分区容器：标题 + 若干行。
fn section(theme: &Theme, title: Option<String>, rows: Vec<gpui::AnyElement>) -> gpui::Div {
    let mut container = crate::glass::surface(theme, GlassLevel::Panel, theme.radius.lg)
        .flex()
        .flex_col()
        .w_full()
        .p(theme.space.md);

    if let Some(title) = title {
        container = container.child(
            div()
                .text_size(theme.font.md)
                .text_color(theme.text.primary)
                .pb(theme.space.xs)
                .child(title),
        );
    }

    let mut body = div().flex().flex_col();
    let count = rows.len();
    for (index, row) in rows.into_iter().enumerate() {
        body = body.child(row);
        if index + 1 < count {
            body = body.child(crate::glass::divider(theme));
        }
    }
    container.child(body)
}

/// 一行：左侧名称（+ 可选说明），右侧控件。
fn row(
    theme: &Theme,
    label: impl Into<SharedString>,
    description: Option<String>,
    control: gpui::AnyElement,
) -> gpui::AnyElement {
    let mut left = div()
        .flex()
        .flex_col()
        .gap(theme.space.xxs)
        .min_w_0()
        .flex_1()
        .child(
            div()
                .text_size(theme.font.md)
                .text_color(theme.text.primary)
                .child(label.into()),
        );
    if let Some(description) = description {
        left = left.child(
            div()
                .text_size(theme.font.xs)
                .text_color(theme.text.tertiary)
                .child(description),
        );
    }

    div()
        .flex()
        .items_center()
        .gap(theme.space.md)
        .w_full()
        .py(theme.space.sm)
        .child(left)
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// 只读值。
fn value(theme: &Theme, text: impl Into<SharedString>) -> gpui::AnyElement {
    div()
        .text_size(theme.font.sm)
        .text_color(theme.text.secondary)
        .child(text.into())
        .into_any_element()
}

/// 链接按钮。
fn link_button(
    theme: &Theme,
    id: &'static str,
    label: String,
    url: &'static str,
) -> gpui::AnyElement {
    Button::new(id)
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Sm)
        .icon(Icon::Link)
        .label(label)
        .render(theme, move |_event, _window, _cx| open_url(url))
        .into_any_element()
}

fn version_section(theme: &Theme, cx: &App, t: &dyn Fn(&'static str) -> String) -> gpui::Div {
    let _ = cx;
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let copy_label = t("about.copy_diagnostics");

    section(
        theme,
        Some("Wallhaven Go".to_string()),
        vec![
            row(
                theme,
                t("about.version"),
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space.sm)
                    .child(value(theme, version))
                    .child(
                        Button::new("about-copy-diagnostics")
                            .kind(ButtonKind::Secondary)
                            .size(ButtonSize::Sm)
                            .icon(Icon::Copy)
                            .label(copy_label)
                            .render(theme, |_event, _window, cx| copy_diagnostics(cx))
                            .into_any_element(),
                    )
                    .into_any_element(),
            ),
            row(
                theme,
                t("about.framework"),
                None,
                value(theme, "GPUI 0.3.0"),
            ),
            row(theme, t("about.license"), None, value(theme, "GPL-3.0")),
        ],
    )
}

fn project_section(theme: &Theme, cx: &App, t: &dyn Fn(&'static str) -> String) -> gpui::Div {
    let _ = cx;
    section(
        theme,
        Some(t("about.section.project")),
        vec![
            row(
                theme,
                t("about.repository"),
                Some(t("about.repository.desc")),
                link_button(theme, "about-repo", t("about.open"), PROJECT_URL),
            ),
            row(
                theme,
                t("about.issues"),
                Some(t("about.issues.desc")),
                link_button(theme, "about-issues", t("about.open"), ISSUES_URL),
            ),
            row(
                theme,
                t("about.wallhaven"),
                Some(t("about.wallhaven.desc")),
                link_button(theme, "about-wallhaven", t("about.open"), WALLHAVEN_URL),
            ),
        ],
    )
}

fn runtime_section(theme: &Theme, cx: &App, t: &dyn Fn(&'static str) -> String) -> gpui::Div {
    let (root, download_dir, proxy, log_level) = {
        let state = cx.global::<AppState>();
        (
            state.root.clone(),
            state.config.effective_download_dir(),
            state.config.download.proxy_mode,
            state.config.advanced.log_level,
        )
    };
    let config_path = root.join(wallhaven_core::config::SETTINGS_FILE);

    section(
        theme,
        Some(t("about.section.runtime")),
        vec![
            row(
                theme,
                t("about.os"),
                None,
                value(
                    theme,
                    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
                ),
            ),
            row(
                theme,
                t("about.config_dir"),
                Some(config_path.to_string_lossy().into_owned()),
                Button::new("about-open-config")
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Sm)
                    .icon(Icon::Folder)
                    .label(t("about.open_folder"))
                    .render(theme, move |_event, _window, _cx| open_folder(&root))
                    .into_any_element(),
            ),
            row(
                theme,
                t("about.download_dir"),
                Some(download_dir.to_string_lossy().into_owned()),
                Button::new("about-open-downloads")
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Sm)
                    .icon(Icon::Folder)
                    .label(t("about.open_folder"))
                    .render(theme, move |_event, _window, _cx| {
                        open_folder(&download_dir)
                    })
                    .into_any_element(),
            ),
            row(
                theme,
                t("about.proxy"),
                None,
                value(theme, t(proxy.i18n_key())),
            ),
            row(
                theme,
                t("about.log_level"),
                None,
                value(theme, log_level.as_str().to_string()),
            ),
        ],
    )
}

fn credits_section(theme: &Theme, cx: &App, t: &dyn Fn(&'static str) -> String) -> gpui::Div {
    let _ = cx;
    let rows = CREDITS
        .iter()
        .map(|(name, desc, url)| {
            row(
                theme,
                *name,
                Some((*desc).to_string()),
                link_button(theme, "about-credit", t("about.open"), url),
            )
        })
        .collect();

    section(theme, Some(t("about.section.credits")), rows)
}

/// 把排查问题最常用的字段写进剪贴板。
fn copy_diagnostics(cx: &mut App) {
    let text = {
        let state = cx.global::<AppState>();
        let cfg = &state.config;
        format!(
            "Wallhaven Go v{}\n\
             OS: {} {}\n\
             根目录: {}\n\
             下载目录: {}\n\
             代理模式: {}\n\
             并发/超时/重试: {} / {}s / {}\n\
             主题: {:?}  配色: {}\n\
             日志级别: {}\n\
             语言: {:?}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            state.root.display(),
            cfg.effective_download_dir().display(),
            cfg.download.proxy_mode.i18n_key(),
            cfg.download.concurrency,
            cfg.download.timeout_secs,
            cfg.download.retry_count,
            cfg.general.theme,
            cfg.appearance.accent_scheme,
            cfg.advanced.log_level.as_str(),
            cfg.general.language,
        )
    };

    match arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
        Ok(()) => {
            let state = cx.global_mut::<AppState>();
            state.toast = Some(state.t("about.diagnostics_copied"));
        }
        Err(err) => tracing::warn!("复制诊断信息失败: {err}"),
    }
}

/// 用系统默认浏览器打开链接。
fn open_url(url: &str) {
    // 第二个参数留空，避免把 URL 当成窗口标题。
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
}

/// 在文件管理器中打开目录。
fn open_folder(dir: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

/// 供其它视图复用的图标引用。
#[allow(dead_code)]
fn info_icon(theme: &Theme) -> gpui::Div {
    div().child(icon(Icon::Alert, theme.font.md, theme.accent, 1.7))
}
