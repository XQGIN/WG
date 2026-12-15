//! API 响应模型与进度计算。
//!
//! ## 为什么 `per_page` 必须是运行时值
//!
//! 实测（2026-12-13，对 `https://wallhaven.cc/api/v1/search`）：
//!
//! | 请求 | `meta.per_page` | `data` 长度 |
//! | --- | --- | --- |
//! | 无 API Key | 24 | 24 |
//! | 带有效 API Key | 64 | 64 |
//!
//! 官方文档声称「每页固定 24 条」，该说法**仅对匿名请求成立**。
//!
//! 这同时解释了旧版的两处现象：
//!
//! - `settings.json` 的 `images_per_page` 默认值为 `64`——正是已认证的每页条数。
//! - 进度公式硬编码 `64`（`main_window.py:484,487`）——在有 Key 时恰好正确，
//!   无 Key 时系统性偏低。
//!
//! 因此**任何进度与总量估算都必须读取响应中的 `meta.per_page`**，不得硬编码。
//!
//! ## NSFW 的真实服务端行为
//!
//! 实测：无 Key 请求 `purity=001` 返回 **HTTP 200，但 `total=0`、`data` 为空**，
//! 而非官方文档所述的 `401`。即 NSFW 被**静默过滤**而非报错。
//!
//! 这比报错更危险：用户勾选 NSFW 而未配置 Key 时，应用会「成功」完成但一张图都没下。
//! 因此客户端必须主动拦截（见 [`crate::model::SearchQuery::validate`] 的
//! `NsfwRequiresKey`），不能依赖服务端报错。
//!
//! 相对地，**无效 Key** 确实返回 `401`。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 宽松读取数值字段：接受 JSON 数字与数字字符串。
///
/// **必要性**：实测 `meta.per_page` 的类型随认证状态变化——
///
/// | 请求 | `meta.per_page` 的 JSON 类型 |
/// | --- | --- |
/// | 匿名 | number（`24`） |
/// | 带有效 API Key | **string（`"64"`）** |
///
/// 其余字段（`current_page` / `last_page` / `total` / 条目数值）实测恒为 number，
/// 但统一走宽松读取可避免服务端类型漂移导致解析失败。
fn num(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .and_then(|f| (f.is_finite() && f >= 0.0).then_some(f as u64))
        }),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

/// 匿名请求的实测每页条数。仅作参考与测试基线，**不得用于进度计算**。
pub const OBSERVED_ANON_PER_PAGE: u32 = 24;

/// 已认证请求的实测每页条数。仅作参考与测试基线，**不得用于进度计算**。
pub const OBSERVED_AUTH_PER_PAGE: u32 = 64;

/// 分页元数据。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PageMeta {
    /// 当前页
    pub current_page: u32,
    /// 最后一页
    pub last_page: u32,
    /// 本次响应每页条数。匿名 24 / 已认证 64，必须按响应取值。
    pub per_page: u32,
    /// 匹配总数
    pub total: u64,
    /// `sorting=random` 时服务端生成的分页种子
    pub seed: Option<String>,
}

impl PageMeta {
    /// 由响应 `meta` 对象解析。
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        Some(Self {
            current_page: num(obj.get("current_page")).unwrap_or(1) as u32,
            last_page: num(obj.get("last_page")).unwrap_or(1) as u32,
            per_page: num(obj.get("per_page")).unwrap_or(0) as u32,
            total: num(obj.get("total")).unwrap_or(0),
            seed: obj
                .get("seed")
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|s| !s.is_empty()),
        })
    }

    /// `per_page` 是否可用（大于 0）。
    #[must_use]
    pub fn has_per_page(&self) -> bool {
        self.per_page > 0
    }

    /// 依据 `last_page` 截断计划页数。
    ///
    /// 请求页数可能超出服务端可用页数（例如 `start_page=999990`），
    /// 调度器应据此收缩区间，避免对必然为空的页反复重试。
    #[must_use]
    pub fn clamp_page_count(&self, start_page: u32, page_count: u32) -> u32 {
        if self.last_page == 0 {
            return page_count;
        }
        let last = start_page.saturating_add(page_count.saturating_sub(1));
        if last <= self.last_page {
            page_count
        } else if start_page > self.last_page {
            0
        } else {
            self.last_page - start_page + 1
        }
    }
}

/// 单个壁纸条目。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wallpaper {
    /// 壁纸 ID
    pub id: String,
    /// 原图直链
    pub path: String,
    /// MIME 类型，如 `image/jpeg`
    pub file_type: Option<String>,
    /// 类别：`general` / `anime` / `people`
    pub category: Option<String>,
    /// 纯度：`sfw` / `sketchy` / `nsfw`
    pub purity: Option<String>,
    /// 宽度（像素）
    pub dimension_x: Option<u32>,
    /// 高度（像素）
    pub dimension_y: Option<u32>,
    /// 文件字节数
    pub file_size: Option<u64>,
}

