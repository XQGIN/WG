//! 配置模型、默认值、设置项规格表与持久化。
//!
//! ## 文件策略
//!
//! 旧版 `settings.json` **只读**。新版写入独立的 [`SETTINGS_FILE`]，因此迁移过程不会
//! 覆盖或破坏用户的旧文件：
//!
//! ```text
//! <dir>/
//!   settings.json          # 旧版，只读，永不改写
//!   settings.v2.json       # 新版，读写
//!   .migration_backup/     # 迁移与重置前的备份
//! ```
//!
//! ## 兼容要点
//!
//! - 新增 [`SCHEMA_VERSION`]；读到旧文件时走 [`migrate`]。
//! - 所有字段带默认值填充，缺失字段自动补齐。
//! - 数值项按 [`SETTINGS`] 的范围钳制，越界不报错、不丢配置。
//! - [`ApiKey`] 的 `Debug`/`Display` 恒为脱敏输出。

pub mod migrate;
pub mod secret;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, ErrorCode};
use crate::model::bits::{CategorySet, PuritySet};
use crate::model::enums::{
    DownloadMode, Language, LogLevel, Order, PreviewSize, Sorting, ThemeMode, TopRange,
};
use crate::model::filters::{ColorFilter, RatioFilter, ResolutionFilter};
use crate::model::query::SearchQuery;

pub use secret::ApiKey;

/// 当前配置结构版本。
pub const SCHEMA_VERSION: u32 = 2;

/// 新版配置文件名。
pub const SETTINGS_FILE: &str = "settings.v2.json";

/// 旧版配置文件名。**只读**。
pub const LEGACY_SETTINGS_FILE: &str = "settings.json";

/// 备份目录名。
pub const BACKUP_DIR: &str = ".migration_backup";

/// 并发数范围。
pub const CONCURRENCY_RANGE: (u32, u32) = (1, 10);
/// 超时秒数范围。
pub const TIMEOUT_RANGE: (u32, u32) = (5, 300);
/// 重试次数范围。
pub const RETRY_RANGE: (u32, u32) = (0, 10);
/// 预览每页条数范围。
pub const PREVIEW_PAGE_SIZE_RANGE: (u32, u32) = (1, 100);
/// 玻璃透明度范围（alpha）。
pub const GLASS_TRANSPARENCY_RANGE: (u32, u32) = (100, 255);
/// 圆角半径范围（像素）。
pub const CORNER_RADIUS_RANGE: (u32, u32) = (0, 32);
/// 阴影强度范围（百分比）。
pub const SHADOW_RANGE: (u32, u32) = (0, 100);
/// 模糊强度范围（百分比）。
pub const BLUR_RANGE: (u32, u32) = (0, 100);
/// 字号缩放范围（百分比）。
pub const TEXT_SCALE_RANGE: (u32, u32) = (80, 150);
/// 间距密度范围（百分比）。
pub const DENSITY_RANGE: (u32, u32) = (85, 125);
/// 背景压暗范围（百分比）。压暗越重，玻璃上的文字越易读。
pub const BACKDROP_DIM_RANGE: (u32, u32) = (0, 90);
/// 起始页范围。
pub const START_PAGE_RANGE: (u32, u32) = (1, 999_999);
/// 页数范围。
pub const PAGE_COUNT_RANGE: (u32, u32) = (1, 999_999);

/// 设置项分组，对应设置界面的左侧导航。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingGroup {
    /// 常规
    General,
    /// 下载
    Download,
    /// 外观
    Appearance,
    /// 高级
    Advanced,
}

impl SettingGroup {
    /// 本地化键。
    #[must_use]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::General => "settings.group.general",
            Self::Download => "settings.group.download",
            Self::Appearance => "settings.group.appearance",
            Self::Advanced => "settings.group.advanced",
        }
    }
}

/// 设置项值类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingKind {
    /// 布尔开关
    Bool,
    /// 整数（带范围）
    Int,
    /// 枚举（带固定取值）
    Enum,
    /// 自由文本
    Text,
    /// 本地路径
    Path,
    /// 敏感文本（密码框）
    Secret,
}

/// 单个设置项的规格。每个设置项都有唯一 key、类型、范围、默认值与本地化键。
#[derive(Debug, Clone, Copy)]
pub struct SettingSpec {
    /// 唯一键，点分路径，与持久化结构一致
    pub key: &'static str,
    /// 值类型
    pub kind: SettingKind,
    /// 数值范围；非数值项为 `None`
    pub range: Option<(u32, u32)>,
    /// 默认值的可读表示
    pub default_repr: &'static str,
    /// 所属分组
    pub group: SettingGroup,
}

impl SettingSpec {
    /// 标题的本地化键，由 `key` 派生，保证与持久化结构不会漂移。
    #[must_use]
    pub fn i18n_key(&self) -> String {
        format!("settings.item.{}", self.key)
    }

    /// 说明文案的本地化键。
    #[must_use]
    pub fn i18n_desc_key(&self) -> String {
        format!("settings.item.{}.desc", self.key)
    }
}

