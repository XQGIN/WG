//! 查询模型：一次搜索/下载请求的全部筛选条件（不含页码）。
//!
//! 页码不进入模型，由调度器在构造 URL 时传入，便于分页与断点恢复独立处理。

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, ErrorCode};
use crate::model::bits::{CategorySet, PuritySet};
use crate::model::enums::{DownloadMode, Order, Sorting, TopRange};
use crate::model::filters::{ColorFilter, RatioFilter, ResolutionFilter};

/// `seed` 的合法格式：6 位字母或数字。
fn is_valid_seed(raw: &str) -> bool {
    raw.len() == 6 && raw.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// 一次查询的完整筛选条件。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    /// 下载模式
    pub mode: DownloadMode,
    /// 搜索关键词。仅 `Search` 模式使用；`None` 或空白视为未填。
    pub keyword: Option<String>,
    /// 类别位掩码
    pub categories: CategorySet,
    /// 纯度位掩码
    pub purity: PuritySet,
    /// 排序方式
    pub sorting: Sorting,
    /// 排序方向
    pub order: Order,
    /// 排行榜时间范围。`None` 表示使用 API 默认 `1M`；仅 `toplist` 生效。
    pub top_range: Option<TopRange>,
    /// 分辨率筛选
    pub resolution: ResolutionFilter,
    /// 比例筛选
    pub ratios: RatioFilter,
    /// 颜色筛选
    pub colors: ColorFilter,
    /// 随机排序的分页种子。由调度器从 `meta.seed` 捕获后回填，不作为 UI 控件。
    pub seed: Option<String>,
}

impl SearchQuery {
    /// 去除首尾空白后的关键词；空白视为未填。
    #[must_use]
    pub fn trimmed_keyword(&self) -> Option<&str> {
        self.keyword
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// 是否请求 NSFW 内容。
    #[must_use]
    pub fn requests_nsfw(&self) -> bool {
        self.purity.has(PuritySet::NSFW)
    }

    /// 实际生效的 `topRange`。
    ///
    /// 仅 `sorting == toplist` 时有值；未显式指定时回退 API 默认 `1M`。
    #[must_use]
    pub fn effective_top_range(&self) -> Option<TopRange> {
        if self.sorting.uses_top_range() {
            Some(self.top_range.unwrap_or_default())
        } else {
            None
        }
    }

    /// 校验查询是否可发起请求。
    ///
    /// # Errors
    ///
    /// - 搜索模式关键词为空 → [`ErrorCode::EmptyQuery`]
    /// - 类别全空 → [`ErrorCode::NoCategory`]
    /// - 纯度全空 → [`ErrorCode::NoPurity`]
    /// - 分辨率筛选不一致 → [`ErrorCode::InvalidResolution`]
    /// - 自定义比例为空 → [`ErrorCode::InvalidRatio`]
    /// - `seed` 格式非法 → [`ErrorCode::InvalidSeed`]
    /// - NSFW 且无有效 Key → [`ErrorCode::NsfwRequiresKey`]
    pub fn validate(&self, has_api_key: bool) -> Result<(), CoreError> {
        if self.mode == DownloadMode::Search && self.trimmed_keyword().is_none() {
            return Err(CoreError::validation(ErrorCode::EmptyQuery));
        }
        if self.categories.is_empty() {
            return Err(CoreError::validation(ErrorCode::NoCategory));
        }
        if self.purity.is_empty() {
            return Err(CoreError::validation(ErrorCode::NoPurity));
        }
        self.resolution.validate()?;
        self.ratios.validate()?;
        if self.top_range.is_some() && !self.sorting.uses_top_range() {
            return Err(CoreError::validation(ErrorCode::InvalidTopRange));
        }
        if let Some(seed) = self.seed.as_deref() {
            if !is_valid_seed(seed) {
                return Err(CoreError::coded(
                    ErrorCode::InvalidSeed,
                    format!("seed must be 6 alphanumeric chars, got {seed:?}"),
                ));
            }
        }
        if self.requests_nsfw() && !has_api_key {
            return Err(CoreError::validation(ErrorCode::NsfwRequiresKey));
        }
        Ok(())
    }

    /// 清除随机种子。仅在排序方式不再是 `random` 时调用。
    pub fn clear_seed(&mut self) {
        self.seed = None;
    }

    /// 排序方式变更时同步 `seed` 与 `top_range` 的有效性。
    pub fn on_sorting_changed(&mut self, sorting: Sorting) {
        self.sorting = sorting;
        if !sorting.uses_seed() {
            self.seed = None;
        }
        if !sorting.uses_top_range() {
            self.top_range = None;
        }
    }
}

#[cfg(test)]
// 测试中「先建默认实例再逐字段覆写」是刻意写法，便于逐项断言
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::model::filters::{Color, Ratio, Resolution};

    fn base() -> SearchQuery {
        SearchQuery::default()
    }

    #[test]
    fn default_query_is_valid_without_api_key() {
        let q = base();
        assert!(q.validate(false).is_ok());
        assert_eq!(q.categories.to_api_code(), "111");
        assert_eq!(q.purity.to_api_code(), "100");
        assert_eq!(q.sorting, Sorting::DateAdded);
        assert_eq!(q.order, Order::Desc);
        assert!(!q.requests_nsfw());
    }

