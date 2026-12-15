//! core ↔ 界面桥接。
//!
//! 这一层只做三件事：
//!
//! 1. 把界面草稿（[`crate::state::FilterDraft`]）翻译成 [`SearchQuery`] 并校验；
//! 2. 在 tokio 运行时里启动 [`Downloader`]，把事件流转发回界面线程；
//! 3. 处理设置保存 / 取消 / 重置、主题导入导出、目录选择等一次性动作。
//!
//! 校验规则全部委托给 `wallhaven-core`，这里不复制任何业务判断。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::App;

use wallhaven_core::config::AppConfig;
use wallhaven_core::download::{event_channel, CancelHandle, DownloadPlan, Downloader};
use wallhaven_core::events::{RunEvent, RunPhase};
use wallhaven_core::http::HttpClient;
use wallhaven_core::model::bits::{CategorySet, PuritySet};
use wallhaven_core::model::enums::TopRange;
use wallhaven_core::model::filters::{
    Color, ColorFilter, Ratio, RatioFilter, RatioPreset, Resolution, ResolutionFilter,
};
use wallhaven_core::preview::{PreviewConfig, PreviewPipeline};
use wallhaven_core::state::{ResumeState, STATE_FILE};
use wallhaven_core::theme::ThemeTokens;
use wallhaven_core::{ErrorCode, SearchQuery};

use crate::app::refresh_theme;
use crate::state::{
    AppState, FilterDraft, Route, Stats, StatusFilter, TaskEntry, COLOR_ORDER, RESOLUTION_PRESETS,
};

