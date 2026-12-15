//! 下载调度：分页、真实并发、去重、断点恢复、取消与事件推送。
//!
//! ## 相对旧版的行为修正
//!
//! | 项 | 旧版 | 新版 |
//! | --- | --- | --- |
//! | 并发 | `submit()` 后立即 `result()`，线程池退化为**串行** | `Semaphore` + `JoinSet` 真实并发 |
//! | 进度 | 硬编码 `64` | 使用响应 `meta.per_page`（匿名 24 / 已认证 64） |
//! | 页面失败 | 重试耗尽后 `return`，**不发完成信号**，UI 永久停在「下载中」 | 任何终止路径都发出 [`RunEvent::Finished`] |
//! | 恢复 | 读另一个状态文件失败即静默从头开始 | 指纹校验，不匹配则拒绝并报错 |
//! | 恢复页数 | 额外多跑 `page_count` 页 | 页数守恒 |
//! | 写盘 | 直接写正式文件名 | `.part` + 原子改名 |
//! | 403/404 | 计入 `skipped` | 同样跳过，但带 [`SkipReason`] 便于展示 |
//!
//! ## 事件
//!
//! 所有事件经 `tokio::sync::mpsc` 推送，**不在调用方线程执行阻塞 I/O**。
//! UI 层只消费事件，不参与下载。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::{mpsc, Mutex, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::error::{CoreError, ErrorCode};
use crate::events::{FailedItem, RunEvent, RunOutcome, RunPhase, SkipReason};
use crate::http::{map_io_error, HttpClient};
use crate::meta::Wallpaper;
use crate::model::query::SearchQuery;
use crate::preview::PreviewPipeline;
use crate::query::page_range;
use crate::state::{ResumeState, StateSource, STATE_FILE};

/// 判定为「不完整文件」的体积上限（字节）。
///
/// 与旧版一致：小于等于 1 KB 的同名文件视为残留半成品，删除后重新下载。
pub const INCOMPLETE_FILE_THRESHOLD: u64 = 1024;

/// 每成功下载多少个文件落一次断点状态。
///
/// 旧版每 10 张保存一次（`download_thread.py` 的 `downloaded_images % 10 == 0`）。
/// core 原来只在**每页结束**时保存，一页有 64 张时中途崩溃/强退会丢掉整页进度。
const STATE_SAVE_INTERVAL: u64 = 10;

/// 事件通道容量。
pub const EVENT_CHANNEL_CAPACITY: usize = 512;

/// 一次下载任务的计划。
#[derive(Debug, Clone)]
pub struct DownloadPlan {
    /// 查询条件
    pub query: SearchQuery,
    /// 起始页
    pub start_page: u32,
    /// 页数
    pub page_count: u32,
    /// 下载目录
    pub dir: PathBuf,
    /// 并发数（1-10）
    pub concurrency: u32,
    /// 跳过已存在文件
    pub skip_duplicates: bool,
    /// 启用断点恢复
    pub resume_enabled: bool,
    /// 最多处理的条目数。`None` 表示不限制。
    ///
    /// 用于「小批量试跑」与配额保护：达到上限后停止并保留断点状态。
    pub max_items: Option<u64>,
}

impl DownloadPlan {
    /// 计划页码区间。
    ///
    /// # Errors
    ///
    /// 起始页或页数越界时返回对应校验错误。
    pub fn page_range(&self) -> Result<std::ops::RangeInclusive<u32>, CoreError> {
        page_range(self.start_page, self.page_count)
    }
}

/// 下载器。
pub struct Downloader {
    http: Arc<HttpClient>,
    plan: DownloadPlan,
    events: mpsc::Sender<RunEvent>,
    cancel: CancellationToken,
    has_api_key: bool,
    preview: Option<Arc<PreviewPipeline>>,
}

