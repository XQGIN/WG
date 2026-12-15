//! 本地化：加载现有 `locales/*.json`，运行时热切换。
//!
//! ## 兼容约束
//!
//! - 沿用现有文件的**点分键**结构（`status.downloading`、`message.error` 等）
//! - 沿用现有**占位符风格** `{count}` / `{filename}` / `{error}`
//! - 缺失键回退为键本身（与旧版 `I18nManager.t` 行为一致）
//! - 新增键**追加**，不改旧键语义
//!
//! ## 相对旧版的改进
//!
//! 旧版切换语言需重启。新实现支持运行时切换：
//! [`I18n::set_language`] 重新加载后，UI 依据 [`I18n::language`] 变化刷新当前窗口。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::{CoreError, ErrorCode};
use crate::model::enums::Language;

/// 本地化资源目录名。
pub const LOCALES_DIR: &str = "locales";

/// 把嵌套 JSON 展平为点分键。
///
/// 例如 `{"status": {"downloading": "正在下载: {filename}"}}`
/// 展平为 `status.downloading` -> `正在下载: {filename}`。
///
/// 非字符串叶子（数字、布尔、数组、null）被忽略。
fn flatten(prefix: &str, value: &Value, out: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&path, child, out);
            }
        }
        Value::String(text) if !prefix.is_empty() => {
            out.insert(prefix.to_string(), text.clone());
        }
        _ => {}
    }
}

/// 把 `{name}` 占位符替换为参数值。
///
/// 未提供参数或参数名不匹配时**保留原占位符**，不做静默删除，
/// 便于在 UI 上暴露缺失的插值。
fn interpolate(template: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match params.get(name) {
                    Some(value) => out.push_str(value),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                // 未闭合的 '{'，原样输出剩余内容
                out.push('{');
                rest = after;
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// 本地化资源。
#[derive(Debug, Clone, Default)]
pub struct I18n {
    language: Language,
    translations: BTreeMap<String, String>,
    source_dir: Option<PathBuf>,
}

impl I18n {
    /// 空资源（所有键回退为键本身）。
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// 当前语言。
    #[must_use]
    pub fn language(&self) -> Language {
        self.language
    }

    /// 已加载的键数量。
    #[must_use]
    pub fn len(&self) -> usize {
        self.translations.len()
    }

    /// 是否未加载任何键。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.translations.is_empty()
    }

    /// 全部键（升序）。
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.translations.keys().map(String::as_str)
    }

    /// 是否存在该键。
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.translations.contains_key(key)
    }

    /// 资源目录。
    #[must_use]
    pub fn source_dir(&self) -> Option<&Path> {
        self.source_dir.as_deref()
    }

    /// 取文案；缺失时回退为键本身。
    #[must_use]
    pub fn t(&self, key: &str) -> String {
        self.translations
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }

    /// 取文案并插值。
    #[must_use]
    pub fn t_with(&self, key: &str, params: &BTreeMap<String, String>) -> String {
        match self.translations.get(key) {
            Some(template) => interpolate(template, params),
            None => key.to_string(),
        }
    }

    /// 取文案并插值（便捷形式）。
    #[must_use]
    pub fn t1(&self, key: &str, name: &str, value: &str) -> String {
        let mut params = BTreeMap::new();
        params.insert(name.to_string(), value.to_string());
        self.t_with(key, &params)
    }

    /// 由内存中的 JSON 文本加载。
    ///
    /// # Errors
    ///
    /// JSON 非法时返回 [`ErrorCode::InvalidJson`]。
    pub fn from_json(language: Language, raw: &str) -> Result<Self, CoreError> {
        let value: Value = serde_json::from_str(raw).map_err(|e| {
            CoreError::coded(
                ErrorCode::InvalidJson,
                format!("语言文件不是合法 JSON: {e}"),
            )
        })?;
        let mut translations = BTreeMap::new();
        flatten("", &value, &mut translations);
        Ok(Self {
            language,
            translations,
            source_dir: None,
        })
    }

    /// 由目录加载指定语言。
    ///
    /// 路径为 `<dir>/locales/<语言>.json`。
    ///
    /// # Errors
    ///
    /// - 文件不存在或不可读 → [`ErrorCode::Io`]
    /// - JSON 非法 → [`ErrorCode::InvalidJson`]
    pub fn load(dir: &Path, language: Language) -> Result<Self, CoreError> {
        let path = locale_path(dir, language);
        let raw = std::fs::read_to_string(&path).map_err(|e| {
            CoreError::coded(
                ErrorCode::Io,
                format!("读取语言文件 {} 失败: {e}", path.display()),
            )
        })?;
        let mut i18n = Self::from_json(language, &raw)?;
        i18n.source_dir = Some(dir.to_path_buf());
        Ok(i18n)
    }

    /// 运行时切换语言。
    ///
    /// 成功后调用方应刷新界面，无需重启。
    ///
    /// # Errors
    ///
    /// 同 [`I18n::load`]。
    pub fn set_language(&mut self, dir: &Path, language: Language) -> Result<(), CoreError> {
        let loaded = Self::load(dir, language)?;
        self.language = loaded.language;
        self.translations = loaded.translations;
        self.source_dir = loaded.source_dir;
        Ok(())
    }
}