const fn spec(
    key: &'static str,
    kind: SettingKind,
    range: Option<(u32, u32)>,
    default_repr: &'static str,
    group: SettingGroup,
) -> SettingSpec {
    SettingSpec {
        key,
        kind,
        range,
        default_repr,
        group,
    }
}

/// 全部设置项规格。key 唯一，测试会校验无重复。
pub const SETTINGS: &[SettingSpec] = &[
    // —— 常规 ——
    spec(
        "general.language",
        SettingKind::Enum,
        None,
        "zh_CN",
        SettingGroup::General,
    ),
    spec(
        "general.theme",
        SettingKind::Enum,
        None,
        "浅色",
        SettingGroup::General,
    ),
    spec(
        "general.minimize_to_tray",
        SettingKind::Bool,
        None,
        "true",
        SettingGroup::General,
    ),
    spec(
        "general.start_minimized",
        SettingKind::Bool,
        None,
        "false",
        SettingGroup::General,
    ),
    // —— 下载 ——
    spec(
        "download.api_key",
        SettingKind::Secret,
        None,
        "",
        SettingGroup::Download,
    ),
    spec(
        "download.download_dir",
        SettingKind::Path,
        None,
        "~/Pictures/Wallhaven",
        SettingGroup::Download,
    ),
    spec(
        "download.concurrency",
        SettingKind::Int,
        Some(CONCURRENCY_RANGE),
        "3",
        SettingGroup::Download,
    ),
    spec(
        "download.timeout_secs",
        SettingKind::Int,
        Some(TIMEOUT_RANGE),
        "30",
        SettingGroup::Download,
    ),
    spec(
        "download.retry_count",
        SettingKind::Int,
        Some(RETRY_RANGE),
        "3",
        SettingGroup::Download,
    ),
    spec(
        "download.skip_duplicates",
        SettingKind::Bool,
        None,
        "true",
        SettingGroup::Download,
    ),
    spec(
        "download.resume_enabled",
        SettingKind::Bool,
        None,
        "true",
        SettingGroup::Download,
    ),
    spec(
        "download.preview_page_size",
        SettingKind::Int,
        Some(PREVIEW_PAGE_SIZE_RANGE),
        "24",
        SettingGroup::Download,
    ),
    spec(
        "download.show_filename",
        SettingKind::Bool,
        None,
        "false",
        SettingGroup::Download,
    ),
    spec(
        "download.proxy_mode",
        SettingKind::Enum,
        None,
        "system",
        SettingGroup::Download,
    ),
    spec(
        "download.proxy_url",
        SettingKind::Text,
        None,
        "（跟随系统）",
        SettingGroup::Download,
    ),
    // —— 外观 ——
    spec(
        "appearance.glass_transparency",
        SettingKind::Int,
        Some(GLASS_TRANSPARENCY_RANGE),
        "200",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.corner_radius",
        SettingKind::Int,
        Some(CORNER_RADIUS_RANGE),
        "12",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.shadow_strength",
        SettingKind::Int,
        Some(SHADOW_RANGE),
        "40",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.blur_strength",
        SettingKind::Int,
        Some(BLUR_RANGE),
        "20",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.preview_size",
        SettingKind::Enum,
        None,
        "中 (200x200)",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.animations_enabled",
        SettingKind::Bool,
        None,
        "true",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.reduce_motion",
        SettingKind::Bool,
        None,
        "false",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.performance_mode",
        SettingKind::Bool,
        None,
        "false",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.accent_scheme",
        SettingKind::Enum,
        None,
        "blue",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.custom_accent_light",
        SettingKind::Text,
        None,
        "（跟随配色方案）",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.custom_accent_dark",
        SettingKind::Text,
        None,
        "（跟随配色方案）",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.text_scale_percent",
        SettingKind::Int,
        Some(TEXT_SCALE_RANGE),
        "100",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.density_percent",
        SettingKind::Int,
        Some(DENSITY_RANGE),
        "100",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.backdrop_image",
        SettingKind::Path,
        None,
        "（无，使用色晕）",
        SettingGroup::Appearance,
    ),
    spec(
        "appearance.backdrop_dim",
        SettingKind::Int,
        Some(BACKDROP_DIM_RANGE),
        "35",
        SettingGroup::Appearance,
    ),
    // —— 高级 ——
    spec(
        "advanced.log_level",
        SettingKind::Enum,
        None,
        "INFO",
        SettingGroup::Advanced,
    ),
    spec(
        "advanced.debug_mode",
        SettingKind::Bool,
        None,
        "false",
        SettingGroup::Advanced,
    ),
    spec(
        "advanced.nsfw_confirmed",
        SettingKind::Bool,
        None,
        "false",
        SettingGroup::Advanced,
    ),
];

/// 按 key 查找设置项规格。
#[must_use]
pub fn setting_spec(key: &str) -> Option<&'static SettingSpec> {
    SETTINGS.iter().find(|s| s.key == key)
}

