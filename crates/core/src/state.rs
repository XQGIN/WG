//! 断点恢复状态。
//!
//! ## 旧版问题
//!
//! 旧版存在两个职责错位的状态文件：
//!
//! | 文件 | 写入方 | 读取方 |
//! | --- | --- | --- |
//! | `.download_state.json` | `stop()` | `startDownload()` |
//! | `download_state.json` | 每页结束 / 每 10 张 | `load_download_state()` |
//!
//! 由此产生三个缺陷：
//!
//! 1. 只有 `.download_state.json` 存在时，`load_download_state()` 读另一个文件失败，
//!    `is_resuming` 被置 `false`，计数器清零并从 UI 起始页重来——恢复完全失效。
//! 2. 恢复成功后循环为 `range(current_page, current_page + page_count)`，总页数超出原请求。
//! 3. 不校验 `base_url` 与当前筛选是否一致。
//!
//! ## 新模型
//!
//! - 单一 v2 状态文件 [`STATE_FILE`]，旧文件**只读**。
//! - 合并读取两个旧文件（结构字段取 `.download_state.json`，计数器取 `download_state.json`）。
//! - 页数守恒：恢复区间为 `current_page ..= start_page + page_count - 1`。
//! - 恢复前比对查询指纹，不匹配则拒绝并报 [`ErrorCode::FilterMismatch`]。

use std::collections::BTreeSet;
use std::fs;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::backup_file;
use crate::error::{CoreError, ErrorCode};
use crate::events::FailedItem;
use crate::model::query::SearchQuery;
use crate::query::{fingerprint_from_url, fingerprint_of};

/// 状态结构版本。
pub const RESUME_STATE_VERSION: u32 = 2;

/// 新版状态文件名。
pub const STATE_FILE: &str = ".download_state.v2.json";

/// 旧版状态文件（`stop()` 写入）。只读。
pub const LEGACY_DOT_STATE_FILE: &str = ".download_state.json";

/// 旧版状态文件（每页写入）。只读。
pub const LEGACY_STATE_FILE: &str = "download_state.json";

fn default_version() -> u32 {
    RESUME_STATE_VERSION
}

/// 断点恢复状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResumeState {
    /// 结构版本
    #[serde(default = "default_version")]
    pub version: u32,
    /// 查询指纹。`None` 表示无法确定原筛选（仅旧版 `download_state.json` 存在时可能出现）。
    pub query_fingerprint: Option<String>,
    /// 原请求起始页
    pub start_page: u32,
    /// 中断时所在页
    pub current_page: u32,
    /// 原请求页数
    pub page_count: u32,
    /// 已下载文件名集合
    pub downloaded_files: BTreeSet<String>,
    /// 已处理 URL 集合
    pub processed_urls: BTreeSet<String>,
    /// 扫描到的图片总数
    pub total_images: u64,
    /// 成功下载数
    pub downloaded_images: u64,
    /// 重复跳过数
    pub duplicate_images: u64,
    /// 实际需要下载的数量（不含重复）
    pub unique_images_to_download: u64,
    /// 成功计数
    pub success_count: u64,
    /// 失败计数
    pub failed_count: u64,
    /// 跳过计数
    pub skipped_count: u64,
    /// 失败项，供重试
    pub failed_items: Vec<FailedItem>,
    /// 保存时间（ISO 8601）
    pub timestamp: String,
}

impl Default for ResumeState {
    fn default() -> Self {
        Self {
            version: RESUME_STATE_VERSION,
            query_fingerprint: None,
            start_page: 1,
            current_page: 1,
            page_count: 1,
            downloaded_files: BTreeSet::new(),
            processed_urls: BTreeSet::new(),
            total_images: 0,
            downloaded_images: 0,
            duplicate_images: 0,
            unique_images_to_download: 0,
            success_count: 0,
            failed_count: 0,
            skipped_count: 0,
            failed_items: Vec::new(),
            timestamp: String::new(),
        }
    }
}

