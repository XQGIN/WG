//! Wallhaven 下载器桌面端入口。
//!
//! 职责边界：
//!
//! - **不在 UI 线程执行下载或阻塞 I/O**：所有网络与磁盘操作在 tokio 运行时中进行，
//!   结果经 `tokio::sync::mpsc` 与 `slint::invoke_from_event_loop` 回到界面。
//! - UI 只做三件事：收集筛选条件、展示状态、消费事件。
//! - 业务规则全部在 `wallhaven-core`，本层不复制校验逻辑。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

use wallhaven_core::config::{AppConfig, ConfigSource};
use wallhaven_core::download::{event_channel, CancelHandle, DownloadPlan, Downloader};
use wallhaven_core::events::{RunEvent, RunPhase};
use wallhaven_core::http::HttpClient;
use wallhaven_core::model::bits::{CategorySet, PuritySet};
use wallhaven_core::model::enums::{DownloadMode, Order, PreviewSize, Sorting, TopRange};
use wallhaven_core::model::filters::{
    Color, ColorFilter, Ratio, RatioFilter, RatioPreset, Resolution, ResolutionFilter,
};
use wallhaven_core::preview::{PreviewConfig, PreviewPipeline};
use wallhaven_core::theme::{ThemeTokens, ACCENT_SCHEMES};
use wallhaven_core::{ErrorCode, I18n, Language, SearchQuery};

slint::include_modules!();

/// 分辨率预设（与 UI 下拉顺序一致）。
const RESOLUTION_PRESETS: &[&str] = &["1920x1080", "2560x1440", "3840x2160", "2560x1080"];

/// 排序下拉顺序（与 UI 一致）。
const SORTING_ORDER: &[Sorting] = &[
    Sorting::Relevance,
    Sorting::Random,
    Sorting::DateAdded,
    Sorting::Views,
    Sorting::Favorites,
    Sorting::Toplist,
    Sorting::Hot,
];

/// 官方色板顺序（与 UI 下拉一致）。
const COLOR_ORDER: &[&str] = &[
    "660000", "990000", "cc0000", "cc3333", "ea4c88", "993399", "663399", "333399", "0066cc",
    "0099cc", "66cccc", "77cc33", "669900", "336600", "666600", "999900", "cccc33", "ffff00",
    "ffcc33", "ff9900", "ff6600", "cc6633", "996633", "663300", "000000", "999999", "cccccc",
    "ffffff", "424153",
];