/// 代理模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    /// 跟随系统（Windows 读 WinINET 设置），找不到时回退到环境变量。
    #[default]
    System,
    /// 使用 [`DownloadSettings::proxy_url`] 指定的地址。
    Custom,
    /// 完全不走代理。
    Off,
}

impl ProxyMode {
    /// 全部取值，顺序即界面顺序。
    pub const ALL: &'static [Self] = &[Self::System, Self::Custom, Self::Off];

    /// 本地化键。
    #[must_use]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::System => "settings.proxy.system",
            Self::Custom => "settings.proxy.custom",
            Self::Off => "settings.proxy.off",
        }
    }
}

/// 常规设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    /// 界面语言
    pub language: Language,
    /// 主题模式
    pub theme: ThemeMode,
    /// 关闭窗口时最小化到托盘（Windows 旧行为）
    pub minimize_to_tray: bool,
    /// 启动时最小化
    pub start_minimized: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            theme: ThemeMode::default(),
            minimize_to_tray: true,
            start_minimized: false,
        }
    }
}

/// 下载设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadSettings {
    /// API Key。默认空，**不含任何内置默认值**。
    pub api_key: ApiKey,
    /// 下载目录。`None` 表示使用默认目录。
    pub download_dir: Option<PathBuf>,
    /// 并发下载数，范围 1-10，默认 3。
    ///
    /// 默认值取自实际运行基线（`main_window.py:2042`）。旧版
    /// `workers/download_thread.py:80` 的 `max(x, 10)` 强制下限属死代码，不予保留。
    pub concurrency: u32,
    /// 单次请求超时秒数，范围 5-300，默认 30。
    ///
    /// 旧版从未读取该设置（硬编码 `timeout=(10,30)`），新实现使其真正生效。
    pub timeout_secs: u32,
    /// 重试次数，范围 0-10，默认 3。
    pub retry_count: u32,
    /// 跳过已存在的文件
    pub skip_duplicates: bool,
    /// 启用断点恢复
    pub resume_enabled: bool,
    /// 预览列表每页条数，范围 1-100，默认 24。
    ///
    /// 旧键为 `images_per_page`（存在 64 与 24 两种默认值）。API **无 `per_page` 参数**，
    /// 每页固定 24 条，因此该项仅控制 UI 预览分页，不参与 URL 构造。
    pub preview_page_size: u32,
    /// 预览卡片显示文件名（旧版死键，保留兼容）
    pub show_filename: bool,
    /// 代理模式。默认跟随系统。
    pub proxy_mode: ProxyMode,
    /// 自定义代理地址（如 `http://127.0.0.1:7890`）。仅 [`ProxyMode::Custom`] 使用。
    pub proxy_url: Option<String>,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            api_key: ApiKey::default(),
            download_dir: None,
            concurrency: 3,
            timeout_secs: 30,
            retry_count: 3,
            skip_duplicates: true,
            resume_enabled: true,
            preview_page_size: 24,
            show_filename: false,
            proxy_mode: ProxyMode::default(),
            proxy_url: None,
        }
    }
}

/// 外观设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    /// 玻璃层透明度（alpha），范围 100-255
    pub glass_transparency: u32,
    /// 圆角半径（像素），范围 0-32
    pub corner_radius: u32,
    /// 阴影强度（百分比），范围 0-100
    pub shadow_strength: u32,
    /// 模糊强度（百分比），范围 0-100
    pub blur_strength: u32,
    /// 预览缩略图尺寸
    pub preview_size: PreviewSize,
    /// 启用动画
    pub animations_enabled: bool,
    /// 减少动态效果（无障碍）
    pub reduce_motion: bool,
    /// 性能模式
    pub performance_mode: bool,
    /// 配色方案 id（见 [`crate::theme::ACCENT_SCHEMES`]）
    pub accent_scheme: String,
    /// 自定义浅色强调色（`#rrggbb`）
    pub custom_accent_light: Option<String>,
    /// 自定义深色强调色（`#rrggbb`）
    pub custom_accent_dark: Option<String>,
    /// 字号缩放（80-150，单位百分比）
    pub text_scale_percent: u32,
    /// 间距密度（85-125，单位百分比）
    pub density_percent: u32,
    /// 背景图路径。`None` 表示使用程序生成的色晕。
    ///
    /// 背景图是液态玻璃的「折射源」：界面在加载时按 [`Self::blur_strength`] 预模糊，
    /// 半透明的玻璃层叠在它上面即可呈现毛玻璃效果（GPUI 没有 `backdrop-filter`）。
    pub backdrop_image: Option<String>,
    /// 背景压暗（0-90，单位百分比）。压暗越重，玻璃上的文字越易读。
    pub backdrop_dim: u32,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            glass_transparency: 200,
            corner_radius: 12,
            shadow_strength: 40,
            blur_strength: 20,
            preview_size: PreviewSize::default(),
            animations_enabled: true,
            reduce_motion: false,
            performance_mode: false,
            accent_scheme: crate::theme::DEFAULT_SCHEME_ID.to_string(),
            custom_accent_light: None,
            custom_accent_dark: None,
            text_scale_percent: 100,
            density_percent: 100,
            backdrop_image: None,
            backdrop_dim: 35,
        }
    }
}

