//! Wallhaven Go 桌面端入口（GPUI）。
//!
//! 职责边界：
//!
//! - **不在 UI 线程执行下载或阻塞 I/O**：所有网络与磁盘操作在 tokio 运行时中进行，
//!   结果经 `tokio::sync::mpsc` 与 `AsyncApp::update` 回到界面线程。
//! - UI 只做三件事：收集筛选条件、展示状态、消费事件。
//! - 业务规则全部在 `wallhaven-core`，本层不复制校验逻辑。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backdrop;
mod bridge;
mod components;
mod glass;
mod icons;
mod images;
mod state;
mod theme;
#[cfg(windows)]
mod tray;
mod views;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{px, size, App, AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowOptions};
use gpui_platform::application;
use tracing_subscriber::EnvFilter;

use wallhaven_core::config::{AppConfig, SettingGroup};
use wallhaven_core::events::RunPhase;
use wallhaven_core::i18n::I18n;
use wallhaven_core::Language;

use crate::state::{AppState, FilterDraft, Route, Stats, StatusFilter};

/// 应用名（窗口标题）。
const APP_NAME: &str = "Wallhaven Go";

/// 内嵌语言资源（与 `rust/locales/*.json` 同源，编译期打入可执行文件）。
///
/// 便携版是**单个 exe**，没有 `locales/` 目录；此时用内嵌副本，界面文案不缺。
/// 安装版仍会带一份 `locales/`，便于以后增改语言而不必重新编译。
const EMBEDDED_LOCALES: [(Language, &str); 2] = [
    (Language::ZhCn, include_str!("../../../locales/zh_CN.json")),
    (Language::EnUs, include_str!("../../../locales/en_US.json")),
];

/// 取内嵌的某语言原文。
fn embedded_locale(language: Language) -> Option<&'static str> {
    EMBEDDED_LOCALES
        .iter()
        .find(|(lang, _)| *lang == language)
        .map(|(_, raw)| *raw)
}

/// 加载语言资源：优先读 `<root>/locales/`，缺失时回退到内嵌副本。
pub fn load_i18n(root: &Path, language: Language) -> I18n {
    match I18n::load(root, language) {
        Ok(i18n) => i18n,
        Err(err) => {
            tracing::warn!("加载语言文件失败（{err}），改用内嵌语言资源");
            I18n::from_json(language, embedded_locale(language).unwrap_or("{}"))
                .unwrap_or_else(|_| I18n::empty())
        }
    }
}

