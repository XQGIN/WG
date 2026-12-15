//! 筛选器：分辨率、比例、颜色。
//!
//! 全部基于实测结论（见 `docs/phase0-compat-matrix.md` §5）：
//!
//! - `atleast` 生效（最小分辨率），`resolutions` 为精确分辨率
//! - `ratios` 接受**任意** `WxH` 并被真实遵守，因此不设固定枚举，仅提供预设组
//! - `colors` 仅接受官方 29 个十六进制值，且**不带 `#`**
//! - 未知或非法参数会被 API 静默忽略并返回 `200`，因此本模块在客户端强制校验

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{CoreError, ErrorCode};

/// 解析 `WxH` 形式（接受 `x`/`X`/`*` 分隔）。
fn parse_pair(raw: &str) -> Option<(u32, u32)> {
    let trimmed = raw.trim();
    let sep = trimmed
        .find(['x', 'X', '*'])
        .filter(|&i| i > 0 && i + 1 < trimmed.len())?;
    let (w, h) = trimmed.split_at(sep);
    let h = &h[1..];
    let width: u32 = w.trim().parse().ok()?;
    let height: u32 = h.trim().parse().ok()?;
    if width == 0 || height == 0 || width > 65_535 || height > 65_535 {
        return None;
    }
    Some((width, height))
}

/// 分辨率 `WxH`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Resolution {
    /// 宽度（像素）
    pub width: u32,
    /// 高度（像素）
    pub height: u32,
}

impl Resolution {
    /// 解析 `WxH`。非法格式返回 `None`。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        parse_pair(raw).map(|(width, height)| Self { width, height })
    }

    /// API 编码，恒为小写 `x` 分隔。
    #[must_use]
    pub fn to_api(self) -> String {
        format!("{}x{}", self.width, self.height)
    }
}

impl fmt::Display for Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_api())
    }
}

impl Serialize for Resolution {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_api())
    }
}

impl<'de> Deserialize<'de> for Resolution {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| {
            serde::de::Error::custom(format!("invalid resolution (expected WxH): {raw}"))
        })
    }
}

/// 宽高比 `WxH`。实测任意值均被服务端遵守。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ratio {
    /// 横向分量
    pub width: u32,
    /// 纵向分量
    pub height: u32,
}

impl Ratio {
    /// 解析 `WxH`。非法格式返回 `None`。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        parse_pair(raw).map(|(width, height)| Self { width, height })
    }

    /// API 编码，恒为小写 `x` 分隔。
    #[must_use]
    pub fn to_api(self) -> String {
        format!("{}x{}", self.width, self.height)
    }

    /// 浮点比值，用于本地校验与展示。
    #[must_use]
    pub fn as_f64(self) -> f64 {
        f64::from(self.width) / f64::from(self.height)
    }
}

impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_api())
    }
}

impl Serialize for Ratio {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_api())
    }
}

impl<'de> Deserialize<'de> for Ratio {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid ratio (expected WxH): {raw}")))
    }
}

/// 分辨率筛选模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ResolutionMode {
    /// 不筛选（省略参数）
    #[default]
    Any,
    /// 最小分辨率，映射 `atleast`
    AtLeast,
    /// 精确分辨率，映射 `resolutions`
    Exact,
}

impl ResolutionMode {
    /// 规范编码。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::AtLeast => "atleast",
            Self::Exact => "exact",
        }
    }

    /// 宽松解析。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "any" | "none" | "" => Some(Self::Any),
            "atleast" | "min" => Some(Self::AtLeast),
            "exact" | "resolutions" => Some(Self::Exact),
            _ => None,
        }
    }
}

/// 分辨率筛选。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolutionFilter {
    /// 筛选模式
    pub mode: ResolutionMode,
    /// 分辨率列表。`Any` 时应为空；`AtLeast` 取首个；`Exact` 取全部。
    pub values: Vec<Resolution>,
}

impl ResolutionFilter {
    /// 不筛选。
    #[must_use]
    pub fn any() -> Self {
        Self::default()
    }

    /// 最小分辨率。
    #[must_use]
    pub fn at_least(resolution: Resolution) -> Self {
        Self {
            mode: ResolutionMode::AtLeast,
            values: vec![resolution],
        }
    }

    /// 精确分辨率。
    #[must_use]
    pub fn exact(values: Vec<Resolution>) -> Self {
        Self {
            mode: ResolutionMode::Exact,
            values,
        }
    }

    /// 是否不筛选。
    #[must_use]
    pub fn is_any(&self) -> bool {
        self.mode == ResolutionMode::Any || self.values.is_empty()
    }

