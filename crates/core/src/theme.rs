//! 个性化主题：配色方案、token 覆盖、主题 JSON 导入导出。
//!
//! 设计参考 FluxDown 的个性化能力：内置多套配色方案、可编辑的尺寸 token、
//! 以及可导入/导出的主题 JSON。**视觉语言仍为本应用自有设计**——这里只定义
//! 「可被用户调整的 token」，不改变布局结构。
//!
//! ## 约束
//!
//! 1. 导入的外部主题必须经过 [`ThemeTokens::sanitize`]：数值钳制到合法区间、
//!    颜色校验为 `#rrggbb`、未知字段忽略。**不允许外部主题破坏布局或可读性。**
//! 2. 所有 token 都是整数或字符串，以便 `AppearanceSettings` 保持 `Eq`。
//! 3. 配色方案 id 未知时回退到默认方案，不报错。

use serde::{Deserialize, Serialize};

use crate::config::AppearanceSettings;
use crate::error::{CoreError, ErrorCode};
use crate::model::enums::ThemeMode;

/// 主题文件格式版本。
pub const THEME_SCHEMA_VERSION: u32 = 1;

/// 默认配色方案 id。
pub const DEFAULT_SCHEME_ID: &str = "blue";

/// 一套内置配色方案。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentScheme {
    /// 唯一标识
    pub id: &'static str,
    /// 本地化键（`theme.scheme.*`）
    pub name_key: &'static str,
    /// 浅色模式下的强调色（`#rrggbb`）
    pub light: &'static str,
    /// 深色模式下的强调色（`#rrggbb`）
    pub dark: &'static str,
    /// 强调色之上的文字色（`#rrggbb`）
    pub on_accent: &'static str,
}

/// 内置配色方案。
///
/// 浅色与深色各取一个值，保证两种模式下强调色都有足够对比度。
pub const ACCENT_SCHEMES: &[AccentScheme] = &[
    AccentScheme {
        id: "blue",
        name_key: "theme.scheme.blue",
        light: "#1f6feb",
        dark: "#4c8dff",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "indigo",
        name_key: "theme.scheme.indigo",
        light: "#4f46e5",
        dark: "#818cf8",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "violet",
        name_key: "theme.scheme.violet",
        light: "#7c3aed",
        dark: "#a78bfa",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "magenta",
        name_key: "theme.scheme.magenta",
        light: "#c026d3",
        dark: "#e879f9",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "rose",
        name_key: "theme.scheme.rose",
        light: "#e11d48",
        dark: "#fb7185",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "orange",
        name_key: "theme.scheme.orange",
        light: "#c2410c",
        dark: "#fb923c",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "amber",
        name_key: "theme.scheme.amber",
        light: "#b45309",
        dark: "#fbbf24",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "green",
        name_key: "theme.scheme.green",
        light: "#15803d",
        dark: "#4ade80",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "teal",
        name_key: "theme.scheme.teal",
        light: "#0f766e",
        dark: "#2dd4bf",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "cyan",
        name_key: "theme.scheme.cyan",
        light: "#0e7490",
        dark: "#22d3ee",
        on_accent: "#ffffff",
    },
    AccentScheme {
        id: "slate",
        name_key: "theme.scheme.slate",
        light: "#334155",
        dark: "#94a3b8",
        on_accent: "#ffffff",
    },
];

/// 默认配色方案。
#[must_use]
pub fn default_scheme() -> &'static AccentScheme {
    scheme_by_id(DEFAULT_SCHEME_ID)
}

/// 按 id 查找配色方案；未知 id 回退到默认方案。
#[must_use]
pub fn scheme_by_id(id: &str) -> &'static AccentScheme {
    ACCENT_SCHEMES
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| {
            ACCENT_SCHEMES
                .iter()
                .find(|s| s.id == DEFAULT_SCHEME_ID)
                .expect("默认配色方案必须存在")
        })
}

/// 规范化十六进制颜色：仅接受 `#rrggbb`，大小写统一为小写。
#[must_use]
pub fn normalize_hex(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix('#')?;
    if body.len() != 6 || !body.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", body.to_ascii_lowercase()))
}

/// 规范化 `#rrggbb` 颜色并校验；失败返回 `None`。
fn parse_color(raw: &str) -> Option<String> {
    normalize_hex(raw)
}