fn init_tracing() {
    let filter = EnvFilter::try_from_env("WALLHAVEN_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,wallhaven_core=debug"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .try_init();
}

/// 解析应用根目录（包含 `locales/` 的目录）。
fn resolve_app_root() -> PathBuf {
    if let Ok(raw) = std::env::var("WALLHAVEN_APP_ROOT") {
        let p = PathBuf::from(raw);
        if p.join("locales").is_dir() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for candidate in [
                parent.to_path_buf(),
                parent.join(".."),
                parent.join("..").join(".."),
            ] {
                if candidate.join("locales").is_dir() {
                    return candidate;
                }
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// 把 `#rrggbb` 解析为 Slint 颜色；非法值回退到默认蓝。
fn slint_color(hex: &str) -> slint::Color {
    let body = hex.trim().trim_start_matches('#');
    if body.len() == 6 {
        let parse = |i: usize| u8::from_str_radix(&body[i..i + 2], 16).unwrap_or(0);
        return slint::Color::from_rgb_u8(parse(0), parse(2), parse(4));
    }
    slint::Color::from_rgb_u8(31, 111, 235)
}

/// 共享的应用状态。
struct Shared {
    root: PathBuf,
    config: RefCell<AppConfig>,
    i18n: RefCell<I18n>,
    cancel: Mutex<Option<CancelHandle>>,
    previews: RefCell<Vec<PreviewEntry>>,
    /// 当前筛选后可见条目在 `previews` 中的下标
    visible: RefCell<Vec<usize>>,
    current_dir: RefCell<PathBuf>,
    status_filter: RefCell<i32>,
    search_text: RefCell<String>,
    selected: RefCell<i32>,
}

/// 任务列表条目。
#[derive(Clone)]
struct PreviewEntry {
    filename: String,
    source_path: PathBuf,
    cache_path: Option<PathBuf>,
    url: String,
    width: Option<u32>,
    height: Option<u32>,
    file_size: Option<u64>,
    category: Option<String>,
    purity: Option<String>,
    failed: bool,
}

/// 由界面状态构造查询。
///
/// 返回错误码时，界面据此禁用「开始 / 刷新」并显示文字原因。
fn build_query(ui: &MainWindow) -> Result<SearchQuery, ErrorCode> {
    let mut query = SearchQuery {
        mode: match ui.get_mode_index() {
            1 => DownloadMode::Category,
            2 => DownloadMode::Search,
            _ => DownloadMode::Latest,
        },
        ..SearchQuery::default()
    };

    let keyword = ui.get_keyword().trim().to_string();
    query.keyword = (!keyword.is_empty()).then_some(keyword);

    let mut categories = CategorySet::empty();
    if ui.get_cat_general() {
        categories = categories.with(CategorySet::GENERAL);
    }
    if ui.get_cat_anime() {
        categories = categories.with(CategorySet::ANIME);
    }
    if ui.get_cat_people() {
        categories = categories.with(CategorySet::PEOPLE);
    }
    query.categories = categories;

    let mut purity = PuritySet::empty();
    if ui.get_purity_sfw() {
        purity = purity.with(PuritySet::SFW);
    }
    if ui.get_purity_sketchy() {
        purity = purity.with(PuritySet::SKETCHY);
    }
    if ui.get_purity_nsfw() {
        purity = purity.with(PuritySet::NSFW);
    }
    query.purity = purity;

    let sorting = SORTING_ORDER
        .get(ui.get_sorting_index() as usize)
        .copied()
        .unwrap_or_default();
    query.sorting = sorting;
    query.order = if ui.get_order_asc() {
        Order::Asc
    } else {
        Order::Desc
    };
    if sorting.uses_top_range() {
        query.top_range = TopRange::ALL
            .get(ui.get_top_range_index() as usize)
            .copied();
    }

    // 分辨率
    let res_index = ui.get_resolution_index() as usize;
    query.resolution = if res_index == 0 {
        ResolutionFilter::any()
    } else if res_index <= RESOLUTION_PRESETS.len() {
        match Resolution::parse(RESOLUTION_PRESETS[res_index - 1]) {
            Some(r) => ResolutionFilter::at_least(r),
            None => ResolutionFilter::any(),
        }
    } else {
        match Resolution::parse(&ui.get_custom_resolution()) {
            Some(r) => ResolutionFilter::at_least(r),
            None => {
                return Err(ErrorCode::InvalidResolution);
            }
        }
    };

    // 比例
    let ratio_index = ui.get_ratio_index() as usize;
    query.ratios = match ratio_index {
        0 => RatioFilter::any(),
        1 => RatioFilter::from_preset(RatioPreset::Landscape),
        2 => RatioFilter::from_preset(RatioPreset::Portrait),
        3 => RatioFilter::from_preset(RatioPreset::Square),
        _ => {
            let raw = ui.get_custom_ratio();
            let parsed: Vec<Ratio> = raw.split(',').filter_map(Ratio::parse).collect();
            if parsed.is_empty() {
                return Err(ErrorCode::InvalidRatio);
            }
            RatioFilter::custom(parsed)
        }
    };

    // 颜色
    let color_index = ui.get_color_index() as usize;
    query.colors = if color_index == 0 {
        ColorFilter::any()
    } else {
        match COLOR_ORDER
            .get(color_index - 1)
            .and_then(|c| Color::parse(c))
        {
            Some(color) => ColorFilter {
                colors: vec![color],
            },
            None => return Err(ErrorCode::InvalidColor),
        }
    };

    Ok(query)
}

/// 校验分页字段。
fn validate_pages(ui: &MainWindow) -> Result<(u32, u32), ErrorCode> {
    let start: u32 = ui
        .get_start_page()
        .trim()
        .parse()
        .map_err(|_| ErrorCode::InvalidStartPage)?;
    let count: u32 = ui
        .get_page_count()
        .trim()
        .parse()
        .map_err(|_| ErrorCode::InvalidPageCount)?;
    if start == 0 || start > 999_999 {
        return Err(ErrorCode::InvalidStartPage);
    }
    if count == 0 || count > 999_999 {
        return Err(ErrorCode::InvalidPageCount);
    }
    Ok((start, count))
}

/// 校验单个页码字段，返回本地化错误文本（空串表示合法）。
fn page_field_error(shared: &Shared, raw: &str, is_start: bool) -> String {
    let i18n = shared.i18n.borrow();
    let code = if raw.trim().parse::<u32>().is_err() {
        if is_start {
            ErrorCode::InvalidStartPage
        } else {
            ErrorCode::InvalidPageCount
        }
    } else {
        let value: u32 = raw.trim().parse().unwrap_or(0);
        if value == 0 || value > 999_999 {
            if is_start {
                ErrorCode::InvalidStartPage
            } else {
                ErrorCode::InvalidPageCount
            }
        } else {
            return String::new();
        }
    };
    i18n.t(code.i18n_key())
}

/// 汇总「不可开始」的原因（本地化文本）。空串表示可开始。
fn start_block_reason(shared: &Shared, ui: &MainWindow) -> String {
    let i18n = shared.i18n.borrow();
    let has_key = shared.config.borrow().has_api_key();

    let query = match build_query(ui) {
        Ok(q) => q,
        Err(code) => return i18n.t(code.i18n_key()),
    };
    if let Err(err) = query.validate(has_key) {
        return i18n.t(err.code().i18n_key());
    }
    if let Err(code) = validate_pages(ui) {
        return i18n.t(code.i18n_key());
    }
    if query.requests_nsfw() && !ui.get_nsfw_confirmed() {
        return i18n.t("filter.nsfw_confirm_required");
    }
    if ui.get_download_dir().trim().is_empty() {
        return i18n.t("error.dir_not_writable");
    }
    String::new()
}

fn phase_index(phase: RunPhase) -> i32 {
    match phase {
        RunPhase::Idle => 0,
        RunPhase::Validating => 1,
        RunPhase::Requesting => 2,
        RunPhase::Downloading => 3,
        RunPhase::Pausing => 4,
        RunPhase::Resuming => 5,
        RunPhase::RateLimited => 6,
        RunPhase::Completed => 7,
        RunPhase::PartialFailure => 8,
        RunPhase::Cancelled => 9,
    }
}

/// 按状态筛选与搜索词重建任务列表。
fn push_previews(shared: &Shared, ui: &MainWindow) {
    let entries = shared.previews.borrow();
    let filter = *shared.status_filter.borrow();
    let needle = shared.search_text.borrow().to_lowercase();

    let count_all = entries.len() as i32;
    let count_failed = entries.iter().filter(|e| e.failed).count() as i32;
    let count_done = count_all - count_failed;

    let mut visible: Vec<usize> = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        let status_ok = match filter {
            1 => !entry.failed,
            2 => entry.failed,
            _ => true,
        };
        let search_ok = needle.is_empty() || entry.filename.to_lowercase().contains(&needle);
        if status_ok && search_ok {
            visible.push(idx);
        }
    }

    let i18n = shared.i18n.borrow();
    let rows: Vec<PreviewRow> = visible
        .iter()
        .map(|&idx| {
            let e = &entries[idx];
            let image = e
                .cache_path
                .as_ref()
                .and_then(|p| slint::Image::load_from_path(p).ok())
                .unwrap_or_default();
            let loaded = !e.failed && image.size().width > 0;
            PreviewItem {
                filename: SharedString::from(e.filename.as_str()),
                path: SharedString::from(e.source_path.to_string_lossy().as_ref()),
                image,
                loaded,
                failed: e.failed,
                status: SharedString::from(
                    if e.failed {
                        i18n.t("list.status_failed")
                    } else {
                        i18n.t("list.status_done")
                    }
                    .as_str(),
                ),
            }
        })
        .map(|item| PreviewRow {
            items: ModelRc::new(VecModel::from(vec![item])),
        })
        .collect();

    ui.set_preview_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_preview_count(visible.len() as i32);
    ui.set_count_all(count_all);
    ui.set_count_done(count_done);
    ui.set_count_failed(count_failed);

    *shared.visible.borrow_mut() = visible;
}

/// 选中第 `row` 个可见条目，填充详情面板。
fn apply_selection(shared: &Shared, ui: &MainWindow, row: i32) {
    let visible = shared.visible.borrow();
    let entries = shared.previews.borrow();
    let Some(&idx) = visible.get(row.max(0) as usize) else {
        ui.set_detail_visible(false);
        *shared.selected.borrow_mut() = -1;
        ui.set_selected_index(-1);
        return;
    };
    let e = &entries[idx];
    let image = e
        .cache_path
        .as_ref()
        .and_then(|p| slint::Image::load_from_path(p).ok())
        .unwrap_or_default();

    let i18n = shared.i18n.borrow();
    ui.set_detail_image(image);
    ui.set_detail_filename(SharedString::from(e.filename.as_str()));
    ui.set_detail_status(SharedString::from(
        if e.failed {
            i18n.t("list.status_failed")
        } else {
            i18n.t("list.status_done")
        }
        .as_str(),
    ));
    let dims = match (e.width, e.height) {
        (Some(w), Some(h)) => format!("{w} x {h}"),
        _ => "-".to_string(),
    };
    let bytes = match e.file_size {
        Some(b) => format!("{} ({:.1} MB)", b, b as f64 / 1_048_576.0),
        None => String::new(),
    };
    ui.set_detail_size(SharedString::from(
        if bytes.is_empty() {
            dims
        } else {
            format!("{dims} · {bytes}")
        }
        .as_str(),
    ));
    ui.set_detail_category(SharedString::from(
        e.category.clone().unwrap_or_default().as_str(),
    ));
    ui.set_detail_purity(SharedString::from(
        e.purity.clone().unwrap_or_default().as_str(),
    ));
    ui.set_detail_path(SharedString::from(e.source_path.to_string_lossy().as_ref()));
    ui.set_detail_url(SharedString::from(e.url.as_str()));
    ui.set_detail_visible(true);
    ui.set_selected_index(row);
    *shared.selected.borrow_mut() = row;
}

/// 把配置同步到设置窗口。
fn config_to_settings(cfg: &AppConfig, win: &SettingsWindow) {
    win.set_language_index(match cfg.general.language {
        Language::ZhCn => 0,
        Language::EnUs => 1,
    });
    win.set_theme_index(match cfg.general.theme {
        wallhaven_core::ThemeMode::Light => 0,
        wallhaven_core::ThemeMode::Dark => 1,
        wallhaven_core::ThemeMode::System => 2,
    });
    win.set_minimize_to_tray(cfg.general.minimize_to_tray);
    win.set_start_minimized(cfg.general.start_minimized);

    win.set_api_key(SharedString::from(cfg.download.api_key.expose()));
    win.set_download_dir(SharedString::from(
        cfg.effective_download_dir().to_string_lossy().as_ref(),
    ));
    win.set_concurrency((cfg.download.concurrency.clamp(1, 10)) as i32);
    win.set_timeout_secs(cfg.download.timeout_secs.clamp(5, 300) as i32);
    win.set_retry_count(cfg.download.retry_count.clamp(0, 10) as i32);
    win.set_skip_duplicates(cfg.download.skip_duplicates);
    win.set_resume_enabled(cfg.download.resume_enabled);
    win.set_preview_page_size(cfg.download.preview_page_size.clamp(1, 100) as i32);

    win.set_glass_transparency(cfg.appearance.glass_transparency.clamp(100, 255) as i32);
    win.set_corner_radius(cfg.appearance.corner_radius.clamp(0, 32) as i32);
    win.set_shadow_strength(cfg.appearance.shadow_strength.clamp(0, 100) as i32);
    win.set_blur_strength(cfg.appearance.blur_strength.clamp(0, 100) as i32);
    win.set_preview_size_index(match cfg.appearance.preview_size {
        PreviewSize::Small => 0,
        PreviewSize::Medium => 1,
        PreviewSize::Large => 2,
    });
    win.set_animations_enabled(cfg.appearance.animations_enabled);
    win.set_reduce_motion(cfg.appearance.reduce_motion);
    win.set_performance_mode(cfg.appearance.performance_mode);

    win.set_scheme_index(
        ACCENT_SCHEMES
            .iter()
            .position(|s| s.id == cfg.appearance.accent_scheme)
            .unwrap_or(0) as i32,
    );
    win.set_text_scale_percent(cfg.appearance.text_scale_percent.clamp(80, 150) as i32);
    win.set_density_percent(cfg.appearance.density_percent.clamp(85, 125) as i32);

    win.set_log_level_index(match cfg.advanced.log_level {
        wallhaven_core::LogLevel::Trace => 0,
        wallhaven_core::LogLevel::Debug => 1,
        wallhaven_core::LogLevel::Info => 2,
        wallhaven_core::LogLevel::Warn => 3,
        wallhaven_core::LogLevel::Error => 4,
    });
    win.set_debug_mode(cfg.advanced.debug_mode);
    win.set_dirty(false);
    win.set_reset_impact(SharedString::new());
}

/// 把设置窗口的值写回配置（仅内存，未保存）。
fn settings_to_config(win: &SettingsWindow, cfg: &mut AppConfig) {
    cfg.general.language = if win.get_language_index() == 1 {
        Language::EnUs
    } else {
        Language::ZhCn
    };
    cfg.general.theme = match win.get_theme_index() {
        1 => wallhaven_core::ThemeMode::Dark,
        2 => wallhaven_core::ThemeMode::System,
        _ => wallhaven_core::ThemeMode::Light,
    };
    cfg.general.minimize_to_tray = win.get_minimize_to_tray();
    cfg.general.start_minimized = win.get_start_minimized();

    cfg.download.api_key = wallhaven_core::config::ApiKey::new(win.get_api_key().to_string());
    let dir = win.get_download_dir().to_string();
    cfg.download.download_dir = (!dir.trim().is_empty()).then(|| PathBuf::from(dir));
    cfg.download.concurrency = (win.get_concurrency() as u32).clamp(1, 10);
    cfg.download.timeout_secs = (win.get_timeout_secs() as u32).clamp(5, 300);
    cfg.download.retry_count = (win.get_retry_count() as u32).clamp(0, 10);
    cfg.download.skip_duplicates = win.get_skip_duplicates();
    cfg.download.resume_enabled = win.get_resume_enabled();
    cfg.download.preview_page_size = (win.get_preview_page_size() as u32).clamp(1, 100);

    cfg.appearance.glass_transparency = (win.get_glass_transparency() as u32).clamp(100, 255);
    cfg.appearance.corner_radius = (win.get_corner_radius() as u32).clamp(0, 32);
    cfg.appearance.shadow_strength = (win.get_shadow_strength() as u32).clamp(0, 100);
    cfg.appearance.blur_strength = (win.get_blur_strength() as u32).clamp(0, 100);
    cfg.appearance.preview_size = match win.get_preview_size_index() {
        0 => PreviewSize::Small,
        2 => PreviewSize::Large,
        _ => PreviewSize::Medium,
    };
    cfg.appearance.animations_enabled = win.get_animations_enabled();
    cfg.appearance.reduce_motion = win.get_reduce_motion();
    cfg.appearance.performance_mode = win.get_performance_mode();

    let idx = win.get_scheme_index().max(0) as usize;
    cfg.appearance.accent_scheme = ACCENT_SCHEMES
        .get(idx)
        .map(|s| s.id.to_string())
        .unwrap_or_else(|| wallhaven_core::theme::DEFAULT_SCHEME_ID.to_string());
    cfg.appearance.text_scale_percent = (win.get_text_scale_percent() as u32).clamp(80, 150);
    cfg.appearance.density_percent = (win.get_density_percent() as u32).clamp(85, 125);

    cfg.advanced.log_level = match win.get_log_level_index() {
        0 => wallhaven_core::LogLevel::Trace,
        1 => wallhaven_core::LogLevel::Debug,
        3 => wallhaven_core::LogLevel::Warn,
        4 => wallhaven_core::LogLevel::Error,
        _ => wallhaven_core::LogLevel::Info,
    };
    cfg.advanced.debug_mode = win.get_debug_mode();
}

/// 把配置中的筛选与分页状态回填到主界面。
///
/// 旧版只恢复了目录、页数与并发数；筛选状态重启后丢失，
/// 导致「重启回显一致」无法满足。
fn config_to_filters(cfg: &AppConfig, ui: &MainWindow) {
    let f = &cfg.filters;

    ui.set_cat_general(f.categories.has(CategorySet::GENERAL));
    ui.set_cat_anime(f.categories.has(CategorySet::ANIME));
    ui.set_cat_people(f.categories.has(CategorySet::PEOPLE));

    ui.set_purity_sfw(f.purity.has(PuritySet::SFW));
    ui.set_purity_sketchy(f.purity.has(PuritySet::SKETCHY));
    ui.set_purity_nsfw(f.purity.has(PuritySet::NSFW));

    ui.set_mode_index(match f.mode {
        DownloadMode::Latest => 0,
        DownloadMode::Category => 1,
        DownloadMode::Search => 2,
    });
    ui.set_keyword(SharedString::from(
        f.keyword.clone().unwrap_or_default().as_str(),
    ));

    let sorting_index = SORTING_ORDER
        .iter()
        .position(|s| *s == f.sorting)
        .unwrap_or(2);
    ui.set_sorting_index(sorting_index as i32);
    ui.set_order_asc(matches!(f.order, Order::Asc));
    ui.set_top_range_index(
        f.top_range
            .and_then(|t| TopRange::ALL.iter().position(|x| *x == t))
            .unwrap_or(3) as i32,
    );

    // 分辨率：预设命中则选预设，否则进入自定义
    match (&f.resolution.mode, f.resolution.values.first()) {
        (wallhaven_core::model::filters::ResolutionMode::Any, _) => {
            ui.set_resolution_index(0);
            ui.set_custom_resolution(SharedString::new());
        }
        (_, Some(res)) => {
            let code = res.to_api();
            match RESOLUTION_PRESETS.iter().position(|p| *p == code) {
                Some(i) => {
                    ui.set_resolution_index((i + 1) as i32);
                    ui.set_custom_resolution(SharedString::new());
                }
                None => {
                    ui.set_resolution_index((RESOLUTION_PRESETS.len() + 1) as i32);
                    ui.set_custom_resolution(SharedString::from(code.as_str()));
                }
            }
        }
        (_, None) => {
            ui.set_resolution_index(0);
            ui.set_custom_resolution(SharedString::new());
        }
    }

    // 比例
    ui.set_ratio_index(match f.ratios.preset {
        RatioPreset::Any => 0,
        RatioPreset::Landscape => 1,
        RatioPreset::Portrait => 2,
        RatioPreset::Square => 3,
        RatioPreset::Custom => 4,
    });
    let custom: Vec<String> = f.ratios.custom.iter().map(|r| r.to_api()).collect();
    ui.set_custom_ratio(SharedString::from(custom.join(",").as_str()));

    // 颜色
    match f.colors.colors.first() {
        Some(color) => {
            let idx = COLOR_ORDER.iter().position(|c| *c == color.as_str());
            ui.set_color_index(idx.map_or(0, |i| (i + 1) as i32));
        }
        None => ui.set_color_index(0),
    }

    ui.set_start_page(SharedString::from(f.start_page.to_string().as_str()));
    ui.set_page_count(SharedString::from(f.page_count.to_string().as_str()));
}

/// 把外观相关配置同步到 Theme token（实时预览）。
fn apply_appearance(cfg: &AppConfig, ui: &MainWindow, settings: &SettingsWindow) {
    let tokens = ThemeTokens::from_settings(cfg.general.theme, &cfg.appearance);
    let accent_light = slint_color(&tokens.accent_light());
    let accent_dark = slint_color(&tokens.accent_dark());
    let on_accent = slint_color(&tokens.on_accent());
    let density = f32::from(u16::try_from(tokens.density_percent).unwrap_or(100)) / 100.0;
    let text_scale = f32::from(u16::try_from(tokens.text_scale_percent).unwrap_or(100)) / 100.0;

    for theme in [ui.global::<Theme>(), settings.global::<Theme>()] {
        theme.set_accent_light(accent_light);
        theme.set_accent_dark(accent_dark);
        theme.set_on_accent_color(on_accent);
        theme.set_density(density);
        theme.set_text_scale(text_scale);
        theme.set_dark(matches!(cfg.general.theme, wallhaven_core::ThemeMode::Dark));
        theme.set_glass_alpha((cfg.appearance.glass_transparency.clamp(100, 255)) as f32);
        theme.set_corner((cfg.appearance.corner_radius.clamp(0, 32) as u16) as f32);
        theme.set_shadow_strength((cfg.appearance.shadow_strength.clamp(0, 100)) as f32);
        theme.set_blur_strength((cfg.appearance.blur_strength.clamp(0, 100)) as f32);
        theme.set_animations(cfg.appearance.animations_enabled);
        theme.set_reduce_motion(cfg.appearance.reduce_motion);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    init_tracing();

    let root = resolve_app_root();
    tracing::info!(root = %root.display(), "启动 Wallhaven 下载器");

    let outcome = AppConfig::load(&root);
    for warning in &outcome.warnings {
        tracing::warn!("配置: {warning}");
    }
    if outcome.corrupted {
        tracing::error!("配置文件损坏，已备份并回退默认值");
    }
    tracing::info!(
        source = ?outcome.source,
        backup = ?outcome.backup_path,
        "配置加载完成"
    );
    let config = outcome.config;

    let i18n = match I18n::load(&root, config.general.language) {
        Ok(i) => i,
        Err(err) => {
            tracing::warn!("加载语言文件失败（{}），使用空资源", err);
            I18n::empty()
        }
    };

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?,
    );

    let shared = Rc::new(Shared {
        root: root.clone(),
        config: RefCell::new(config.clone()),
        i18n: RefCell::new(i18n),
        cancel: Mutex::new(None),
        previews: RefCell::new(Vec::new()),
        visible: RefCell::new(Vec::new()),
        current_dir: RefCell::new(PathBuf::new()),
        status_filter: RefCell::new(0),
        search_text: RefCell::new(String::new()),
        selected: RefCell::new(-1),
    });

    let ui = MainWindow::new()?;
    let settings = SettingsWindow::new()?;

    // winit 后端不采纳 preferred-width；且在 run() 之前设置会被首次显示覆盖，
    // 因此投递到事件循环中执行，确保窗口最终为 1280x800
    {
        // winit 后端不采纳 preferred-width，且首次显示可能覆盖尺寸。
        // 因此：事件循环内立即设置一次，再由后台线程延时后回到事件循环设置一次。
        fn apply(weak: &slint::Weak<MainWindow>, tag: &str) {
            if let Some(ui) = weak.upgrade() {
                ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
                tracing::info!(
                    tag,
                    width = ui.window().size().width,
                    height = ui.window().size().height,
                    scale = ui.window().scale_factor(),
                    "窗口尺寸已设置"
                );
            }
        }

        let weak = ui.as_weak();
        let _ = slint::invoke_from_event_loop(move || apply(&weak, "immediate"));

        // 首次显示与窗口管理器可能在不同时机覆盖尺寸，因此多次重试
        for (delay_ms, tag) in [(800u64, "delayed"), (2500, "retry-1"), (6000, "retry-2")] {
            let weak = ui.as_weak();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                let _ = slint::invoke_from_event_loop(move || apply(&weak, tag));
            });
        }
    }

    apply_appearance(&config, &ui, &settings);
    config_to_settings(&config, &settings);

    // —— 本地化桥 ——
    {
        let s = Rc::clone(&shared);
        ui.global::<I18nBridge>()
            .on_tr(move |key, _rev| SharedString::from(s.i18n.borrow().t(key.as_str()).as_str()));
        let s = Rc::clone(&shared);
        ui.global::<I18nBridge>()
            .on_tr1(move |key, _rev, name, value| {
                SharedString::from(
                    s.i18n
                        .borrow()
                        .t1(key.as_str(), name.as_str(), value.as_str())
                        .as_str(),
                )
            });
        let s = Rc::clone(&shared);
        settings
            .global::<I18nBridge>()
            .on_tr(move |key, _rev| SharedString::from(s.i18n.borrow().t(key.as_str()).as_str()));
        let s = Rc::clone(&shared);
        settings
            .global::<I18nBridge>()
            .on_tr1(move |key, _rev, name, value| {
                SharedString::from(
                    s.i18n
                        .borrow()
                        .t1(key.as_str(), name.as_str(), value.as_str())
                        .as_str(),
                )
            });
    }

    // —— 初始界面状态 ——
    {
        let cfg = shared.config.borrow();
        ui.set_has_api_key(cfg.has_api_key());
        ui.set_nsfw_confirmed(cfg.advanced.nsfw_confirmed);
        ui.set_concurrency((cfg.download.concurrency.clamp(1, 10)) as i32);
        ui.set_download_dir(SharedString::from(
            cfg.effective_download_dir().to_string_lossy().as_ref(),
        ));
        ui.set_start_page(SharedString::from(
            cfg.filters.start_page.to_string().as_str(),
        ));
        ui.set_page_count(SharedString::from(
            cfg.filters.page_count.to_string().as_str(),
        ));
        ui.set_status_text(SharedString::from(
            shared.i18n.borrow().t("status.phase.idle").as_str(),
        ));
        ui.set_app_version(SharedString::from(
            format!("v{}", env!("CARGO_PKG_VERSION")).as_str(),
        ));
    }
    config_to_filters(&config, &ui);

    let refresh_validation = {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            ui.set_start_page_error(SharedString::from(
                page_field_error(&s, &ui.get_start_page(), true).as_str(),
            ));
            ui.set_page_count_error(SharedString::from(
                page_field_error(&s, &ui.get_page_count(), false).as_str(),
            ));
            let reason = start_block_reason(&s, &ui);
            ui.set_start_disabled_reason(SharedString::from(reason.as_str()));
        }
    };
    refresh_validation();

    // —— 筛选变更 ——
    {
        let refresh = refresh_validation.clone();
        ui.on_filter_changed(refresh);
    }

    // —— NSFW 开关与确认 ——
    {
        let refresh = refresh_validation.clone();
        ui.on_nsfw_toggled(move |_on| refresh());
    }
    {
        let s = Rc::clone(&shared);
        let refresh = refresh_validation.clone();
        let ui_weak = ui.as_weak();
        ui.on_nsfw_confirm_clicked(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_nsfw_confirmed(true);
            }
            s.config.borrow_mut().advanced.nsfw_confirmed = true;
            refresh();
        });
    }

    // —— 主题切换 ——
    {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        let settings_weak = settings.as_weak();
        ui.on_toggle_theme(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let next = !ui.global::<Theme>().get_dark();
            // 两个窗口各有独立的全局实例，必须同步
            ui.global::<Theme>().set_dark(next);
            w.global::<Theme>().set_dark(next);
            s.config.borrow_mut().general.theme = if next {
                wallhaven_core::ThemeMode::Dark
            } else {
                wallhaven_core::ThemeMode::Light
            };
        });
    }

    // —— 浏览目录 ——
    {
        let ui_weak = ui.as_weak();
        ui.on_browse_clicked(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let current = ui.get_download_dir().to_string();
            let picked = rfd::FileDialog::new().set_directory(current).pick_folder();
            if let Some(dir) = picked {
                ui.set_download_dir(SharedString::from(dir.to_string_lossy().as_ref()));
            }
        });
    }

    // —— 打开设置 ——
    {
        let settings_weak = settings.as_weak();
        ui.on_open_settings(move || {
            if let Some(w) = settings_weak.upgrade() {
                let _ = w.show();
            }
        });
    }

    // —— 配色方案模型 ——
    {
        let i18n = shared.i18n.borrow();
        let items: Vec<SchemeItem> = ACCENT_SCHEMES
            .iter()
            .map(|s| SchemeItem {
                id: SharedString::from(s.id),
                name: SharedString::from(i18n.t(s.name_key).as_str()),
                light: slint_color(s.light),
                dark: slint_color(s.dark),
            })
            .collect();
        settings.set_schemes(ModelRc::new(VecModel::from(items)));
    }

    // —— 配色方案切换（实时预览）——
    {
        let s = Rc::clone(&shared);
        let settings_weak = settings.as_weak();
        let ui_weak = ui.as_weak();
        settings.on_scheme_changed(move |index| {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            w.set_scheme_index(index);
            w.set_dirty(true);
            let mut cfg = s.config.borrow().clone();
            settings_to_config(&w, &mut cfg);
            apply_appearance(&cfg, &ui, &w);
        });
    }

    // —— 预览区块 token 提示 ——
    {
        let settings_weak = settings.as_weak();
        settings.on_preview_token_clicked(move |token| {
            if let Some(w) = settings_weak.upgrade() {
                w.set_preview_token_hint(token);
            }
        });
    }

    // —— 导入主题 ——
    {
        let s = Rc::clone(&shared);
        let settings_weak = settings.as_weak();
        let ui_weak = ui.as_weak();
        settings.on_theme_import_clicked(move || {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            let Some(path) = rfd::FileDialog::new()
                .add_filter("主题 JSON", &["json"])
                .pick_file()
            else {
                return;
            };
            let raw = match std::fs::read_to_string(&path) {
                Ok(r) => r,
                Err(err) => {
                    w.set_theme_message(SharedString::from(format!("读取失败: {err}").as_str()));
                    return;
                }
            };
            match ThemeTokens::import(&raw) {
                Ok((tokens, warnings)) => {
                    let mut cfg = s.config.borrow().clone();
                    tokens.apply_to(&mut cfg.appearance);
                    cfg.general.theme = tokens.mode;
                    *s.config.borrow_mut() = cfg.clone();
                    config_to_settings(&cfg, &w);
                    apply_appearance(&cfg, &ui, &w);
                    w.set_dirty(true);
                    let msg = if warnings.is_empty() {
                        s.i18n.borrow().t("settings.theme_imported")
                    } else {
                        warnings.join("；")
                    };
                    w.set_theme_message(SharedString::from(msg.as_str()));
                    tracing::info!("主题已导入: {}", path.display());
                }
                Err(err) => {
                    w.set_theme_message(SharedString::from(err.to_string().as_str()));
                    tracing::warn!("导入主题失败: {err}");
                }
            }
        });
    }

    // —— 导出主题 ——
    {
        let s = Rc::clone(&shared);
        let settings_weak = settings.as_weak();
        settings.on_theme_export_clicked(move || {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let cfg = s.config.borrow().clone();
            let tokens = ThemeTokens::from_settings(cfg.general.theme, &cfg.appearance);
            let Some(path) = rfd::FileDialog::new()
                .add_filter("主题 JSON", &["json"])
                .set_file_name("wallhaven-theme.json")
                .save_file()
            else {
                return;
            };
            match std::fs::write(&path, tokens.to_json_pretty()) {
                Ok(()) => {
                    w.set_theme_message(SharedString::from(
                        s.i18n.borrow().t("settings.theme_exported").as_str(),
                    ));
                    tracing::info!("主题已导出: {}", path.display());
                }
                Err(err) => {
                    w.set_theme_message(SharedString::from(format!("写入失败: {err}").as_str()));
                }
            }
        });
    }

    // —— 设置：字段变更（实时预览，只改内存）——
    {
        let s = Rc::clone(&shared);
        let settings_weak = settings.as_weak();
        let ui_weak = ui.as_weak();
        settings.on_field_changed(move || {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            w.set_dirty(true);
            let mut cfg = s.config.borrow().clone();
            settings_to_config(&w, &mut cfg);
            apply_appearance(&cfg, &ui, &w);
        });
    }

    // —— 设置：保存 ——
    {
        let s = Rc::clone(&shared);
        let settings_weak = settings.as_weak();
        let ui_weak = ui.as_weak();
        settings.on_save_clicked(move || {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut cfg = s.config.borrow().clone();
            settings_to_config(&w, &mut cfg);
            let warnings = cfg.sanitize();
            for warning in &warnings {
                tracing::warn!("设置: {warning}");
            }
            if let Err(err) = cfg.save(&s.root) {
                tracing::error!("保存设置失败: {err}");
                w.set_reset_impact(SharedString::from(format!("保存失败: {err}").as_str()));
                return;
            }
            *s.config.borrow_mut() = cfg.clone();
            w.set_dirty(false);
            w.set_reset_impact(SharedString::new());
            apply_appearance(&cfg, &ui, &w);

            // 语言变更后立即刷新，无需重启
            if let Err(err) = s
                .i18n
                .borrow_mut()
                .set_language(&s.root, cfg.general.language)
            {
                tracing::error!("切换语言失败: {err}");
            } else {
                for bridge in [ui.global::<I18nBridge>(), w.global::<I18nBridge>()] {
                    bridge.set_revision(bridge.get_revision() + 1);
                }
            }

            ui.set_has_api_key(cfg.has_api_key());
            ui.set_nsfw_confirmed(cfg.advanced.nsfw_confirmed);
            ui.set_concurrency(cfg.download.concurrency as i32);
            ui.set_download_dir(SharedString::from(
                cfg.effective_download_dir().to_string_lossy().as_ref(),
            ));
            tracing::info!("设置已保存");
        });
    }

    // —— 设置：取消（必须回滚）——
    {
        let s = Rc::clone(&shared);
        let settings_weak = settings.as_weak();
        let ui_weak = ui.as_weak();
        settings.on_cancel_clicked(move || {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            let cfg = s.config.borrow().clone();
            config_to_settings(&cfg, &w);
            apply_appearance(&cfg, &ui, &w);
            let _ = w.hide();
        });
    }

    // —— 设置：恢复默认（先备份并显示影响范围）——
    {
        let s = Rc::clone(&shared);
        let settings_weak = settings.as_weak();
        let ui_weak = ui.as_weak();
        settings.on_reset_clicked(move || {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            let impact = format!(
                "{}: general / download / appearance / advanced；{}",
                s.i18n.borrow().t("settings.reset_impact_groups"),
                s.i18n.borrow().t("settings.reset_impact_backup")
            );
            w.set_reset_impact(SharedString::from(impact.as_str()));

            match AppConfig::reset_to_default(&s.root) {
                Ok(_) => {
                    let cfg = AppConfig::default();
                    *s.config.borrow_mut() = cfg.clone();
                    config_to_settings(&cfg, &w);
                    apply_appearance(&cfg, &ui, &w);
                    ui.set_has_api_key(cfg.has_api_key());
                    ui.set_nsfw_confirmed(false);
                    tracing::warn!("设置已重置为默认值（原配置已备份）");
                }
                Err(err) => {
                    tracing::error!("重置失败: {err}");
                    w.set_reset_impact(SharedString::from(format!("重置失败: {err}").as_str()));
                }
            }
        });
    }

    // —— 设置：浏览目录 ——
    {
        let settings_weak = settings.as_weak();
        settings.on_browse_clicked(move || {
            let Some(w) = settings_weak.upgrade() else {
                return;
            };
            let current = w.get_download_dir().to_string();
            if let Some(dir) = rfd::FileDialog::new().set_directory(current).pick_folder() {
                w.set_download_dir(SharedString::from(dir.to_string_lossy().as_ref()));
                w.set_dirty(true);
            }
        });
    }

    // —— 状态筛选 ——
    {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        ui.on_status_filter_changed(move |index| {
            let Some(ui) = ui_weak.upgrade() else { return };
            *s.status_filter.borrow_mut() = index;
            push_previews(&s, &ui);
        });
    }

    // —— 搜索 ——
    {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        ui.on_search_changed(move |text| {
            let Some(ui) = ui_weak.upgrade() else { return };
            *s.search_text.borrow_mut() = text.to_string();
            push_previews(&s, &ui);
        });
    }

    // —— 选中条目 ——
    {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        ui.on_item_selected(move |row| {
            let Some(ui) = ui_weak.upgrade() else { return };
            apply_selection(&s, &ui, row);
        });
    }

    // —— 关闭详情 ——
    {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        ui.on_detail_closed(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            ui.set_detail_visible(false);
            ui.set_selected_index(-1);
            *s.selected.borrow_mut() = -1;
        });
    }

    // —— 打开所在文件夹 ——
    {
        let s = Rc::clone(&shared);
        ui.on_open_folder(move || {
            let entries = s.previews.borrow();
            let visible = s.visible.borrow();
            let sel = *s.selected.borrow();
            if sel < 0 {
                return;
            }
            let Some(&idx) = visible.get(sel as usize) else {
                return;
            };
            let Some(parent) = entries[idx].source_path.parent() else {
                return;
            };
            let _ = std::process::Command::new("explorer").arg(parent).spawn();
        });
    }

    // —— 复制直链 ——
    {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        ui.on_copy_url(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let entries = s.previews.borrow();
            let visible = s.visible.borrow();
            let sel = *s.selected.borrow();
            if sel < 0 {
                return;
            }
            let Some(&idx) = visible.get(sel as usize) else {
                return;
            };
            let url = entries[idx].url.clone();
            if url.is_empty() {
                return;
            }
            match arboard::Clipboard::new().and_then(|mut c| c.set_text(url.clone())) {
                Ok(()) => ui.set_status_detail(SharedString::from(
                    s.i18n.borrow().t("detail.copied").as_str(),
                )),
                Err(err) => tracing::warn!("复制到剪贴板失败: {err}"),
            }
        });
    }

    // —— 停止 ——
    {
        let s = Rc::clone(&shared);
        ui.on_stop_clicked(move || {
            if let Some(handle) = s.cancel.lock().unwrap().as_ref() {
                handle.cancel();
            }
        });
    }

    // —— 重试失败项（当前实现：重新发起一次同筛选下载）——
    {
        let s = Rc::clone(&shared);
        let ui_weak = ui.as_weak();
        ui.on_retry_failed(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let reason = start_block_reason(&s, &ui);
            if reason.is_empty() {
                ui.invoke_start_clicked();
            }
        });
    }

    // —— 开始 / 刷新 ——
    {
        let s = Rc::clone(&shared);
        let rt = Arc::clone(&runtime);
        let ui_weak = ui.as_weak();
        let start = move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_running() {
                return;
            }
            let reason = start_block_reason(&s, &ui);
            if !reason.is_empty() {
                ui.set_error_text(SharedString::from(reason.as_str()));
                return;
            }
            let Ok(query) = build_query(&ui) else { return };
            let Ok((start_page, page_count)) = validate_pages(&ui) else {
                return;
            };

            let cfg = s.config.borrow().clone();
            let dir = PathBuf::from(ui.get_download_dir().to_string());

            let settings_for_client = cfg.download.clone();
            let http = match HttpClient::new(&settings_for_client) {
                Ok(c) => Arc::new(c),
                Err(err) => {
                    ui.set_error_text(SharedString::from(err.to_string().as_str()));
                    return;
                }
            };

            let preview = Arc::new(PreviewPipeline::new(PreviewConfig::new(
                &dir,
                cfg.appearance.preview_size,
            )));

            let plan = DownloadPlan {
                query,
                start_page,
                page_count,
                dir,
                concurrency: cfg.download.concurrency.clamp(1, 10),
                skip_duplicates: cfg.download.skip_duplicates,
                resume_enabled: cfg.download.resume_enabled,
                max_items: None,
            };

            let handle = CancelHandle::new();
            let cancel = handle.token();
            *s.cancel.lock().unwrap() = Some(handle);

            *s.current_dir.borrow_mut() = plan.dir.clone();
            let (tx, mut rx) = event_channel();
            shared_previews_reset(&s);
            ui.set_running(true);
            ui.set_error_text(SharedString::new());
            ui.set_progress(0.0);
            ui.set_stat_total(0);
            ui.set_stat_downloaded(0);
            ui.set_stat_skipped(0);
            ui.set_stat_failed(0);

            // 事件转发：异步任务 → UI 事件循环
            let ui_weak2 = ui.as_weak();
            let s2 = Rc::clone(&s);
            let _ = slint::spawn_local(async move {
                while let Some(event) = rx.recv().await {
                    let Some(ui) = ui_weak2.upgrade() else { break };
                    handle_event(&s2, &ui, event);
                }
            });

            rt.spawn(async move {
                let downloader = Downloader::new(http, plan, tx, cancel).with_preview(preview);
                let outcome = downloader.run().await;
                tracing::info!(
                    total = outcome.total,
                    downloaded = outcome.downloaded,
                    skipped = outcome.skipped,
                    failed = outcome.failed,
                    "下载任务结束"
                );
            });
        };

        let start_rc = Rc::new(start);
        let a = Rc::clone(&start_rc);
        ui.on_start_clicked(move || a());
        let b = Rc::clone(&start_rc);
        ui.on_refresh_clicked(move || b());
    }

    ui.run()?;
    Ok(())
}