/// 高级设置。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedSettings {
    /// 日志级别
    pub log_level: LogLevel,
    /// 调试模式
    pub debug_mode: bool,
    /// 用户已显式确认 NSFW 风险
    pub nsfw_confirmed: bool,
}

/// 筛选与分页设置（对应主界面顶部筛选栏与左侧下载配置）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterSettings {
    /// 下载模式
    pub mode: DownloadMode,
    /// 搜索关键词
    pub keyword: Option<String>,
    /// 类别位掩码
    pub categories: CategorySet,
    /// 纯度位掩码
    pub purity: PuritySet,
    /// 排序方式
    pub sorting: Sorting,
    /// 排序方向
    pub order: Order,
    /// 排行榜时间范围
    pub top_range: Option<TopRange>,
    /// 分辨率筛选
    pub resolution: ResolutionFilter,
    /// 比例筛选
    pub ratios: RatioFilter,
    /// 颜色筛选
    pub colors: ColorFilter,
    /// 起始页
    pub start_page: u32,
    /// 页数
    pub page_count: u32,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            mode: DownloadMode::default(),
            keyword: None,
            categories: CategorySet::default(),
            purity: PuritySet::default(),
            sorting: Sorting::default(),
            order: Order::default(),
            top_range: None,
            resolution: ResolutionFilter::default(),
            ratios: RatioFilter::default(),
            colors: ColorFilter::default(),
            start_page: 1,
            page_count: 1,
        }
    }
}

impl FilterSettings {
    /// 转换为查询模型。
    #[must_use]
    pub fn to_query(&self) -> SearchQuery {
        SearchQuery {
            mode: self.mode,
            keyword: self.keyword.clone(),
            categories: self.categories,
            purity: self.purity,
            sorting: self.sorting,
            order: self.order,
            top_range: self.top_range,
            resolution: self.resolution.clone(),
            ratios: self.ratios.clone(),
            colors: self.colors.clone(),
            seed: None,
        }
    }

    /// 由查询模型回填（保留 `seed` 之外的全部字段）。
    pub fn apply_query(&mut self, query: &SearchQuery) {
        self.mode = query.mode;
        self.keyword = query.keyword.clone();
        self.categories = query.categories;
        self.purity = query.purity;
        self.sorting = query.sorting;
        self.order = query.order;
        self.top_range = query.top_range;
        self.resolution = query.resolution.clone();
        self.ratios = query.ratios.clone();
        self.colors = query.colors.clone();
    }
}

fn current_schema_version() -> u32 {
    SCHEMA_VERSION
}

/// 应用配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// 配置结构版本
    #[serde(default = "current_schema_version")]
    pub schema_version: u32,
    /// 常规
    pub general: GeneralSettings,
    /// 下载
    pub download: DownloadSettings,
    /// 外观
    pub appearance: AppearanceSettings,
    /// 高级
    pub advanced: AdvancedSettings,
    /// 筛选与分页
    pub filters: FilterSettings,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            general: GeneralSettings::default(),
            download: DownloadSettings::default(),
            appearance: AppearanceSettings::default(),
            advanced: AdvancedSettings::default(),
            filters: FilterSettings::default(),
        }
    }
}

/// 配置来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigSource {
    /// 无任何配置文件，使用默认值
    Default,
    /// 读取到新版配置
    V2File,
    /// 由旧版 `settings.json` 迁移而来
    MigratedFromLegacy,
}

/// 配置加载结果。
#[derive(Debug, Clone)]
pub struct LoadOutcome {
    /// 生效配置（任何失败路径都回退到可用配置）
    pub config: AppConfig,
    /// 配置来源
    pub source: ConfigSource,
    /// 迁移与校验过程中的告警，供 UI 展示
    pub warnings: Vec<String>,
    /// 原文件是否损坏
    pub corrupted: bool,
    /// 若发生了备份，这里是备份路径
    pub backup_path: Option<PathBuf>,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 备份文件到 `<dir>/.migration_backup/`。返回备份路径。
///
/// # Errors
///
/// 源文件读取失败或备份目录创建失败时返回 [`CoreError::Io`]。
pub fn backup_file(dir: &Path, file: &Path, tag: &str) -> Result<PathBuf, CoreError> {
    let backup_dir = dir.join(BACKUP_DIR);
    fs::create_dir_all(&backup_dir)?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".to_string());
    let target = backup_dir.join(format!("{name}.{}.{tag}.bak", now_epoch_secs()));
    fs::copy(file, &target)?;
    Ok(target)
}

fn clamp(value: &mut u32, range: (u32, u32), key: &str, warnings: &mut Vec<String>) {
    let (min, max) = range;
    if *value < min {
        warnings.push(format!("{key}: {value} 低于下限，已钳制为 {min}"));
        *value = min;
    } else if *value > max {
        warnings.push(format!("{key}: {value} 高于上限，已钳制为 {max}"));
        *value = max;
    }
}

impl AppConfig {
    /// 默认下载目录：`<用户主目录>/Pictures/Wallhaven`。
    #[must_use]
    pub fn default_download_dir() -> PathBuf {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        Path::new(&home).join("Pictures").join("Wallhaven")
    }