    /// 校验模式与取值的一致性。
    ///
    /// # Errors
    ///
    /// 模式为 `AtLeast` 但取值数量不为 1，或模式为 `Exact` 但取值为空时返回
    /// [`ErrorCode::InvalidResolution`]。
    pub fn validate(&self) -> Result<(), CoreError> {
        match self.mode {
            ResolutionMode::Any => Ok(()),
            ResolutionMode::AtLeast => {
                if self.values.len() == 1 {
                    Ok(())
                } else {
                    Err(CoreError::validation(ErrorCode::InvalidResolution))
                }
            }
            ResolutionMode::Exact => {
                if self.values.is_empty() {
                    Err(CoreError::validation(ErrorCode::InvalidResolution))
                } else {
                    Ok(())
                }
            }
        }
    }
}

#[derive(Serialize)]
struct ResolutionFilterOut<'a> {
    mode: &'a str,
    values: &'a [Resolution],
}

#[derive(Deserialize)]
struct ResolutionFilterIn {
    #[serde(default)]
    mode: String,
    #[serde(default)]
    values: Vec<Resolution>,
}

impl Serialize for ResolutionFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        ResolutionFilterOut {
            mode: self.mode.as_str(),
            values: &self.values,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ResolutionFilter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = ResolutionFilterIn::deserialize(deserializer)?;
        Ok(Self {
            mode: ResolutionMode::parse(&raw.mode).unwrap_or_default(),
            values: raw.values,
        })
    }
}

/// 比例预设。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RatioPreset {
    /// 不筛选（省略参数）
    #[default]
    Any,
    /// 横向
    Landscape,
    /// 纵向
    Portrait,
    /// 正方形
    Square,
    /// 自定义
    Custom,
}

impl RatioPreset {
    /// 规范编码，用于新增的 `wallpaper_ratio_code` 键。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Landscape => "landscape",
            Self::Portrait => "portrait",
            Self::Square => "square",
            Self::Custom => "custom",
        }
    }

    /// 宽松解析：接受规范编码与旧版中文显示文本。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "any" | "all" | "none" | "" | "全部" => Some(Self::Any),
            "landscape" | "横向壁纸" | "横向" => Some(Self::Landscape),
            "portrait" | "纵向壁纸" | "纵向" => Some(Self::Portrait),
            "square" | "正方形壁纸" | "正方形" => Some(Self::Square),
            "custom" | "自定义比例" | "自定义" => Some(Self::Custom),
            _ => None,
        }
    }

    /// 预设对应的比例列表。
    ///
    /// 取值与旧版 `main_window.py:3029-3036` 逐字符一致，保证 URL 不变。
    #[must_use]
    pub fn preset_ratios(self) -> Vec<Ratio> {
        let raw: &[&str] = match self {
            Self::Any | Self::Custom => &[],
            Self::Landscape => &["16x9", "32x9", "21x9"],
            Self::Portrait => &["9x16", "9x18"],
            Self::Square => &["1x1"],
        };
        raw.iter()
            .filter_map(|s| Ratio::parse(s))
            .collect::<Vec<_>>()
    }
}

/// 比例筛选。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RatioFilter {
    /// 预设
    pub preset: RatioPreset,
    /// 自定义比例列表，仅在 `preset == Custom` 时生效。
    pub custom: Vec<Ratio>,
}

impl RatioFilter {
    /// 不筛选。
    #[must_use]
    pub fn any() -> Self {
        Self::default()
    }

    /// 由预设构造。
    #[must_use]
    pub fn from_preset(preset: RatioPreset) -> Self {
        Self {
            preset,
            custom: Vec::new(),
        }
    }

    /// 由旧版中文显示文本构造。
    #[must_use]
    pub fn from_legacy_text(raw: &str) -> Self {
        Self::from_preset(RatioPreset::parse(raw).unwrap_or_default())
    }

    /// 自定义比例。
    #[must_use]
    pub fn custom(ratios: Vec<Ratio>) -> Self {
        Self {
            preset: RatioPreset::Custom,
            custom: ratios,
        }
    }

    /// 是否不筛选。
    #[must_use]
    pub fn is_any(&self) -> bool {
        self.api_values().is_empty()
    }

    /// 实际参与 API 调用的比例列表。
    #[must_use]
    pub fn api_values(&self) -> Vec<Ratio> {
        match self.preset {
            RatioPreset::Custom => self.custom.clone(),
            other => other.preset_ratios(),
        }
    }

    /// 校验自定义比例。
    ///
    /// # Errors
    ///
    /// `preset == Custom` 但列表为空时返回 [`ErrorCode::InvalidRatio`]。
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.preset == RatioPreset::Custom && self.custom.is_empty() {
            return Err(CoreError::validation(ErrorCode::InvalidRatio));
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct RatioFilterOut<'a> {
    code: &'a str,
    custom: &'a [Ratio],
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RatioFilterIn {
    /// 旧版 `wallpaper_ratio` 中文文本
    Legacy(String),
    /// 新版结构
    Full {
        #[serde(default)]
        code: String,
        #[serde(default)]
        custom: Vec<Ratio>,
    },
}

impl Serialize for RatioFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        RatioFilterOut {
            code: self.preset.as_str(),
            custom: &self.custom,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RatioFilter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match RatioFilterIn::deserialize(deserializer)? {
            RatioFilterIn::Legacy(text) => Self::from_legacy_text(&text),
            RatioFilterIn::Full { code, custom } => Self {
                preset: RatioPreset::parse(&code).unwrap_or_default(),
                custom,
            },
        })
    }
}

