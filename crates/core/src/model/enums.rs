//! 简单字符串枚举：排序、方向、时间范围、下载模式、主题、语言、日志级别、预览尺寸。
//!
//! 持久化编码与旧版 `settings.json` 保持双向兼容：
//!
//! - [`Sorting`] / [`Order`] / [`TopRange`] / [`DownloadMode`] 写 API 编码
//! - [`ThemeMode`] / [`PreviewSize`] 写中文显示文本（旧文件即为此格式）
//! - 读取时大小写与空白不敏感，并接受英文别名；未知值回退默认值

use serde::{Deserialize, Deserializer, Serialize, Serializer};

macro_rules! str_enum {
    (
        $(#[$doc:meta])*
        $name:ident,
        default = $default:ident,
        variants = {
            $(
                $(#[$vdoc:meta])*
                $variant:ident => $code:literal, keys = [$($key:literal),+ $(,)?]
            ),+ $(,)?
        }
    ) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $(
                $(#[$vdoc])*
                $variant,
            )+
        }

        impl $name {
            /// 全部变体，顺序即 UI 展示顺序。
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// 规范编码（持久化与 API 使用）。
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $code,)+
                }
            }

            /// 宽松解析：大小写与空白不敏感，接受全部别名；未知值返回 `None`。
            #[must_use]
            pub fn parse(raw: &str) -> Option<Self> {
                let key = raw.trim().to_ascii_lowercase();
                $(
                    if [$($key),+].contains(&key.as_str()) {
                        return Some(Self::$variant);
                    }
                )+
                None
            }

            /// 宽松解析，失败回退默认值。
            #[must_use]
            pub fn parse_lenient(raw: &str) -> Self {
                Self::parse(raw).unwrap_or_default()
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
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

str_enum! {
    /// `sorting` 参数。
    ///
    /// 官方文档收录 6 个值；[`Sorting::Hot`] 未出现在文档中，但实测服务端生效
    /// （结果集独立，`total` 与 `date_added` 完全不同），因此保留并标记为未文档化。
    Sorting,
    default = DateAdded,
    variants = {
        /// 相关度
        Relevance => "relevance", keys = ["relevance"],
        /// 随机。分页时必须回传 `meta.seed`，否则跨页结果会重复。
        Random => "random", keys = ["random"],
        /// 最新添加（API 默认）
        DateAdded => "date_added", keys = ["date_added", "dateadded", "date"],
        /// 浏览量
        Views => "views", keys = ["views", "view"],
        /// 收藏数
        Favorites => "favorites", keys = ["favorites", "favorite"],
        /// 排行榜。唯一使 `topRange` 生效的排序。
        Toplist => "toplist", keys = ["toplist", "top"],
        /// 热门。官方文档未收录，实测生效。
        Hot => "hot", keys = ["hot"],
    }
}

impl Sorting {
    /// 是否为官方文档未收录的值。UI 需据此给出提示。
    #[must_use]
    pub const fn is_undocumented(self) -> bool {
        matches!(self, Self::Hot)
    }

    /// 是否需要 `topRange` 参数。
    #[must_use]
    pub const fn uses_top_range(self) -> bool {
        matches!(self, Self::Toplist)
    }

    /// 是否需要 `seed` 参数以保证分页一致性。
    #[must_use]
    pub const fn uses_seed(self) -> bool {
        matches!(self, Self::Random)
    }
}

str_enum! {
    /// `order` 参数。
    ///
    /// 旧版实现完全未发送该参数，恒为 API 默认 `desc`；新实现显式发送。
    Order,
    default = Desc,
    variants = {
        /// 降序（API 默认）
        Desc => "desc", keys = ["desc", "descending"],
        /// 升序
        Asc => "asc", keys = ["asc", "ascending"],
    }
}

str_enum! {
    /// `topRange` 参数。
    ///
    /// 仅在 `sorting=toplist` 时有意义：实测在 `date_added` 下附加该参数后 `total` 不变，
    /// 即被静默忽略。API 默认 `1M`。
    TopRange,
    default = OneMonth,
    variants = {
        /// 1 天
        OneDay => "1d", keys = ["1d"],
        /// 3 天
        ThreeDays => "3d", keys = ["3d"],
        /// 1 周
        OneWeek => "1w", keys = ["1w"],
        /// 1 个月（API 默认）
        OneMonth => "1M", keys = ["1m", "1month"],
        /// 3 个月
        ThreeMonths => "3M", keys = ["3m", "3month"],
        /// 6 个月
        SixMonths => "6M", keys = ["6m", "6month"],
        /// 1 年
        OneYear => "1y", keys = ["1y", "1year"],
    }
}

str_enum! {
    /// 下载模式。
    ///
    /// 旧版三种模式生成的 URL 参数不一致（`latest` 与 `search` 丢失 `categories`/`purity`），
    /// 新实现统一携带完整筛选。默认 `latest` 与旧版 `loadSettings` 一致。
    DownloadMode,
    default = Latest,
    variants = {
        /// 最新壁纸
        Latest => "latest", keys = ["latest"],
        /// 按类别下载
        Category => "category", keys = ["category"],
        /// 按搜索词下载
        Search => "search", keys = ["search"],
    }
}

str_enum! {
    /// 主题模式。
    ///
    /// 持久化继续写中文字符串以兼容旧文件；内部枚举为 `Light`/`Dark`/`System`。
    /// 旧版 `SettingsManager` 曾强制回退 `浅色`，但该校验属死代码，运行时接受三值。
    ThemeMode,
    default = Light,
    variants = {
        /// 浅色
        Light => "浅色", keys = ["浅色", "light"],
        /// 深色
        Dark => "深色", keys = ["深色", "dark"],
        /// 跟随系统
        System => "自动", keys = ["自动", "system", "auto", "follow_system"],
    }
}

str_enum! {
    /// 界面语言。
    Language,
    default = ZhCn,
    variants = {
        /// 简体中文
        ZhCn => "zh_CN", keys = ["zh_cn", "zh", "zh-cn", "zh_hans"],
        /// English
        EnUs => "en_US", keys = ["en_us", "en", "en-us"],
    }
}

str_enum! {
    /// 日志级别。
    LogLevel,
    default = Info,
    variants = {
        /// TRACE
        Trace => "TRACE", keys = ["trace"],
        /// DEBUG
        Debug => "DEBUG", keys = ["debug"],
        /// INFO
        Info => "INFO", keys = ["info"],
        /// WARN
        Warn => "WARN", keys = ["warn", "warning"],
        /// ERROR
        Error => "ERROR", keys = ["error"],
    }
}

str_enum! {
    /// 预览缩略图尺寸。
    ///
    /// 持久化写旧版中文文本（含尺寸），读取时额外接受纯尺寸与英文别名。
    PreviewSize,
    default = Medium,
    variants = {
        /// 150x150
        Small => "小 (150x150)", keys = ["小 (150x150)", "小(150x150)", "small", "150x150"],
        /// 200x200（旧版默认）
        Medium => "中 (200x200)", keys = ["中 (200x200)", "中(200x200)", "medium", "200x200"],
        /// 300x300
        Large => "大 (300x300)", keys = ["大 (300x300)", "大(300x300)", "large", "300x300"],
    }
}

impl PreviewSize {
    /// 缩略图边长（像素）。
    #[must_use]
    pub const fn edge_px(self) -> u32 {
        match self {
            Self::Small => 150,
            Self::Medium => 200,
            Self::Large => 300,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_codes_match_legacy_combo_values() {
        // 与 main_window.py:2569-2575 的 currentData() 逐项一致
        let expected = [
            (Sorting::Relevance, "relevance"),
            (Sorting::Random, "random"),
            (Sorting::DateAdded, "date_added"),
            (Sorting::Views, "views"),
            (Sorting::Favorites, "favorites"),
            (Sorting::Toplist, "toplist"),
            (Sorting::Hot, "hot"),
        ];
        for (variant, code) in expected {
            assert_eq!(variant.as_str(), code);
            assert_eq!(Sorting::parse(code), Some(variant));
        }
        assert_eq!(Sorting::ALL.len(), 7);
    }

    #[test]
    fn sorting_default_is_date_added() {
        assert_eq!(Sorting::default(), Sorting::DateAdded);
        assert_eq!(Sorting::default().as_str(), "date_added");
    }

    #[test]
    fn only_hot_is_undocumented() {
        for s in Sorting::ALL {
            assert_eq!(s.is_undocumented(), *s == Sorting::Hot, "{s:?}");
        }
    }

    #[test]
    fn only_toplist_uses_top_range() {
        for s in Sorting::ALL {
            assert_eq!(s.uses_top_range(), *s == Sorting::Toplist, "{s:?}");
        }
    }

    #[test]
    fn only_random_uses_seed() {
        for s in Sorting::ALL {
            assert_eq!(s.uses_seed(), *s == Sorting::Random, "{s:?}");
        }
    }

    #[test]
    fn top_range_codes_are_case_sensitive_on_wire_but_lenient_on_parse() {
        // API 区分 1M（1 月）与 1y（1 年）；写出必须保持大写 M
        assert_eq!(TopRange::OneMonth.as_str(), "1M");
        assert_eq!(TopRange::ThreeMonths.as_str(), "3M");
        assert_eq!(TopRange::SixMonths.as_str(), "6M");
        // 读取容忍小写
        assert_eq!(TopRange::parse("1m"), Some(TopRange::OneMonth));
        assert_eq!(TopRange::parse("3M"), Some(TopRange::ThreeMonths));
        assert_eq!(TopRange::parse("1y"), Some(TopRange::OneYear));
        assert_eq!(TopRange::default(), TopRange::OneMonth);
        assert_eq!(TopRange::ALL.len(), 7);
    }

    #[test]
    fn order_default_matches_api_default() {
        assert_eq!(Order::default(), Order::Desc);
        assert_eq!(Order::Desc.as_str(), "desc");
        assert_eq!(Order::Asc.as_str(), "asc");
        assert_eq!(Order::parse("ASC"), Some(Order::Asc));
    }

    #[test]
    fn theme_round_trips_chinese_and_accepts_english() {
        assert_eq!(ThemeMode::default(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.as_str(), "浅色");
        assert_eq!(ThemeMode::Dark.as_str(), "深色");
        assert_eq!(ThemeMode::System.as_str(), "自动");
        for (raw, expected) in [
            ("浅色", ThemeMode::Light),
            ("深色", ThemeMode::Dark),
            ("自动", ThemeMode::System),
            ("light", ThemeMode::Light),
            ("dark", ThemeMode::Dark),
            ("system", ThemeMode::System),
            ("auto", ThemeMode::System),
        ] {
            assert_eq!(ThemeMode::parse(raw), Some(expected), "{raw}");
        }
    }

    #[test]
    fn theme_serialization_stays_chinese_for_legacy_compat() {
        let json = serde_json::to_string(&ThemeMode::System).unwrap();
        assert_eq!(json, "\"自动\"");
        let back: ThemeMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ThemeMode::System);
    }

    #[test]
    fn preview_size_round_trips_legacy_text() {
        assert_eq!(PreviewSize::default(), PreviewSize::Medium);
        assert_eq!(PreviewSize::default().as_str(), "中 (200x200)");
        assert_eq!(PreviewSize::default().edge_px(), 200);
        assert_eq!(PreviewSize::Small.edge_px(), 150);
        assert_eq!(PreviewSize::Large.edge_px(), 300);
        let back: PreviewSize = serde_json::from_str("\"中 (200x200)\"").unwrap();
        assert_eq!(back, PreviewSize::Medium);
        assert_eq!(PreviewSize::parse("300x300"), Some(PreviewSize::Large));
    }

    #[test]
    fn download_mode_matches_legacy_values() {
        assert_eq!(DownloadMode::default(), DownloadMode::Latest);
        for (raw, expected) in [
            ("latest", DownloadMode::Latest),
            ("category", DownloadMode::Category),
            ("search", DownloadMode::Search),
        ] {
            assert_eq!(DownloadMode::parse(raw), Some(expected));
        }
    }

    #[test]
    fn language_and_log_level_round_trip() {
        assert_eq!(Language::default(), Language::ZhCn);
        assert_eq!(Language::parse("en_US"), Some(Language::EnUs));
        assert_eq!(LogLevel::default(), LogLevel::Info);
        assert_eq!(LogLevel::parse("warning"), Some(LogLevel::Warn));
        assert_eq!(LogLevel::Warn.as_str(), "WARN");
    }

    #[test]
    fn unknown_values_fall_back_to_default() {
        assert_eq!(Sorting::parse_lenient("nope"), Sorting::DateAdded);
        assert_eq!(Order::parse_lenient(""), Order::Desc);
        assert_eq!(TopRange::parse_lenient("2w"), TopRange::OneMonth);
        assert_eq!(ThemeMode::parse_lenient("blue"), ThemeMode::Light);
        let back: Sorting = serde_json::from_str("\"nope\"").unwrap();
        assert_eq!(back, Sorting::default());
    }

    #[test]
    fn parse_is_whitespace_and_case_insensitive() {
        assert_eq!(Sorting::parse("  TOPLIST "), Some(Sorting::Toplist));
        assert_eq!(DownloadMode::parse("Search"), Some(DownloadMode::Search));
    }
}