    /// 生效的下载目录。
    #[must_use]
    pub fn effective_download_dir(&self) -> PathBuf {
        self.download
            .download_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(Self::default_download_dir)
    }

    /// 是否已配置 API Key。
    #[must_use]
    pub fn has_api_key(&self) -> bool {
        !self.download.api_key.is_empty()
    }

    /// 当前筛选对应的查询模型。
    #[must_use]
    pub fn query(&self) -> SearchQuery {
        self.filters.to_query()
    }

    /// 按设置项规格钳制全部数值范围。返回被修正的告警列表。
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();

        clamp(
            &mut self.download.concurrency,
            CONCURRENCY_RANGE,
            "download.concurrency",
            &mut warnings,
        );
        clamp(
            &mut self.download.timeout_secs,
            TIMEOUT_RANGE,
            "download.timeout_secs",
            &mut warnings,
        );
        clamp(
            &mut self.download.retry_count,
            RETRY_RANGE,
            "download.retry_count",
            &mut warnings,
        );
        clamp(
            &mut self.download.preview_page_size,
            PREVIEW_PAGE_SIZE_RANGE,
            "download.preview_page_size",
            &mut warnings,
        );
        clamp(
            &mut self.appearance.glass_transparency,
            GLASS_TRANSPARENCY_RANGE,
            "appearance.glass_transparency",
            &mut warnings,
        );
        clamp(
            &mut self.appearance.corner_radius,
            CORNER_RADIUS_RANGE,
            "appearance.corner_radius",
            &mut warnings,
        );
        clamp(
            &mut self.appearance.shadow_strength,
            SHADOW_RANGE,
            "appearance.shadow_strength",
            &mut warnings,
        );
        clamp(
            &mut self.appearance.blur_strength,
            BLUR_RANGE,
            "appearance.blur_strength",
            &mut warnings,
        );
        clamp(
            &mut self.appearance.text_scale_percent,
            TEXT_SCALE_RANGE,
            "appearance.text_scale_percent",
            &mut warnings,
        );
        clamp(
            &mut self.appearance.density_percent,
            DENSITY_RANGE,
            "appearance.density_percent",
            &mut warnings,
        );
        clamp(
            &mut self.appearance.backdrop_dim,
            BACKDROP_DIM_RANGE,
            "appearance.backdrop_dim",
            &mut warnings,
        );
        if self
            .download
            .proxy_url
            .as_deref()
            .is_some_and(|p| p.trim().is_empty())
        {
            self.download.proxy_url = None;
        }
        // 空字符串视为「未设置」，避免把无效路径写进配置。
        if self
            .appearance
            .backdrop_image
            .as_deref()
            .is_some_and(|p| p.trim().is_empty())
        {
            self.appearance.backdrop_image = None;
        }
        clamp(
            &mut self.filters.start_page,
            START_PAGE_RANGE,
            "filters.start_page",
            &mut warnings,
        );
        clamp(
            &mut self.filters.page_count,
            PAGE_COUNT_RANGE,
            "filters.page_count",
            &mut warnings,
        );

        self.schema_version = SCHEMA_VERSION;
        warnings
    }

    /// 序列化为 JSON 文本。
    ///
    /// # Errors
    ///
    /// 序列化失败时返回 [`CoreError::Json`]。
    pub fn to_json(&self) -> Result<String, CoreError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// 由 JSON 文本解析并钳制。
    ///
    /// # Errors
    ///
    /// JSON 非法或结构不匹配时返回 [`CoreError::Json`]。
    pub fn from_json(raw: &str) -> Result<(Self, Vec<String>), CoreError> {
        let mut config: Self = serde_json::from_str(raw)?;
        let warnings = config.sanitize();
        Ok((config, warnings))
    }

    /// 从目录加载配置。
    ///
    /// 该方法**不会失败**：任何异常路径都回退到可用配置，并通过 [`LoadOutcome`]
    /// 的 `corrupted` / `warnings` / `backup_path` 告知调用方。
    ///
    /// 流程：
    ///
    /// 1. 存在新版配置 → 读取；解析失败则备份并回退默认值。
    /// 2. 否则存在旧版配置 → 备份后迁移，写出新版；旧文件保持原样。
    /// 3. 都不存在 → 默认值。
    #[must_use]
    pub fn load(dir: &Path) -> LoadOutcome {
        let v2_path = dir.join(SETTINGS_FILE);
        let legacy_path = dir.join(LEGACY_SETTINGS_FILE);

        if v2_path.exists() {
            return Self::load_v2(dir, &v2_path);
        }
        if legacy_path.exists() {
            return Self::load_legacy(dir, &legacy_path);
        }
        LoadOutcome {
            config: Self::default(),
            source: ConfigSource::Default,
            warnings: Vec::new(),
            corrupted: false,
            backup_path: None,
        }
    }

