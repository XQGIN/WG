//! 领域模型。
//!
//! 所有枚举的持久化编码与旧版 `settings.json` 双向兼容：读取时接受旧值（含中文显示文本
//! 与 API 编码），写出时使用规范值。反序列化对未知值回退默认值，避免单个脏值导致
//! 整份配置不可用。

pub mod bits;
pub mod enums;
pub mod filters;
pub mod query;

pub use bits::{CategorySet, PuritySet};
pub use enums::{
    DownloadMode, Language, LogLevel, Order, PreviewSize, Sorting, ThemeMode, TopRange,
};
pub use filters::{Color, ColorFilter, Ratio, RatioFilter, Resolution, ResolutionFilter};
pub use query::SearchQuery;
