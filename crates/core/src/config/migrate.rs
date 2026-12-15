//! 旧版 `settings.json` 迁移。
//!
//! 迁移是**只读**的：本模块只消费 [`serde_json::Value`]，不触碰文件系统。
//! 旧文件由调用方先行备份，迁移结果写入独立的 `settings.v2.json`。
//!
//! ## 字段映射
//!
//! | 旧键 | 新位置 | 说明 |
//! | --- | --- | --- |
//! | `api_key` | `download.api_key` | 用户自填值原样保留 |
//! | `theme` | `general.theme` | 中文值原样可读 |
//! | `glass_transparency` | `appearance.glass_transparency` | |
//! | `images_per_page` | `download.preview_page_size` | 语义重定义，见告警 |
//! | `download_timeout` | `download.timeout_secs` | 新实现首次真正生效 |
//! | `concurrent_downloads` | `download.concurrency` | |
//! | `preview_size` | `appearance.preview_size` | 中文文本原样可读 |
//! | `download_dir` | `download.download_dir` | 空串视为未设置 |
//! | `download_method` | `filters.mode` | |
//! | `category` | `filters.categories` | 单值 → 位掩码 |
//! | `purity` | `filters.purity` | 单值 → 位掩码 |
//! | `search_query` | `filters.keyword` | 空串 → `None` |
//! | `page_count` | `filters.page_count` | |
//! | `wallpaper_ratio` | `filters.ratios` | 中文显示文本 → 预设编码 |
//! | `sorting` | `filters.sorting` | |
//! | `start_page` | `filters.start_page` | |
//! | `show_filename` | `download.show_filename` | 旧版死键 |
//! | `log_level` | `advanced.log_level` | 旧版死键 |
//! | `language` | `general.language` | 旧版死键 |
//!
//! 未列入的键会产生告警但不影响迁移结果。

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::config::{ApiKey, AppConfig};
use crate::model::bits::{CategorySet, PuritySet};
use crate::model::enums::{DownloadMode, Language, LogLevel, PreviewSize, Sorting, ThemeMode};
use crate::model::filters::RatioFilter;

/// 旧版已知的全部键。用于识别未知键并产生告警。
pub const LEGACY_KEYS: &[&str] = &[
    "api_key",
    "theme",
    "glass_transparency",
    "images_per_page",
    "download_timeout",
    "concurrent_downloads",
    "preview_size",
    "download_dir",
    "download_method",
    "category",
    "purity",
    "search_query",
    "page_count",
    "wallpaper_ratio",
    "sorting",
    "start_page",
    "show_filename",
    "log_level",
    "language",
];

fn get_str(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key).and_then(Value::as_str).map(str::to_string)
}

