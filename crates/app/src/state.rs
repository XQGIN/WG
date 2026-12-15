//! 应用状态（GPUI 全局）。
//!
//! 界面层只做两件事：读取这里的状态渲染、把用户操作写回这里。业务规则（校验、URL 构造、
//! 下载调度、配置持久化）全部留在 `wallhaven-core`，本模块不复制任何校验逻辑。
//!
//! ## 为什么用全局而不是一堆 Entity
//!
//! 顶栏、侧栏、任务列表、详情面板、状态栏、设置页、对话框都要读同一份状态，且彼此之间
//! 有大量跨区域联动（开始下载 → 列表清空 + 状态栏变化 + 按钮禁用）。用单一全局可以避免
//! 层层传递 `Entity` 造成的回调地狱；视图只需 `cx.observe_global::<AppState>` 即可在状态
//! 变化时重绘。

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Global;
use tokio::runtime::Runtime;

use wallhaven_core::config::{AppConfig, SettingGroup};
use wallhaven_core::download::CancelHandle;
use wallhaven_core::events::RunPhase;
use wallhaven_core::i18n::I18n;
use wallhaven_core::model::bits::{CategorySet, PuritySet};
use wallhaven_core::model::enums::{DownloadMode, Order, Sorting, TopRange};
use wallhaven_core::model::filters::RatioPreset;

/// 主导航路由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// 下载任务。
    Downloads,
    /// 个性化设置。
    Settings,
    /// 关于。
    About,
}

/// 任务列表的状态筛选。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    /// 全部
    All,
    /// 已完成
    Done,
    /// 失败
    Failed,
}

impl StatusFilter {
    /// 全部筛选项，顺序即界面顺序。
    pub const ALL: [Self; 3] = [Self::All, Self::Done, Self::Failed];

    /// 本地化键。
    #[must_use]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::All => "list.status_all",
            Self::Done => "list.status_done",
            Self::Failed => "list.status_failed",
        }
    }
}

/// 任务列表中的一条记录。
#[derive(Debug, Clone)]
pub struct TaskEntry {
    /// 文件名。
    pub filename: String,
    /// 源文件落盘路径。
    pub source_path: PathBuf,
    /// 预览缩略图缓存路径；预览生成后回填。
    pub cache_path: Option<PathBuf>,
    /// 原图直链。
    pub url: String,
    /// 宽度（像素）。
    pub width: Option<u32>,
    /// 高度（像素）。
    pub height: Option<u32>,
    /// 文件字节数。
    pub file_size: Option<u64>,
    /// 类别。
    pub category: Option<String>,
    /// 纯度。
    pub purity: Option<String>,
    /// 是否失败。
    pub failed: bool,
}

impl TaskEntry {
    /// 尺寸与体积的可读文本。
    #[must_use]
    pub fn size_text(&self) -> String {
        let dims = match (self.width, self.height) {
            (Some(w), Some(h)) => format!("{w} × {h}"),
            _ => "-".to_string(),
        };
        match self.file_size {
            Some(bytes) => format!("{dims} · {}", human_bytes(bytes)),
            None => dims,
        }
    }
}

/// 字节数的可读表示。
#[must_use]
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// 运行统计。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// 已处理总数。
    pub total: u64,
    /// 成功下载数。
    pub downloaded: u64,
    /// 跳过数。
    pub skipped: u64,
    /// 失败数。
    pub failed: u64,
}

/// 分辨率下拉的取值。
pub const RESOLUTION_PRESETS: &[&str] = &["1920x1080", "2560x1440", "3840x2160", "2560x1080"];

/// 排序下拉的顺序。
pub const SORTING_ORDER: &[Sorting] = &[
    Sorting::Relevance,
    Sorting::Random,
    Sorting::DateAdded,
    Sorting::Views,
    Sorting::Favorites,
    Sorting::Toplist,
    Sorting::Hot,
];

/// 官方色板顺序。
pub const COLOR_ORDER: &[&str] = &[
    "660000", "990000", "cc0000", "cc3333", "ea4c88", "993399", "663399", "333399", "0066cc",
    "0099cc", "66cccc", "77cc33", "669900", "336600", "666600", "999900", "cccc33", "ffff00",
    "ffcc33", "ff9900", "ff6600", "cc6633", "996633", "663300", "000000", "999999", "cccccc",
    "ffffff", "424153",
];

