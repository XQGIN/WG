//! 类别与纯度的三位位掩码。
//!
//! Wallhaven API 使用三位开关值：第一位、第二位、第三位各代表一个维度，`1` 为开启。
//!
//! - `categories`：General / Anime / People，默认 `111`
//! - `purity`：SFW / Sketchy / NSFW，默认 `100`
//!
//! 实测该参数被服务端严格遵守；`000` 会被 API 接受但语义无意义，因此本模块提供
//! [`CategorySet::is_empty`] / [`PuritySet::is_empty`] 供上层拦截。

use serde::{Deserialize, Deserializer, Serialize, Serializer};

const MASK: u8 = 0b111;

/// 解析三位开关值，例如 `"101"`。长度或字符不合法时返回 `None`。
fn parse_code(raw: &str) -> Option<u8> {
    if raw.len() != 3 || !raw.bytes().all(|b| b == b'0' || b == b'1') {
        return None;
    }
    u8::from_str_radix(raw, 2).ok().map(|v| v & MASK)
}

/// 渲染为三位开关值，例如 `0b101` -> `"101"`。
fn render_code(bits: u8) -> String {
    format!("{bits:03b}")
}

macro_rules! bitmask {
    (
        $(#[$doc:meta])*
        $name:ident,
        default = $default:expr,
        flags = { $($flag:ident = $bit:expr),+ $(,)? },
        legacy = { $($legacy:literal => $legacy_bits:expr),+ $(,)? }
    ) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(u8);

        impl $name {
            $(
                /// 单个维度的位标志。
                pub const $flag: u8 = $bit;
            )+

            /// 全部关闭（`000`）。
            #[must_use]
            pub const fn empty() -> Self {
                Self(0)
            }

            /// 全部开启（`111`）。
            #[must_use]
            pub const fn all() -> Self {
                Self(MASK)
            }

            /// 由原始位构造，溢出位被丢弃。
            #[must_use]
            pub const fn from_bits(bits: u8) -> Self {
                Self(bits & MASK)
            }

            /// 原始位。
            #[must_use]
            pub const fn bits(self) -> u8 {
                self.0
            }

            /// 是否全部关闭。该状态下 API 调用无意义，上层必须拦截。
            #[must_use]
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }

            /// 是否包含指定维度。
            #[must_use]
            pub const fn has(self, flag: u8) -> bool {
                self.0 & flag != 0
            }

            /// 开启指定维度。
            #[must_use]
            pub const fn with(self, flag: u8) -> Self {
                Self((self.0 | flag) & MASK)
            }

            /// 关闭指定维度。
            #[must_use]
            pub const fn without(self, flag: u8) -> Self {
                Self(self.0 & !flag & MASK)
            }

            /// 切换指定维度。
            #[must_use]
            pub const fn toggled(self, flag: u8) -> Self {
                Self((self.0 ^ flag) & MASK)
            }

            /// API 编码，恒为三位字符串。
            #[must_use]
            pub fn to_api_code(self) -> String {
                render_code(self.0)
            }

            /// 由 API 编码解析。
            #[must_use]
            pub fn from_api_code(raw: &str) -> Option<Self> {
                parse_code(raw.trim()).map(Self)
            }

            /// 由旧版 `settings.json` 的单值名称解析。
            #[must_use]
            pub fn from_legacy_name(raw: &str) -> Option<Self> {
                let key = raw.trim().to_ascii_lowercase();
                Some(match key.as_str() {
                    $($legacy => Self::from_bits($legacy_bits),)+
                    _ => return None,
                })
            }

            /// 宽松解析：依次尝试 API 编码与旧版名称，失败回退默认值。
            #[must_use]
            pub fn parse_lenient(raw: &str) -> Self {
                Self::from_api_code(raw)
                    .or_else(|| Self::from_legacy_name(raw))
                    .unwrap_or_default()
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::from_bits($default)
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.to_api_code())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.to_api_code())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.to_api_code())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = String::deserialize(deserializer)?;
                Ok(Self::parse_lenient(&raw))
            }
        }
    };
}

bitmask! {
    /// `categories` 位掩码：General / Anime / People。
    ///
    /// 默认 `111`（全部开启），与 API 默认值一致。
    CategorySet,
    default = 0b111,
    flags = {
        GENERAL = 0b100,
        ANIME = 0b010,
        PEOPLE = 0b001,
    },
    legacy = {
        "all" => 0b111,
        "general" => 0b100,
        "anime" => 0b010,
        "people" => 0b001,
        "ga" => 0b110,
        "gp" => 0b101,
        "ap" => 0b011,
    }
}

