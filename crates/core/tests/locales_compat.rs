//! 与真实 `locales/*.json` 的兼容性校验。
//!
//! 运行方式：
//!
//! ```text
//! WALLHAVEN_LOCALES_DIR=<包含 locales/ 的目录> \
//!   cargo test --test locales_compat -- --ignored --nocapture
//! ```
//!
//! 校验目标（对应需求三.4 与四的本地化要求）：
//!
//! - 两语言键集合完全一致
//! - 旧版全部顶层键仍然存在
//! - 旧版占位符仍然可用
//! - 切换语言不需要重启

use std::collections::BTreeSet;

use wallhaven_core::{I18n, Language};

/// 旧版 `locales/*.json` 的 21 个顶层键（阶段 0 §3.4 实测）。
const LEGACY_TOP_LEVEL: &[&str] = &[
    "about_dialog",
    "app",
    "category",
    "common",
    "download",
    "empty_state",
    "fullscreen_preview",
    "image_card",
    "language",
    "main_window",
    "message",
    "preview",
    "preview_size",
    "purity",
    "ratio",
    "search",
    "settings_dialog",
    "sorting",
    "status",
    "theme",
    "tray",
    "window",
];

fn locales_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(
        std::env::var("WALLHAVEN_LOCALES_DIR")
            .unwrap_or_else(|_| panic!("请设置 WALLHAVEN_LOCALES_DIR")),
    )
}

/// 收集某个顶层键下的全部点分键。
fn keys_under(i18n: &I18n, top: &str) -> BTreeSet<String> {
    i18n.keys()
        .filter(|k| k.starts_with(&format!("{top}.")))
        .map(str::to_string)
        .collect()
}

#[test]
#[ignore = "依赖真实 locales 目录；用 --ignored 运行"]
fn both_languages_load_and_share_identical_keys() {
    let dir = locales_dir();
    let zh = I18n::load(&dir, Language::ZhCn).expect("zh_CN 应可加载");
    let en = I18n::load(&dir, Language::EnUs).expect("en_US 应可加载");

    println!("zh_CN 键数: {}", zh.len());
    println!("en_US 键数: {}", en.len());

    let zh_keys: BTreeSet<&str> = zh.keys().collect();
    let en_keys: BTreeSet<&str> = en.keys().collect();

    let only_zh: Vec<&&str> = zh_keys.difference(&en_keys).collect();
    let only_en: Vec<&&str> = en_keys.difference(&zh_keys).collect();
    assert!(only_zh.is_empty(), "zh_CN 独有键: {only_zh:?}");
    assert!(only_en.is_empty(), "en_US 独有键: {only_en:?}");
    assert_eq!(zh.len(), en.len());
}

#[test]
#[ignore = "依赖真实 locales 目录；用 --ignored 运行"]
fn legacy_top_level_keys_are_all_present() {
    let dir = locales_dir();
    for language in [Language::ZhCn, Language::EnUs] {
        let i18n = I18n::load(&dir, language).expect("应可加载");
        for top in LEGACY_TOP_LEVEL {
            let count = keys_under(&i18n, top).len();
            assert!(count > 0, "{language:?} 缺少顶层键 {top}");
        }
    }
}

#[test]
#[ignore = "依赖真实 locales 目录；用 --ignored 运行"]
fn legacy_placeholders_still_interpolate() {
    let dir = locales_dir();
    let zh = I18n::load(&dir, Language::ZhCn).unwrap();

    // 阶段 0 §3.4 记录的占位符风格：{count} / {filename} / {error}
    if zh.has("status.downloading") {
        let rendered = zh.t1("status.downloading", "filename", "wallhaven-a.jpg");
        println!("status.downloading -> {rendered}");
        assert!(rendered.contains("wallhaven-a.jpg"), "{rendered}");
        assert!(!rendered.contains("{filename}"), "{rendered}");
    }
    if zh.has("status.fetching_with_duplicates") {
        let rendered = zh.t1("status.fetching_with_duplicates", "count", "7");
        println!("status.fetching_with_duplicates -> {rendered}");
        assert!(rendered.contains('7'), "{rendered}");
    }
    if zh.has("message.download_failed_msg") {
        let rendered = zh.t1("message.download_failed_msg", "error", "timeout");
        println!("message.download_failed_msg -> {rendered}");
        assert!(rendered.contains("timeout"), "{rendered}");
    }
}

#[test]
#[ignore = "依赖真实 locales 目录；用 --ignored 运行"]
fn language_switch_needs_no_restart() {
    let dir = locales_dir();
    let mut i18n = I18n::load(&dir, Language::ZhCn).unwrap();
    let key = "sorting.date_added";

    let zh_text = i18n.t(key);
    i18n.set_language(&dir, Language::EnUs).unwrap();
    let en_text = i18n.t(key);

    println!("{key}: zh={zh_text} en={en_text}");
    assert_ne!(zh_text, en_text, "切换语言后文案应立即变化");
    assert_eq!(i18n.language(), Language::EnUs);
    assert!(!zh_text.is_empty() && !en_text.is_empty());
}

#[test]
#[ignore = "依赖真实 locales 目录；用 --ignored 运行"]
fn new_error_keys_are_missing_and_fall_back_gracefully() {
    // 新增的错误码键尚未写入 locales；此时必须回退为键本身，而不是崩溃或返回空串
    let dir = locales_dir();
    let zh = I18n::load(&dir, Language::ZhCn).unwrap();
    for key in [
        "error.empty_query",
        "error.no_category",
        "error.nsfw_requires_key",
        "error.rate_limited",
        "error.filter_mismatch",
        "status.phase.downloading",
    ] {
        let text = zh.t(key);
        if !zh.has(key) {
            assert_eq!(text, key, "缺失键应回退为键本身");
        }
    }
    println!("新增键回退行为符合预期（待 locales 补齐）");
}