/// 「新建下载」对话框里正在编辑的筛选条件。
///
/// 用下标保存下拉选择、用字符串保存自由文本，这样控件可以直接双向绑定，
/// 不必在每次渲染时做枚举 ↔ 文本的往返转换。
#[derive(Debug, Clone)]
pub struct FilterDraft {
    /// 下载模式。
    pub mode: DownloadMode,
    /// 搜索关键词。
    pub keyword: String,
    /// 类别。
    pub categories: CategorySet,
    /// 纯度。
    pub purity: PuritySet,
    /// 排序下标（指向 [`SORTING_ORDER`]）。
    pub sorting_index: usize,
    /// 升序。
    pub order_asc: bool,
    /// 排行榜时间范围下标（指向 [`TopRange::ALL`]）。
    pub top_range_index: usize,
    /// 分辨率下拉：0 = 不限，1..=4 = 预设，5 = 自定义。
    pub resolution_index: usize,
    /// 自定义分辨率文本。
    pub custom_resolution: String,
    /// 比例下拉：0 = 不限，1..=3 = 预设，4 = 自定义。
    pub ratio_index: usize,
    /// 自定义比例文本。
    pub custom_ratio: String,
    /// 颜色下拉：0 = 不限，1.. = [`COLOR_ORDER`] 的某一项。
    pub color_index: usize,
    /// 起始页（文本，保留用户输入以便显示内联错误）。
    pub start_page: String,
    /// 页数（文本）。
    pub page_count: String,
    /// 下载目录（文本）。
    pub download_dir: String,
    /// 用户已确认 NSFW 风险。
    pub nsfw_confirmed: bool,
}

impl FilterDraft {
    /// 由配置回填（重启后界面状态不丢失）。
    #[must_use]
    pub fn from_config(config: &AppConfig) -> Self {
        use wallhaven_core::model::filters::ResolutionMode;

        let f = &config.filters;
        let sorting_index = SORTING_ORDER
            .iter()
            .position(|s| *s == f.sorting)
            .unwrap_or(2);
        let top_range_index = f
            .top_range
            .and_then(|t| TopRange::ALL.iter().position(|x| *x == t))
            .unwrap_or(3);

        let (resolution_index, custom_resolution) =
            match (&f.resolution.mode, f.resolution.values.first()) {
                (ResolutionMode::Any, _) | (_, None) => (0, String::new()),
                (_, Some(res)) => {
                    let code = res.to_api();
                    match RESOLUTION_PRESETS.iter().position(|p| *p == code) {
                        Some(i) => (i + 1, String::new()),
                        None => (RESOLUTION_PRESETS.len() + 1, code),
                    }
                }
            };

        let ratio_index = match f.ratios.preset {
            RatioPreset::Any => 0,
            RatioPreset::Landscape => 1,
            RatioPreset::Portrait => 2,
            RatioPreset::Square => 3,
            RatioPreset::Custom => 4,
        };
        let custom_ratio = f
            .ratios
            .custom
            .iter()
            .map(|r| r.to_api())
            .collect::<Vec<_>>()
            .join(",");

        let color_index = f
            .colors
            .colors
            .first()
            .and_then(|c| COLOR_ORDER.iter().position(|x| *x == c.as_str()))
            .map_or(0, |i| i + 1);

        Self {
            mode: f.mode,
            keyword: f.keyword.clone().unwrap_or_default(),
            categories: f.categories,
            purity: f.purity,
            sorting_index,
            order_asc: matches!(f.order, Order::Asc),
            top_range_index,
            resolution_index,
            custom_resolution,
            ratio_index,
            custom_ratio,
            color_index,
            start_page: f.start_page.to_string(),
            page_count: f.page_count.to_string(),
            download_dir: config
                .effective_download_dir()
                .to_string_lossy()
                .into_owned(),
            nsfw_confirmed: config.advanced.nsfw_confirmed,
        }
    }

    /// 当前排序。
    #[must_use]
    pub fn sorting(&self) -> Sorting {
        SORTING_ORDER
            .get(self.sorting_index)
            .copied()
            .unwrap_or_default()
    }

