//! API URL 构造与查询指纹。
//!
//! 构造规则集中在此模块，作为纯函数便于单元测试。关键约束：
//!
//! 1. **API Key 永不进入 URL**，统一走 `X-API-Key` 请求头。
//! 2. 三种下载模式**统一携带** `categories` 与 `purity`。旧版在 `latest` 与 `search`
//!    模式下丢失这两个参数，导致用户选择被静默忽略。
//! 3. `topRange` 仅在 `sorting=toplist` 时附加。
//! 4. `seed` 仅在 `sorting=random` 时附加。
//! 5. 「任意」语义的筛选器**省略参数**，而非发送空值。
//!
//! 实测 API 对未知或非法参数一律返回 `200` 并静默忽略，因此客户端校验是唯一防线。

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use url::Url;

use crate::error::{CoreError, ErrorCode};
use crate::model::enums::{DownloadMode, TopRange};
use crate::model::filters::{ResolutionFilter, ResolutionMode};
use crate::model::query::SearchQuery;

/// Wallhaven 搜索 API 端点。
pub const API_BASE: &str = "https://wallhaven.cc/api/v1/search";

/// API Key 请求头名称。官方文档支持该方式，可避免 Key 出现在 URL 中。
pub const API_KEY_HEADER: &str = "X-API-Key";

/// 最小页码。
pub const MIN_PAGE: u32 = 1;

/// 最大页码。与旧版 `VALIDATION_RULES` 的 `1..999999` 一致。
pub const MAX_PAGE: u32 = 999_999;

/// 指纹中省略的参数：与筛选语义无关或每次请求都会变化。
const FINGERPRINT_SKIP: &[&str] = &["apikey", "page", "seed"];

/// 指纹中缺省时采用的 API 默认值。
const FINGERPRINT_DEFAULTS: &[(&str, &str)] = &[
    ("categories", "111"),
    ("purity", "100"),
    ("sorting", "date_added"),
    ("order", "desc"),
];