    fn load_v2(dir: &Path, path: &Path) -> LoadOutcome {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) => {
                return LoadOutcome {
                    config: Self::default(),
                    source: ConfigSource::Default,
                    warnings: vec![format!("读取 {SETTINGS_FILE} 失败：{err}，已回退默认值")],
                    corrupted: true,
                    backup_path: backup_file(dir, path, "unreadable").ok(),
                };
            }
        };

        match Self::from_json(&raw) {
            Ok((config, warnings)) => LoadOutcome {
                config,
                source: ConfigSource::V2File,
                warnings,
                corrupted: false,
                backup_path: None,
            },
            Err(err) => LoadOutcome {
                config: Self::default(),
                source: ConfigSource::Default,
                warnings: vec![format!(
                    "{SETTINGS_FILE} 解析失败：{err}，已备份并回退默认值"
                )],
                corrupted: true,
                backup_path: backup_file(dir, path, "corrupted").ok(),
            },
        }
    }

    fn load_legacy(dir: &Path, path: &Path) -> LoadOutcome {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) => {
                return LoadOutcome {
                    config: Self::default(),
                    source: ConfigSource::Default,
                    warnings: vec![format!(
                        "读取旧版 {LEGACY_SETTINGS_FILE} 失败：{err}，已回退默认值"
                    )],
                    corrupted: true,
                    backup_path: backup_file(dir, path, "unreadable").ok(),
                };
            }
        };

        let value: serde_json::Value = match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(err) => {
                return LoadOutcome {
                    config: Self::default(),
                    source: ConfigSource::Default,
                    warnings: vec![format!(
                        "旧版 {LEGACY_SETTINGS_FILE} 损坏：{err}，已备份并回退默认值"
                    )],
                    corrupted: true,
                    backup_path: backup_file(dir, path, "corrupted").ok(),
                };
            }
        };

        let backup = backup_file(dir, path, "legacy").ok();
        let mut config = migrate::migrate_legacy(&value);
        let mut warnings = migrate::collect_warnings(&value);
        warnings.extend(config.sanitize());

        // 迁移结果写入新版文件；旧文件保持只读
        if let Err(err) = config.save(dir) {
            warnings.push(format!(
                "写出 {SETTINGS_FILE} 失败：{err}（旧文件未被修改）"
            ));
        }

        LoadOutcome {
            config,
            source: ConfigSource::MigratedFromLegacy,
            warnings,
            corrupted: false,
            backup_path: backup,
        }
    }

    /// 保存到 `<dir>/settings.v2.json`。
    ///
    /// 采用「写临时文件 + 原子改名」，避免中途崩溃留下半截配置。
    ///
    /// # Errors
    ///
    /// 目录不可写或磁盘错误时返回 [`CoreError::Io`]。
    pub fn save(&self, dir: &Path) -> Result<PathBuf, CoreError> {
        fs::create_dir_all(dir)?;
        let target = dir.join(SETTINGS_FILE);
        let tmp = dir.join(format!("{SETTINGS_FILE}.tmp"));
        let json = self.to_json()?;
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &target)?;
        Ok(target)
    }

    /// 重置为默认值。重置前备份当前新版配置。
    ///
    /// # Errors
    ///
    /// 备份或写入失败时返回 [`CoreError::Io`]。
    pub fn reset_to_default(dir: &Path) -> Result<PathBuf, CoreError> {
        let current = dir.join(SETTINGS_FILE);
        if current.exists() {
            backup_file(dir, &current, "before_reset")?;
        }
        Self::default().save(dir)
    }

    /// 校验当前筛选是否可发起下载。
    ///
    /// # Errors
    ///
    /// 见 [`SearchQuery::validate`]，另含起始页与页数越界。
    pub fn validate_for_download(&self) -> Result<(), CoreError> {
        if !(START_PAGE_RANGE.0..=START_PAGE_RANGE.1).contains(&self.filters.start_page) {
            return Err(CoreError::validation(ErrorCode::InvalidStartPage));
        }
        if !(PAGE_COUNT_RANGE.0..=PAGE_COUNT_RANGE.1).contains(&self.filters.page_count) {
            return Err(CoreError::validation(ErrorCode::InvalidPageCount));
        }
        if self.query().requests_nsfw() && !self.advanced.nsfw_confirmed {
            return Err(CoreError::validation(ErrorCode::NsfwRequiresKey));
        }
        self.query().validate(self.has_api_key())
    }
}