    /// 是否需要显示排行榜时间范围（仅 `toplist` 生效）。
    #[must_use]
    pub fn shows_top_range(&self) -> bool {
        self.sorting().uses_top_range()
    }
}

/// 全局应用状态。
pub struct AppState {
    /// 应用根目录（含 `locales/`）。
    pub root: PathBuf,
    /// 已保存的配置。
    pub config: AppConfig,
    /// 设置页正在编辑的配置副本；未打开设置页时与 `config` 相同。
    pub draft_config: AppConfig,
    /// 本地化。
    pub i18n: I18n,
    /// tokio 运行时；所有网络与磁盘操作在其中执行。
    pub runtime: Arc<Runtime>,
    /// 当前下载的取消句柄。
    pub cancel: Option<CancelHandle>,
    /// 当前路由。
    pub route: Route,
    /// 「新建下载」对话框是否打开。
    pub dialog_open: bool,
    /// 设置页当前分组。
    pub settings_group: SettingGroup,
    /// 设置页是否有未保存的改动。
    pub settings_dirty: bool,
    /// 设置页的提示信息（导入导出结果、重置影响范围等）。
    pub settings_message: Option<String>,
    /// 设置页「外观」实时预览中被点选的 token 名。
    pub preview_token: Option<String>,
    /// 「新建下载」对话框的筛选草稿。
    pub draft: FilterDraft,
    /// 任务列表。
    pub tasks: Vec<TaskEntry>,
    /// 状态筛选。
    pub status_filter: StatusFilter,
    /// 文件名搜索词。
    pub search: String,
    /// 选中项在「可见列表」中的下标。
    pub selected: Option<usize>,
    /// 当前阶段。
    pub phase: RunPhase,
    /// 是否正在运行。
    pub running: bool,
    /// 总进度（0.0–1.0）。
    pub progress: f32,
    /// 状态栏的次要文本（当前文件名、限流等待等）。
    pub status_detail: String,
    /// 错误横幅文本。
    pub error: Option<String>,
    /// 统计。
    pub stats: Stats,
    /// 本次下载的目录（失败条目没有真实路径时用）。
    pub current_dir: PathBuf,
    /// 短暂提示（复制成功等）。
    pub toast: Option<String>,
    /// 当前展开的下拉（同一时刻只允许一个）。
    pub open_select: Option<&'static str>,
}

impl Global for AppState {}

impl AppState {
    /// 取本地化文本。
    #[must_use]
    pub fn t(&self, key: &str) -> String {
        self.i18n.t(key)
    }

    /// 取带单个占位符的本地化文本。
    #[must_use]
    pub fn t1(&self, key: &str, name: &str, value: &str) -> String {
        self.i18n.t1(key, name, value)
    }

    /// 按当前筛选与搜索词返回可见条目的下标。
    #[must_use]
    pub fn visible_indices(&self) -> Vec<usize> {
        let needle = self.search.trim().to_lowercase();
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let status_ok = match self.status_filter {
                    StatusFilter::All => true,
                    StatusFilter::Done => !entry.failed,
                    StatusFilter::Failed => entry.failed,
                };
                let search_ok =
                    needle.is_empty() || entry.filename.to_lowercase().contains(&needle);
                status_ok && search_ok
            })
            .map(|(idx, _)| idx)
            .collect()
    }

    /// 当前选中的条目。
    #[must_use]
    pub fn selected_entry(&self) -> Option<&TaskEntry> {
        let visible = self.visible_indices();
        let row = self.selected?;
        visible.get(row).and_then(|&idx| self.tasks.get(idx))
    }

    /// 各状态计数（全部 / 已完成 / 失败）。
    #[must_use]
    pub fn status_counts(&self) -> (usize, usize, usize) {
        let all = self.tasks.len();
        let failed = self.tasks.iter().filter(|e| e.failed).count();
        (all, all - failed, failed)
    }

    /// 用于渲染的主题来源：设置页打开时用草稿（实时预览），否则用已保存配置。
    #[must_use]
    pub fn themed_config(&self) -> &AppConfig {
        if self.route == Route::Settings {
            &self.draft_config
        } else {
            &self.config
        }
    }
}