fn join_api<T: std::fmt::Display>(values: &[T]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// 校验页码范围。
///
/// # Errors
///
/// 页码为 0 或超过 [`MAX_PAGE`] 时返回 [`ErrorCode::InvalidStartPage`]。
pub fn validate_page(page: u32) -> Result<(), CoreError> {
    if (MIN_PAGE..=MAX_PAGE).contains(&page) {
        Ok(())
    } else {
        Err(CoreError::validation(ErrorCode::InvalidStartPage))
    }
}

/// 计算起始页与页数对应的页码区间（闭区间）。
///
/// 语义为「从 `start_page` 起连续 `page_count` 页」，即
/// `start_page ..= start_page + page_count - 1`。
///
/// # Errors
///
/// - `start_page` 越界 → [`ErrorCode::InvalidStartPage`]
/// - `page_count` 为 0 或越界 → [`ErrorCode::InvalidPageCount`]
pub fn page_range(start_page: u32, page_count: u32) -> Result<RangeInclusive<u32>, CoreError> {
    validate_page(start_page)?;
    if page_count == 0 || page_count > MAX_PAGE {
        return Err(CoreError::validation(ErrorCode::InvalidPageCount));
    }
    let last = start_page.saturating_add(page_count - 1);
    if last > MAX_PAGE {
        return Err(CoreError::validation(ErrorCode::InvalidPageCount));
    }
    Ok(start_page..=last)
}

/// 构造搜索 URL。
///
/// 该函数是纯函数：不含时间、随机数、I/O 与 API Key。页码由调用方传入。
///
/// # Errors
///
/// - 页码越界 → [`ErrorCode::InvalidStartPage`]
/// - 端点解析失败 → [`CoreError::Url`]
pub fn build_search_url(query: &SearchQuery, page: u32) -> Result<String, CoreError> {
    validate_page(page)?;

    let mut url = Url::parse(API_BASE)?;
    {
        let mut pairs = url.query_pairs_mut();

        // 搜索词仅在 search 模式发送，与旧版行为一致
        if query.mode == DownloadMode::Search {
            if let Some(keyword) = query.trimmed_keyword() {
                pairs.append_pair("q", keyword);
            }
        }

        // 三种模式统一携带，旧版在 latest/search 下丢失这两个参数
        pairs.append_pair("categories", &query.categories.to_api_code());
        pairs.append_pair("purity", &query.purity.to_api_code());

        pairs.append_pair("sorting", query.sorting.as_str());
        pairs.append_pair("order", query.order.as_str());

        // topRange 仅对 toplist 有意义；实测其他排序下附加后无效果
        if let Some(top_range) = query.effective_top_range() {
            pairs.append_pair("topRange", top_range.as_str());
        }

        match &query.resolution {
            ResolutionFilter {
                mode: ResolutionMode::AtLeast,
                values,
            } if !values.is_empty() => {
                pairs.append_pair("atleast", &values[0].to_api());
            }
            ResolutionFilter {
                mode: ResolutionMode::Exact,
                values,
            } if !values.is_empty() => {
                pairs.append_pair("resolutions", &join_api(values));
            }
            _ => {}
        }

        let ratios = query.ratios.api_values();
        if !ratios.is_empty() {
            pairs.append_pair("ratios", &join_api(&ratios));
        }

        if !query.colors.is_any() {
            pairs.append_pair("colors", &join_api(&query.colors.colors));
        }

        // seed 仅在 random 排序下需要，用于保证翻页结果一致
        if query.sorting.uses_seed() {
            if let Some(seed) = query.seed.as_deref() {
                pairs.append_pair("seed", seed);
            }
        }

        pairs.append_pair("page", &page.to_string());
    }

    Ok(url.to_string())
}

fn canonicalize(mut map: BTreeMap<String, String>) -> String {
    for (key, value) in FINGERPRINT_DEFAULTS {
        map.entry((*key).to_string())
            .or_insert_with(|| (*value).to_string());
    }
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// 计算查询指纹，用于判断断点状态与当前筛选是否匹配。
///
/// 指纹忽略 `apikey`、`page`、`seed`，并对缺省参数补齐 API 默认值，
/// 因此旧版 `latest` 模式（不带 `categories`/`purity`）与新版显式携带默认值
/// 的查询会得到相同指纹。
#[must_use]
pub fn fingerprint_of(query: &SearchQuery) -> String {
    let mut map: BTreeMap<String, String> = BTreeMap::new();

    if query.mode == DownloadMode::Search {
        if let Some(keyword) = query.trimmed_keyword() {
            map.insert("q".to_string(), keyword.to_string());
        }
    }
    map.insert("categories".to_string(), query.categories.to_api_code());
    map.insert("purity".to_string(), query.purity.to_api_code());
    map.insert("sorting".to_string(), query.sorting.as_str().to_string());
    map.insert("order".to_string(), query.order.as_str().to_string());

    if let Some(top_range) = query.effective_top_range() {
        map.insert("topRange".to_string(), top_range.as_str().to_string());
    }

    match &query.resolution {
        ResolutionFilter {
            mode: ResolutionMode::AtLeast,
            values,
        } if !values.is_empty() => {
            map.insert("atleast".to_string(), values[0].to_api());
        }
        ResolutionFilter {
            mode: ResolutionMode::Exact,
            values,
        } if !values.is_empty() => {
            map.insert("resolutions".to_string(), join_api(values));
        }
        _ => {}
    }

    let ratios = query.ratios.api_values();
    if !ratios.is_empty() {
        map.insert("ratios".to_string(), join_api(&ratios));
    }
    if !query.colors.is_any() {
        map.insert("colors".to_string(), join_api(&query.colors.colors));
    }

    canonicalize(map)
}

/// 从 URL（通常是旧版断点状态中保存的 `base_url`）提取查询指纹。
///
/// 无法解析时返回 `None`，调用方应据此拒绝恢复。
#[must_use]
pub fn fingerprint_from_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        let key = key.into_owned();
        if FINGERPRINT_SKIP.contains(&key.as_str()) {
            continue;
        }
        // 同一键重复出现时以最后一次为准
        map.insert(key, value.into_owned());
    }
    Some(canonicalize(map))
}