impl Downloader {
    /// 构造下载器。
    #[must_use]
    pub fn new(
        http: Arc<HttpClient>,
        plan: DownloadPlan,
        events: mpsc::Sender<RunEvent>,
        cancel: CancellationToken,
    ) -> Self {
        let has_api_key = http.has_api_key();
        Self {
            http,
            plan,
            events,
            cancel,
            has_api_key,
            preview: None,
        }
    }

    /// 挂载预览管线。下载成功后异步生成缩略图，不阻塞下载。
    #[must_use]
    pub fn with_preview(mut self, preview: Arc<PreviewPipeline>) -> Self {
        self.preview = Some(preview);
        self
    }

    async fn emit(&self, event: RunEvent) {
        // 通道关闭说明 UI 已不再消费，直接丢弃即可，不影响下载正确性
        let _ = self.events.send(event).await;
    }

    /// 执行下载。
    ///
    /// **无论成功、失败还是取消，都必定发出 [`RunEvent::Finished`]**，
    /// 避免旧版「页面失败后直接 return」导致 UI 永久停在「下载中」。
    pub async fn run(self) -> RunOutcome {
        let mut outcome = RunOutcome::default();
        let mut cancelled = false;
        let mut limit_reached = false;

        if let Err(err) = self
            .execute(&mut outcome, &mut cancelled, &mut limit_reached)
            .await
        {
            let code = err.code();
            let detail = err.to_string();
            tracing::error!(code = code.as_code(), "下载终止: {detail}");
            self.emit(RunEvent::Fatal { code, detail }).await;
            outcome.failed += 1;
        }

        outcome.phase = Some(outcome.derive_phase(cancelled));
        self.emit(RunEvent::Finished(outcome.clone())).await;
        outcome
    }