/// 状态来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateSource {
    /// 无状态文件
    None,
    /// 新版状态
    V2,
    /// 旧版 `.download_state.json`
    LegacyDot,
    /// 旧版 `download_state.json`
    LegacyPlain,
    /// 两个旧文件合并
    LegacyMerged,
}

/// 状态加载结果。
#[derive(Debug, Clone)]
pub struct StateLoad {
    /// 状态；无可用状态时为 `None`
    pub state: Option<ResumeState>,
    /// 来源
    pub source: StateSource,
    /// 告警
    pub warnings: Vec<String>,
    /// 状态文件是否损坏
    pub corrupted: bool,
    /// 备份路径
    pub backup_path: Option<PathBuf>,
}

fn as_u64(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn as_u32(value: Option<&Value>) -> Option<u32> {
    as_u64(value).and_then(|v| u32::try_from(v).ok())
}

fn as_string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn as_string_set(value: Option<&Value>) -> BTreeSet<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => BTreeSet::new(),
    }
}

impl ResumeState {
    /// 新建状态。
    #[must_use]
    pub fn new(query: &SearchQuery, start_page: u32, page_count: u32) -> Self {
        Self {
            version: RESUME_STATE_VERSION,
            query_fingerprint: Some(fingerprint_of(query)),
            start_page,
            current_page: start_page,
            page_count,
            ..Self::default()
        }
    }

    /// 原请求的最后一页。
    #[must_use]
    pub fn last_page(&self) -> u32 {
        self.start_page
            .saturating_add(self.page_count.saturating_sub(1))
    }

    /// 恢复区间：`current_page ..= last_page`（页数守恒）。
    ///
    /// 与旧版 `range(current_page, current_page + page_count)` 不同：旧版会额外多跑
    /// `page_count` 页。若 `current_page` 已越过末页，迭代结果为空。
    #[must_use]
    pub fn resume_page_range(&self) -> RangeInclusive<u32> {
        self.current_page..=self.last_page()
    }

    /// 剩余页数。
    #[must_use]
    pub fn remaining_pages(&self) -> u32 {
        let last = self.last_page();
        if self.current_page > last {
            0
        } else {
            last - self.current_page + 1
        }
    }