/// 脱敏 URL 中的 `apikey` 参数，用于日志与错误消息。
///
/// 旧版把 Key 放在 query 中，因此读取旧断点状态或打印旧 URL 时必须经过此函数。
#[must_use]
pub fn redact_url(raw: &str) -> String {
    let Ok(mut url) = Url::parse(raw.trim()) else {
        return "<unparsable-url>".to_string();
    };
    if url.query().is_none() {
        return url.to_string();
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| {
            let key = k.into_owned();
            let value = if key.eq_ignore_ascii_case("apikey") {
                "***".to_string()
            } else {
                v.into_owned()
            };
            (key, value)
        })
        .collect();
    {
        let mut serializer = url.query_pairs_mut();
        serializer.clear();
        for (key, value) in &pairs {
            serializer.append_pair(key, value);
        }
    }
    url.to_string()
}

/// 校验 `topRange` 与排序的组合是否合法。
///
/// # Errors
///
/// 非 `toplist` 排序却指定了 `top_range` 时返回 [`ErrorCode::InvalidTopRange`]。
pub fn validate_top_range_combination(query: &SearchQuery) -> Result<(), CoreError> {
    if query.top_range.is_some() && !query.sorting.uses_top_range() {
        return Err(CoreError::coded(
            ErrorCode::InvalidTopRange,
            format!(
                "topRange is only meaningful with sorting=toplist, got sorting={}",
                query.sorting.as_str()
            ),
        ));
    }
    Ok(())
}

/// 供 UI 展示的 `topRange` 可选值。仅 `toplist` 时可用。
#[must_use]
pub fn top_range_options() -> &'static [TopRange] {
    TopRange::ALL
}