#[cfg(test)]
// 测试中「先建默认实例再逐字段覆写」是刻意写法，便于逐项断言
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::model::filters::RatioPreset;

    #[test]
    fn setting_keys_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for s in SETTINGS {
            assert!(seen.insert(s.key), "重复的设置项 key: {}", s.key);
        }
    }

    #[test]
    fn every_setting_has_type_default_and_group() {
        for s in SETTINGS {
            assert!(!s.key.is_empty());
            if s.kind == SettingKind::Secret {
                // 敏感项的默认值必须为空，不允许内置任何凭据
                assert_eq!(s.default_repr, "", "{} 的默认值必须为空", s.key);
            } else {
                assert!(!s.default_repr.is_empty(), "{} 缺少默认值表示", s.key);
            }
            if s.kind == SettingKind::Int {
                assert!(s.range.is_some(), "{} 是整数但未声明范围", s.key);
            }
        }
    }

    #[test]
    fn every_setting_has_unique_i18n_keys() {
        let mut titles = std::collections::BTreeSet::new();
        let mut descs = std::collections::BTreeSet::new();
        for s in SETTINGS {
            assert!(titles.insert(s.i18n_key()), "标题键重复: {}", s.key);
            assert!(descs.insert(s.i18n_desc_key()), "说明键重复: {}", s.key);
        }
    }

    #[test]
    fn setting_groups_cover_all_four_sections() {
        for group in [
            SettingGroup::General,
            SettingGroup::Download,
            SettingGroup::Appearance,
            SettingGroup::Advanced,
        ] {
            assert!(
                SETTINGS.iter().any(|s| s.group == group),
                "分组 {group:?} 没有任何设置项"
            );
            assert!(!group.i18n_key().is_empty());
        }
    }

    #[test]
    fn setting_spec_lookup_works() {
        assert!(setting_spec("download.concurrency").is_some());
        assert!(setting_spec("download.api_key").is_some());
        assert!(setting_spec("nope.nope").is_none());
        let spec = setting_spec("download.concurrency").unwrap();
        assert_eq!(spec.range, Some((1, 10)));
        assert_eq!(spec.kind, SettingKind::Int);
        assert_eq!(spec.group, SettingGroup::Download);
    }

    #[test]
    fn api_key_setting_is_secret_kind() {
        let spec = setting_spec("download.api_key").unwrap();
        assert_eq!(spec.kind, SettingKind::Secret);
        assert_eq!(spec.default_repr, "", "API Key 默认必须为空");
    }

    #[test]
    fn defaults_match_decided_values() {
        let c = AppConfig::default();
        assert_eq!(c.schema_version, SCHEMA_VERSION);
        assert_eq!(c.download.concurrency, 3);
        assert_eq!(c.download.timeout_secs, 30);
        assert_eq!(c.download.retry_count, 3);
        assert_eq!(c.download.preview_page_size, 24);
        assert_eq!(c.appearance.glass_transparency, 200);
        assert_eq!(c.appearance.preview_size, PreviewSize::Medium);
        assert_eq!(c.general.theme, ThemeMode::Light);
        assert_eq!(c.general.language, Language::ZhCn);
        assert_eq!(c.filters.start_page, 1);
        assert_eq!(c.filters.page_count, 1);
        assert!(c.download.skip_duplicates);
        assert!(c.download.resume_enabled);
        assert!(c.general.minimize_to_tray);
    }

    #[test]
    fn default_config_has_no_api_key() {
        let c = AppConfig::default();
        assert!(!c.has_api_key());
        assert!(c.download.api_key.is_empty());
    }

    #[test]
    fn sanitize_clamps_out_of_range_values() {
        let mut c = AppConfig::default();
        c.download.concurrency = 99;
        c.download.timeout_secs = 1;
        c.download.retry_count = 50;
        c.download.preview_page_size = 0;
        c.appearance.glass_transparency = 10;
        c.appearance.corner_radius = 200;
        c.appearance.shadow_strength = 500;
        c.appearance.blur_strength = 500;
        c.filters.start_page = 0;
        c.filters.page_count = 0;

        let warnings = c.sanitize();
        assert_eq!(c.download.concurrency, 10);
        assert_eq!(c.download.timeout_secs, 5);
        assert_eq!(c.download.retry_count, 10);
        assert_eq!(c.download.preview_page_size, 1);
        assert_eq!(c.appearance.glass_transparency, 100);
        assert_eq!(c.appearance.corner_radius, 32);
        assert_eq!(c.appearance.shadow_strength, 100);
        assert_eq!(c.appearance.blur_strength, 100);
        assert_eq!(c.filters.start_page, 1);
        assert_eq!(c.filters.page_count, 1);
        assert_eq!(warnings.len(), 10);
    }

    #[test]
    fn sanitize_keeps_in_range_values_untouched() {
        let mut c = AppConfig::default();
        c.download.concurrency = 10;
        c.download.timeout_secs = 300;
        let warnings = c.sanitize();
        assert!(warnings.is_empty());
        assert_eq!(c.download.concurrency, 10);
        assert_eq!(c.download.timeout_secs, 300);
    }

    #[test]
    fn sanitize_preserves_api_key() {
        let mut c = AppConfig::default();
        c.download.api_key = ApiKey::new("testkey0000000000000000000000fake");
        c.sanitize();
        assert_eq!(
            c.download.api_key.expose(),
            "testkey0000000000000000000000fake"
        );
    }

    #[test]
    fn json_round_trip_preserves_all_fields() {
        let mut c = AppConfig::default();
        c.general.language = Language::EnUs;
        c.general.theme = ThemeMode::Dark;
        c.download.api_key = ApiKey::new("testkey0000000000000000000000fake");
        c.download.concurrency = 7;
        c.filters.categories = CategorySet::from_bits(CategorySet::ANIME);
        c.filters.purity = PuritySet::from_bits(PuritySet::SFW | PuritySet::SKETCHY);
        c.filters.ratios = RatioFilter::from_preset(RatioPreset::Portrait);
        c.filters.sorting = Sorting::Favorites;
        c.filters.order = Order::Asc;
        c.filters.keyword = Some("anime".to_string());
        c.advanced.log_level = LogLevel::Debug;

        let json = c.to_json().unwrap();
        let (back, warnings) = AppConfig::from_json(&json).unwrap();
        assert_eq!(back, c);
        assert!(warnings.is_empty());
    }

    #[test]
    fn debug_output_never_leaks_api_key() {
        let mut c = AppConfig::default();
        c.download.api_key = ApiKey::new("testkey0000000000000000000000fake");
        let rendered = format!("{c:?}");
        assert!(!rendered.contains("testkey"), "{rendered}");
    }

    #[test]
    fn missing_fields_are_filled_with_defaults() {
        let (c, warnings) = AppConfig::from_json("{}").unwrap();
        assert_eq!(c, AppConfig::default());
        assert!(warnings.is_empty());
    }

    #[test]
    fn partial_json_keeps_specified_fields() {
        let (c, _) =
            AppConfig::from_json(r#"{"download":{"concurrency":8},"general":{"theme":"深色"}}"#)
                .unwrap();
        assert_eq!(c.download.concurrency, 8);
        assert_eq!(c.general.theme, ThemeMode::Dark);
        assert_eq!(c.download.timeout_secs, 30);
    }

    #[test]
    fn unknown_fields_are_tolerated() {
        let (c, _) =
            AppConfig::from_json(r#"{"future_field":123,"download":{"concurrency":4}}"#).unwrap();
        assert_eq!(c.download.concurrency, 4);
    }

    #[test]
    fn schema_version_is_written_and_normalized() {
        let c = AppConfig::default();
        let json = c.to_json().unwrap();
        assert!(json.contains("\"schema_version\": 2"), "{json}");

        let (back, _) = AppConfig::from_json(r#"{"schema_version":1}"#).unwrap();
        assert_eq!(back.schema_version, SCHEMA_VERSION);
    }

    #[test]
    fn filter_settings_round_trip_through_query() {
        let mut f = FilterSettings::default();
        f.mode = DownloadMode::Search;
        f.keyword = Some("anime".to_string());
        f.categories = CategorySet::from_bits(CategorySet::GENERAL | CategorySet::ANIME);
        f.sorting = Sorting::Toplist;
        f.top_range = Some(TopRange::OneYear);

        let q = f.to_query();
        assert_eq!(q.mode, DownloadMode::Search);
        assert_eq!(q.categories.bits(), 0b110);
        assert_eq!(q.top_range, Some(TopRange::OneYear));

        let mut back = FilterSettings::default();
        back.apply_query(&q);
        assert_eq!(back, f);
    }

    #[test]
    fn validate_for_download_rejects_nsfw_without_confirmation() {
        let mut c = AppConfig::default();
        c.filters.purity = PuritySet::from_bits(PuritySet::NSFW);
        c.download.api_key = ApiKey::new("testkey0000000000000000000000fake");
        assert_eq!(
            c.validate_for_download().unwrap_err().code(),
            ErrorCode::NsfwRequiresKey
        );
        c.advanced.nsfw_confirmed = true;
        assert!(c.validate_for_download().is_ok());
    }

    #[test]
    fn validate_for_download_rejects_out_of_range_pagination() {
        let mut c = AppConfig::default();
        c.filters.start_page = 0;
        assert_eq!(
            c.validate_for_download().unwrap_err().code(),
            ErrorCode::InvalidStartPage
        );

        let mut c = AppConfig::default();
        c.filters.page_count = 0;
        assert_eq!(
            c.validate_for_download().unwrap_err().code(),
            ErrorCode::InvalidPageCount
        );
    }

    #[test]
    fn effective_download_dir_falls_back_to_default() {
        let mut c = AppConfig::default();
        assert_eq!(
            c.effective_download_dir(),
            AppConfig::default_download_dir()
        );
        c.download.download_dir = Some(PathBuf::from("D:/图片/test"));
        assert_eq!(c.effective_download_dir(), PathBuf::from("D:/图片/test"));
        c.download.download_dir = Some(PathBuf::new());
        assert_eq!(
            c.effective_download_dir(),
            AppConfig::default_download_dir()
        );
    }

    #[test]
    fn default_download_dir_ends_with_pictures_wallhaven() {
        let dir = AppConfig::default_download_dir();
        assert!(dir.ends_with("Pictures/Wallhaven") || dir.ends_with("Pictures\\Wallhaven"));
    }
}