/// 由草稿构造查询。
fn build_query(draft: &FilterDraft) -> Result<SearchQuery, ErrorCode> {
    let mut query = SearchQuery {
        mode: draft.mode,
        ..SearchQuery::default()
    };

    let keyword = draft.keyword.trim().to_string();
    query.keyword = (!keyword.is_empty()).then_some(keyword);
    query.categories = draft.categories;
    query.purity = draft.purity;

    let sorting = draft.sorting();
    query.sorting = sorting;
    query.order = if draft.order_asc {
        wallhaven_core::model::enums::Order::Asc
    } else {
        wallhaven_core::model::enums::Order::Desc
    };
    if sorting.uses_top_range() {
        query.top_range = TopRange::ALL.get(draft.top_range_index).copied();
    }

    // 分辨率
    query.resolution = if draft.resolution_index == 0 {
        ResolutionFilter::any()
    } else if draft.resolution_index <= RESOLUTION_PRESETS.len() {
        match Resolution::parse(RESOLUTION_PRESETS[draft.resolution_index - 1]) {
            Some(r) => ResolutionFilter::at_least(r),
            None => ResolutionFilter::any(),
        }
    } else {
        match Resolution::parse(&draft.custom_resolution) {
            Some(r) => ResolutionFilter::at_least(r),
            None => return Err(ErrorCode::InvalidResolution),
        }
    };

    // 比例
    query.ratios = match draft.ratio_index {
        0 => RatioFilter::any(),
        1 => RatioFilter::from_preset(RatioPreset::Landscape),
        2 => RatioFilter::from_preset(RatioPreset::Portrait),
        3 => RatioFilter::from_preset(RatioPreset::Square),
        _ => {
            let parsed: Vec<Ratio> = draft
                .custom_ratio
                .split(',')
                .filter_map(Ratio::parse)
                .collect();
            if parsed.is_empty() {
                return Err(ErrorCode::InvalidRatio);
            }
            RatioFilter::custom(parsed)
        }
    };

    // 颜色
    query.colors = if draft.color_index == 0 {
        ColorFilter::any()
    } else {
        match COLOR_ORDER
            .get(draft.color_index - 1)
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
fn validate_pages(draft: &FilterDraft) -> Result<(u32, u32), ErrorCode> {
    let start: u32 = draft
        .start_page
        .trim()
        .parse()
        .map_err(|_| ErrorCode::InvalidStartPage)?;
    let count: u32 = draft
        .page_count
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

/// 单个页码字段的本地化错误（空串表示合法）。
#[must_use]
pub fn page_field_error(state: &AppState, raw: &str, is_start: bool) -> String {
    let parsed = raw.trim().parse::<u32>();
    let bad = match parsed {
        Ok(v) => v == 0 || v > 999_999,
        Err(_) => true,
    };
    if !bad {
        return String::new();
    }
    let code = if is_start {
        ErrorCode::InvalidStartPage
    } else {
        ErrorCode::InvalidPageCount
    };
    state.t(code.i18n_key())
}

/// 「不可开始」的原因（本地化文本）。空串表示可以开始。
#[must_use]
pub fn start_block_reason(state: &AppState) -> String {
    let draft = &state.draft;
    let has_key = state.config.has_api_key();

    let query = match build_query(draft) {
        Ok(q) => q,
        Err(code) => return state.t(code.i18n_key()),
    };
    if let Err(err) = query.validate(has_key) {
        return state.t(err.code().i18n_key());
    }
    if let Err(code) = validate_pages(draft) {
        return state.t(code.i18n_key());
    }
    if query.requests_nsfw() && !draft.nsfw_confirmed {
        return state.t("filter.nsfw_confirm_required");
    }
    if draft.download_dir.trim().is_empty() {
        return state.t("error.dir_not_writable");
    }
    String::new()
}

/// 开始一次下载。
pub fn start(cx: &mut App) {
    let (query, start_page, page_count, dir, config, runtime, running, reason) = {
        let state = cx.global::<AppState>();
        (
            build_query(&state.draft),
            validate_pages(&state.draft).map(|(s, _)| s),
            validate_pages(&state.draft).map(|(_, c)| c),
            PathBuf::from(state.draft.download_dir.trim()),
            state.config.clone(),
            Arc::clone(&state.runtime),
            state.running,
            start_block_reason(state),
        )
    };

    if running {
        return;
    }
    if !reason.is_empty() {
        cx.global_mut::<AppState>().error = Some(reason);
        return;
    }
    let (Ok(query), Ok(start_page), Ok(page_count)) = (query, start_page, page_count) else {
        return;
    };

    let http = match HttpClient::new(&config.download) {
        Ok(c) => Arc::new(c),
        Err(err) => {
            cx.global_mut::<AppState>().error = Some(err.to_string());
            return;
        }
    };
    let preview = Arc::new(PreviewPipeline::new(PreviewConfig::new(
        &dir,
        config.appearance.preview_size,
    )));

    // 预检断点状态：core 在状态与当前筛选不一致时会直接终止（error.filter_mismatch）。
    // 用户改了筛选就等于放弃上一轮的续跑，而这份状态已经无法再被任何筛选使用，
    // 因此这里先把它丢弃，让下载正常开始。**只动 v2 状态文件**，旧版状态文件保持只读。
    let stale_state_discarded = discard_stale_resume_state(&dir, &query);

    let plan = DownloadPlan {
        query,
        start_page,
        page_count,
        dir: dir.clone(),
        concurrency: config.download.concurrency.clamp(1, 10),
        skip_duplicates: config.download.skip_duplicates,
        resume_enabled: config.download.resume_enabled,
        max_items: None,
    };

    let handle = CancelHandle::new();
    let cancel = handle.token();
    let (tx, mut rx) = event_channel();

    {
        let state = cx.global_mut::<AppState>();
        state.cancel = Some(handle);
        state.current_dir = dir;
        state.tasks.clear();
        state.selected = None;
        state.status_filter = StatusFilter::All;
        state.search.clear();
        state.running = true;
        state.error = None;
        state.progress = 0.0;
        state.stats = Stats::default();
        state.status_detail = if stale_state_discarded {
            state.t("status.stale_state_discarded")
        } else {
            String::new()
        };
        state.phase = RunPhase::Validating;
        state.dialog_open = false;
    }

    runtime.spawn(async move {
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

    cx.spawn(async move |cx| {
        while let Some(event) = rx.recv().await {
            cx.update(|cx| handle_event(event, cx));
        }
    })
    .detach();
}

/// 丢弃与当前查询不一致的 v2 断点状态；返回是否真的丢弃了。
///
/// 只处理 `.download_state.v2.json`（本应用自己写的文件）。旧版状态文件保持只读——
/// 若不一致来自旧版状态，这里不做任何删除，交给 core 报错并由界面如实展示。
fn discard_stale_resume_state(dir: &Path, query: &SearchQuery) -> bool {
    let path = dir.join(STATE_FILE);
    if !path.exists() {
        return false;
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(state) = ResumeState::from_json(&raw) else {
        // 解析失败交给 core 的损坏处理流程（会备份并回退）。
        return false;
    };
    if state.matches_query(query) {
        return false;
    }
    match std::fs::remove_file(&path) {
        Ok(()) => {
            tracing::warn!(
                dir = %dir.display(),
                "断点状态与当前筛选不一致，已丢弃并重新开始"
            );
            true
        }
        Err(err) => {
            tracing::warn!("丢弃过期断点状态失败: {err}");
            false
        }
    }
}

/// 停止当前下载。
pub fn stop(cx: &mut App) {
    if let Some(handle) = cx.global::<AppState>().cancel.clone() {
        handle.cancel();
    }
}

/// 把 core 事件翻译为界面状态更新。
fn handle_event(event: RunEvent, cx: &mut App) {
    let state = cx.global_mut::<AppState>();
    match event {
        RunEvent::Phase(phase) => {
            state.phase = phase;
            state.running = phase.is_running();
        }
        RunEvent::Progress {
            done,
            total,
            filename,
            ..
        } => {
            state.progress = if total == 0 {
                0.0
            } else {
                (done as f32 / total as f32).clamp(0.0, 1.0)
            };
            state.status_detail = state.t1("status.downloading", "filename", &filename);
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
            state.stats.downloaded += 1;
            state.stats.total += 1;
            state.tasks.push(TaskEntry {
                filename,
                source_path: path,
                cache_path: None,
                url,
                width,
                height,
                file_size,
                category,
                purity,
                failed: false,
            });
        }
        RunEvent::ItemSkipped { .. } => {
            state.stats.skipped += 1;
            state.stats.total += 1;
        }
        RunEvent::ItemFailed(item) => {
            state.stats.failed += 1;
            state.stats.total += 1;
            let dir = state.current_dir.clone();
            state.tasks.push(TaskEntry {
                filename: item.filename.clone(),
                source_path: dir.join(&item.filename),
                cache_path: None,
                url: item.url,
                width: None,
                height: None,
                file_size: None,
                category: None,
                purity: None,
                failed: true,
            });
        }
        RunEvent::PageFailed { page, code } => {
            // 「第 N 页获取失败」本身没有信息量：用户无法判断是限流、Key 失效还是网络问题。
            // 这里把错误码对应的本地化原因一并写出来。
            let reason = state.t(code.i18n_key());
            state.error = Some(format!(
                "{}：{reason}",
                state.t1("error.page_failed", "page", &page.to_string())
            ));
            tracing::warn!(page, code = code.as_code(), "页面获取失败");
        }
        RunEvent::PreviewReady { filename, path } => {
            if let Some(entry) = state.tasks.iter_mut().find(|e| e.filename == filename) {
                entry.cache_path = Some(path);
            }
        }
        RunEvent::RateLimited { retry_after_secs } => {
            state.status_detail = state.t1(
                "error.rate_limited_wait",
                "seconds",
                &retry_after_secs.to_string(),
            );
        }
        RunEvent::Fatal { code, detail } => {
            state.error = Some(state.t(code.i18n_key()));
            tracing::error!(code = code.as_code(), "{detail}");
        }
        RunEvent::Finished(outcome) => {
            state.running = false;
            state.cancel = None;
            if let Some(phase) = outcome.phase {
                state.phase = phase;
            }
            state.progress = 1.0;
            // 结束后清掉「正在下载 xxx」——否则完成态仍挂着最后一个文件名，
            // 与「完成」徽标自相矛盾。
            state.status_detail.clear();
            // 致命错误（Fatal）已经把真正的原因写进 error 了，这里绝不能覆盖成笼统的
            // 「有 N 项失败」——那会让用户看到一条毫无信息量的提示，无法判断发生了什么。
            if outcome.failed > 0 && state.error.is_none() {
                state.error = Some(state.t1(
                    "error.partial_failure",
                    "count",
                    &outcome.failed.to_string(),
                ));
            }
        }
    }
}

/// 打开「新建下载」对话框，并把配置中的筛选回填到草稿。
pub fn open_dialog(cx: &mut App) {
    let (draft, nsfw) = {
        let state = cx.global::<AppState>();
        (
            FilterDraft::from_config(&state.config),
            state.config.advanced.nsfw_confirmed,
        )
    };
    let state = cx.global_mut::<AppState>();
    state.draft = draft;
    state.draft.nsfw_confirmed = nsfw;
    state.dialog_open = true;
    state.error = None;
}

/// 关闭对话框（不启动下载）。
pub fn close_dialog(cx: &mut App) {
    cx.global_mut::<AppState>().dialog_open = false;
}

/// 切换明暗主题（立即生效并写回草稿）。
pub fn toggle_theme(cx: &mut App) {
    {
        let state = cx.global_mut::<AppState>();
        let next = match state.draft_config.general.theme {
            wallhaven_core::ThemeMode::Dark => wallhaven_core::ThemeMode::Light,
            _ => wallhaven_core::ThemeMode::Dark,
        };
        state.draft_config.general.theme = next;
        state.config.general.theme = next;
        state.settings_dirty = true;
    }
    refresh_theme(cx);
}

/// 进入设置页（草稿从已保存配置克隆）。
pub fn open_settings(cx: &mut App) {
    let config = cx.global::<AppState>().config.clone();
    let state = cx.global_mut::<AppState>();
    state.draft_config = config;
    state.route = Route::Settings;
    state.settings_dirty = false;
    state.settings_message = None;
    refresh_theme(cx);
}

/// 离开设置页（丢弃草稿）。
pub fn leave_settings(cx: &mut App) {
    let config = cx.global::<AppState>().config.clone();
    let state = cx.global_mut::<AppState>();
    state.draft_config = config;
    state.route = Route::Downloads;
    state.settings_dirty = false;
    state.settings_message = None;
    refresh_theme(cx);
}

/// 切到任务列表页。
///
/// 三个路由的切换统一走这里，避免各入口各自判断导致「点不动」：
/// 此前活动栏的「任务列表」只在 `Route::Settings` 下有动作，从关于页点击时
/// 路由不变，表现为按钮无响应。
pub fn goto_downloads(cx: &mut App) {
    let route = cx.global::<AppState>().route;
    match route {
        // 已在任务列表：什么都不做（避免重复刷新主题）。
        Route::Downloads => {}
        // 设置页要丢弃草稿并回到已保存配置。
        Route::Settings => leave_settings(cx),
        // 关于页直接切路由；主题来源本就是已保存配置，仍刷新一次保持一致。
        Route::About => {
            cx.global_mut::<AppState>().route = Route::Downloads;
            refresh_theme(cx);
        }
    }
}

/// 切到关于页（从设置页进入时丢弃草稿）。
pub fn open_about(cx: &mut App) {
    let from_settings = cx.global::<AppState>().route == Route::Settings;
    if from_settings {
        let config = cx.global::<AppState>().config.clone();
        let state = cx.global_mut::<AppState>();
        state.draft_config = config;
        state.settings_dirty = false;
        state.settings_message = None;
    }
    cx.global_mut::<AppState>().route = Route::About;
    refresh_theme(cx);
}

/// 关闭请求的处理：开启「关闭时最小化到托盘」时把窗口藏进托盘，而不是退出。
///
/// 返回 `true` 表示**不要**再关闭窗口（调用方直接返回即可）。
///
/// - 已确认退出（托盘菜单的「退出」）→ 不拦截；
/// - 设置关闭 → 不拦截；
/// - 托盘不可用 → 退一步「最小化到任务栏」，同样不退出，避免正在进行的下载被杀掉。
pub fn close_to_tray(cx: &App) -> bool {
    if crate::tray::allow_close() {
        return false;
    }
    if !cx.global::<AppState>().config.general.minimize_to_tray {
        return false;
    }
    if crate::tray::ensure() {
        crate::tray::hide_main_window();
        tracing::info!("窗口已最小化到托盘");
    } else {
        crate::tray::minimize_main_window();
        tracing::warn!("系统托盘不可用，已改为最小化到任务栏");
    }
    true
}

/// 保存设置。
pub fn save_settings(cx: &mut App) {
    let (root, mut config, language) = {
        let state = cx.global::<AppState>();
        (
            state.root.clone(),
            state.draft_config.clone(),
            state.draft_config.general.language,
        )
    };

    for warning in config.sanitize() {
        tracing::warn!("设置: {warning}");
    }
    if let Err(err) = config.save(&root) {
        let state = cx.global_mut::<AppState>();
        state.settings_message = Some(format!("{}: {err}", state.t("message.error")));
        return;
    }

    {
        let state = cx.global_mut::<AppState>();
        state.config = config.clone();
        state.draft_config = config.clone();
        state.settings_dirty = false;
        state.settings_message = None;
        state.draft = FilterDraft::from_config(&config);
    }

    // 语言热切换（磁盘资源缺失时回退到内嵌副本，见 `crate::load_i18n`）。
    let switched = {
        let state = cx.global_mut::<AppState>();
        crate::switch_language(&mut state.i18n, &root, language)
    };
    if !switched {
        tracing::error!("切换语言失败");
    }

    refresh_theme(cx);
}

/// 取消设置（回滚草稿）。
pub fn cancel_settings(cx: &mut App) {
    leave_settings(cx);
}

/// 恢复默认设置（原配置已由 core 备份）。
pub fn reset_settings(cx: &mut App) {
    let root = cx.global::<AppState>().root.clone();
    let impact = {
        let state = cx.global::<AppState>();
        format!(
            "{}: general / download / appearance / advanced；{}",
            state.t("settings.reset_impact_groups"),
            state.t("settings.reset_impact_backup")
        )
    };

    match AppConfig::reset_to_default(&root) {
        Ok(_) => {
            let cfg = AppConfig::default();
            let state = cx.global_mut::<AppState>();
            state.config = cfg.clone();
            state.draft_config = cfg.clone();
            state.draft = FilterDraft::from_config(&cfg);
            state.settings_dirty = false;
            state.settings_message = Some(impact);
            tracing::warn!("设置已重置为默认值（原配置已备份）");
        }
        Err(err) => {
            tracing::error!("重置失败: {err}");
            cx.global_mut::<AppState>().settings_message = Some(format!("{err}"));
        }
    }
    refresh_theme(cx);
}

/// 导入主题文件。
pub fn import_theme(cx: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("主题 JSON", &["json"])
        .pick_file()
    else {
        return;
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(r) => r,
        Err(err) => {
            cx.global_mut::<AppState>().settings_message = Some(format!("读取失败: {err}"));
            return;
        }
    };
    match ThemeTokens::import(&raw) {
        Ok((tokens, warnings)) => {
            let message = {
                let state = cx.global_mut::<AppState>();
                tokens.apply_to(&mut state.draft_config.appearance);
                state.draft_config.general.theme = tokens.mode;
                state.settings_dirty = true;
                if warnings.is_empty() {
                    state.t("settings.theme_imported")
                } else {
                    warnings.join("；")
                }
            };
            cx.global_mut::<AppState>().settings_message = Some(message);
            tracing::info!("主题已导入: {}", path.display());
            refresh_theme(cx);
        }
        Err(err) => {
            cx.global_mut::<AppState>().settings_message = Some(err.to_string());
            tracing::warn!("导入主题失败: {err}");
        }
    }
}

/// 导出主题文件。
pub fn export_theme(cx: &mut App) {
    let tokens = {
        let state = cx.global::<AppState>();
        ThemeTokens::from_settings(
            state.draft_config.general.theme,
            &state.draft_config.appearance,
        )
    };
    let Some(path) = rfd::FileDialog::new()
        .add_filter("主题 JSON", &["json"])
        .set_file_name("wallhaven-theme.json")
        .save_file()
    else {
        return;
    };
    let message = match std::fs::write(&path, tokens.to_json_pretty()) {
        Ok(()) => {
            tracing::info!("主题已导出: {}", path.display());
            cx.global::<AppState>().t("settings.theme_exported")
        }
        Err(err) => format!("写入失败: {err}"),
    };
    cx.global_mut::<AppState>().settings_message = Some(message);
}

/// 选择下载目录（写回草稿）。
pub fn browse_download_dir(cx: &mut App) {
    let current = cx.global::<AppState>().draft.download_dir.clone();
    if let Some(dir) = rfd::FileDialog::new().set_directory(&current).pick_folder() {
        cx.global_mut::<AppState>().draft.download_dir = dir.to_string_lossy().into_owned();
    }
}

/// 选择背景图（写回设置草稿）。
pub fn browse_backdrop(cx: &mut App) {
    let current = cx
        .global::<AppState>()
        .draft_config
        .appearance
        .backdrop_image
        .clone()
        .unwrap_or_default();
    let Some(path) = rfd::FileDialog::new()
        .add_filter("图片", &["png", "jpg", "jpeg"])
        .set_directory(&current)
        .pick_file()
    else {
        return;
    };
    let state = cx.global_mut::<AppState>();
    state.draft_config.appearance.backdrop_image = Some(path.to_string_lossy().into_owned());
    state.settings_dirty = true;
    refresh_theme(cx);
}

/// 清除背景图。
pub fn clear_backdrop(cx: &mut App) {
    let state = cx.global_mut::<AppState>();
    state.draft_config.appearance.backdrop_image = None;
    state.settings_dirty = true;
    refresh_theme(cx);
}

/// 打开选中条目所在文件夹。
pub fn open_selected_folder(cx: &mut App) {
    let parent = {
        let state = cx.global::<AppState>();
        state
            .selected_entry()
            .and_then(|e| e.source_path.parent().map(PathBuf::from))
    };
    if let Some(parent) = parent {
        let _ = std::process::Command::new("explorer").arg(parent).spawn();
    }
}

/// 复制选中条目的直链。
pub fn copy_selected_url(cx: &mut App) {
    let url = cx
        .global::<AppState>()
        .selected_entry()
        .map(|e| e.url.clone())
        .unwrap_or_default();
    if url.is_empty() {
        return;
    }
    match arboard::Clipboard::new().and_then(|mut c| c.set_text(url)) {
        Ok(()) => {
            let state = cx.global_mut::<AppState>();
            state.toast = Some(state.t("detail.copied"));
        }
        Err(err) => tracing::warn!("复制到剪贴板失败: {err}"),
    }
}

/// 确认 NSFW 风险（写回配置草稿与运行配置）。
pub fn confirm_nsfw(cx: &mut App) {
    let state = cx.global_mut::<AppState>();
    state.draft.nsfw_confirmed = true;
    state.config.advanced.nsfw_confirmed = true;
}

/// 更新设置草稿中的一个字段并标记为已修改。
pub fn mutate_draft_config<R>(cx: &mut App, f: impl FnOnce(&mut AppConfig) -> R) -> R {
    let state = cx.global_mut::<AppState>();
    let out = f(&mut state.draft_config);
    state.settings_dirty = true;
    out
}

/// 类别位切换。
pub fn toggle_category(cx: &mut App, flag: u8) {
    let state = cx.global_mut::<AppState>();
    let current = state.draft.categories;
    state.draft.categories = if current.has(flag) {
        CategorySet::from_bits(current.bits() & !flag)
    } else {
        CategorySet::from_bits(current.bits() | flag)
    };
}

/// 纯度位切换。
pub fn toggle_purity(cx: &mut App, flag: u8) {
    let state = cx.global_mut::<AppState>();
    let current = state.draft.purity;
    state.draft.purity = if current.has(flag) {
        PuritySet::from_bits(current.bits() & !flag)
    } else {
        PuritySet::from_bits(current.bits() | flag)
    };
}