#[cfg(test)]
// 测试中「先建默认实例再逐字段覆写」是刻意写法，便于逐项断言
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::model::bits::{CategorySet, PuritySet};
    use crate::model::enums::{Order, Sorting};
    use crate::model::filters::{Color, ColorFilter, Ratio, RatioFilter, RatioPreset, Resolution};

    fn params(url: &str) -> BTreeMap<String, String> {
        Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    #[test]
    fn url_never_contains_api_key() {
        let mut q = SearchQuery::default();
        q.purity = PuritySet::all();
        for mode in DownloadMode::ALL {
            q.mode = *mode;
            q.keyword = Some("anime".to_string());
            let url = build_search_url(&q, 1).unwrap();
            assert!(!url.contains("apikey"), "{url}");
            assert!(!url.to_ascii_lowercase().contains("apikey"), "{url}");
        }
    }

    #[test]
    fn all_modes_carry_categories_and_purity() {
        // 修正旧版 D1：latest 与 search 模式曾丢失这两个参数
        let mut q = SearchQuery::default();
        q.categories = CategorySet::from_bits(CategorySet::GENERAL);
        q.purity = PuritySet::from_bits(PuritySet::SFW | PuritySet::SKETCHY);
        q.keyword = Some("anime".to_string());

        for mode in DownloadMode::ALL {
            q.mode = *mode;
            let p = params(&build_search_url(&q, 1).unwrap());
            assert_eq!(
                p.get("categories").map(String::as_str),
                Some("100"),
                "{mode:?}"
            );
            assert_eq!(p.get("purity").map(String::as_str), Some("110"), "{mode:?}");
        }
    }

    #[test]
    fn keyword_only_in_search_mode() {
        let mut q = SearchQuery::default();
        q.keyword = Some("anime".to_string());

        q.mode = DownloadMode::Search;
        assert_eq!(
            params(&build_search_url(&q, 1).unwrap())
                .get("q")
                .map(String::as_str),
            Some("anime")
        );

        for mode in [DownloadMode::Latest, DownloadMode::Category] {
            q.mode = mode;
            assert!(!params(&build_search_url(&q, 1).unwrap()).contains_key("q"));
        }
    }

    #[test]
    fn keyword_is_trimmed_and_form_encoded() {
        let mut q = SearchQuery::default();
        q.mode = DownloadMode::Search;
        q.keyword = Some("  anime girl  ".to_string());
        let url = build_search_url(&q, 1).unwrap();
        // 空格按 form 编码为 '+'，与旧版 urllib.parse.quote_plus 一致
        assert!(url.contains("q=anime+girl"), "{url}");
        assert_eq!(
            params(&url).get("q").map(String::as_str),
            Some("anime girl")
        );
    }

    #[test]
    fn keyword_with_special_characters_is_encoded() {
        let mut q = SearchQuery::default();
        q.mode = DownloadMode::Search;
        q.keyword = Some("a&b=c+d".to_string());
        let url = build_search_url(&q, 1).unwrap();
        assert!(!url.contains("a&b=c"), "未编码的 & 会破坏查询串: {url}");
        assert_eq!(params(&url).get("q").map(String::as_str), Some("a&b=c+d"));
    }

    #[test]
    fn blank_keyword_is_omitted() {
        let mut q = SearchQuery::default();
        q.mode = DownloadMode::Search;
        q.keyword = Some("   ".to_string());
        assert!(!params(&build_search_url(&q, 1).unwrap()).contains_key("q"));
    }

    #[test]
    fn order_is_always_sent() {
        // 修正旧版 D2：完全没有 order 参数
        let mut q = SearchQuery::default();
        assert_eq!(
            params(&build_search_url(&q, 1).unwrap())
                .get("order")
                .map(String::as_str),
            Some("desc")
        );
        q.order = Order::Asc;
        assert_eq!(
            params(&build_search_url(&q, 1).unwrap())
                .get("order")
                .map(String::as_str),
            Some("asc")
        );
    }

    #[test]
    fn top_range_only_for_toplist() {
        let mut q = SearchQuery::default();
        for sorting in Sorting::ALL {
            q.sorting = *sorting;
            q.top_range = Some(TopRange::OneYear);
            let p = params(&build_search_url(&q, 1).unwrap());
            if *sorting == Sorting::Toplist {
                assert_eq!(
                    p.get("topRange").map(String::as_str),
                    Some("1y"),
                    "{sorting:?}"
                );
            } else {
                assert!(!p.contains_key("topRange"), "{sorting:?} 不应携带 topRange");
            }
        }
    }

    #[test]
    fn toplist_defaults_top_range_to_one_month() {
        // 旧版固定附加 topRange=1M
        let mut q = SearchQuery::default();
        q.sorting = Sorting::Toplist;
        q.top_range = None;
        assert_eq!(
            params(&build_search_url(&q, 1).unwrap())
                .get("topRange")
                .map(String::as_str),
            Some("1M")
        );
    }

    #[test]
    fn seed_only_for_random() {
        let mut q = SearchQuery::default();
        q.seed = Some("abc123".to_string());
        for sorting in Sorting::ALL {
            q.sorting = *sorting;
            let p = params(&build_search_url(&q, 1).unwrap());
            if *sorting == Sorting::Random {
                assert_eq!(p.get("seed").map(String::as_str), Some("abc123"));
            } else {
                assert!(!p.contains_key("seed"), "{sorting:?} 不应携带 seed");
            }
        }
    }

    #[test]
    fn any_filters_are_omitted_not_empty() {
        let q = SearchQuery::default();
        let p = params(&build_search_url(&q, 1).unwrap());
        for key in ["atleast", "resolutions", "ratios", "colors"] {
            assert!(!p.contains_key(key), "{key} 应被省略");
        }
    }

    #[test]
    fn resolution_at_least_maps_to_atleast() {
        let mut q = SearchQuery::default();
        q.resolution = ResolutionFilter::at_least(Resolution::parse("1920x1080").unwrap());
        let p = params(&build_search_url(&q, 1).unwrap());
        assert_eq!(p.get("atleast").map(String::as_str), Some("1920x1080"));
        assert!(!p.contains_key("resolutions"));
    }

    #[test]
    fn resolution_exact_maps_to_resolutions_list() {
        let mut q = SearchQuery::default();
        q.resolution = ResolutionFilter::exact(vec![
            Resolution::parse("1920x1080").unwrap(),
            Resolution::parse("2560x1440").unwrap(),
        ]);
        let p = params(&build_search_url(&q, 1).unwrap());
        assert_eq!(
            p.get("resolutions").map(String::as_str),
            Some("1920x1080,2560x1440")
        );
        assert!(!p.contains_key("atleast"));
    }

    #[test]
    fn ratio_presets_produce_legacy_strings() {
        let mut q = SearchQuery::default();
        for (preset, expected) in [
            (RatioPreset::Landscape, "16x9,32x9,21x9"),
            (RatioPreset::Portrait, "9x16,9x18"),
            (RatioPreset::Square, "1x1"),
        ] {
            q.ratios = RatioFilter::from_preset(preset);
            assert_eq!(
                params(&build_search_url(&q, 1).unwrap())
                    .get("ratios")
                    .map(String::as_str),
                Some(expected),
                "{preset:?}"
            );
        }
    }

    #[test]
    fn custom_ratios_are_comma_joined() {
        let mut q = SearchQuery::default();
        q.ratios = RatioFilter::custom(vec![
            Ratio::parse("16x9").unwrap(),
            Ratio::parse("1x1").unwrap(),
        ]);
        assert_eq!(
            params(&build_search_url(&q, 1).unwrap())
                .get("ratios")
                .map(String::as_str),
            Some("16x9,1x1")
        );
    }

    #[test]
    fn colors_are_sent_without_hash() {
        let mut q = SearchQuery::default();
        q.colors = ColorFilter {
            colors: vec![
                Color::parse("#660000").unwrap(),
                Color::parse("ffffff").unwrap(),
            ],
        };
        let url = build_search_url(&q, 1).unwrap();
        assert!(!url.contains("%23"), "颜色不应带 #: {url}");
        assert_eq!(
            params(&url).get("colors").map(String::as_str),
            Some("660000,ffffff")
        );
    }

    #[test]
    fn page_is_appended_and_validated() {
        let q = SearchQuery::default();
        assert_eq!(
            params(&build_search_url(&q, 7).unwrap())
                .get("page")
                .map(String::as_str),
            Some("7")
        );
        assert_eq!(
            build_search_url(&q, 0).unwrap_err().code(),
            ErrorCode::InvalidStartPage
        );
        assert_eq!(
            build_search_url(&q, MAX_PAGE + 1).unwrap_err().code(),
            ErrorCode::InvalidStartPage
        );
        assert!(build_search_url(&q, MAX_PAGE).is_ok());
    }

    #[test]
    fn url_endpoint_is_unchanged() {
        let q = SearchQuery::default();
        let url = build_search_url(&q, 1).unwrap();
        assert!(
            url.starts_with("https://wallhaven.cc/api/v1/search?"),
            "{url}"
        );
    }

    #[test]
    fn page_range_is_inclusive_and_conserves_count() {
        let range = page_range(1, 3).unwrap();
        assert_eq!(range.collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(page_range(5, 1).unwrap().collect::<Vec<_>>(), [5]);
        assert_eq!(
            page_range(10, 4).unwrap().collect::<Vec<_>>(),
            [10, 11, 12, 13]
        );
    }

    #[test]
    fn page_range_rejects_invalid_bounds() {
        assert_eq!(
            page_range(0, 1).unwrap_err().code(),
            ErrorCode::InvalidStartPage
        );
        assert_eq!(
            page_range(1, 0).unwrap_err().code(),
            ErrorCode::InvalidPageCount
        );
        assert_eq!(
            page_range(MAX_PAGE, 2).unwrap_err().code(),
            ErrorCode::InvalidPageCount
        );
    }

    #[test]
    fn fingerprint_ignores_page_seed_and_apikey() {
        let mut q = SearchQuery::default();
        q.sorting = Sorting::Random;
        q.seed = Some("abc123".to_string());
        let base = fingerprint_of(&q);

        let url_a = build_search_url(&q, 1).unwrap();
        let url_b = build_search_url(&q, 42).unwrap();
        assert_eq!(fingerprint_from_url(&url_a).unwrap(), base);
        assert_eq!(fingerprint_from_url(&url_b).unwrap(), base);
    }

    #[test]
    fn fingerprint_from_legacy_url_matches_equivalent_query() {
        // 旧版 latest 模式 URL：带 apikey、不带 categories/purity/order
        let legacy = "https://wallhaven.cc/api/v1/search?apikey=SECRET&ratios=16x9,32x9,21x9&sorting=date_added&page=";
        let mut q = SearchQuery::default();
        q.mode = DownloadMode::Latest;
        q.ratios = RatioFilter::from_preset(RatioPreset::Landscape);
        q.sorting = Sorting::DateAdded;
        q.order = Order::Desc;

        assert_eq!(fingerprint_from_url(legacy).unwrap(), fingerprint_of(&q));
    }

    #[test]
    fn fingerprint_detects_real_filter_change() {
        let base = SearchQuery::default();
        let mut changed = base.clone();
        changed.purity = PuritySet::from_bits(PuritySet::NSFW);
        assert_ne!(fingerprint_of(&base), fingerprint_of(&changed));

        let mut changed = base.clone();
        changed.categories = CategorySet::from_bits(CategorySet::ANIME);
        assert_ne!(fingerprint_of(&base), fingerprint_of(&changed));

        let mut changed = base.clone();
        changed.order = Order::Asc;
        assert_ne!(fingerprint_of(&base), fingerprint_of(&changed));

        let mut changed = base.clone();
        changed.sorting = Sorting::Favorites;
        assert_ne!(fingerprint_of(&base), fingerprint_of(&changed));
    }

    #[test]
    fn fingerprint_from_unparsable_url_is_none() {
        assert!(fingerprint_from_url("not a url").is_none());
        assert!(fingerprint_from_url("").is_none());
    }

    #[test]
    fn redact_url_masks_apikey_only() {
        let raw = "https://wallhaven.cc/api/v1/search?apikey=SUPERSECRET&categories=111&page=1";
        let redacted = redact_url(raw);
        assert!(!redacted.contains("SUPERSECRET"), "{redacted}");
        assert!(redacted.contains("apikey=***"), "{redacted}");
        assert!(redacted.contains("categories=111"));
        assert!(redacted.contains("page=1"));
    }

    #[test]
    fn redact_url_handles_no_query_and_bad_input() {
        assert_eq!(
            redact_url("https://wallhaven.cc/api/v1/search"),
            "https://wallhaven.cc/api/v1/search"
        );
        assert_eq!(redact_url("garbage"), "<unparsable-url>");
    }

    #[test]
    fn redact_url_is_case_insensitive_on_key() {
        let redacted = redact_url("https://wallhaven.cc/api/v1/search?APIKEY=SECRET&page=1");
        assert!(!redacted.contains("SECRET"), "{redacted}");
    }

    #[test]
    fn top_range_combination_is_validated() {
        let mut q = SearchQuery::default();
        q.sorting = Sorting::DateAdded;
        q.top_range = Some(TopRange::OneYear);
        assert!(validate_top_range_combination(&q).is_err());

        q.sorting = Sorting::Toplist;
        assert!(validate_top_range_combination(&q).is_ok());

        q.sorting = Sorting::DateAdded;
        q.top_range = None;
        assert!(validate_top_range_combination(&q).is_ok());
    }

    #[test]
    fn top_range_options_match_api_values() {
        let options = top_range_options();
        assert_eq!(options.len(), 7);
        let codes: Vec<&str> = options.iter().map(|t| t.as_str()).collect();
        assert_eq!(codes, ["1d", "3d", "1w", "1M", "3M", "6M", "1y"]);
    }
}