    #[test]
    fn search_mode_requires_non_blank_keyword() {
        let mut q = base();
        q.mode = DownloadMode::Search;
        assert_eq!(q.validate(false).unwrap_err().code(), ErrorCode::EmptyQuery);

        q.keyword = Some("   ".to_string());
        assert_eq!(q.validate(false).unwrap_err().code(), ErrorCode::EmptyQuery);

        q.keyword = Some("  anime  ".to_string());
        assert!(q.validate(false).is_ok());
        assert_eq!(q.trimmed_keyword(), Some("anime"));
    }

    #[test]
    fn non_search_modes_ignore_keyword() {
        let mut q = base();
        q.mode = DownloadMode::Latest;
        q.keyword = None;
        assert!(q.validate(false).is_ok());
        q.mode = DownloadMode::Category;
        assert!(q.validate(false).is_ok());
    }

    #[test]
    fn empty_category_selection_is_rejected() {
        let mut q = base();
        q.categories = CategorySet::empty();
        assert_eq!(q.validate(false).unwrap_err().code(), ErrorCode::NoCategory);
    }

    #[test]
    fn empty_purity_selection_is_rejected() {
        let mut q = base();
        q.purity = PuritySet::empty();
        assert_eq!(q.validate(false).unwrap_err().code(), ErrorCode::NoPurity);
    }

    #[test]
    fn nsfw_requires_api_key() {
        let mut q = base();
        q.purity = PuritySet::from_bits(PuritySet::NSFW);
        assert!(q.requests_nsfw());
        assert_eq!(
            q.validate(false).unwrap_err().code(),
            ErrorCode::NsfwRequiresKey
        );
        assert!(q.validate(true).is_ok());
    }

    #[test]
    fn sketchy_does_not_require_api_key() {
        let mut q = base();
        q.purity = PuritySet::from_bits(PuritySet::SFW | PuritySet::SKETCHY);
        assert!(!q.requests_nsfw());
        assert!(q.validate(false).is_ok());
    }

    #[test]
    fn invalid_filters_are_rejected() {
        let mut q = base();
        q.resolution = ResolutionFilter {
            mode: crate::model::filters::ResolutionMode::Exact,
            values: Vec::new(),
        };
        assert_eq!(
            q.validate(false).unwrap_err().code(),
            ErrorCode::InvalidResolution
        );

        let mut q = base();
        q.ratios = RatioFilter::custom(Vec::new());
        assert_eq!(
            q.validate(false).unwrap_err().code(),
            ErrorCode::InvalidRatio
        );
    }

    #[test]
    fn seed_must_be_six_alphanumeric_chars() {
        let mut q = base();
        q.sorting = Sorting::Random;
        for bad in ["", "abc", "abcdefg", "abc-12", "abc 12"] {
            q.seed = Some(bad.to_string());
            assert!(q.validate(false).is_err(), "should reject seed {bad:?}");
        }
        q.seed = Some("abc123".to_string());
        assert!(q.validate(false).is_ok());
    }

    #[test]
    fn effective_top_range_only_for_toplist() {
        let mut q = base();
        assert_eq!(q.effective_top_range(), None);

        q.sorting = Sorting::Toplist;
        assert_eq!(q.effective_top_range(), Some(TopRange::OneMonth));

        q.top_range = Some(TopRange::OneYear);
        assert_eq!(q.effective_top_range(), Some(TopRange::OneYear));

        q.sorting = Sorting::DateAdded;
        assert_eq!(q.effective_top_range(), None);
    }

    #[test]
    fn changing_sorting_clears_inapplicable_fields() {
        let mut q = base();
        q.sorting = Sorting::Random;
        q.seed = Some("abc123".to_string());
        q.top_range = Some(TopRange::OneYear);

        q.on_sorting_changed(Sorting::Toplist);
        assert_eq!(q.seed, None, "toplist 不需要 seed");
        assert_eq!(q.top_range, Some(TopRange::OneYear), "toplist 保留时间范围");

        q.on_sorting_changed(Sorting::DateAdded);
        assert_eq!(q.seed, None);
        assert_eq!(q.top_range, None, "非 toplist 不保留时间范围");
    }

    #[test]
    fn changing_to_random_keeps_existing_seed() {
        let mut q = base();
        q.seed = Some("abc123".to_string());
        q.on_sorting_changed(Sorting::Random);
        assert_eq!(q.seed.as_deref(), Some("abc123"));
    }

    #[test]
    fn serialization_round_trip_with_defaults() {
        let mut q = base();
        q.mode = DownloadMode::Search;
        q.keyword = Some("anime".to_string());
        q.purity = PuritySet::from_bits(PuritySet::SFW | PuritySet::SKETCHY);
        q.resolution = ResolutionFilter::at_least(Resolution::parse("1920x1080").unwrap());
        q.ratios = RatioFilter::from_preset(crate::model::filters::RatioPreset::Landscape);
        q.colors = ColorFilter {
            colors: vec![Color::parse("660000").unwrap()],
        };

        let json = serde_json::to_string(&q).unwrap();
        let back: SearchQuery = serde_json::from_str(&json).unwrap();
        assert_eq!(back, q);
    }

    #[test]
    fn deserialization_fills_missing_fields_with_defaults() {
        let back: SearchQuery = serde_json::from_str("{}").unwrap();
        assert_eq!(back, SearchQuery::default());
    }

    #[test]
    fn custom_ratio_list_survives_round_trip() {
        let mut q = base();
        q.ratios = RatioFilter::custom(vec![
            Ratio::parse("16x9").unwrap(),
            Ratio::parse("1x1").unwrap(),
        ]);
        let json = serde_json::to_string(&q).unwrap();
        let back: SearchQuery = serde_json::from_str(&json).unwrap();
        assert_eq!(back.ratios, q.ratios);
    }
}
