//! API Key 的安全封装。
//!
//! 设计目标：
//!
//! - `Debug` / `Display` **恒为脱敏输出**，因此任何 `{:?}`、`{}`、日志格式化都不会泄露明文。
//! - `Serialize` 写出明文，这是持久化所必需的（否则重启后 Key 丢失）。
//! - 显式取值只能通过 [`ApiKey::expose`]，该方法名本身即提示调用点需要审查。

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 脱敏占位符。
pub const MASK: &str = "***";

/// API Key。
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ApiKey(String);

impl ApiKey {
    /// 构造。首尾空白会被去除。
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into().trim().to_string())
    }

    /// 是否未配置。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 取出明文。**仅用于构造请求头与持久化**，不得用于日志或错误消息。
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// 脱敏表示。未配置时为空字符串，已配置时为 [`MASK`]。
    #[must_use]
    pub fn masked(&self) -> String {
        if self.is_empty() {
            String::new()
        } else {
            MASK.to_string()
        }
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ApiKey({})", self.masked())
    }
}

impl fmt::Display for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.masked())
    }
}

impl Serialize for ApiKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // 持久化需要明文；日志路径不经过 Serialize
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ApiKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::new(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 测试专用假值，与任何真实 Key 无关
    const FAKE: &str = "testkey0000000000000000000000fake";

    #[test]
    fn debug_never_leaks_plaintext() {
        let key = ApiKey::new(FAKE);
        let rendered = format!("{key:?}");
        assert!(!rendered.contains(FAKE), "{rendered}");
        assert_eq!(rendered, "ApiKey(***)");
    }

    #[test]
    fn display_never_leaks_plaintext() {
        let key = ApiKey::new(FAKE);
        assert_eq!(format!("{key}"), "***");
        assert!(!format!("{key}").contains(FAKE));
    }

    #[test]
    fn empty_key_masks_to_empty_string() {
        let key = ApiKey::default();
        assert!(key.is_empty());
        assert_eq!(key.masked(), "");
        assert_eq!(format!("{key:?}"), "ApiKey()");
    }

    #[test]
    fn serialization_writes_plaintext_for_persistence() {
        let key = ApiKey::new(FAKE);
        let json = serde_json::to_string(&key).unwrap();
        assert_eq!(json, format!("\"{FAKE}\""));
        let back: ApiKey = serde_json::from_str(&json).unwrap();
        assert_eq!(back, key);
    }

    #[test]
    fn config_debug_output_is_safe() {
        // AppConfig 的派生 Debug 会调用本类型的 Debug，因此整份配置打印也是安全的
        let key = ApiKey::new(FAKE);
        let rendered = format!("{:?}", vec![key.clone(), key]);
        assert!(!rendered.contains(FAKE), "{rendered}");
    }

    #[test]
    fn surrounding_whitespace_is_trimmed() {
        let key = ApiKey::new("  abc123  ");
        assert_eq!(key.expose(), "abc123");
    }

    #[test]
    fn expose_returns_plaintext() {
        assert_eq!(ApiKey::new(FAKE).expose(), FAKE);
    }
}