/// 运行时切换语言：磁盘资源优先，失败时回退到内嵌副本。返回是否切换成功。
pub fn switch_language(i18n: &mut I18n, root: &Path, language: Language) -> bool {
    if i18n.set_language(root, language).is_ok() {
        return true;
    }
    match I18n::from_json(language, embedded_locale(language).unwrap_or("{}")) {
        Ok(loaded) => {
            *i18n = loaded;
            true
        }
        Err(err) => {
            tracing::error!("切换语言失败（内嵌资源也不可用）: {err}");
            false
        }
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_env("WALLHAVEN_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,wallhaven_core=debug"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .try_init();
}

/// 解析应用根目录（包含 `locales/` 的目录）。
///
/// 查找顺序：`WALLHAVEN_APP_ROOT` → exe 所在目录及其上级（最多 6 级）→ 当前目录及其上级。
/// 逐级向上找是为了让 `cargo run`（exe 在 `target/debug/`）与打包后的安装布局都能命中。
///
/// 都找不到时（**便携版：单个 exe 旁边没有 `locales/`**）以 exe 所在目录为根，
/// 语言资源改用内嵌副本，配置与断点状态仍写在 exe 旁边。
fn resolve_app_root() -> PathBuf {
    let has_locales = |dir: &Path| dir.join("locales").is_dir();

    if let Ok(raw) = std::env::var("WALLHAVEN_APP_ROOT") {
        let candidate = PathBuf::from(raw);
        if has_locales(&candidate) {
            return candidate;
        }
    }

    let mut bases: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            bases.push(parent.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        bases.push(cwd);
    }

    for base in bases {
        let mut current = Some(base.as_path());
        for _ in 0..6 {
            let Some(dir) = current else { break };
            if has_locales(dir) {
                return dir.to_path_buf();
            }
            // 仓库布局：`<根>/wallhaven_downloader/locales`（Python 工程目录与 rust/ 同级）。
            let sibling = dir.join("wallhaven_downloader");
            if has_locales(&sibling) {
                return sibling;
            }
            current = dir.parent();
        }
    }

    // 便携版：没有 locales/ 目录，根目录取 exe 所在目录（拿不到时退回当前目录）。
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 取窗口的原生句柄（Windows 下即 `HWND`），供系统托盘与关闭拦截使用。
#[cfg(windows)]
fn window_hwnd(window: &gpui::Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // `gpui::Window` 自身有同名的固有方法（返回 `AnyWindowHandle`），必须显式走 trait。
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

/// 自测钩子：模拟托盘菜单的「退出」（`WALLHAVEN_TRAY_QUIT=1`）。
///
/// 托盘菜单需要真实点击才能验证，这个钩子走同一条代码路径
/// （`tray::request_quit` → `WM_CLOSE` → 关闭回调放行），用于自动化验收。
fn apply_tray_quit_hook(cx: &mut App) {
    if std::env::var("WALLHAVEN_TRAY_QUIT").is_ok_and(|v| v == "1") {
        cx.defer(|_cx| tray::request_quit());
    }
}

/// 验收截图用的自测钩子（仅在设置了环境变量时生效）。
///
/// - `WALLHAVEN_UI_SNAPSHOT=dialog|settings|settings-appearance|dark`：预置界面状态。
/// - `WALLHAVEN_UI_DEMO=1`：注入若干条**虚构**任务条目，用于验证列表 / 详情 / 缩略图的
///   渲染与响应式布局。条目不对应任何真实文件，也不触发下载。
///
/// 这些钩子不参与正常启动路径；不设置环境变量时行为完全不变。
fn apply_snapshot_hooks(cx: &mut App) {
    let snapshot = std::env::var("WALLHAVEN_UI_SNAPSHOT").unwrap_or_default();
    let demo = std::env::var("WALLHAVEN_UI_DEMO").is_ok_and(|v| v == "1");

    if snapshot.contains("dark") {
        let state = cx.global_mut::<AppState>();
        state.config.general.theme = wallhaven_core::ThemeMode::Dark;
        state.draft_config.general.theme = wallhaven_core::ThemeMode::Dark;
    }
    if snapshot.contains("settings") {
        let state = cx.global_mut::<AppState>();
        state.route = Route::Settings;
        state.settings_group = if snapshot.contains("appearance") {
            SettingGroup::Appearance
        } else {
            SettingGroup::General
        };
    }
    if snapshot.contains("dialog") {
        cx.global_mut::<AppState>().dialog_open = true;
    }

    if demo {
        let dir = std::env::temp_dir().join("wallhaven-ui-demo");
        let state = cx.global_mut::<AppState>();
        for i in 0..24 {
            let failed = i % 7 == 6;
            state.tasks.push(state::TaskEntry {
                filename: format!("wallhaven-{i:03}-demo-wallpaper.jpg"),
                source_path: dir.join(format!("wallhaven-{i:03}-demo-wallpaper.jpg")),
                cache_path: None,
                url: format!("https://w.wallhaven.cc/full/demo/wallhaven-{i:03}.jpg"),
                width: Some(3840),
                height: Some(2160),
                file_size: Some(2_400_000 + i as u64 * 131_071),
                category: Some(if i % 2 == 0 {
                    "anime".into()
                } else {
                    "general".into()
                }),
                purity: Some(if failed {
                    "sketchy".into()
                } else {
                    "sfw".into()
                }),
                failed,
            });
        }
        state.stats = Stats {
            total: 24,
            downloaded: 21,
            skipped: 0,
            failed: 3,
        };
        state.progress = 1.0;
        state.phase = RunPhase::Completed;
    }
}

fn main() {
    init_tracing();

    let root = resolve_app_root();
    tracing::info!(root = %root.display(), "启动 {APP_NAME}");

    let outcome = AppConfig::load(&root);
    for warning in &outcome.warnings {
        tracing::warn!("配置: {warning}");
    }
    if outcome.corrupted {
        tracing::error!("配置文件损坏，已备份并回退默认值");
    }
    let config = outcome.config;

    let i18n = load_i18n(&root, config.general.language);

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("无法创建 tokio 运行时"),
    );

    application().run(move |cx: &mut App| {
        cx.set_global(images::ImageStore::default());
        cx.set_global(backdrop::Backdrop::default());

        cx.set_global(AppState {
            root: root.clone(),
            draft: FilterDraft::from_config(&config),
            draft_config: config.clone(),
            config: config.clone(),
            i18n,
            runtime,
            cancel: None,
            route: Route::Downloads,
            dialog_open: false,
            settings_group: SettingGroup::General,
            settings_dirty: false,
            settings_message: None,
            preview_token: None,
            tasks: Vec::new(),
            status_filter: StatusFilter::All,
            search: String::new(),
            selected: None,
            phase: RunPhase::Idle,
            running: false,
            progress: 0.0,
            status_detail: String::new(),
            error: None,
            stats: Stats::default(),
            current_dir: PathBuf::new(),
            toast: None,
            open_select: None,
        });

        apply_snapshot_hooks(cx);
        app::refresh_theme(cx);
        components::input::bind_keys(cx);

        let bounds = Bounds::centered(None, size(px(1280.0), px(820.0)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |window, cx| {
                // 系统托盘与关闭拦截：先记下主窗口句柄，再注册关闭回调。
                if let Some(hwnd) = window_hwnd(window) {
                    tray::set_main_window(hwnd);
                }
                window.on_window_should_close(cx, |_window, cx| !bridge::close_to_tray(cx));

                let view = cx.new(app::Workspace::new);

                apply_tray_quit_hook(cx);

                // 「启动时最小化」：托盘可用且开启了「关闭时最小化到托盘」时直接进托盘，
                // 否则最小化到任务栏。延后到下一轮事件循环，等窗口真正创建完成。
                let (start_minimized, to_tray) = {
                    let general = &cx.global::<AppState>().config.general;
                    (general.start_minimized, general.minimize_to_tray)
                };
                if start_minimized {
                    cx.defer(move |_cx| {
                        if to_tray && tray::ensure() {
                            tray::hide_main_window();
                        } else {
                            tray::minimize_main_window();
                        }
                    });
                }
                view
            },
        );
        opened.detach_and_log_err(cx);
        cx.activate(true);
    });
}