/// 官方色板中的颜色。值不带 `#`。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Color(String);

impl Color {
    /// 官方文档列出的全部 29 个允许值（不带 `#`）。
    pub const ALLOWED: &'static [&'static str] = &[
        "660000", "990000", "cc0000", "cc3333", "ea4c88", "993399", "663399", "333399", "0066cc",
        "0099cc", "66cccc", "77cc33", "669900", "336600", "666600", "999900", "cccc33", "ffff00",
        "ffcc33", "ff9900", "ff6600", "cc6633", "996633", "663300", "000000", "999999", "cccccc",
        "ffffff", "424153",
    ];

    /// 解析并校验。接受带 `#` 的输入，输出统一为不带 `#` 的小写形式。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().trim_start_matches('#').to_ascii_lowercase();
        Self::ALLOWED
            .iter()
            .any(|allowed| *allowed == normalized)
            .then_some(Self(normalized))
    }

    /// API 编码（不带 `#`）。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 本地化键。`locales` 中缺失时回退为十六进制值本身。
    #[must_use]
    pub fn i18n_key(&self) -> String {
        format!("color.{}", self.0)
    }

    /// 全部颜色。
    #[must_use]
    pub fn all() -> Vec<Self> {
        Self::ALLOWED
            .iter()
            .map(|s| Self((*s).to_string()))
            .collect()
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| {
            serde::de::Error::custom(format!("color not in official palette: {raw}"))
        })
    }
}

/// 颜色筛选。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColorFilter {
    /// 颜色列表。空表示不筛选。
    pub colors: Vec<Color>,
}

impl ColorFilter {
    /// 不筛选。
    #[must_use]
    pub fn any() -> Self {
        Self::default()
    }

    /// 是否不筛选。
    #[must_use]
    pub fn is_any(&self) -> bool {
        self.colors.is_empty()
    }
}

