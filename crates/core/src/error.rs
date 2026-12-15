//! 错误码与本地化键映射。
//!
//! 每个错误码对应一个稳定的 i18n 键，UI 层据此取文案；错误本身不携带用户输入，
//! 因此不会因报错而清空表单。

use std::fmt;

/// 稳定的错误码。UI 依据此枚举决定提示形态（内联 / 弹窗 / 引导到设置页）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    // —— 校验类：禁止开始，不发任何网络请求 ——
    /// 搜索模式下关键词为空
    EmptyQuery,
    /// 类别全部取消
    NoCategory,
    /// 纯度全部取消
    NoPurity,
    /// 起始页非数字或越界
    InvalidStartPage,
    /// 页数非数字或越界
    InvalidPageCount,
    /// 自定义分辨率格式非法
    InvalidResolution,
    /// 自定义比例格式非法
    InvalidRatio,
    /// 颜色不在官方色板内
    InvalidColor,
    /// 随机种子格式非法（须为 6 位字母数字）
    InvalidSeed,
    /// `topRange` 与排序方式组合非法（仅 toplist 可用）
    InvalidTopRange,

    // —— 凭据类 ——
    /// 未配置 API Key
    MissingApiKey,
    /// API Key 失效
    InvalidApiKey,
    /// NSFW 需要有效 API Key
    NsfwRequiresKey,

    // —— HTTP / 网络 ——
    /// 401
    Unauthorized,
    /// 403
    Forbidden,
    /// 404
    NotFound,
    /// 429 限流
    RateLimited,
    /// 5xx
    ServerError,
    /// 连接或读取超时
    Timeout,
    /// 其他网络层错误
    Network,
    /// 响应不是合法 JSON
    InvalidJson,

    // —— 本地 I/O ——
    /// 下载目录不可写
    DirNotWritable,
    /// 磁盘空间不足
    DiskFull,
    /// 其它 I/O 错误
    Io,

    // —— 配置 / 状态 ——
    /// 配置文件损坏
    ConfigCorrupted,
    /// 断点状态损坏
    StateCorrupted,
    /// 恢复状态与当前筛选不匹配
    FilterMismatch,

    // —— 其它 ——
    /// 图片解码失败
    ImageDecode,
    /// 用户取消
    Cancelled,
}