/// 语言文件路径。
#[must_use]
pub fn locale_path(dir: &Path, language: Language) -> PathBuf {
    dir.join(LOCALES_DIR)
        .join(format!("{}.json", language.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SAMPLE: &str = r#"{
        "app": {"name": "Wallhaven 壁纸下载器"},
        "status": {
            "downloading": "正在下载: {filename}",
            "fetching_with_duplicates": "正在获取图片列表... (检测到 {count} 个重复文件)"
        },
        "message": {
            "download_failed_msg": "下载失败: {error}",
            "multi": "{a} 与 {b}"
        },
        "sorting": {"date_added": "最新添加", "hot": "热门"},
        "numeric_leaf": 42,
        "array_leaf": ["x"],
        "null_leaf": null
    }"#;

    fn sample() -> I18n {
        I18n::from_json(Language::ZhCn, SAMPLE).unwrap()
    }

    #[test]
    fn flattens_nested_keys_with_dots() {
        let i18n = sample();
        assert_eq!(i18n.t("app.name"), "Wallhaven 壁纸下载器");
        assert_eq!(i18n.t("sorting.date_added"), "最新添加");
        assert_eq!(i18n.t("sorting.hot"), "热门");
        assert!(i18n.has("status.downloading"));
    }

    #[test]
    fn non_string_leaves_are_ignored() {
        let i18n = sample();
        assert!(!i18n.has("numeric_leaf"));
        assert!(!i18n.has("array_leaf"));
        assert!(!i18n.has("null_leaf"));
    }

    #[test]
    fn missing_key_falls_back_to_key_itself() {
        let i18n = sample();
        assert_eq!(i18n.t("no.such.key"), "no.such.key");
        assert!(!i18n.has("no.such.key"));
    }

    #[test]
    fn interpolation_replaces_named_placeholders() {
        let i18n = sample();
        assert_eq!(
            i18n.t1("status.downloading", "filename", "wallhaven-a.jpg"),
            "正在下载: wallhaven-a.jpg"
        );
        assert_eq!(
            i18n.t1("status.fetching_with_duplicates", "count", "12"),
            "正在获取图片列表... (检测到 12 个重复文件)"
        );
    }

    #[test]
    fn interpolation_handles_multiple_placeholders() {
        let i18n = sample();
        let mut params = BTreeMap::new();
        params.insert("a".to_string(), "甲".to_string());
        params.insert("b".to_string(), "乙".to_string());
        assert_eq!(i18n.t_with("message.multi", &params), "甲 与 乙");
    }

    #[test]
    fn missing_parameter_keeps_placeholder_visible() {
        let i18n = sample();
        // 未提供 filename：占位符保留，便于发现缺失插值
        assert_eq!(
            i18n.t_with("status.downloading", &BTreeMap::new()),
            "正在下载: {filename}"
        );
    }

    #[test]
    fn unclosed_brace_does_not_panic() {
        assert_eq!(interpolate("a {b", &BTreeMap::new()), "a {b");
        assert_eq!(interpolate("{}", &BTreeMap::new()), "{}");
        assert_eq!(interpolate("", &BTreeMap::new()), "");
        assert_eq!(interpolate("no braces", &BTreeMap::new()), "no braces");
    }

    #[test]
    fn interpolation_preserves_literal_text_around_placeholders() {
        let mut params = BTreeMap::new();
        params.insert("x".to_string(), "1".to_string());
        assert_eq!(interpolate("pre{x}post", &params), "pre1post");
        assert_eq!(interpolate("{x}{x}", &params), "11");
    }

    #[test]
    fn invalid_json_is_reported() {
        let err = I18n::from_json(Language::ZhCn, "{not json").unwrap_err();
        assert_eq!(err.code(), ErrorCode::InvalidJson);
    }

    #[test]
    fn empty_resource_returns_keys() {
        let i18n = I18n::empty();
        assert!(i18n.is_empty());
        assert_eq!(i18n.len(), 0);
        assert_eq!(i18n.t("anything"), "anything");
        assert_eq!(i18n.language(), Language::ZhCn);
    }

    #[test]
    fn keys_are_sorted_and_counted() {
        let i18n = sample();
        let keys: Vec<&str> = i18n.keys().collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(keys, sorted);
        assert_eq!(i18n.len(), keys.len());
    }

    #[test]
    fn locale_path_uses_language_code() {
        let p = locale_path(Path::new("/app"), Language::EnUs);
        assert!(p.ends_with("locales/en_US.json"), "{}", p.display());
        let p = locale_path(Path::new("/app"), Language::ZhCn);
        assert!(p.ends_with("locales/zh_CN.json"), "{}", p.display());
    }

    #[test]
    fn loading_missing_file_reports_io_error() {
        let err = I18n::load(Path::new("/definitely/not/here"), Language::ZhCn).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Io);
    }

    #[test]
    fn set_language_swaps_translations_without_restart() {
        let dir = std::env::temp_dir().join(format!("wallhaven_i18n_{}", std::process::id()));
        let locales = dir.join(LOCALES_DIR);
        std::fs::create_dir_all(&locales).unwrap();

        std::fs::write(
            locales.join("zh_CN.json"),
            serde_json::to_string(&json!({"status": {"ready": "就绪"}})).unwrap(),
        )
        .unwrap();
        std::fs::write(
            locales.join("en_US.json"),
            serde_json::to_string(&json!({"status": {"ready": "Ready"}})).unwrap(),
        )
        .unwrap();

        let mut i18n = I18n::load(&dir, Language::ZhCn).unwrap();
        assert_eq!(i18n.t("status.ready"), "就绪");
        assert_eq!(i18n.language(), Language::ZhCn);

        i18n.set_language(&dir, Language::EnUs).unwrap();
        assert_eq!(i18n.t("status.ready"), "Ready");
        assert_eq!(i18n.language(), Language::EnUs);
        assert_eq!(i18n.source_dir(), Some(dir.as_path()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_switch_keeps_previous_language() {
        let dir = std::env::temp_dir().join(format!("wallhaven_i18n_fail_{}", std::process::id()));
        let locales = dir.join(LOCALES_DIR);
        std::fs::create_dir_all(&locales).unwrap();
        std::fs::write(
            locales.join("zh_CN.json"),
            serde_json::to_string(&json!({"status": {"ready": "就绪"}})).unwrap(),
        )
        .unwrap();

        let mut i18n = I18n::load(&dir, Language::ZhCn).unwrap();
        // en_US.json 不存在
        assert!(i18n.set_language(&dir, Language::EnUs).is_err());
        // 失败后保持原语言与原文案，不留半切换状态
        assert_eq!(i18n.language(), Language::ZhCn);
        assert_eq!(i18n.t("status.ready"), "就绪");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