/// 可导出的主题 token 集合。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeTokens {
    /// 格式版本
    pub schema_version: u32,
    /// 主题模式
    pub mode: ThemeMode,
    /// 配色方案 id
    pub accent_scheme: String,
    /// 自定义浅色强调色（`#rrggbb`）
    pub custom_accent_light: Option<String>,
    /// 自定义深色强调色（`#rrggbb`）
    pub custom_accent_dark: Option<String>,
    /// 圆角半径（0-32）
    pub corner_radius: u32,
    /// 阴影强度（0-100）
    pub shadow_strength: u32,
    /// 模糊强度（0-100）
    pub blur_strength: u32,
    /// 玻璃透明度（100-255）
    pub glass_transparency: u32,
    /// 字号缩放（80-150，单位百分比）
    pub text_scale_percent: u32,
    /// 间距密度（85-125，单位百分比）
    pub density_percent: u32,
    /// 启用动画
    pub animations_enabled: bool,
    /// 减少动态效果
    pub reduce_motion: bool,
}

impl Default for ThemeTokens {
    fn default() -> Self {
        let a = AppearanceSettings::default();
        Self {
            schema_version: THEME_SCHEMA_VERSION,
            mode: ThemeMode::Light,
            accent_scheme: DEFAULT_SCHEME_ID.to_string(),
            custom_accent_light: None,
            custom_accent_dark: None,
            corner_radius: a.corner_radius,
            shadow_strength: a.shadow_strength,
            blur_strength: a.blur_strength,
            glass_transparency: a.glass_transparency,
            text_scale_percent: 100,
            density_percent: 100,
            animations_enabled: a.animations_enabled,
            reduce_motion: a.reduce_motion,
        }
    }
}

impl ThemeTokens {
    /// 由当前外观配置构造。
    #[must_use]
    pub fn from_settings(mode: ThemeMode, a: &AppearanceSettings) -> Self {
        Self {
            schema_version: THEME_SCHEMA_VERSION,
            mode,
            accent_scheme: a.accent_scheme.clone(),
            custom_accent_light: a.custom_accent_light.clone(),
            custom_accent_dark: a.custom_accent_dark.clone(),
            corner_radius: a.corner_radius,
            shadow_strength: a.shadow_strength,
            blur_strength: a.blur_strength,
            glass_transparency: a.glass_transparency,
            text_scale_percent: a.text_scale_percent,
            density_percent: a.density_percent,
            animations_enabled: a.animations_enabled,
            reduce_motion: a.reduce_motion,
        }
    }

    /// 写回外观配置。
    pub fn apply_to(&self, a: &mut AppearanceSettings) {
        a.accent_scheme = self.accent_scheme.clone();
        a.custom_accent_light = self.custom_accent_light.clone();
        a.custom_accent_dark = self.custom_accent_dark.clone();
        a.corner_radius = self.corner_radius;
        a.shadow_strength = self.shadow_strength;
        a.blur_strength = self.blur_strength;
        a.glass_transparency = self.glass_transparency;
        a.text_scale_percent = self.text_scale_percent;
        a.density_percent = self.density_percent;
        a.animations_enabled = self.animations_enabled;
        a.reduce_motion = self.reduce_motion;
    }

    /// 当前生效的浅色强调色。
    #[must_use]
    pub fn accent_light(&self) -> String {
        self.custom_accent_light
            .as_deref()
            .and_then(parse_color)
            .unwrap_or_else(|| scheme_by_id(&self.accent_scheme).light.to_string())
    }

    /// 当前生效的深色强调色。
    #[must_use]
    pub fn accent_dark(&self) -> String {
        self.custom_accent_dark
            .as_deref()
            .and_then(parse_color)
            .unwrap_or_else(|| scheme_by_id(&self.accent_scheme).dark.to_string())
    }

    /// 强调色之上的文字色。
    #[must_use]
    pub fn on_accent(&self) -> String {
        scheme_by_id(&self.accent_scheme).on_accent.to_string()
    }

    /// 钳制数值并校验颜色，返回需要提示用户的修正项。
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();

        if self.schema_version != THEME_SCHEMA_VERSION {
            warnings.push(format!(
                "主题文件版本为 {}，当前支持 {}，已按当前版本解析",
                self.schema_version, THEME_SCHEMA_VERSION
            ));
            self.schema_version = THEME_SCHEMA_VERSION;
        }

        if ACCENT_SCHEMES.iter().all(|s| s.id != self.accent_scheme) {
            warnings.push(format!(
                "未知配色方案 `{}`，已回退为 `{DEFAULT_SCHEME_ID}`",
                self.accent_scheme
            ));
            self.accent_scheme = DEFAULT_SCHEME_ID.to_string();
        }

        for (field, value) in [
            ("custom_accent_light", &mut self.custom_accent_light),
            ("custom_accent_dark", &mut self.custom_accent_dark),
        ] {
            if let Some(raw) = value.clone() {
                match normalize_hex(&raw) {
                    Some(ok) => *value = Some(ok),
                    None => {
                        warnings.push(format!("`{field}` 不是合法的 #rrggbb 颜色，已忽略"));
                        *value = None;
                    }
                }
            }
        }