impl ErrorCode {
    /// 本地化键。格式沿用现有 `locales/*.json` 的点分风格。
    #[must_use]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::EmptyQuery => "error.empty_query",
            Self::NoCategory => "error.no_category",
            Self::NoPurity => "error.no_purity",
            Self::InvalidStartPage => "error.invalid_start_page",
            Self::InvalidPageCount => "error.invalid_page_count",
            Self::InvalidResolution => "error.invalid_resolution",
            Self::InvalidRatio => "error.invalid_ratio",
            Self::InvalidColor => "error.invalid_color",
            Self::InvalidSeed => "error.invalid_seed",
            Self::InvalidTopRange => "error.invalid_top_range",
            Self::MissingApiKey => "error.missing_api_key",
            Self::InvalidApiKey => "error.invalid_api_key",
            Self::NsfwRequiresKey => "error.nsfw_requires_key",
            Self::Unauthorized => "error.unauthorized",
            Self::Forbidden => "error.forbidden",
            Self::NotFound => "error.not_found",
            Self::RateLimited => "error.rate_limited",
            Self::ServerError => "error.server_error",
            Self::Timeout => "error.timeout",
            Self::Network => "error.network",
            Self::InvalidJson => "error.invalid_json",
            Self::DirNotWritable => "error.dir_not_writable",
            Self::DiskFull => "error.disk_full",
            Self::Io => "error.io",
            Self::ConfigCorrupted => "error.config_corrupted",
            Self::StateCorrupted => "error.state_corrupted",
            Self::FilterMismatch => "error.filter_mismatch",
            Self::ImageDecode => "error.image_decode",
            Self::Cancelled => "error.cancelled",
        }
    }

    /// 该错误是否可以在不修改用户输入的前提下自动重试。
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::RateLimited | Self::ServerError | Self::Timeout | Self::Network
        )
    }

    /// 该错误是否应引导用户前往设置页。
    #[must_use]
    pub const fn needs_settings(self) -> bool {
        matches!(
            self,
            Self::MissingApiKey | Self::InvalidApiKey | Self::NsfwRequiresKey
        )
    }

    /// 该错误是否属于「禁止开始下载」的校验失败。
    #[must_use]
    pub const fn blocks_start(self) -> bool {
        matches!(
            self,
            Self::EmptyQuery
                | Self::NoCategory
                | Self::NoPurity
                | Self::InvalidStartPage
                | Self::InvalidPageCount
                | Self::InvalidResolution
                | Self::InvalidRatio
                | Self::InvalidColor
                | Self::InvalidSeed
                | Self::InvalidTopRange
                | Self::MissingApiKey
                | Self::NsfwRequiresKey
                | Self::FilterMismatch
        )
    }

    /// 全部错误码，用于序列化往返与穷举校验。
    pub const ALL: &'static [Self] = &[
        Self::EmptyQuery,
        Self::NoCategory,
        Self::NoPurity,
        Self::InvalidStartPage,
        Self::InvalidPageCount,
        Self::InvalidResolution,
        Self::InvalidRatio,
        Self::InvalidColor,
        Self::InvalidSeed,
        Self::InvalidTopRange,
        Self::MissingApiKey,
        Self::InvalidApiKey,
        Self::NsfwRequiresKey,
        Self::Unauthorized,
        Self::Forbidden,
        Self::NotFound,
        Self::RateLimited,
        Self::ServerError,
        Self::Timeout,
        Self::Network,
        Self::InvalidJson,
        Self::DirNotWritable,
        Self::DiskFull,
        Self::Io,
        Self::ConfigCorrupted,
        Self::StateCorrupted,
        Self::FilterMismatch,
        Self::ImageDecode,
        Self::Cancelled,
    ];

    /// 稳定的机器可读编码，用于持久化（断点状态中的失败列表）。
    #[must_use]
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::EmptyQuery => "empty_query",
            Self::NoCategory => "no_category",
            Self::NoPurity => "no_purity",
            Self::InvalidStartPage => "invalid_start_page",
            Self::InvalidPageCount => "invalid_page_count",
            Self::InvalidResolution => "invalid_resolution",
            Self::InvalidRatio => "invalid_ratio",
            Self::InvalidColor => "invalid_color",
            Self::InvalidSeed => "invalid_seed",
            Self::InvalidTopRange => "invalid_top_range",
            Self::MissingApiKey => "missing_api_key",
            Self::InvalidApiKey => "invalid_api_key",
            Self::NsfwRequiresKey => "nsfw_requires_key",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::RateLimited => "rate_limited",
            Self::ServerError => "server_error",
            Self::Timeout => "timeout",
            Self::Network => "network",
            Self::InvalidJson => "invalid_json",
            Self::DirNotWritable => "dir_not_writable",
            Self::DiskFull => "disk_full",
            Self::Io => "io",
            Self::ConfigCorrupted => "config_corrupted",
            Self::StateCorrupted => "state_corrupted",
            Self::FilterMismatch => "filter_mismatch",
            Self::ImageDecode => "image_decode",
            Self::Cancelled => "cancelled",
        }
    }

    /// 由机器可读编码解析。
    #[must_use]
    pub fn from_code(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_code() == raw)
    }
}

impl serde::Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_code())
    }
}

impl<'de> serde::Deserialize<'de> for ErrorCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = <String as serde::Deserialize>::deserialize(deserializer)?;
        // 未知编码回退为通用 I/O 错误，避免单个脏值导致整份状态不可解析
        Ok(Self::from_code(&raw).unwrap_or(Self::Io))
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.i18n_key())
    }
}

/// core 层统一错误类型。
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// 校验失败，携带具体错误码
    #[error("{code}")]
    Validation {
        /// 错误码
        code: ErrorCode,
    },
    /// I/O 失败
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON 解析失败
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// URL 解析失败
    #[error("url error: {0}")]
    Url(#[from] url::ParseError),
    /// 携带错误码的运行期失败
    #[error("{code}: {detail}")]
    Coded {
        /// 错误码
        code: ErrorCode,
        /// 供排查的细节（已保证不含 API Key）
        detail: String,
    },
}

impl CoreError {
    /// 构造校验错误。
    #[must_use]
    pub const fn validation(code: ErrorCode) -> Self {
        Self::Validation { code }
    }

    /// 构造带细节的运行期错误。
    #[must_use]
    pub fn coded(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self::Coded {
            code,
            detail: detail.into(),
        }
    }

    /// 取出错误码；无法归类时返回 [`ErrorCode::Io`] 或 [`ErrorCode::InvalidJson`]。
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Validation { code } | Self::Coded { code, .. } => *code,
            Self::Io(_) => ErrorCode::Io,
            Self::Json(_) => ErrorCode::InvalidJson,
            Self::Url(_) => ErrorCode::Network,
        }
    }
}

/// 便捷结果别名。
pub type CoreResult<T> = Result<T, CoreError>;