bitmask! {
    /// `purity` 位掩码：SFW / Sketchy / NSFW。
    ///
    /// 默认 `100`（仅 SFW），与 API 默认值一致。开启 [`PuritySet::NSFW`] 需要有效 API Key，
    /// 否则服务端返回 `401`。
    PuritySet,
    default = 0b100,
    flags = {
        SFW = 0b100,
        SKETCHY = 0b010,
        NSFW = 0b001,
    },
    legacy = {
        "all" => 0b111,
        "sfw" => 0b100,
        "sketchy" => 0b010,
        "nsfw" => 0b001,
        "ws" => 0b110,
        "wn" => 0b101,
        "sn" => 0b011,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_defaults_match_api_default() {
        assert_eq!(CategorySet::default().to_api_code(), "111");
        assert_eq!(PuritySet::default().to_api_code(), "100");
    }

    #[test]
    fn category_api_codes_cover_all_eight_combinations() {
        let expected = [
            (0b000, "000"),
            (0b001, "001"),
            (0b010, "010"),
            (0b011, "011"),
            (0b100, "100"),
            (0b101, "101"),
            (0b110, "110"),
            (0b111, "111"),
        ];
        for (bits, code) in expected {
            assert_eq!(CategorySet::from_bits(bits).to_api_code(), code);
            assert_eq!(PuritySet::from_bits(bits).to_api_code(), code);
            assert_eq!(CategorySet::from_api_code(code).unwrap().bits(), bits);
            assert_eq!(PuritySet::from_api_code(code).unwrap().bits(), bits);
        }
    }

    #[test]
    fn legacy_category_names_match_legacy_mapping() {
        // 与 main_window.py:3044-3051 的映射逐项一致
        assert_eq!(CategorySet::from_legacy_name("all").unwrap().bits(), 0b111);
        assert_eq!(
            CategorySet::from_legacy_name("general").unwrap().bits(),
            0b100
        );
        assert_eq!(
            CategorySet::from_legacy_name("anime").unwrap().bits(),
            0b010
        );
        assert_eq!(
            CategorySet::from_legacy_name("people").unwrap().bits(),
            0b001
        );
        assert_eq!(CategorySet::from_legacy_name("ga").unwrap().bits(), 0b110);
        assert_eq!(CategorySet::from_legacy_name("gp").unwrap().bits(), 0b101);
    }

    #[test]
    fn legacy_purity_names_match_legacy_mapping() {
        // 与 main_window.py:3054-3062 的映射逐项一致
        assert_eq!(PuritySet::from_legacy_name("sfw").unwrap().bits(), 0b100);
        assert_eq!(
            PuritySet::from_legacy_name("sketchy").unwrap().bits(),
            0b010
        );
        assert_eq!(PuritySet::from_legacy_name("nsfw").unwrap().bits(), 0b001);
        assert_eq!(PuritySet::from_legacy_name("ws").unwrap().bits(), 0b110);
        assert_eq!(PuritySet::from_legacy_name("wn").unwrap().bits(), 0b101);
        assert_eq!(PuritySet::from_legacy_name("sn").unwrap().bits(), 0b011);
        assert_eq!(PuritySet::from_legacy_name("all").unwrap().bits(), 0b111);
    }

    #[test]
    fn from_bits_masks_overflow() {
        assert_eq!(CategorySet::from_bits(0b1_0000).bits(), 0);
        assert_eq!(CategorySet::from_bits(0b1_0101).bits(), 0b101);
    }

    #[test]
    fn with_without_toggled_are_consistent() {
        let base = CategorySet::empty();
        assert!(base.is_empty());
        let one = base.with(CategorySet::ANIME);
        assert!(one.has(CategorySet::ANIME));
        assert!(!one.has(CategorySet::GENERAL));
        assert_eq!(one.without(CategorySet::ANIME), base);
        assert_eq!(one.toggled(CategorySet::ANIME), base);
        assert_eq!(one.toggled(CategorySet::PEOPLE).bits(), 0b011);
    }

    #[test]
    fn all_enables_every_flag() {
        let all = CategorySet::all();
        assert!(all.has(CategorySet::GENERAL));
        assert!(all.has(CategorySet::ANIME));
        assert!(all.has(CategorySet::PEOPLE));
        assert!(!all.is_empty());
    }

    #[test]
    fn invalid_api_codes_are_rejected() {
        for bad in ["", "1", "11", "1111", "112", "abc", "1 1", "-11"] {
            assert!(
                CategorySet::from_api_code(bad).is_none(),
                "should reject {bad:?}"
            );
            assert!(
                PuritySet::from_api_code(bad).is_none(),
                "should reject {bad:?}"
            );
        }
    }

    #[test]
    fn lenient_parse_falls_back_to_default() {
        assert_eq!(
            CategorySet::parse_lenient("garbage"),
            CategorySet::default()
        );
        assert_eq!(PuritySet::parse_lenient(""), PuritySet::default());
        // 接受带空白与大小写差异
        assert_eq!(CategorySet::parse_lenient("  ANIME ").bits(), 0b010);
    }

    #[test]
    fn serde_round_trip_uses_api_code() {
        let set = CategorySet::from_bits(0b101);
        let json = serde_json::to_string(&set).unwrap();
        assert_eq!(json, "\"101\"");
        let back: CategorySet = serde_json::from_str(&json).unwrap();
        assert_eq!(back, set);
    }

    #[test]
    fn serde_accepts_legacy_names() {
        let back: CategorySet = serde_json::from_str("\"people\"").unwrap();
        assert_eq!(back.bits(), 0b001);
        let back: PuritySet = serde_json::from_str("\"nsfw\"").unwrap();
        assert_eq!(back.bits(), 0b001);
    }

    #[test]
    fn serde_falls_back_on_unknown_value() {
        let back: CategorySet = serde_json::from_str("\"nonsense\"").unwrap();
        assert_eq!(back, CategorySet::default());
    }
}