    /// 是否已无剩余页。
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.remaining_pages() == 0
    }

    /// 状态记录的筛选是否与给定查询一致。
    ///
    /// 指纹为 `None`（无法确定原筛选）时返回 `false`，避免静默混用。
    #[must_use]
    pub fn matches_query(&self, query: &SearchQuery) -> bool {
        self.query_fingerprint.as_deref() == Some(fingerprint_of(query).as_str())
    }

    /// 校验是否可恢复。
    ///
    /// # Errors
    ///
    /// 指纹缺失或不匹配时返回 [`ErrorCode::FilterMismatch`]；已无剩余页时返回
    /// [`ErrorCode::StateCorrupted`]。
    pub fn check_resumable(&self, query: &SearchQuery) -> Result<(), CoreError> {
        if self.is_finished() {
            return Err(CoreError::coded(
                ErrorCode::StateCorrupted,
                "断点状态已无剩余页，无需恢复",
            ));
        }
        if !self.matches_query(query) {
            let detail = match self.query_fingerprint.as_deref() {
                Some(saved) => format!("断点状态筛选与当前筛选不一致（saved={saved}）"),
                None => "断点状态缺少筛选指纹，无法确认与当前筛选一致".to_string(),
            };
            return Err(CoreError::coded(ErrorCode::FilterMismatch, detail));
        }
        Ok(())
    }

    /// 推进到指定页。
    pub fn advance_to(&mut self, page: u32) {
        self.current_page = page;
    }

    /// 记录一次成功下载。
    pub fn record_success(&mut self, filename: &str) {
        self.downloaded_files.insert(filename.to_string());
        self.success_count += 1;
        self.downloaded_images += 1;
        self.unique_images_to_download += 1;
    }

    /// 记录一次重复跳过。
    pub fn record_duplicate(&mut self) {
        self.duplicate_images += 1;
        self.skipped_count += 1;
    }

    /// 记录一次失败，并保留可重试项。
    pub fn record_failure(&mut self, item: FailedItem) {
        self.failed_count += 1;
        self.failed_items.push(item);
    }

    /// 序列化为 JSON。
    ///
    /// # Errors
    ///
    /// 序列化失败时返回 [`CoreError::Json`]。
    pub fn to_json(&self) -> Result<String, CoreError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// 由 JSON 解析。
    ///
    /// # Errors
    ///
    /// JSON 非法或结构不匹配时返回 [`CoreError::Json`]。
    pub fn from_json(raw: &str) -> Result<Self, CoreError> {
        Ok(serde_json::from_str(raw)?)
    }

    /// 保存到 `<dir>/.download_state.v2.json`。**不触碰任何旧文件。**
    ///
    /// # Errors
    ///
    /// 目录不可写或磁盘错误时返回 [`CoreError::Io`]。
    pub fn save(&self, dir: &Path) -> Result<PathBuf, CoreError> {
        fs::create_dir_all(dir)?;
        let target = dir.join(STATE_FILE);
        let tmp = dir.join(format!("{STATE_FILE}.tmp"));
        fs::write(&tmp, self.to_json()?)?;
        fs::rename(&tmp, &target)?;
        Ok(target)
    }

    /// 读取状态。优先新版，其次合并读取两个旧文件。
    ///
    /// 该方法不会失败：任何异常路径都返回 `state: None` 并通过
    /// [`StateLoad`] 的 `corrupted` / `warnings` 报告。
    #[must_use]
    pub fn load(dir: &Path) -> StateLoad {
        let v2_path = dir.join(STATE_FILE);
        if v2_path.exists() {
            return Self::load_v2(dir, &v2_path);
        }
        Self::load_legacy(dir)
    }

    fn load_v2(dir: &Path, path: &Path) -> StateLoad {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) => {
                return StateLoad {
                    state: None,
                    source: StateSource::None,
                    warnings: vec![format!("读取 {STATE_FILE} 失败：{err}")],
                    corrupted: true,
                    backup_path: backup_file(dir, path, "unreadable").ok(),
                };
            }
        };
        match Self::from_json(&raw) {
            Ok(state) => StateLoad {
                state: Some(state),
                source: StateSource::V2,
                warnings: Vec::new(),
                corrupted: false,
                backup_path: None,
            },
            Err(err) => StateLoad {
                state: None,
                source: StateSource::None,
                warnings: vec![format!("{STATE_FILE} 损坏：{err}，已备份并忽略")],
                corrupted: true,
                backup_path: backup_file(dir, path, "corrupted").ok(),
            },
        }
    }

    fn read_legacy(path: &Path) -> Option<Value> {
        let raw = fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    fn load_legacy(dir: &Path) -> StateLoad {
        let dot_path = dir.join(LEGACY_DOT_STATE_FILE);
        let plain_path = dir.join(LEGACY_STATE_FILE);

        let dot = dot_path
            .exists()
            .then(|| Self::read_legacy(&dot_path))
            .flatten();
        let plain = plain_path
            .exists()
            .then(|| Self::read_legacy(&plain_path))
            .flatten();

        let source = match (dot.is_some(), plain.is_some()) {
            (false, false) => {
                return StateLoad {
                    state: None,
                    source: StateSource::None,
                    warnings: Vec::new(),
                    corrupted: false,
                    backup_path: None,
                };
            }
            (true, false) => StateSource::LegacyDot,
            (false, true) => StateSource::LegacyPlain,
            (true, true) => StateSource::LegacyMerged,
        };

        let mut warnings = Vec::new();
        if dot_path.exists() && dot.is_none() {
            warnings.push(format!("旧版 {LEGACY_DOT_STATE_FILE} 损坏，已忽略"));
        }
        if plain_path.exists() && plain.is_none() {
            warnings.push(format!("旧版 {LEGACY_STATE_FILE} 损坏，已忽略"));
        }

        // 旧文件只读：迁移前先备份，备份失败不阻塞读取
        let mut backup_path = None;
        if let Some(p) = [dot_path, plain_path].into_iter().find(|p| p.exists()) {
            backup_path = backup_file(dir, &p, "legacy_state").ok();
        }

        match Self::from_legacy(dot.as_ref(), plain.as_ref()) {
            Some(state) => {
                warnings.push("已从旧版断点状态迁移；旧文件保持原样未被改写".to_string());
                StateLoad {
                    state: Some(state),
                    source,
                    warnings,
                    corrupted: false,
                    backup_path,
                }
            }
            None => {
                warnings.push(
                    "旧版断点状态缺少 page_count，无法安全恢复（无法保证页数守恒），已忽略"
                        .to_string(),
                );
                StateLoad {
                    state: None,
                    source: StateSource::None,
                    warnings,
                    corrupted: false,
                    backup_path,
                }
            }
        }
    }

    /// 合并两个旧版状态文件。
    ///
    /// 字段优先级：
    ///
    /// - 结构字段（`start_page` / `current_page` / `page_count` / `base_url`）：
    ///   `.download_state.json` 优先——它由 `stop()` 在中断时刻写入，比每页写入的
    ///   `download_state.json` 更新。
    /// - `success_count` / `failed_count` / `skipped_count` / `timestamp`：
    ///   只能来自 `download_state.json`（另一个文件不含这些字段）。
    /// - 文件名与 URL 集合：取并集。
    ///
    /// 缺少 `page_count` 时返回 `None`：无法保证页数守恒，宁可放弃恢复也不多下。
    #[must_use]
    pub fn from_legacy(dot: Option<&Value>, plain: Option<&Value>) -> Option<Self> {
        let get = |key: &str| -> Option<&Value> {
            dot.and_then(|v| v.get(key))
                .or_else(|| plain.and_then(|v| v.get(key)))
        };
        let get_plain = |key: &str| -> Option<&Value> { plain.and_then(|v| v.get(key)) };

        let page_count = as_u32(get("page_count"))?;
        if page_count == 0 {
            return None;
        }
        let start_page = as_u32(get("start_page")).unwrap_or(1).max(1);
        let current_page = as_u32(get("current_page"))
            .unwrap_or(start_page)
            .max(start_page);

        let mut downloaded_files = as_string_set(dot.and_then(|v| v.get("downloaded_files")));
        downloaded_files.extend(as_string_set(plain.and_then(|v| v.get("downloaded_files"))));

        let mut processed_urls = as_string_set(dot.and_then(|v| v.get("processed_urls")));
        processed_urls.extend(as_string_set(plain.and_then(|v| v.get("processed_urls"))));

        let query_fingerprint = as_string(dot.and_then(|v| v.get("base_url")))
            .and_then(|url| fingerprint_from_url(&url))
            .or_else(|| {
                as_string(plain.and_then(|v| v.get("base_url")))
                    .and_then(|url| fingerprint_from_url(&url))
            });

        Some(Self {
            version: RESUME_STATE_VERSION,
            query_fingerprint,
            start_page,
            current_page,
            page_count,
            downloaded_files,
            processed_urls,
            total_images: as_u64(get("total_images")).unwrap_or(0),
            downloaded_images: as_u64(get("downloaded_images")).unwrap_or(0),
            duplicate_images: as_u64(get("duplicate_images")).unwrap_or(0),
            unique_images_to_download: as_u64(get("unique_images_to_download")).unwrap_or(0),
            success_count: as_u64(get_plain("success_count")).unwrap_or(0),
            failed_count: as_u64(get_plain("failed_count")).unwrap_or(0),
            skipped_count: as_u64(get_plain("skipped_count")).unwrap_or(0),
            failed_items: Vec::new(),
            timestamp: as_string(get_plain("timestamp")).unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::bits::PuritySet;
    use crate::model::enums::{Order, Sorting};
    use crate::model::filters::{RatioFilter, RatioPreset};
    use serde_json::json;

    fn base_query() -> SearchQuery {
        SearchQuery::default()
    }

    #[test]
    fn new_state_records_fingerprint_and_bounds() {
        let q = base_query();
        let s = ResumeState::new(&q, 3, 5);
        assert_eq!(s.start_page, 3);
        assert_eq!(s.current_page, 3);
        assert_eq!(s.page_count, 5);
        assert_eq!(s.last_page(), 7);
        assert_eq!(s.query_fingerprint, Some(fingerprint_of(&q)));
        assert!(s.matches_query(&q));
    }

    #[test]
    fn resume_range_conserves_total_page_count() {
        // 修正旧版 D11：旧实现为 range(current, current + page_count)，会多下 page_count 页
        let q = base_query();
        let mut s = ResumeState::new(&q, 1, 10);
        s.advance_to(4);
        let range: Vec<u32> = s.resume_page_range().collect();
        assert_eq!(range, [4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(range.len(), 7, "总共 10 页，已完成 3 页，剩余 7 页");
        assert_eq!(s.remaining_pages(), 7);
        assert!(!s.is_finished());
    }

    #[test]
    fn resume_range_is_empty_when_past_last_page() {
        let q = base_query();
        let mut s = ResumeState::new(&q, 1, 3);
        s.advance_to(10);
        assert_eq!(s.resume_page_range().count(), 0);
        assert_eq!(s.remaining_pages(), 0);
        assert!(s.is_finished());
    }

    #[test]
    fn single_page_state_resumes_correctly() {
        let q = base_query();
        let s = ResumeState::new(&q, 5, 1);
        assert_eq!(s.last_page(), 5);
        assert_eq!(s.resume_page_range().collect::<Vec<_>>(), [5]);
    }

    #[test]
    fn filter_mismatch_is_rejected() {
        let q = base_query();
        let s = ResumeState::new(&q, 1, 3);

        let mut changed = q.clone();
        changed.purity = PuritySet::from_bits(PuritySet::NSFW);
        assert!(!s.matches_query(&changed));
        assert_eq!(
            s.check_resumable(&changed).unwrap_err().code(),
            ErrorCode::FilterMismatch
        );

        let mut changed = q.clone();
        changed.order = Order::Asc;
        assert_eq!(
            s.check_resumable(&changed).unwrap_err().code(),
            ErrorCode::FilterMismatch
        );

        let mut changed = q.clone();
        changed.sorting = Sorting::Favorites;
        assert_eq!(
            s.check_resumable(&changed).unwrap_err().code(),
            ErrorCode::FilterMismatch
        );
    }

    #[test]
    fn identical_query_is_resumable() {
        let mut q = base_query();
        q.ratios = RatioFilter::from_preset(RatioPreset::Landscape);
        q.sorting = Sorting::Toplist;
        let s = ResumeState::new(&q, 1, 3);
        assert!(s.check_resumable(&q).is_ok());
    }

    #[test]
    fn missing_fingerprint_blocks_resume() {
        let mut s = ResumeState::new(&base_query(), 1, 3);
        s.query_fingerprint = None;
        assert!(!s.matches_query(&base_query()));
        assert_eq!(
            s.check_resumable(&base_query()).unwrap_err().code(),
            ErrorCode::FilterMismatch
        );
    }

    #[test]
    fn finished_state_is_not_resumable() {
        let q = base_query();
        let mut s = ResumeState::new(&q, 1, 2);
        s.advance_to(9);
        assert_eq!(
            s.check_resumable(&q).unwrap_err().code(),
            ErrorCode::StateCorrupted
        );
    }

    #[test]
    fn counters_and_failed_items_are_retained() {
        let mut s = ResumeState::new(&base_query(), 1, 1);
        s.record_success("a.jpg");
        s.record_success("b.jpg");
        s.record_duplicate();
        s.record_failure(FailedItem {
            url: "https://example.invalid/c.jpg".to_string(),
            filename: "c.jpg".to_string(),
            code: ErrorCode::Timeout,
            attempts: 3,
        });

        assert_eq!(s.success_count, 2);
        assert_eq!(s.downloaded_images, 2);
        assert_eq!(s.unique_images_to_download, 2);
        assert_eq!(s.duplicate_images, 1);
        assert_eq!(s.skipped_count, 1);
        assert_eq!(s.failed_count, 1);
        assert_eq!(s.failed_items.len(), 1);
        assert_eq!(s.failed_items[0].code, ErrorCode::Timeout);
        assert!(s.downloaded_files.contains("a.jpg"));
    }

    #[test]
    fn json_round_trip_preserves_everything() {
        let mut s = ResumeState::new(&base_query(), 2, 4);
        s.advance_to(3);
        s.record_success("a.jpg");
        s.record_duplicate();
        s.record_failure(FailedItem {
            url: "u".to_string(),
            filename: "b.jpg".to_string(),
            code: ErrorCode::ServerError,
            attempts: 3,
        });
        s.timestamp = "2026-12-13T12:00:00".to_string();

        let json = s.to_json().unwrap();
        let back = ResumeState::from_json(&json).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn missing_fields_are_filled_with_defaults() {
        let s = ResumeState::from_json("{}").unwrap();
        assert_eq!(s, ResumeState::default());
        assert_eq!(s.version, RESUME_STATE_VERSION);
    }

    #[test]
    fn corrupt_json_is_reported_as_error() {
        assert!(ResumeState::from_json("{not json").is_err());
    }

    #[test]
    fn legacy_dot_state_is_migrated() {
        let dot = json!({
            "start_page": 1,
            "current_page": 4,
            "page_count": 10,
            "base_url": "https://wallhaven.cc/api/v1/search?apikey=SECRET&ratios=16x9,32x9,21x9&sorting=date_added&page=",
            "download_dir": "D:/图片/test",
            "processed_urls": ["u1", "u2"],
            "downloaded_files": ["a.jpg", "b.jpg"],
            "total_images": 72,
            "downloaded_images": 60,
            "duplicate_images": 12,
            "unique_images_to_download": 60,
            "concurrent_downloads": 3
        });
        let s = ResumeState::from_legacy(Some(&dot), None).unwrap();
        assert_eq!(s.start_page, 1);
        assert_eq!(s.current_page, 4);
        assert_eq!(s.page_count, 10);
        assert_eq!(s.last_page(), 10);
        assert_eq!(s.total_images, 72);
        assert_eq!(s.downloaded_images, 60);
        assert_eq!(s.duplicate_images, 12);
        assert_eq!(s.downloaded_files.len(), 2);
        assert_eq!(s.processed_urls.len(), 2);
        assert!(s.query_fingerprint.is_some());
    }

    #[test]
    fn legacy_fingerprint_ignores_embedded_apikey() {
        let dot = json!({
            "start_page": 1, "current_page": 1, "page_count": 2,
            "base_url": "https://wallhaven.cc/api/v1/search?apikey=SECRET&categories=111&purity=100&sorting=date_added&page="
        });
        let s = ResumeState::from_legacy(Some(&dot), None).unwrap();
        let fp = s.query_fingerprint.unwrap();
        assert!(!fp.contains("SECRET"), "{fp}");
        assert!(!fp.contains("apikey"), "{fp}");
        assert_eq!(fp, fingerprint_of(&base_query()));
    }

    #[test]
    fn legacy_plain_state_alone_lacks_page_count_and_is_refused() {
        let plain = json!({
            "start_page": 1,
            "current_page": 4,
            "downloaded_files": ["a.jpg"],
            "success_count": 60,
            "failed_count": 2,
            "skipped_count": 12,
            "total_images": 72,
            "downloaded_images": 60,
            "duplicate_images": 12,
            "unique_images_to_download": 60,
            "timestamp": "2026-12-13T11:00:00"
        });
        assert!(ResumeState::from_legacy(None, Some(&plain)).is_none());
    }

    #[test]
    fn legacy_merge_combines_both_files() {
        let dot = json!({
            "start_page": 1, "current_page": 5, "page_count": 10,
            "base_url": "https://wallhaven.cc/api/v1/search?categories=111&purity=100&sorting=date_added&page=",
            "processed_urls": ["u1"],
            "downloaded_files": ["a.jpg"],
            "total_images": 96,
            "downloaded_images": 80,
            "duplicate_images": 16,
            "unique_images_to_download": 80
        });
        let plain = json!({
            "start_page": 1, "current_page": 4,
            "downloaded_files": ["a.jpg", "b.jpg"],
            "success_count": 78,
            "failed_count": 2,
            "skipped_count": 16,
            "total_images": 72,
            "downloaded_images": 60,
            "duplicate_images": 12,
            "unique_images_to_download": 60,
            "timestamp": "2026-12-13T11:00:00"
        });
        let s = ResumeState::from_legacy(Some(&dot), Some(&plain)).unwrap();
        // 结构字段取 dot（stop() 写入，更新）
        assert_eq!(s.current_page, 5);
        assert_eq!(s.page_count, 10);
        assert_eq!(s.total_images, 96);
        // 计数器取 plain（dot 不含这些字段）
        assert_eq!(s.success_count, 78);
        assert_eq!(s.failed_count, 2);
        assert_eq!(s.skipped_count, 16);
        assert_eq!(s.timestamp, "2026-12-13T11:00:00");
        // 集合取并集
        assert_eq!(s.downloaded_files.len(), 2);
        assert_eq!(s.processed_urls.len(), 1);
    }

    #[test]
    fn legacy_merge_without_base_url_has_no_fingerprint() {
        let dot = json!({"start_page": 1, "current_page": 1, "page_count": 2});
        let s = ResumeState::from_legacy(Some(&dot), None).unwrap();
        assert_eq!(s.query_fingerprint, None);
        assert!(!s.matches_query(&base_query()));
    }

    #[test]
    fn legacy_zero_page_count_is_refused() {
        let dot = json!({"start_page": 1, "current_page": 1, "page_count": 0});
        assert!(ResumeState::from_legacy(Some(&dot), None).is_none());
    }

    #[test]
    fn legacy_current_page_is_clamped_to_start_page() {
        let dot = json!({"start_page": 5, "current_page": 2, "page_count": 3});
        let s = ResumeState::from_legacy(Some(&dot), None).unwrap();
        assert_eq!(s.current_page, 5);
    }

    #[test]
    fn legacy_numeric_strings_are_accepted() {
        let dot = json!({"start_page": "2", "current_page": "3", "page_count": "5"});
        let s = ResumeState::from_legacy(Some(&dot), None).unwrap();
        assert_eq!(s.start_page, 2);
        assert_eq!(s.current_page, 3);
        assert_eq!(s.page_count, 5);
    }

    #[test]
    fn legacy_non_array_collections_yield_empty_sets() {
        let dot = json!({
            "start_page": 1, "current_page": 1, "page_count": 1,
            "downloaded_files": "not-an-array",
            "processed_urls": 42
        });
        let s = ResumeState::from_legacy(Some(&dot), None).unwrap();
        assert!(s.downloaded_files.is_empty());
        assert!(s.processed_urls.is_empty());
    }

    #[test]
    fn legacy_state_never_carries_api_key_into_new_state() {
        let dot = json!({
            "start_page": 1, "current_page": 1, "page_count": 1,
            "base_url": "https://wallhaven.cc/api/v1/search?apikey=SECRET&page="
        });
        let s = ResumeState::from_legacy(Some(&dot), None).unwrap();
        let json = s.to_json().unwrap();
        assert!(!json.contains("SECRET"), "{json}");
        assert!(!json.contains("apikey"), "{json}");
    }
}
