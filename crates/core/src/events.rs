//! 运行阶段、事件与终态。
//!
//! UI 层通过 channel 消费 [`RunEvent`]，不在 UI 线程执行任何下载或阻塞 I/O。
//! 阶段枚举覆盖需求要求的全部状态：空闲、校验中、请求中、下载中、暂停/停止中、
//! 完成、部分失败、限流、取消、恢复。
//!
//! 约束：**任何终止路径都必须发出 [`RunEvent::Finished`]**，避免旧版
//! 「页面获取失败后直接 `return`、不发完成信号」导致 UI 永久停在「下载中」。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::ErrorCode;

/// 运行阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunPhase {
    /// 空闲
    Idle,
    /// 校验中
    Validating,
    /// 请求中（获取页面列表）
    Requesting,
    /// 下载中
    Downloading,
    /// 暂停/停止中
    Pausing,
    /// 恢复中
    Resuming,
    /// 限流等待
    RateLimited,
    /// 完成
    Completed,
    /// 部分失败
    PartialFailure,
    /// 已取消
    Cancelled,
}

impl RunPhase {
    /// 全部阶段。
    pub const ALL: &'static [Self] = &[
        Self::Idle,
        Self::Validating,
        Self::Requesting,
        Self::Downloading,
        Self::Pausing,
        Self::Resuming,
        Self::RateLimited,
        Self::Completed,
        Self::PartialFailure,
        Self::Cancelled,
    ];

    /// 本地化键。
    #[must_use]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::Idle => "status.phase.idle",
            Self::Validating => "status.phase.validating",
            Self::Requesting => "status.phase.requesting",
            Self::Downloading => "status.phase.downloading",
            Self::Pausing => "status.phase.pausing",
            Self::Resuming => "status.phase.resuming",
            Self::RateLimited => "status.phase.rate_limited",
            Self::Completed => "status.phase.completed",
            Self::PartialFailure => "status.phase.partial_failure",
            Self::Cancelled => "status.phase.cancelled",
        }
    }

    /// 是否为终态。终态下允许再次开始下载。
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Idle | Self::Completed | Self::PartialFailure | Self::Cancelled
        )
    }

    /// 是否正在运行（非终态）。运行中「开始」按钮必须禁用并给出文字原因。
    #[must_use]
    pub const fn is_running(self) -> bool {
        !self.is_terminal()
    }

    /// 是否允许发起新的下载。
    #[must_use]
    pub const fn allows_start(self) -> bool {
        self.is_terminal()
    }
}

/// 跳过原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// 文件已存在（重复跳过）
    AlreadyExists,
    /// 远端 404
    NotFound,
    /// 远端 403
    Forbidden,
    /// 用户取消
    Cancelled,
}

impl SkipReason {
    /// 本地化键。
    #[must_use]
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::AlreadyExists => "status.skip.already_exists",
            Self::NotFound => "status.skip.not_found",
            Self::Forbidden => "status.skip.forbidden",
            Self::Cancelled => "status.skip.cancelled",
        }
    }
}

/// 失败项。保留在断点状态中，用于失败计数与可重试列表。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedItem {
    /// 图片直链
    pub url: String,
    /// 文件名
    pub filename: String,
    /// 错误码
    pub code: ErrorCode,
    /// 已尝试次数
    pub attempts: u32,
}

/// 运行终态汇总。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RunOutcome {
    /// 终态阶段
    pub phase: Option<RunPhase>,
    /// 扫描到的图片总数
    pub total: u64,
    /// 成功下载数
    pub downloaded: u64,
    /// 跳过数（含重复）
    pub skipped: u64,
    /// 重复文件数
    pub duplicates: u64,
    /// 失败数
    pub failed: u64,
    /// 已完成页数
    pub pages_done: u32,
    /// 计划总页数
    pub pages_total: u32,
    /// 失败项列表，供重试
    pub failed_items: Vec<FailedItem>,
}

impl RunOutcome {
    /// 依据计数推导终态阶段。
    ///
    /// 规则：有失败项 → 部分失败；否则完成。取消由调用方显式指定。
    #[must_use]
    pub fn derive_phase(&self, cancelled: bool) -> RunPhase {
        if cancelled {
            RunPhase::Cancelled
        } else if self.failed > 0 {
            RunPhase::PartialFailure
        } else {
            RunPhase::Completed
        }
    }
}