    async fn execute(
        &self,
        outcome: &mut RunOutcome,
        cancelled: &mut bool,
        limit_reached: &mut bool,
    ) -> Result<(), CoreError> {
        self.emit(RunEvent::Phase(RunPhase::Validating)).await;

        // 客户端校验：不依赖服务端报错（实测未知参数与无 Key 的 NSFW 都会静默返回空结果）
        self.plan.query.validate(self.has_api_key)?;
        // 先校验计划区间本身合法，再依据断点状态决定实际遍历区间
        let plan_range = self.plan.page_range()?;
        outcome.pages_total = self.plan.page_count;

        tokio::fs::create_dir_all(&self.plan.dir)
            .await
            .map_err(map_io_error)?;
        self.ensure_writable(&self.plan.dir).await?;

        // 断点状态
        let loaded = ResumeState::load(&self.plan.dir);
        let mut state = self.resolve_state(loaded).await?;

        // 恢复时必须从中断页继续，而不是从计划起始页重来（修正旧版恢复失效问题）。
        // `resume_page_range()` 保证页数守恒：current_page ..= start_page + page_count - 1
        let (range, progress_base) = match &state {
            Some(s) => {
                self.emit(RunEvent::Phase(RunPhase::Resuming)).await;
                (
                    s.resume_page_range(),
                    s.current_page.saturating_sub(s.start_page),
                )
            }
            None => (plan_range, 0),
        };

        let mut existing = scan_existing(&self.plan.dir).await;
        let state = state.get_or_insert_with(|| {
            ResumeState::new(&self.plan.query, self.plan.start_page, self.plan.page_count)
        });

        let semaphore = Arc::new(Semaphore::new(self.plan.concurrency.max(1) as usize));
        let mut per_page = 0u32;
        let mut pages_done = 0u32;

        for page in range {
            if self.cancel.is_cancelled() {
                *cancelled = true;
                break;
            }

            self.emit(RunEvent::Phase(RunPhase::Requesting)).await;
            let response = match self.http.fetch_page(&self.plan.query, page).await {
                Ok(resp) => resp,
                Err(err) => {
                    let code = err.code();
                    self.emit(RunEvent::PageFailed { page, code }).await;
                    outcome.failed += 1;
                    outcome.failed_items.push(FailedItem {
                        url: String::new(),
                        filename: format!("page {page}"),
                        code,
                        attempts: self.http.retry_policy().max_retries + 1,
                    });
                    // 整页失败不终止整体：继续后续页，保留失败计数供重试
                    continue;
                }
            };

            if per_page == 0 {
                per_page = response.meta.per_page;
            }
            state.advance_to(page);

            let items: Vec<Wallpaper> = response.data;
            let mut items_done_in_page = 0u32;

            let mut set = JoinSet::new();
            for item in &items {
                if self.cancel.is_cancelled() {
                    *cancelled = true;
                    break;
                }
                if let Some(max) = self.plan.max_items {
                    if outcome.total >= max {
                        *limit_reached = true;
                        break;
                    }
                }
                let Some(filename) = item.filename() else {
                    continue;
                };
                outcome.total += 1;
                state.processed_urls.insert(item.path.clone());

                if self.plan.skip_duplicates
                    && (existing.contains(&filename) || state.downloaded_files.contains(&filename))
                {
                    state.record_duplicate();
                    outcome.duplicates += 1;
                    outcome.skipped += 1;
                    items_done_in_page += 1;
                    self.emit(RunEvent::ItemSkipped {
                        filename: filename.clone(),
                        reason: SkipReason::AlreadyExists,
                    })
                    .await;
                    self.emit_progress(
                        outcome,
                        progress_base + pages_done,
                        items_done_in_page,
                        per_page,
                        page,
                        &filename,
                    )
                    .await;
                    continue;
                }

                let dest = self.plan.dir.join(&filename);
                let http = Arc::clone(&self.http);
                let cancel = self.cancel.clone();
                let url = item.path.clone();
                let permit = Arc::clone(&semaphore).acquire_owned().await.map_err(|e| {
                    CoreError::coded(ErrorCode::Io, format!("并发许可获取失败: {e}"))
                })?;

                let meta = (
                    url.clone(),
                    item.dimension_x,
                    item.dimension_y,
                    item.file_size,
                    item.category.clone(),
                    item.purity.clone(),
                );
                set.spawn(async move {
                    let _permit = permit;
                    let result = http.download_to(&url, &dest, &cancel).await;
                    (filename, meta, result)
                });
            }

            // 收集本页结果
            while let Some(joined) = set.join_next().await {
                let Ok((filename, meta, result)) = joined else {
                    continue;
                };
                let (url, width, height, file_size, category, purity) = meta;
                items_done_in_page += 1;
                match result {
                    Ok(_bytes) => {
                        state.record_success(&filename);
                        existing.insert(filename.clone());
                        outcome.downloaded += 1;
                        // 定期落盘：中途崩溃或强退后可以从最近的进度续跑，而不是整页重来。
                        if outcome.downloaded.is_multiple_of(STATE_SAVE_INTERVAL) {
                            if let Err(err) = state.save(&self.plan.dir) {
                                tracing::warn!("保存断点状态失败: {err}");
                            }
                        }
                        let source_path = self.plan.dir.join(&filename);
                        self.emit(RunEvent::ItemDone {
                            filename: filename.clone(),
                            path: source_path.clone(),
                            preview_ready: self.preview.is_some(),
                            url: url.clone(),
                            width,
                            height,
                            file_size,
                            category,
                            purity,
                        })
                        .await;
                        self.spawn_preview(&filename, &source_path);
                    }
                    Err(err) => {
                        let code = err.code();
                        match code {
                            ErrorCode::Forbidden => {
                                state.skipped_count += 1;
                                outcome.skipped += 1;
                                self.emit(RunEvent::ItemSkipped {
                                    filename: filename.clone(),
                                    reason: SkipReason::Forbidden,
                                })
                                .await;
                            }
                            ErrorCode::NotFound => {
                                state.skipped_count += 1;
                                outcome.skipped += 1;
                                self.emit(RunEvent::ItemSkipped {
                                    filename: filename.clone(),
                                    reason: SkipReason::NotFound,
                                })
                                .await;
                            }
                            ErrorCode::Cancelled => {
                                *cancelled = true;
                                self.emit(RunEvent::ItemSkipped {
                                    filename: filename.clone(),
                                    reason: SkipReason::Cancelled,
                                })
                                .await;
                            }
                            _ => {
                                state.record_failure(FailedItem {
                                    url: url.clone(),
                                    filename: filename.clone(),
                                    code,
                                    attempts: self.http.retry_policy().max_retries + 1,
                                });
                                outcome.failed += 1;
                                outcome.failed_items.push(FailedItem {
                                    url,
                                    filename: filename.clone(),
                                    code,
                                    attempts: self.http.retry_policy().max_retries + 1,
                                });
                                self.emit(RunEvent::ItemFailed(FailedItem {
                                    url: String::new(),
                                    filename: filename.clone(),
                                    code,
                                    attempts: self.http.retry_policy().max_retries + 1,
                                }))
                                .await;
                            }
                        }
                    }
                }
                self.emit_progress(
                    outcome,
                    progress_base + pages_done,
                    items_done_in_page,
                    per_page,
                    page,
                    &filename,
                )
                .await;
            }

            pages_done += 1;
            outcome.pages_done = pages_done;

            if *limit_reached {
                break;
            }

            // 每页结束保存状态，便于中断后恢复
            if let Err(err) = state.save(&self.plan.dir) {
                tracing::warn!("保存断点状态失败: {err}");
            }

            if *cancelled {
                break;
            }
        }

        self.emit(RunEvent::Phase(RunPhase::Pausing)).await;
        self.finalize_state(state, outcome, *cancelled || *limit_reached)
            .await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn emit_progress(
        &self,
        outcome: &RunOutcome,
        pages_done: u32,
        items_done_in_page: u32,
        per_page: u32,
        page: u32,
        filename: &str,
    ) {
        // 分母使用响应中的 meta.per_page，而非旧版硬编码的 64
        let total = u64::from(self.plan.page_count) * u64::from(per_page.max(1));
        let done =
            u64::from(pages_done) * u64::from(per_page.max(1)) + u64::from(items_done_in_page);
        self.emit(RunEvent::Progress {
            done: done.min(total),
            total,
            current_page: page,
            filename: filename.to_string(),
        })
        .await;
        let _ = outcome;
    }

    /// 异步生成预览缩略图，完成后推送 [`RunEvent::PreviewReady`]。
    ///
    /// 生成失败只记录日志，不影响下载结果——预览是增强功能，不是下载前置条件。
    fn spawn_preview(&self, filename: &str, source: &Path) {
        let Some(pipeline) = self.preview.as_ref() else {
            return;
        };
        let pipeline = Arc::clone(pipeline);
        let tx = self.events.clone();
        let filename = filename.to_string();
        let source = source.to_path_buf();
        tokio::spawn(async move {
            match pipeline.generate(&source, &filename).await {
                Ok(path) => {
                    let _ = tx.send(RunEvent::PreviewReady { filename, path }).await;
                }
                Err(err) => {
                    tracing::warn!(
                        file = %filename,
                        code = err.code().as_code(),
                        "预览生成失败"
                    );
                }
            }
        });
    }

    /// 加载或拒绝断点状态。
    async fn resolve_state(
        &self,
        loaded: crate::state::StateLoad,
    ) -> Result<Option<ResumeState>, CoreError> {
        if !self.plan.resume_enabled {
            return Ok(None);
        }
        let Some(state) = loaded.state else {
            return Ok(None);
        };
        if loaded.source == StateSource::V2 {
            // v2 状态必须与当前筛选一致
            state.check_resumable(&self.plan.query)?;
            return Ok(Some(state));
        }
        // 旧版状态：指纹可能缺失，无法确认一致性时拒绝自动恢复
        if state.matches_query(&self.plan.query) {
            return Ok(Some(state));
        }
        Err(CoreError::coded(
            ErrorCode::FilterMismatch,
            "旧版断点状态与当前筛选不一致，已拒绝自动恢复；旧文件未被修改",
        ))
    }

    /// 校验目录可写。
    async fn ensure_writable(&self, dir: &Path) -> Result<(), CoreError> {
        let probe = dir.join(".wallhaven_write_probe");
        match tokio::fs::write(&probe, b"").await {
            Ok(()) => {
                let _ = tokio::fs::remove_file(&probe).await;
                Ok(())
            }
            Err(err) => Err(map_io_error(err)),
        }
    }

    /// 收尾：完成则清理状态文件，否则保留供恢复。
    async fn finalize_state(&self, state: &ResumeState, outcome: &RunOutcome, cancelled: bool) {
        if !cancelled && outcome.failed == 0 {
            // 全部完成，删除新版状态文件（旧文件不动）
            let _ = tokio::fs::remove_file(self.plan.dir.join(STATE_FILE)).await;
            return;
        }
        if let Err(err) = state.save(&self.plan.dir) {
            tracing::warn!("保存断点状态失败: {err}");
        }
    }
}

/// 扫描目录中符合旧版去重规则的文件名。
///
/// 规则来自 `main_window.py:361-363`：`wallhaven-` 前缀且 `.jpg` / `.png` 后缀。
pub async fn scan_existing(dir: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return found;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if Wallpaper::is_dedup_candidate(&name) {
            found.insert(name);
        }
    }
    found
}