impl Wallpaper {
    /// 由响应条目解析。
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        Some(Self {
            id: obj
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            path: obj
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            file_type: obj
                .get("file_type")
                .and_then(Value::as_str)
                .map(str::to_string),
            category: obj
                .get("category")
                .and_then(Value::as_str)
                .map(str::to_string),
            purity: obj
                .get("purity")
                .and_then(Value::as_str)
                .map(str::to_string),
            dimension_x: num(obj.get("dimension_x")).map(|v| v as u32),
            dimension_y: num(obj.get("dimension_y")).map(|v| v as u32),
            file_size: num(obj.get("file_size")),
        })
    }

    /// 由 `path` 推导的本地文件名。
    ///
    /// 与旧版 `os.path.basename(img_url)` 一致；`path` 为空时返回 `None`。
    #[must_use]
    pub fn filename(&self) -> Option<String> {
        let trimmed = self.path.trim();
        if trimmed.is_empty() {
            return None;
        }
        let name = trimmed
            .rsplit('/')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        Some(name.to_string())
    }

    /// 是否为旧版去重规则认可的文件名（`wallhaven-` 前缀且 `.jpg`/`.png` 后缀）。
    #[must_use]
    pub fn is_dedup_candidate(filename: &str) -> bool {
        filename.starts_with("wallhaven-")
            && (filename.ends_with(".jpg") || filename.ends_with(".png"))
    }
}

/// 搜索响应。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchResponse {
    /// 分页元数据
    pub meta: PageMeta,
    /// 条目列表
    pub data: Vec<Wallpaper>,
}

impl SearchResponse {
    /// 解析完整响应体。
    ///
    /// `meta` 或 `data` 结构不符时返回 `None`；`data` 中无法解析的条目被跳过。
    #[must_use]
    pub fn from_json(body: &Value) -> Option<Self> {
        let meta = PageMeta::from_json(body.get("meta")?)?;
        let data = body
            .get("data")?
            .as_array()?
            .iter()
            .filter_map(Wallpaper::from_json)
            .collect();
        Some(Self { meta, data })
    }
}