fn shared_previews_reset(shared: &Shared) {
    shared.previews.borrow_mut().clear();
    shared.visible.borrow_mut().clear();
    *shared.selected.borrow_mut() = -1;
    *shared.status_filter.borrow_mut() = 0;
    *shared.search_text.borrow_mut() = String::new();
}

/// 把 core 事件翻译为界面更新。
fn handle_event(shared: &Shared, ui: &MainWindow, event: RunEvent) {
    match event {
        RunEvent::Phase(phase) => {
            ui.set_phase_index(phase_index(phase));
            ui.set_status_text(SharedString::from(
                shared.i18n.borrow().t(phase.i18n_key()).as_str(),
            ));
            ui.set_running(phase.is_running());
        }
        RunEvent::Progress {
            done,
            total,
            current_page: _,
            filename,
        } => {
            let ratio = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            ui.set_progress(ratio.clamp(0.0, 1.0));
            ui.set_status_detail(SharedString::from(
                shared
                    .i18n
                    .borrow()
                    .t1("status.downloading", "filename", filename.as_str())
                    .as_str(),
            ));
        }
        RunEvent::ItemDone {
            filename,
            path,
            url,
            width,
            height,
            file_size,
            category,
            purity,
            ..
        } => {
            ui.set_stat_downloaded(ui.get_stat_downloaded() + 1);
            ui.set_stat_total(ui.get_stat_total() + 1);
            shared.previews.borrow_mut().push(PreviewEntry {
                filename: filename.to_string(),
                source_path: PathBuf::from(path.to_string_lossy().to_string()),
                cache_path: None,
                url: url.to_string(),
                width,
                height,
                file_size,
                category: category.map(|c| c.to_string()),
                purity: purity.map(|p| p.to_string()),
                failed: false,
            });
            push_previews(shared, ui);
        }
        RunEvent::ItemSkipped { .. } => {
            ui.set_stat_skipped(ui.get_stat_skipped() + 1);
            ui.set_stat_total(ui.get_stat_total() + 1);
        }
        RunEvent::ItemFailed(item) => {
            ui.set_stat_failed(ui.get_stat_failed() + 1);
            ui.set_stat_total(ui.get_stat_total() + 1);
            let dir = shared.current_dir.borrow().clone();
            shared.previews.borrow_mut().push(PreviewEntry {
                filename: item.filename.clone(),
                source_path: dir.join(&item.filename),
                cache_path: None,
                url: item.url.clone(),
                width: None,
                height: None,
                file_size: None,
                category: None,
                purity: None,
                failed: true,
            });
            push_previews(shared, ui);
        }
        RunEvent::PageFailed { page, code } => {
            ui.set_error_text(SharedString::from(
                shared
                    .i18n
                    .borrow()
                    .t1("error.page_failed", "page", &page.to_string())
                    .as_str(),
            ));
            tracing::warn!(page, code = code.as_code(), "页面获取失败");
        }
        RunEvent::PreviewReady { filename, path } => {
            {
                let mut entries = shared.previews.borrow_mut();
                if let Some(entry) = entries.iter_mut().find(|e| e.filename == filename.as_str()) {
                    entry.cache_path = Some(PathBuf::from(path.to_string_lossy().to_string()));
                }
            }
            push_previews(shared, ui);
            let sel = *shared.selected.borrow();
            if sel >= 0 {
                apply_selection(shared, ui, sel);
            }
        }
        RunEvent::RateLimited { retry_after_secs } => {
            ui.set_status_detail(SharedString::from(
                shared
                    .i18n
                    .borrow()
                    .t1(
                        "error.rate_limited_wait",
                        "seconds",
                        &retry_after_secs.to_string(),
                    )
                    .as_str(),
            ));
        }
        RunEvent::Fatal { code, detail } => {
            ui.set_error_text(SharedString::from(
                shared.i18n.borrow().t(code.i18n_key()).as_str(),
            ));
            tracing::error!(code = code.as_code(), "{detail}");
        }
        RunEvent::Finished(outcome) => {
            ui.set_running(false);
            if let Some(phase) = outcome.phase {
                ui.set_phase_index(phase_index(phase));
                ui.set_status_text(SharedString::from(
                    shared.i18n.borrow().t(phase.i18n_key()).as_str(),
                ));
            }
            ui.set_progress(1.0);
            if outcome.failed > 0 {
                ui.set_error_text(SharedString::from(
                    shared
                        .i18n
                        .borrow()
                        .t1(
                            "error.partial_failure",
                            "count",
                            &outcome.failed.to_string(),
                        )
                        .as_str(),
                ));
            }
            *shared.cancel.lock().unwrap() = None;
        }
    }
}

/// 供将来扩展：把配置来源映射为可读文本。
#[allow(dead_code)]
fn describe_source(source: ConfigSource) -> &'static str {
    match source {
        ConfigSource::Default => "default",
        ConfigSource::V2File => "v2",
        ConfigSource::MigratedFromLegacy => "migrated",
    }
}

/// 供将来扩展：占位符参数构造。
#[allow(dead_code)]
fn params(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// 供将来扩展：路径辅助。
#[allow(dead_code)]
fn as_shared(path: &Path) -> SharedString {
    SharedString::from(path.to_string_lossy().as_ref())
}

/// 供将来扩展：通道类型别名。
#[allow(dead_code)]
type EventSender = mpsc::Sender<RunEvent>;

/// 供将来扩展：取消令牌别名。
#[allow(dead_code)]
type Cancel = CancellationToken;