/// 判定已存在文件是否应视为不完整残留（需删除后重下）。
#[must_use]
pub fn is_incomplete(size: u64) -> bool {
    size <= INCOMPLETE_FILE_THRESHOLD
}

/// 供 UI 使用的取消句柄。
#[derive(Debug, Clone)]
pub struct CancelHandle(CancellationToken);

impl CancelHandle {
    /// 新建句柄。
    #[must_use]
    pub fn new() -> Self {
        Self(CancellationToken::new())
    }

    /// 触发取消。
    pub fn cancel(&self) {
        self.0.cancel();
    }

    /// 取出底层令牌。
    #[must_use]
    pub fn token(&self) -> CancellationToken {
        self.0.clone()
    }
}

impl Default for CancelHandle {
    fn default() -> Self {
        Self::new()
    }
}

/// 进程内共享的下载结果收集器，供测试与 CLI 使用。
#[derive(Debug, Default)]
pub struct OutcomeCollector {
    /// 终态
    pub outcome: Option<RunOutcome>,
    /// 收到的事件
    pub events: Vec<RunEvent>,
}

/// 消费事件通道直到结束。
pub async fn drain_events(mut rx: mpsc::Receiver<RunEvent>) -> Vec<RunEvent> {
    let mut events = Vec::new();
    while let Some(event) = rx.recv().await {
        let finished = matches!(event, RunEvent::Finished(_));
        events.push(event);
        if finished {
            break;
        }
    }
    events
}