impl Serialize for ColorFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.colors.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ColorFilter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Vec::<Color>::deserialize(deserializer)?;
        Ok(Self { colors: raw })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_parses_and_renders() {
        let r = Resolution::parse("1920x1080").unwrap();
        assert_eq!((r.width, r.height), (1920, 1080));
        assert_eq!(r.to_api(), "1920x1080");
        // 容忍大写与星号分隔
        assert_eq!(Resolution::parse("1920X1080").unwrap(), r);
        assert_eq!(Resolution::parse("1920*1080").unwrap(), r);
        assert_eq!(Resolution::parse("  1920 x 1080 ").unwrap(), r);
    }

    #[test]
    fn resolution_rejects_malformed_input() {
        for bad in [
            "",
            "1920",
            "x1080",
            "1920x",
            "0x1080",
            "1920x0",
            "-1x1080",
            "axb",
            "1920x1080x5",
            "99999x1080",
        ] {
            assert!(Resolution::parse(bad).is_none(), "should reject {bad:?}");
        }
    }

    #[test]
    fn ratio_presets_match_legacy_strings_exactly() {
        // main_window.py:3029-3034
        let landscape: Vec<String> = RatioPreset::Landscape
            .preset_ratios()
            .iter()
            .map(|r| r.to_api())
            .collect();
        assert_eq!(landscape, ["16x9", "32x9", "21x9"]);

        let portrait: Vec<String> = RatioPreset::Portrait
            .preset_ratios()
            .iter()
            .map(|r| r.to_api())
            .collect();
        assert_eq!(portrait, ["9x16", "9x18"]);

        let square: Vec<String> = RatioPreset::Square
            .preset_ratios()
            .iter()
            .map(|r| r.to_api())
            .collect();
        assert_eq!(square, ["1x1"]);
    }

    #[test]
    fn any_and_custom_presets_have_no_preset_ratios() {
        assert!(RatioPreset::Any.preset_ratios().is_empty());
        assert!(RatioPreset::Custom.preset_ratios().is_empty());
        assert!(RatioFilter::any().is_any());
    }

    #[test]
    fn legacy_ratio_text_maps_to_presets() {
        for (text, preset) in [
            ("全部", RatioPreset::Any),
            ("横向壁纸", RatioPreset::Landscape),
            ("纵向壁纸", RatioPreset::Portrait),
            ("正方形壁纸", RatioPreset::Square),
            ("自定义比例", RatioPreset::Custom),
        ] {
            assert_eq!(RatioFilter::from_legacy_text(text).preset, preset, "{text}");
        }
        assert_eq!(
            RatioFilter::from_legacy_text("乱码").preset,
            RatioPreset::Any
        );
    }

    #[test]
    fn custom_ratio_uses_custom_values() {
        let filter = RatioFilter::custom(vec![
            Ratio::parse("16x9").unwrap(),
            Ratio::parse("9x16").unwrap(),
        ]);
        assert!(!filter.is_any());
        let values: Vec<String> = filter.api_values().iter().map(|r| r.to_api()).collect();
        assert_eq!(values, ["16x9", "9x16"]);
    }

    #[test]
    fn custom_ratio_requires_at_least_one_value() {
        let empty = RatioFilter::custom(Vec::new());
        assert!(empty.validate().is_err());
        assert_eq!(
            empty.validate().unwrap_err().code(),
            ErrorCode::InvalidRatio
        );
        let ok = RatioFilter::custom(vec![Ratio::parse("1x1").unwrap()]);
        assert!(ok.validate().is_ok());
    }

    #[test]
    fn ratio_filter_deserializes_legacy_string() {
        let back: RatioFilter = serde_json::from_str("\"横向壁纸\"").unwrap();
        assert_eq!(back.preset, RatioPreset::Landscape);
    }

    #[test]
    fn ratio_filter_round_trips_structured_form() {
        let filter = RatioFilter::custom(vec![Ratio::parse("21x9").unwrap()]);
        let json = serde_json::to_string(&filter).unwrap();
        let back: RatioFilter = serde_json::from_str(&json).unwrap();
        assert_eq!(back, filter);
    }

    #[test]
    fn resolution_filter_validation() {
        assert!(ResolutionFilter::any().validate().is_ok());
        let at_least = ResolutionFilter::at_least(Resolution::parse("1920x1080").unwrap());
        assert!(at_least.validate().is_ok());
        assert!(!at_least.is_any());

        let bad_at_least = ResolutionFilter {
            mode: ResolutionMode::AtLeast,
            values: vec![
                Resolution::parse("1920x1080").unwrap(),
                Resolution::parse("2560x1440").unwrap(),
            ],
        };
        assert_eq!(
            bad_at_least.validate().unwrap_err().code(),
            ErrorCode::InvalidResolution
        );

        let bad_exact = ResolutionFilter {
            mode: ResolutionMode::Exact,
            values: Vec::new(),
        };
        assert!(bad_exact.validate().is_err());
    }

    #[test]
    fn resolution_filter_round_trip() {
        let filter = ResolutionFilter::exact(vec![Resolution::parse("3840x2160").unwrap()]);
        let json = serde_json::to_string(&filter).unwrap();
        let back: ResolutionFilter = serde_json::from_str(&json).unwrap();
        assert_eq!(back, filter);
    }

    #[test]
    fn color_palette_has_exactly_29_official_values() {
        assert_eq!(Color::ALLOWED.len(), 29);
        assert_eq!(Color::all().len(), 29);
        // 抽查文档首尾与中间值
        assert_eq!(Color::ALLOWED[0], "660000");
        assert_eq!(Color::ALLOWED[28], "424153");
        assert!(Color::ALLOWED.contains(&"ffffff"));
    }

    #[test]
    fn color_parse_normalizes_hash_and_case() {
        let c = Color::parse("#FFFFFF").unwrap();
        assert_eq!(c.as_str(), "ffffff");
        assert_eq!(Color::parse(" 660000 ").unwrap().as_str(), "660000");
        assert_eq!(c.i18n_key(), "color.ffffff");
    }

    #[test]
    fn color_rejects_values_outside_official_palette() {
        for bad in ["", "123456", "fff", "gggggg", "#000001"] {
            assert!(Color::parse(bad).is_none(), "should reject {bad:?}");
        }
        // 纯十六进制但不在色板内
        assert!(Color::parse("abcdef").is_none());
    }

    #[test]
    fn color_tolerates_surrounding_whitespace() {
        // 与 Resolution/Ratio 一致：首尾空白被去除
        assert_eq!(Color::parse(" ffffff ").unwrap().as_str(), "ffffff");
    }

    #[test]
    fn color_filter_round_trip() {
        let filter = ColorFilter {
            colors: vec![Color::parse("660000").unwrap()],
        };
        let json = serde_json::to_string(&filter).unwrap();
        assert_eq!(json, "[\"660000\"]");
        let back: ColorFilter = serde_json::from_str(&json).unwrap();
        assert_eq!(back, filter);
        assert!(ColorFilter::any().is_any());
    }

    #[test]
    fn ratio_as_f64_is_correct() {
        let r = Ratio::parse("16x9").unwrap();
        assert!((r.as_f64() - 16.0 / 9.0).abs() < 1e-9);
    }
}