/// 计算下载进度百分比。
///
/// `per_page` **必须**取自响应 `meta.per_page`（匿名 24 / 已认证 64），
/// 这修正了旧版硬编码 64 导致的无 Key 场景进度偏低问题。
///
/// 公式：`(已完成页数 × per_page + 当前页已处理条目) / (计划页数 × per_page) × 100`，
/// 结果钳制在 `0..=100`。
#[must_use]
pub fn page_progress(
    pages_done: u32,
    items_done_in_page: u32,
    per_page: u32,
    total_pages: u32,
) -> u8 {
    if total_pages == 0 || per_page == 0 {
        return 0;
    }
    let done = u64::from(pages_done) * u64::from(per_page) + u64::from(items_done_in_page);
    let total = u64::from(total_pages) * u64::from(per_page);
    let pct = done.saturating_mul(100) / total;
    u8::try_from(pct.min(100)).unwrap_or(100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn anon_meta() -> PageMeta {
        PageMeta {
            current_page: 1,
            last_page: 26298,
            per_page: 24,
            total: 631_134,
            seed: None,
        }
    }

    fn auth_meta() -> PageMeta {
        PageMeta {
            current_page: 1,
            last_page: 9862,
            per_page: 64,
            total: 631_134,
            seed: None,
        }
    }

    #[test]
    fn observed_per_page_constants_reflect_measurement() {
        assert_eq!(OBSERVED_ANON_PER_PAGE, 24);
        assert_eq!(OBSERVED_AUTH_PER_PAGE, 64);
        assert_ne!(OBSERVED_ANON_PER_PAGE, OBSERVED_AUTH_PER_PAGE);
    }

    #[test]
    fn meta_parses_anonymous_response() {
        let body = json!({
            "meta": {"current_page": 1, "last_page": 26298, "per_page": 24,
                     "total": 631134, "query": null, "seed": null},
            "data": []
        });
        let meta = PageMeta::from_json(&body["meta"]).unwrap();
        assert_eq!(meta, anon_meta());
        assert!(meta.has_per_page());
        assert_eq!(meta.seed, None);
    }

    #[test]
    fn meta_parses_authenticated_response() {
        let body = json!({
            "meta": {"current_page": 2, "last_page": 9862, "per_page": 64,
                     "total": 631134, "seed": null},
            "data": []
        });
        let meta = PageMeta::from_json(&body["meta"]).unwrap();
        assert_eq!(meta.per_page, auth_meta().per_page);
        assert_eq!(meta.current_page, 2);
    }

    #[test]
    fn per_page_is_parsed_when_returned_as_string() {
        // 实测：带 API Key 时 meta.per_page 是字符串 "64" 而非数字
        let body = json!({"meta": {"current_page": 1, "last_page": 5358,
                                   "per_page": "64", "total": 342878, "seed": null}});
        let meta = PageMeta::from_json(&body["meta"]).unwrap();
        assert_eq!(meta.per_page, 64);
        assert_eq!(meta.total, 342_878);
        assert!(meta.has_per_page());
    }

    #[test]
    fn per_page_is_parsed_when_returned_as_number() {
        // 实测：匿名请求时 meta.per_page 是数字 24
        let body = json!({"meta": {"current_page": 1, "last_page": 26298,
                                   "per_page": 24, "total": 631134, "seed": null}});
        let meta = PageMeta::from_json(&body["meta"]).unwrap();
        assert_eq!(meta.per_page, 24);
    }

    #[test]
    fn non_numeric_string_fields_degrade_gracefully() {
        let body = json!({"meta": {"per_page": "many", "total": "n/a",
                                   "last_page": "x", "current_page": "y"}});
        let meta = PageMeta::from_json(&body["meta"]).unwrap();
        assert_eq!(meta.per_page, 0);
        assert_eq!(meta.total, 0);
        assert_eq!(meta.last_page, 1);
        assert_eq!(meta.current_page, 1);
        assert!(!meta.has_per_page());
    }

    #[test]
    fn item_numeric_fields_accept_both_shapes() {
        let item = json!({"id": "a", "path": "https://x/a.jpg",
                          "dimension_x": "1920", "dimension_y": 1080,
                          "file_size": "2048"});
        let w = Wallpaper::from_json(&item).unwrap();
        assert_eq!(w.dimension_x, Some(1920));
        assert_eq!(w.dimension_y, Some(1080));
        assert_eq!(w.file_size, Some(2048));
    }

    #[test]
    fn meta_parses_random_seed() {
        let body = json!({"meta": {"current_page": 1, "last_page": 1, "per_page": 24,
                                   "total": 10, "seed": "zLAo2W"}});
        let meta = PageMeta::from_json(&body["meta"]).unwrap();
        assert_eq!(meta.seed.as_deref(), Some("zLAo2W"));
    }

    #[test]
    fn meta_rejects_non_object() {
        assert!(PageMeta::from_json(&json!(42)).is_none());
        assert!(PageMeta::from_json(&json!(null)).is_none());
    }

    #[test]
    fn meta_missing_fields_use_defaults() {
        let meta = PageMeta::from_json(&json!({})).unwrap();
        assert_eq!(meta.current_page, 1);
        assert_eq!(meta.last_page, 1);
        assert_eq!(meta.per_page, 0);
        assert!(!meta.has_per_page());
    }

    #[test]
    fn clamp_page_count_within_range_is_unchanged() {
        assert_eq!(anon_meta().clamp_page_count(1, 10), 10);
    }

    #[test]
    fn clamp_page_count_truncates_at_last_page() {
        let meta = PageMeta {
            last_page: 5,
            ..anon_meta()
        };
        assert_eq!(meta.clamp_page_count(3, 10), 3, "3..=5 共 3 页");
        assert_eq!(meta.clamp_page_count(5, 10), 1);
    }

    #[test]
    fn clamp_page_count_beyond_last_page_is_zero() {
        let meta = PageMeta {
            last_page: 5,
            ..anon_meta()
        };
        assert_eq!(meta.clamp_page_count(9, 10), 0);
    }

    #[test]
    fn clamp_page_count_with_unknown_last_page_is_unchanged() {
        let meta = PageMeta {
            last_page: 0,
            ..anon_meta()
        };
        assert_eq!(meta.clamp_page_count(1, 10), 10);
    }

    #[test]
    fn wallpaper_filename_matches_legacy_basename() {
        let w = Wallpaper {
            path: "https://w.wallhaven.cc/full/w5/wallhaven-w5wzk7.jpg".to_string(),
            ..Wallpaper::default()
        };
        assert_eq!(w.filename().as_deref(), Some("wallhaven-w5wzk7.jpg"));
    }

    #[test]
    fn wallpaper_filename_handles_edge_cases() {
        assert_eq!(Wallpaper::default().filename(), None);
        assert_eq!(
            Wallpaper {
                path: "  ".to_string(),
                ..Wallpaper::default()
            }
            .filename(),
            None
        );
        assert_eq!(
            Wallpaper {
                path: "https://x/y/".to_string(),
                ..Wallpaper::default()
            }
            .filename(),
            None
        );
        assert_eq!(
            Wallpaper {
                path: "plain.jpg".to_string(),
                ..Wallpaper::default()
            }
            .filename()
            .as_deref(),
            Some("plain.jpg")
        );
    }

    #[test]
    fn dedup_rule_matches_legacy_scan() {
        // main_window.py:361-363
        assert!(Wallpaper::is_dedup_candidate("wallhaven-w5wzk7.jpg"));
        assert!(Wallpaper::is_dedup_candidate("wallhaven-abc.png"));
        assert!(!Wallpaper::is_dedup_candidate("wallhaven-abc.webp"));
        assert!(!Wallpaper::is_dedup_candidate("other-abc.jpg"));
        assert!(!Wallpaper::is_dedup_candidate("wallhaven-abc"));
    }

    #[test]
    fn wallpaper_parses_real_shaped_item() {
        let item = json!({
            "id": "w5wzk7",
            "url": "https://wallhaven.cc/w/w5wzk7",
            "short_url": "https://whvn.cc/w5wzk7",
            "views": 7,
            "favorites": 5,
            "source": "https://www.pixiv.net/en/users/81314627",
            "purity": "sfw",
            "category": "anime",
            "dimension_x": 1544,
            "dimension_y": 1200,
            "resolution": "1544x1200",
            "ratio": "1.29",
            "file_size": 123456,
            "file_type": "image/jpeg",
            "created_at": "2026-01-01 00:00:00",
            "colors": ["660000"],
            "path": "https://w.wallhaven.cc/full/w5/wallhaven-w5wzk7.jpg",
            "thumbs": {}
        });
        let w = Wallpaper::from_json(&item).unwrap();
        assert_eq!(w.id, "w5wzk7");
        assert_eq!(w.purity.as_deref(), Some("sfw"));
        assert_eq!(w.category.as_deref(), Some("anime"));
        assert_eq!(w.dimension_x, Some(1544));
        assert_eq!(w.dimension_y, Some(1200));
        assert_eq!(w.file_size, Some(123_456));
        assert_eq!(w.filename().as_deref(), Some("wallhaven-w5wzk7.jpg"));
    }

    #[test]
    fn wallpaper_rejects_non_object() {
        assert!(Wallpaper::from_json(&json!("x")).is_none());
    }

    #[test]
    fn search_response_parses_and_skips_bad_items() {
        let body = json!({
            "meta": {"current_page": 1, "last_page": 10, "per_page": 64, "total": 640},
            "data": [
                {"id": "a", "path": "https://x/a.jpg"},
                "not-an-object",
                {"id": "b", "path": "https://x/b.png"}
            ]
        });
        let resp = SearchResponse::from_json(&body).unwrap();
        assert_eq!(resp.meta.per_page, 64);
        assert_eq!(resp.data.len(), 2, "无法解析的条目被跳过");
        assert_eq!(resp.data[0].id, "a");
    }

    #[test]
    fn search_response_rejects_missing_sections() {
        assert!(SearchResponse::from_json(&json!({"meta": {}})).is_none());
        assert!(SearchResponse::from_json(&json!({"data": []})).is_none());
        assert!(SearchResponse::from_json(&json!({})).is_none());
    }

    #[test]
    fn progress_is_zero_at_start_and_100_at_end() {
        assert_eq!(page_progress(0, 0, 24, 10), 0);
        assert_eq!(page_progress(10, 0, 24, 10), 100);
        assert_eq!(page_progress(9, 24, 24, 10), 100);
    }

    #[test]
    fn progress_is_monotonic_within_page() {
        let mut last = 0u8;
        for items in 0..=24 {
            let p = page_progress(2, items, 24, 10);
            assert!(p >= last, "进度倒退: {last} -> {p}");
            last = p;
        }
        assert!(last > 0);
    }

    #[test]
    fn progress_uses_actual_per_page_not_hardcoded_64() {
        // 同一处理量在两种 per_page 下应给出不同百分比——证明未硬编码
        let anon = page_progress(5, 0, 24, 10);
        let auth = page_progress(5, 0, 64, 10);
        assert_eq!(anon, 50);
        assert_eq!(auth, 50, "按页数比例计算时两者一致");

        // 但条目数不同时必须体现 per_page 差异
        let anon_mid = page_progress(0, 12, 24, 1);
        let auth_mid = page_progress(0, 12, 64, 1);
        assert_eq!(anon_mid, 50);
        assert_eq!(auth_mid, 18, "已认证每页 64 条时 12 条仅占 18%");
        assert_ne!(anon_mid, auth_mid);
    }

    #[test]
    fn progress_handles_degenerate_inputs() {
        assert_eq!(page_progress(0, 0, 0, 10), 0, "per_page 未知时不臆造进度");
        assert_eq!(page_progress(0, 0, 24, 0), 0);
        assert_eq!(page_progress(0, 0, 0, 0), 0);
    }

    #[test]
    fn progress_never_exceeds_100() {
        assert_eq!(page_progress(100, 999, 24, 10), 100);
        assert_eq!(page_progress(u32::MAX, u32::MAX, 64, 1), 100);
    }
}