/// 便捷构造：创建事件通道。
#[must_use]
pub fn event_channel() -> (mpsc::Sender<RunEvent>, mpsc::Receiver<RunEvent>) {
    mpsc::channel(EVENT_CHANNEL_CAPACITY)
}

/// 互斥包装，供需要跨任务共享的状态使用。
pub type SharedState<T> = Arc<Mutex<T>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DownloadSettings;
    use crate::model::enums::DownloadMode;

    fn plan(dir: PathBuf) -> DownloadPlan {
        DownloadPlan {
            query: SearchQuery::default(),
            start_page: 1,
            page_count: 2,
            dir,
            concurrency: 3,
            skip_duplicates: true,
            resume_enabled: true,
            max_items: None,
        }
    }

    fn client() -> Arc<HttpClient> {
        let settings = DownloadSettings::default();
        Arc::new(HttpClient::new(&settings).unwrap())
    }

    #[test]
    fn incomplete_threshold_matches_legacy_1kb_rule() {
        assert_eq!(INCOMPLETE_FILE_THRESHOLD, 1024);
        assert!(is_incomplete(0));
        assert!(is_incomplete(1024));
        assert!(!is_incomplete(1025));
    }

    #[test]
    fn plan_page_range_is_validated() {
        let mut p = plan(PathBuf::from("/tmp"));
        assert_eq!(p.page_range().unwrap().collect::<Vec<_>>(), [1, 2]);

        p.start_page = 0;
        assert_eq!(
            p.page_range().unwrap_err().code(),
            ErrorCode::InvalidStartPage
        );

        p.start_page = 1;
        p.page_count = 0;
        assert_eq!(
            p.page_range().unwrap_err().code(),
            ErrorCode::InvalidPageCount
        );
    }

    #[tokio::test]
    async fn scan_existing_applies_legacy_dedup_rule() {
        let dir = std::env::temp_dir().join(format!("wallhaven_scan_test_{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();

        for name in [
            "wallhaven-a.jpg",
            "wallhaven-b.png",
            "wallhaven-c.webp",
            "other-d.jpg",
            "wallhaven-e",
        ] {
            tokio::fs::write(dir.join(name), b"x").await.unwrap();
        }

        let found = scan_existing(&dir).await;
        assert_eq!(found.len(), 2);
        assert!(found.contains("wallhaven-a.jpg"));
        assert!(found.contains("wallhaven-b.png"));

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn scan_existing_on_missing_dir_returns_empty() {
        let found = scan_existing(Path::new("/definitely/not/here")).await;
        assert!(found.is_empty());
    }

    #[tokio::test]
    async fn validation_failure_still_emits_finished() {
        let dir = std::env::temp_dir().join("wallhaven_invalid_query");
        let mut p = plan(dir);
        p.query.mode = DownloadMode::Search;
        p.query.keyword = None;

        let (tx, rx) = event_channel();
        let downloader = Downloader::new(client(), p, tx, CancellationToken::new());
        let outcome = downloader.run().await;

        let events = drain_events(rx).await;
        assert!(
            events.iter().any(|e| matches!(e, RunEvent::Finished(_))),
            "校验失败也必须发出 Finished"
        );
        assert!(
            events.iter().any(|e| matches!(
                e,
                RunEvent::Fatal {
                    code: ErrorCode::EmptyQuery,
                    ..
                }
            )),
            "应发出 EmptyQuery 致命错误"
        );
        assert_eq!(outcome.phase, Some(RunPhase::PartialFailure));
    }

    #[tokio::test]
    async fn nsfw_without_key_is_blocked_before_any_request() {
        use crate::model::bits::PuritySet;

        let mut p = plan(std::env::temp_dir().join("wallhaven_nsfw_gate"));
        p.query.purity = PuritySet::from_bits(PuritySet::NSFW);

        let (tx, rx) = event_channel();
        let outcome = Downloader::new(client(), p, tx, CancellationToken::new())
            .run()
            .await;

        let events = drain_events(rx).await;
        assert!(events.iter().any(|e| matches!(
            e,
            RunEvent::Fatal {
                code: ErrorCode::NsfwRequiresKey,
                ..
            }
        )));
        assert_eq!(outcome.downloaded, 0);
        assert!(outcome.failed_items.is_empty());
    }

    #[tokio::test]
    async fn cancelled_before_start_emits_finished_with_cancelled_phase() {
        let cancel = CancellationToken::new();
        cancel.cancel();

        let (tx, rx) = event_channel();
        let outcome = Downloader::new(
            client(),
            plan(std::env::temp_dir().join("wallhaven_cancelled")),
            tx,
            cancel,
        )
        .run()
        .await;

        assert_eq!(outcome.phase, Some(RunPhase::Cancelled));
        let events = drain_events(rx).await;
        assert!(events.iter().any(|e| matches!(e, RunEvent::Finished(_))));
    }

    #[tokio::test]
    async fn unwritable_directory_is_reported_as_dir_not_writable() {
        // 使用一个路径中包含非法片段的目录，确保创建失败
        let mut p = plan(PathBuf::from("Z:/__definitely_missing_volume__/x"));
        p.query = SearchQuery::default();

        let (tx, rx) = event_channel();
        let outcome = Downloader::new(client(), p, tx, CancellationToken::new())
            .run()
            .await;

        let events = drain_events(rx).await;
        let fatal = events.iter().find_map(|e| match e {
            RunEvent::Fatal { code, .. } => Some(*code),
            _ => None,
        });
        assert!(
            matches!(
                fatal,
                Some(ErrorCode::DirNotWritable | ErrorCode::Io | ErrorCode::DiskFull)
            ),
            "实际错误码: {fatal:?}"
        );
        assert_eq!(outcome.phase, Some(RunPhase::PartialFailure));
    }

    #[tokio::test]
    async fn legacy_state_with_mismatched_filter_is_refused() {
        let dir =
            std::env::temp_dir().join(format!("wallhaven_legacy_mismatch_{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();

        // 写入一个筛选不同的旧版状态
        let legacy = serde_json::json!({
            "start_page": 1,
            "current_page": 1,
            "page_count": 2,
            "base_url": "https://wallhaven.cc/api/v1/search?categories=010&purity=100&sorting=views&page="
        });
        tokio::fs::write(
            dir.join(".download_state.json"),
            serde_json::to_string(&legacy).unwrap(),
        )
        .await
        .unwrap();

        let (tx, rx) = event_channel();
        let outcome = Downloader::new(client(), plan(dir.clone()), tx, CancellationToken::new())
            .run()
            .await;

        let events = drain_events(rx).await;
        assert!(
            events.iter().any(|e| matches!(
                e,
                RunEvent::Fatal {
                    code: ErrorCode::FilterMismatch,
                    ..
                }
            )),
            "应拒绝恢复"
        );
        assert_eq!(outcome.downloaded, 0);

        // 旧文件必须保持原样
        assert!(dir.join(".download_state.json").exists());
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn resume_disabled_ignores_existing_state() {
        let dir = std::env::temp_dir().join(format!("wallhaven_resume_off_{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();

        let mut state = ResumeState::new(&SearchQuery::default(), 1, 2);
        state.advance_to(2);
        state.save(&dir).unwrap();

        let mut p = plan(dir.clone());
        p.resume_enabled = false;

        // 预先取消：确保本单测不发起任何真实网络请求
        let cancel = CancellationToken::new();
        cancel.cancel();

        let (tx, rx) = event_channel();
        let outcome = Downloader::new(client(), p, tx, cancel).run().await;

        let events = drain_events(rx).await;
        assert!(
            !events.iter().any(|e| matches!(
                e,
                RunEvent::Fatal {
                    code: ErrorCode::FilterMismatch,
                    ..
                }
            )),
            "resume_enabled=false 时不应因状态不匹配而拒绝"
        );
        assert_eq!(outcome.phase, Some(RunPhase::Cancelled));
        assert_eq!(outcome.total, 0, "取消后不得发起请求");

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[test]
    fn cancel_handle_triggers_token() {
        let handle = CancelHandle::new();
        let token = handle.token();
        assert!(!token.is_cancelled());
        handle.cancel();
        assert!(token.is_cancelled());
    }

    #[test]
    fn event_channel_has_documented_capacity() {
        let (_tx, _rx) = event_channel();
        assert_eq!(EVENT_CHANNEL_CAPACITY, 512);
    }
}