/// 推送给 UI 的事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEvent {
    /// 阶段变更
    Phase(RunPhase),
    /// 进度更新
    Progress {
        /// 已处理条目数
        done: u64,
        /// 总条目数（未知时为 0）
        total: u64,
        /// 当前页
        current_page: u32,
        /// 当前文件名
        filename: String,
    },
    /// 单个文件下载完成
    ItemDone {
        /// 文件名
        filename: String,
        /// 落盘路径
        path: PathBuf,
        /// 是否已生成预览
        preview_ready: bool,
        /// 原图直链
        url: String,
        /// 宽度（像素）
        width: Option<u32>,
        /// 高度（像素）
        height: Option<u32>,
        /// 文件字节数
        file_size: Option<u64>,
        /// 类别
        category: Option<String>,
        /// 纯度
        purity: Option<String>,
    },
    /// 单个文件被跳过
    ItemSkipped {
        /// 文件名
        filename: String,
        /// 跳过原因
        reason: SkipReason,
    },
    /// 单个文件失败
    ItemFailed(FailedItem),
    /// 整页获取失败
    PageFailed {
        /// 页码
        page: u32,
        /// 错误码
        code: ErrorCode,
    },
    /// 致命错误：无法继续（如目录不可写、磁盘不足、校验失败）。
    ///
    /// 发出后必定紧随 [`RunEvent::Finished`]。
    Fatal {
        /// 错误码
        code: ErrorCode,
        /// 供排查的细节（已保证不含 API Key）
        detail: String,
    },
    /// 预览缩略图已生成
    PreviewReady {
        /// 源文件名
        filename: String,
        /// 缩略图缓存路径
        path: PathBuf,
    },
    /// 触发限流
    RateLimited {
        /// 建议等待秒数
        retry_after_secs: u64,
    },
    /// 运行结束。**任何终止路径都必须发出。**
    Finished(RunOutcome),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_set_covers_all_required_states() {
        // 需求要求：空闲、校验中、请求中、下载中、暂停/停止中、完成、部分失败、限流、取消、恢复
        assert_eq!(RunPhase::ALL.len(), 10);
        for phase in [
            RunPhase::Idle,
            RunPhase::Validating,
            RunPhase::Requesting,
            RunPhase::Downloading,
            RunPhase::Pausing,
            RunPhase::Resuming,
            RunPhase::RateLimited,
            RunPhase::Completed,
            RunPhase::PartialFailure,
            RunPhase::Cancelled,
        ] {
            assert!(RunPhase::ALL.contains(&phase));
            assert!(!phase.i18n_key().is_empty());
        }
    }

    #[test]
    fn phase_i18n_keys_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for phase in RunPhase::ALL {
            assert!(
                seen.insert(phase.i18n_key()),
                "重复键: {}",
                phase.i18n_key()
            );
        }
    }

    #[test]
    fn terminal_phases_allow_start() {
        for phase in RunPhase::ALL {
            let terminal = matches!(
                phase,
                RunPhase::Idle
                    | RunPhase::Completed
                    | RunPhase::PartialFailure
                    | RunPhase::Cancelled
            );
            assert_eq!(phase.is_terminal(), terminal, "{phase:?}");
            assert_eq!(phase.allows_start(), terminal, "{phase:?}");
            assert_eq!(phase.is_running(), !terminal, "{phase:?}");
        }
    }

    #[test]
    fn phase_serialization_is_snake_case() {
        let json = serde_json::to_string(&RunPhase::PartialFailure).unwrap();
        assert_eq!(json, "\"partial_failure\"");
        let back: RunPhase = serde_json::from_str(&json).unwrap();
        assert_eq!(back, RunPhase::PartialFailure);
    }

    #[test]
    fn outcome_derives_completed_when_clean() {
        let outcome = RunOutcome {
            total: 24,
            downloaded: 24,
            ..RunOutcome::default()
        };
        assert_eq!(outcome.derive_phase(false), RunPhase::Completed);
    }

    #[test]
    fn outcome_derives_partial_failure_when_any_failed() {
        let outcome = RunOutcome {
            total: 24,
            downloaded: 20,
            failed: 4,
            ..RunOutcome::default()
        };
        assert_eq!(outcome.derive_phase(false), RunPhase::PartialFailure);
    }

    #[test]
    fn cancellation_overrides_other_phases() {
        let outcome = RunOutcome {
            failed: 3,
            ..RunOutcome::default()
        };
        assert_eq!(outcome.derive_phase(true), RunPhase::Cancelled);
    }

    #[test]
    fn failed_item_round_trips() {
        let item = FailedItem {
            url: "https://w.wallhaven.cc/full/w5/wallhaven-w5wzk7.jpg".to_string(),
            filename: "wallhaven-w5wzk7.jpg".to_string(),
            code: ErrorCode::Timeout,
            attempts: 3,
        };
        let json = serde_json::to_string(&item).unwrap();
        let back: FailedItem = serde_json::from_str(&json).unwrap();
        assert_eq!(back, item);
    }

    #[test]
    fn error_code_serialization_round_trips_for_every_variant() {
        for code in ErrorCode::ALL {
            let json = serde_json::to_string(code).unwrap();
            let back: ErrorCode = serde_json::from_str(&json).unwrap();
            assert_eq!(back, *code, "{code:?}");
            assert_eq!(ErrorCode::from_code(code.as_code()), Some(*code));
        }
    }

    #[test]
    fn error_code_codes_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for code in ErrorCode::ALL {
            assert!(seen.insert(code.as_code()), "重复编码: {}", code.as_code());
        }
    }

    #[test]
    fn unknown_error_code_falls_back_instead_of_failing() {
        let back: ErrorCode = serde_json::from_str("\"not_a_code\"").unwrap();
        assert_eq!(back, ErrorCode::Io);
    }

    #[test]
    fn error_code_i18n_keys_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for code in ErrorCode::ALL {
            assert!(seen.insert(code.i18n_key()), "重复键: {}", code.i18n_key());
        }
    }

    #[test]
    fn retryable_and_blocking_classifications_are_disjoint() {
        for code in ErrorCode::ALL {
            assert!(
                !(code.is_retryable() && code.blocks_start()),
                "{code:?} 不应同时可重试且阻止开始"
            );
        }
    }

    #[test]
    fn rate_limit_and_server_errors_are_retryable() {
        assert!(ErrorCode::RateLimited.is_retryable());
        assert!(ErrorCode::ServerError.is_retryable());
        assert!(ErrorCode::Timeout.is_retryable());
        assert!(!ErrorCode::Unauthorized.is_retryable());
        assert!(!ErrorCode::InvalidJson.is_retryable());
    }

    #[test]
    fn credential_errors_point_to_settings() {
        assert!(ErrorCode::MissingApiKey.needs_settings());
        assert!(ErrorCode::InvalidApiKey.needs_settings());
        assert!(ErrorCode::NsfwRequiresKey.needs_settings());
        assert!(!ErrorCode::Timeout.needs_settings());
    }

    #[test]
    fn validation_errors_block_start() {
        for code in [
            ErrorCode::EmptyQuery,
            ErrorCode::NoCategory,
            ErrorCode::NoPurity,
            ErrorCode::InvalidStartPage,
            ErrorCode::InvalidPageCount,
            ErrorCode::FilterMismatch,
        ] {
            assert!(code.blocks_start(), "{code:?}");
        }
        assert!(!ErrorCode::Timeout.blocks_start());
    }

    #[test]
    fn outcome_round_trips_with_defaults() {
        let outcome = RunOutcome {
            phase: Some(RunPhase::PartialFailure),
            total: 48,
            downloaded: 40,
            skipped: 5,
            duplicates: 5,
            failed: 3,
            pages_done: 2,
            pages_total: 2,
            failed_items: vec![FailedItem {
                url: "u".to_string(),
                filename: "f.jpg".to_string(),
                code: ErrorCode::ServerError,
                attempts: 3,
            }],
        };
        let json = serde_json::to_string(&outcome).unwrap();
        let back: RunOutcome = serde_json::from_str(&json).unwrap();
        assert_eq!(back, outcome);
    }

    #[test]
    fn outcome_missing_fields_fall_back_to_defaults() {
        let back: RunOutcome = serde_json::from_str("{}").unwrap();
        assert_eq!(back, RunOutcome::default());
    }

    #[test]
    fn skip_reason_i18n_keys_are_unique() {
        let keys = [
            SkipReason::AlreadyExists.i18n_key(),
            SkipReason::NotFound.i18n_key(),
            SkipReason::Forbidden.i18n_key(),
            SkipReason::Cancelled.i18n_key(),
        ];
        let unique: std::collections::BTreeSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }
}
