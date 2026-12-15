//! Wallhaven 下载器领域核心。
//!
//! 本 crate 不依赖任何 UI 框架，可独立编译与测试。职责边界：
//!
//! - [`model`]：领域模型（类别/纯度位掩码、排序、筛选器、查询）
//! - [`query`]：API URL 构造（纯函数，集中且可单测）与查询指纹
//! - [`meta`]：响应模型（`meta`/`data`）与进度计算
//! - [`config`]：配置模型、默认值填充、旧版 `settings.json` 迁移
//! - [`state`]：断点恢复状态（v2）与旧版双状态文件合并读取
//! - [`events`]：运行阶段与事件，供 UI 经 channel 消费
//! - [`error`]：错误码与本地化键映射
//!
//! 约定：
//!
//! 1. API Key 永不进入 URL，统一走 `X-API-Key` 请求头。
//! 2. [`config::ApiKey`] 的 `Debug`/`Display` 恒为脱敏输出，仅 `Serialize` 写出明文以支持持久化。
//! 3. 所有枚举的反序列化对未知值回退默认值，避免单个脏值导致整份配置不可用。
//! 4. **每页条数必须取自响应 `meta.per_page`**：实测匿名 24、已认证 64，
//!    任何硬编码都会导致进度失真（详见 [`meta`]）。

pub mod config;
pub mod download;
pub mod error;
pub mod events;
pub mod http;
pub mod i18n;
pub mod meta;
pub mod model;
pub mod preview;
pub mod query;
pub mod state;
pub mod theme;

pub use download::{
    CancelHandle, DownloadPlan, Downloader, EVENT_CHANNEL_CAPACITY, INCOMPLETE_FILE_THRESHOLD,
};
pub use error::{CoreError, ErrorCode};
pub use events::{FailedItem, RunEvent, RunOutcome, RunPhase, SkipReason};
pub use http::{HttpClient, RetryPolicy};
pub use i18n::{I18n, LOCALES_DIR};
pub use meta::{
    page_progress, PageMeta, SearchResponse, Wallpaper, OBSERVED_ANON_PER_PAGE,
    OBSERVED_AUTH_PER_PAGE,
};
pub use model::{
    CategorySet, Color, ColorFilter, DownloadMode, Language, LogLevel, Order, PreviewSize,
    PuritySet, Ratio, RatioFilter, Resolution, ResolutionFilter, SearchQuery, Sorting, ThemeMode,
    TopRange,
};
pub use preview::{PreviewConfig, PreviewPipeline};
pub use query::{
    build_search_url, fingerprint_from_url, fingerprint_of, page_range, redact_url, validate_page,
    API_BASE, API_KEY_HEADER,
};
pub use state::{ResumeState, RESUME_STATE_VERSION};
pub use theme::{
    default_scheme, scheme_by_id, AccentScheme, ThemeTokens, ACCENT_SCHEMES, DEFAULT_SCHEME_ID,
    THEME_SCHEMA_VERSION,
};