fn get_u32(obj: &Map<String, Value>, key: &str) -> Option<u32> {
    match obj.get(key)? {
        Value::Number(n) => n.as_u64().and_then(|v| u32::try_from(v).ok()).or_else(|| {
            n.as_f64()
                .and_then(|f| (f.is_finite() && f >= 0.0).then_some(f as u32))
        }),
        Value::String(s) => s.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn get_bool(obj: &Map<String, Value>, key: &str) -> Option<bool> {
    match obj.get(key)? {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// 由旧版 JSON 迁移出新配置。
///
/// 该函数永不失败：缺失或类型不符的键一律回退默认值，具体问题由
/// [`collect_warnings`] 报告。
#[must_use]
pub fn migrate_legacy(raw: &Value) -> AppConfig {
    let mut config = AppConfig::default();
    let Some(obj) = raw.as_object() else {
        return config;
    };

    if let Some(v) = get_str(obj, "api_key") {
        // 用户自填值原样保留；旧版内嵌默认值不在此处理，默认值本身就是空
        config.download.api_key = ApiKey::new(v);
    }
    if let Some(v) = get_str(obj, "theme") {
        config.general.theme = ThemeMode::parse_lenient(&v);
    }
    if let Some(v) = get_u32(obj, "glass_transparency") {
        config.appearance.glass_transparency = v;
    }
    if let Some(v) = get_u32(obj, "images_per_page") {
        config.download.preview_page_size = v;
    }
    if let Some(v) = get_u32(obj, "download_timeout") {
        config.download.timeout_secs = v;
    }
    if let Some(v) = get_u32(obj, "concurrent_downloads") {
        config.download.concurrency = v;
    }
    if let Some(v) = get_str(obj, "preview_size") {
        config.appearance.preview_size = PreviewSize::parse_lenient(&v);
    }
    if let Some(v) = get_str(obj, "download_dir") {
        if !v.trim().is_empty() {
            config.download.download_dir = Some(PathBuf::from(v));
        }
    }
    if let Some(v) = get_str(obj, "download_method") {
        config.filters.mode = DownloadMode::parse_lenient(&v);
    }
    if let Some(v) = get_str(obj, "category") {
        config.filters.categories = CategorySet::parse_lenient(&v);
    }
    if let Some(v) = get_str(obj, "purity") {
        config.filters.purity = PuritySet::parse_lenient(&v);
    }
    if let Some(v) = get_str(obj, "search_query") {
        config.filters.keyword = (!v.trim().is_empty()).then_some(v);
    }
    if let Some(v) = get_u32(obj, "page_count") {
        config.filters.page_count = v;
    }
    if let Some(v) = get_str(obj, "wallpaper_ratio") {
        config.filters.ratios = RatioFilter::from_legacy_text(&v);
    }
    if let Some(v) = get_str(obj, "sorting") {
        config.filters.sorting = Sorting::parse_lenient(&v);
    }
    if let Some(v) = get_u32(obj, "start_page") {
        config.filters.start_page = v;
    }
    if let Some(v) = get_bool(obj, "show_filename") {
        config.download.show_filename = v;
    }
    if let Some(v) = get_str(obj, "log_level") {
        config.advanced.log_level = LogLevel::parse_lenient(&v);
    }
    if let Some(v) = get_str(obj, "language") {
        config.general.language = Language::parse_lenient(&v);
    }

    config
}

/// 收集迁移告警：未知键、类型不符、以及语义变更提示。
#[must_use]
pub fn collect_warnings(raw: &Value) -> Vec<String> {
    let mut warnings = Vec::new();
    let Some(obj) = raw.as_object() else {
        warnings.push("旧版配置不是 JSON 对象，已回退默认值".to_string());
        return warnings;
    };

    let known: BTreeSet<&str> = LEGACY_KEYS.iter().copied().collect();
    for key in obj.keys() {
        if !known.contains(key.as_str()) {
            warnings.push(format!("旧版配置含未识别键 `{key}`，已忽略"));
        }
    }

    // 类型不符的数值键
    for key in [
        "glass_transparency",
        "images_per_page",
        "download_timeout",
        "concurrent_downloads",
        "page_count",
        "start_page",
    ] {
        if obj.contains_key(key) && get_u32(obj, key).is_none() {
            warnings.push(format!("旧版配置 `{key}` 不是有效数字，已回退默认值"));
        }
    }

    if obj.contains_key("images_per_page") {
        warnings.push(
            "旧键 `images_per_page` 已重定义为「预览列表每页条数」；\
             Wallhaven API 无 per_page 参数，每页固定 24 条，该值不参与 URL 构造"
                .to_string(),
        );
    }
    if obj.contains_key("download_timeout") {
        warnings.push(
            "旧键 `download_timeout` 现已真正生效；旧版下载超时为硬编码 (10s 连接 / 30s 读取)"
                .to_string(),
        );
    }
    if obj.contains_key("concurrent_downloads") {
        warnings.push(
            "旧键 `concurrent_downloads` 现已真正生效：旧版提交任务后立即等待结果，\
             线程池退化为串行，并发设置实际未起作用"
                .to_string(),
        );
    }
    if obj.contains_key("wallpaper_ratio") {
        warnings.push(
            "旧键 `wallpaper_ratio` 存的是中文显示文本，已映射为 API 编码；\
             旧键本身保留在原文件中未被改写"
                .to_string(),
        );
    }
    if obj.contains_key("category") || obj.contains_key("purity") {
        warnings.push(
            "旧键 `category` / `purity` 为单选下拉；新版为多选位掩码，\
             新增 ga/gp 与 ws/wn/sn/all 组合"
                .to_string(),
        );
    }

    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::filters::RatioPreset;
    use serde_json::json;

    /// 与用户真实 `settings.json` 的键集合一致，值使用占位或原样非敏感值。
    fn realistic_legacy() -> Value {
        json!({
            "api_key": "testkey0000000000000000000000fake",
            "theme": "浅色",
            "glass_transparency": 200,
            "images_per_page": 64,
            "download_timeout": 30,
            "concurrent_downloads": 3,
            "preview_size": "中 (200x200)",
            "download_dir": "D:/图片/test",
            "download_method": "category",
            "category": "people",
            "purity": "nsfw",
            "search_query": "",
            "page_count": 100,
            "wallpaper_ratio": "全部",
            "sorting": "favorites",
            "start_page": 1
        })
    }

    #[test]
    fn migrates_all_realistic_fields() {
        let c = migrate_legacy(&realistic_legacy());
        assert_eq!(
            c.download.api_key.expose(),
            "testkey0000000000000000000000fake"
        );
        assert_eq!(c.general.theme, ThemeMode::Light);
        assert_eq!(c.appearance.glass_transparency, 200);
        assert_eq!(c.download.preview_page_size, 64);
        assert_eq!(c.download.timeout_secs, 30);
        assert_eq!(c.download.concurrency, 3);
        assert_eq!(c.appearance.preview_size, PreviewSize::Medium);
        assert_eq!(c.download.download_dir, Some(PathBuf::from("D:/图片/test")));
        assert_eq!(c.filters.mode, DownloadMode::Category);
        assert_eq!(c.filters.categories.bits(), CategorySet::PEOPLE);
        assert_eq!(c.filters.purity.bits(), PuritySet::NSFW);
        assert_eq!(c.filters.keyword, None);
        assert_eq!(c.filters.page_count, 100);
        assert_eq!(c.filters.ratios.preset, RatioPreset::Any);
        assert_eq!(c.filters.sorting, Sorting::Favorites);
        assert_eq!(c.filters.start_page, 1);
    }

    #[test]
    fn user_api_key_is_preserved_verbatim() {
        let c = migrate_legacy(&realistic_legacy());
        assert!(c.has_api_key());
        assert_eq!(
            c.download.api_key.expose(),
            "testkey0000000000000000000000fake"
        );
    }

    #[test]
    fn images_per_page_64_is_not_silently_rewritten() {
        // 旧值 64 原样保留为预览分页值，不静默改为 24
        let c = migrate_legacy(&json!({"images_per_page": 64}));
        assert_eq!(c.download.preview_page_size, 64);
        let c = migrate_legacy(&json!({"images_per_page": 24}));
        assert_eq!(c.download.preview_page_size, 24);
    }

    #[test]
    fn ratio_chinese_text_maps_to_presets() {
        for (text, preset) in [
            ("全部", RatioPreset::Any),
            ("横向壁纸", RatioPreset::Landscape),
            ("纵向壁纸", RatioPreset::Portrait),
            ("正方形壁纸", RatioPreset::Square),
            ("自定义比例", RatioPreset::Custom),
        ] {
            let c = migrate_legacy(&json!({ "wallpaper_ratio": text }));
            assert_eq!(c.filters.ratios.preset, preset, "{text}");
        }
    }

    #[test]
    fn single_value_category_becomes_bitmask() {
        assert_eq!(
            migrate_legacy(&json!({"category": "all"}))
                .filters
                .categories
                .bits(),
            0b111
        );
        assert_eq!(
            migrate_legacy(&json!({"category": "anime"}))
                .filters
                .categories
                .bits(),
            0b010
        );
        assert_eq!(
            migrate_legacy(&json!({"category": "ga"}))
                .filters
                .categories
                .bits(),
            0b110
        );
    }

    #[test]
    fn single_value_purity_becomes_bitmask() {
        assert_eq!(
            migrate_legacy(&json!({"purity": "sfw"}))
                .filters
                .purity
                .bits(),
            0b100
        );
        assert_eq!(
            migrate_legacy(&json!({"purity": "nsfw"}))
                .filters
                .purity
                .bits(),
            0b001
        );
        assert_eq!(
            migrate_legacy(&json!({"purity": "all"}))
                .filters
                .purity
                .bits(),
            0b111
        );
    }

    #[test]
    fn empty_strings_become_none() {
        let c = migrate_legacy(&json!({"search_query": "", "download_dir": ""}));
        assert_eq!(c.filters.keyword, None);
        assert_eq!(c.download.download_dir, None);
    }

    #[test]
    fn dead_keys_are_migrated_when_present() {
        let c = migrate_legacy(&json!({
            "show_filename": true,
            "log_level": "DEBUG",
            "language": "en_US"
        }));
        assert!(c.download.show_filename);
        assert_eq!(c.advanced.log_level, LogLevel::Debug);
        assert_eq!(c.general.language, Language::EnUs);
    }

    #[test]
    fn dead_keys_default_when_absent() {
        let c = migrate_legacy(&json!({}));
        assert!(!c.download.show_filename);
        assert_eq!(c.advanced.log_level, LogLevel::Info);
        assert_eq!(c.general.language, Language::ZhCn);
    }

    #[test]
    fn numeric_strings_are_accepted() {
        let c = migrate_legacy(&json!({"concurrent_downloads": "7", "start_page": "3"}));
        assert_eq!(c.download.concurrency, 7);
        assert_eq!(c.filters.start_page, 3);
    }

    #[test]
    fn float_numbers_are_truncated() {
        let c = migrate_legacy(&json!({"glass_transparency": 180.0}));
        assert_eq!(c.appearance.glass_transparency, 180);
    }

    #[test]
    fn invalid_types_fall_back_to_defaults() {
        let c = migrate_legacy(&json!({
            "concurrent_downloads": "abc",
            "glass_transparency": null,
            "theme": 123,
            "show_filename": "maybe"
        }));
        assert_eq!(c.download.concurrency, 3);
        assert_eq!(c.appearance.glass_transparency, 200);
        assert_eq!(c.general.theme, ThemeMode::Light);
        assert!(!c.download.show_filename);
    }

    #[test]
    fn boolean_strings_are_accepted() {
        assert!(
            migrate_legacy(&json!({"show_filename": "true"}))
                .download
                .show_filename
        );
        assert!(
            !migrate_legacy(&json!({"show_filename": "no"}))
                .download
                .show_filename
        );
    }

    #[test]
    fn non_object_input_yields_defaults() {
        assert_eq!(migrate_legacy(&json!([1, 2, 3])), AppConfig::default());
        assert_eq!(migrate_legacy(&Value::Null), AppConfig::default());
    }

    #[test]
    fn unknown_keys_produce_warnings_but_do_not_break_migration() {
        let raw = json!({"concurrent_downloads": 5, "mystery_key": 42});
        let c = migrate_legacy(&raw);
        assert_eq!(c.download.concurrency, 5);
        let warnings = collect_warnings(&raw);
        assert!(warnings.iter().any(|w| w.contains("mystery_key")));
    }

    #[test]
    fn warnings_cover_semantic_changes() {
        let warnings = collect_warnings(&realistic_legacy());
        assert!(warnings.iter().any(|w| w.contains("images_per_page")));
        assert!(warnings.iter().any(|w| w.contains("download_timeout")));
        assert!(warnings.iter().any(|w| w.contains("concurrent_downloads")));
        assert!(warnings.iter().any(|w| w.contains("wallpaper_ratio")));
        assert!(warnings.iter().any(|w| w.contains("category")));
    }

    #[test]
    fn clean_legacy_without_semantic_keys_has_no_unknown_warnings() {
        let raw = json!({"theme": "深色"});
        let warnings = collect_warnings(&raw);
        assert!(!warnings.iter().any(|w| w.contains("未识别键")));
    }

    #[test]
    fn non_object_input_warns() {
        let warnings = collect_warnings(&json!("string"));
        assert!(warnings.iter().any(|w| w.contains("不是 JSON 对象")));
    }

    #[test]
    fn invalid_numeric_value_is_reported() {
        let warnings = collect_warnings(&json!({"concurrent_downloads": "abc"}));
        assert!(warnings.iter().any(|w| w.contains("concurrent_downloads")));
    }

    #[test]
    fn migrated_config_passes_sanitize_without_clamping() {
        let mut c = migrate_legacy(&realistic_legacy());
        let warnings = c.sanitize();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn out_of_range_legacy_values_are_clamped_by_sanitize() {
        let mut c = migrate_legacy(&json!({"concurrent_downloads": 999, "page_count": 0}));
        let warnings = c.sanitize();
        assert_eq!(c.download.concurrency, 10);
        assert_eq!(c.filters.page_count, 1);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn legacy_key_list_covers_real_settings_keys() {
        let raw = realistic_legacy();
        for key in raw.as_object().unwrap().keys() {
            assert!(
                LEGACY_KEYS.contains(&key.as_str()),
                "LEGACY_KEYS 缺少 {key}"
            );
        }
    }

    #[test]
    fn migrated_config_debug_does_not_leak_key() {
        let c = migrate_legacy(&realistic_legacy());
        let rendered = format!("{c:?}");
        assert!(!rendered.contains("testkey"), "{rendered}");
    }
}