        for (field, value, min, max) in [
            ("corner_radius", &mut self.corner_radius, 0u32, 32u32),
            ("shadow_strength", &mut self.shadow_strength, 0, 100),
            ("blur_strength", &mut self.blur_strength, 0, 100),
            ("glass_transparency", &mut self.glass_transparency, 100, 255),
            ("text_scale_percent", &mut self.text_scale_percent, 80, 150),
            ("density_percent", &mut self.density_percent, 85, 125),
        ] {
            if *value < min || *value > max {
                let clamped = (*value).clamp(min, max);
                warnings.push(format!(
                    "`{field}` 超出范围 {min}-{max}，已钳制为 {clamped}"
                ));
                *value = clamped;
            }
        }

        warnings
    }

    /// 导出为格式化 JSON。
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// 由 JSON 导入。
    ///
    /// # Errors
    ///
    /// JSON 非法时返回 [`ErrorCode::InvalidJson`]。
    pub fn from_json(raw: &str) -> Result<Self, CoreError> {
        serde_json::from_str(raw).map_err(|e| {
            CoreError::coded(
                ErrorCode::InvalidJson,
                format!("主题文件不是合法 JSON: {e}"),
            )
        })
    }

    /// 导入并立即校验。
    ///
    /// # Errors
    ///
    /// 同 [`ThemeTokens::from_json`]。
    pub fn import(raw: &str) -> Result<(Self, Vec<String>), CoreError> {
        let mut tokens = Self::from_json(raw)?;
        let warnings = tokens.sanitize();
        Ok((tokens, warnings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_ids_are_unique() {
        let mut ids: Vec<&str> = ACCENT_SCHEMES.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "配色方案 id 必须唯一");
    }

    #[test]
    fn scheme_ids_are_non_empty_and_have_name_keys() {
        for s in ACCENT_SCHEMES {
            assert!(!s.id.is_empty());
            assert!(s.name_key.starts_with("theme.scheme."));
            assert!(!s.name_key.ends_with('.'));
        }
    }

    #[test]
    fn all_scheme_colors_are_valid_hex() {
        for s in ACCENT_SCHEMES {
            assert!(normalize_hex(s.light).is_some(), "{} light", s.id);
            assert!(normalize_hex(s.dark).is_some(), "{} dark", s.id);
            assert!(normalize_hex(s.on_accent).is_some(), "{} on_accent", s.id);
        }
    }

    #[test]
    fn default_scheme_exists_and_is_reachable() {
        assert_eq!(default_scheme().id, DEFAULT_SCHEME_ID);
        assert_eq!(scheme_by_id(DEFAULT_SCHEME_ID).id, DEFAULT_SCHEME_ID);
    }

    #[test]
    fn unknown_scheme_falls_back_without_error() {
        assert_eq!(scheme_by_id("no-such-scheme").id, DEFAULT_SCHEME_ID);
        assert_eq!(scheme_by_id("").id, DEFAULT_SCHEME_ID);
    }

    #[test]
    fn normalize_hex_accepts_only_six_digit_hash_form() {
        assert_eq!(normalize_hex("#1F6FEB").as_deref(), Some("#1f6feb"));
        assert_eq!(normalize_hex("  #1f6feb  ").as_deref(), Some("#1f6feb"));
        assert_eq!(normalize_hex("1f6feb"), None, "缺少 # 前缀");
        assert_eq!(normalize_hex("#fff"), None, "不支持三位缩写");
        assert_eq!(normalize_hex("#1f6fe"), None);
        assert_eq!(normalize_hex("#1f6feb0"), None);
        assert_eq!(normalize_hex("#gggggg"), None);
        assert_eq!(normalize_hex(""), None);
    }

    #[test]
    fn defaults_are_within_legal_ranges() {
        let mut t = ThemeTokens::default();
        assert!(t.sanitize().is_empty(), "默认值不应产生任何修正");
        assert_eq!(t.accent_scheme, DEFAULT_SCHEME_ID);
        assert_eq!(t.text_scale_percent, 100);
        assert_eq!(t.density_percent, 100);
    }

    #[test]
    fn sanitize_clamps_out_of_range_values() {
        let mut t = ThemeTokens {
            corner_radius: 999,
            shadow_strength: 500,
            blur_strength: 0,
            glass_transparency: 10,
            text_scale_percent: 500,
            density_percent: 10,
            ..ThemeTokens::default()
        };

        let warnings = t.sanitize();
        assert_eq!(t.corner_radius, 32);
        assert_eq!(t.shadow_strength, 100);
        assert_eq!(t.blur_strength, 0);
        assert_eq!(t.glass_transparency, 100);
        assert_eq!(t.text_scale_percent, 150);
        assert_eq!(t.density_percent, 85);
        assert_eq!(warnings.len(), 5, "每项越界都应提示");
    }

    #[test]
    fn sanitize_rejects_invalid_custom_colors() {
        let mut t = ThemeTokens {
            custom_accent_light: Some("not-a-color".to_string()),
            custom_accent_dark: Some("#ABCDEF".to_string()),
            ..ThemeTokens::default()
        };

        let warnings = t.sanitize();
        assert_eq!(t.custom_accent_light, None);
        assert_eq!(t.custom_accent_dark.as_deref(), Some("#abcdef"));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn sanitize_falls_back_for_unknown_scheme() {
        let mut t = ThemeTokens {
            accent_scheme: "holographic".to_string(),
            ..ThemeTokens::default()
        };
        let warnings = t.sanitize();
        assert_eq!(t.accent_scheme, DEFAULT_SCHEME_ID);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn sanitize_normalises_schema_version() {
        let mut t = ThemeTokens {
            schema_version: 99,
            ..ThemeTokens::default()
        };
        let warnings = t.sanitize();
        assert_eq!(t.schema_version, THEME_SCHEMA_VERSION);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn accent_resolution_prefers_custom_then_scheme() {
        let mut t = ThemeTokens::default();
        assert_eq!(t.accent_light(), default_scheme().light);

        t.accent_scheme = "green".to_string();
        assert_eq!(t.accent_light(), scheme_by_id("green").light);

        t.custom_accent_light = Some("#123456".to_string());
        assert_eq!(t.accent_light(), "#123456");
        // 深色未自定义，仍用方案值
        assert_eq!(t.accent_dark(), scheme_by_id("green").dark);
    }

    #[test]
    fn invalid_custom_color_falls_back_to_scheme_at_read_time() {
        let t = ThemeTokens {
            custom_accent_light: Some("bogus".to_string()),
            ..ThemeTokens::default()
        };
        assert_eq!(t.accent_light(), default_scheme().light);
    }

    #[test]
    fn json_round_trip_preserves_everything() {
        let t = ThemeTokens {
            mode: ThemeMode::Dark,
            accent_scheme: "teal".to_string(),
            custom_accent_light: Some("#0f766e".to_string()),
            corner_radius: 20,
            text_scale_percent: 115,
            density_percent: 90,
            animations_enabled: false,
            ..ThemeTokens::default()
        };

        let json = t.to_json_pretty();
        let back = ThemeTokens::from_json(&json).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn import_sanitises_and_reports_warnings() {
        let raw = r#"{
            "accent_scheme": "nope",
            "corner_radius": 900,
            "custom_accent_dark": "xyz",
            "text_scale_percent": 10
        }"#;
        let (t, warnings) = ThemeTokens::import(raw).unwrap();
        assert_eq!(t.accent_scheme, DEFAULT_SCHEME_ID);
        assert_eq!(t.corner_radius, 32);
        assert_eq!(t.custom_accent_dark, None);
        assert_eq!(t.text_scale_percent, 80);
        assert_eq!(warnings.len(), 4);
    }

    #[test]
    fn import_tolerates_missing_and_unknown_fields() {
        let raw = r#"{"accent_scheme": "rose", "unknown_field": 42}"#;
        let (t, warnings) = ThemeTokens::import(raw).unwrap();
        assert_eq!(t.accent_scheme, "rose");
        assert_eq!(t.corner_radius, ThemeTokens::default().corner_radius);
        assert!(warnings.is_empty());
    }

    #[test]
    fn import_rejects_malformed_json() {
        let err = ThemeTokens::import("{not json").unwrap_err();
        assert_eq!(err.code(), ErrorCode::InvalidJson);
    }

    #[test]
    fn apply_to_and_from_settings_round_trip() {
        let a = AppearanceSettings {
            accent_scheme: "violet".to_string(),
            text_scale_percent: 120,
            density_percent: 95,
            corner_radius: 24,
            ..AppearanceSettings::default()
        };

        let tokens = ThemeTokens::from_settings(ThemeMode::Dark, &a);
        let mut b = AppearanceSettings::default();
        tokens.apply_to(&mut b);

        assert_eq!(b.accent_scheme, "violet");
        assert_eq!(b.text_scale_percent, 120);
        assert_eq!(b.density_percent, 95);
        assert_eq!(b.corner_radius, 24);
    }

    #[test]
    fn exported_json_contains_schema_version() {
        let json = ThemeTokens::default().to_json_pretty();
        assert!(json.contains("schema_version"));
        assert!(json.contains(&THEME_SCHEMA_VERSION.to_string()));
    }
}
