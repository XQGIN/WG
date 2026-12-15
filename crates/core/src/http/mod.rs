//! HTTP 客户端：分页请求与流式下载。
//!
//! ## 设计约束
//!
//! 1. **API Key 只走 `X-API-Key` 请求头**，永不进入 URL。
//! 2. 超时由 [`DownloadSettings::timeout_secs`] 派生（旧版硬编码 `(10, 30)`，从不读取该设置）。
//! 3. 重试策略显式建模：仅对 `429` / `5xx` / 超时 / 网络错误重试；
//!    `401` / `403` / `404` 立即失败，不浪费配额。
//! 4. `429` 优先遵守服务端的 `Retry-After`。
//! 5. 下载先写 `<name>.part`，成功后原子改名为正式文件名；
//!    失败或取消时删除 `.part`，避免半成品被后续运行误判为「已存在」。
//! 6. 错误消息与日志**不含 API Key**。
//!
//! ## 与旧版的行为差异
//!
//! | 项 | 旧版 | 新版 |
//! | --- | --- | --- |
//! | 超时 | 硬编码 `(10, 30)` | 由配置派生 |
//! | 401/403/404 | 403/404 计入 skipped，不重试 | 同样不重试，但错误码可区分 |
//! | 写盘 | 直接写正式文件名 | `.part` + 原子改名 |
//! | 重试 | `urllib3.Retry` + 手写循环叠加 | 单一显式策略 |

use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, REFERER, USER_AGENT as UA_HEADER,
};
use reqwest::{Client, Proxy, StatusCode};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::config::{ApiKey, DownloadSettings, ProxyMode};
use crate::error::{CoreError, ErrorCode};
use crate::meta::SearchResponse;
use crate::model::query::SearchQuery;
use crate::query::{build_search_url, redact_url, API_KEY_HEADER};

/// 请求头中的 User-Agent。
///
/// 旧版 Python 实现用的是浏览器 UA（见 `workers/download_thread.py` 的 `_create_session`），
/// 并且长期稳定可用。服务端对自定义 UA 的容忍度明显更低——这是「同一把 Key、同一个查询，
/// 旧版能下、新版偶发整页失败」最可能的差异来源，因此沿用浏览器 UA。
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// 请求头中的 Referer。图片 CDN 对来源有校验，旧版一直带这个头。
pub const REFERER_VALUE: &str = "https://wallhaven.cc/";

/// 读取 Windows 系统代理（WinINET）。
///
/// 只在 `ProxyEnable == 1` 时返回地址；`ProxyServer` 可能是 `host:port`，
/// 也可能是 `http=host:port;https=host:port` 的分协议形式，两种都支持。
#[cfg(windows)]
fn system_proxy() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").ok()?;
    if enabled == 0 {
        return None;
    }
    let raw: String = key.get_value("ProxyServer").ok()?;
    parse_proxy_server(&raw)
}

/// 非 Windows 平台没有统一的系统代理设置，返回 `None`（由环境变量兜底）。
#[cfg(not(windows))]
fn system_proxy() -> Option<String> {
    None
}

/// 解析 WinINET 的 `ProxyServer` 取值。
///
/// - `127.0.0.1:7890` → `http://127.0.0.1:7890`
/// - `http=127.0.0.1:7890;https=127.0.0.1:7891` → 优先取 `https`
fn parse_proxy_server(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let pick = |scheme: &str| {
        raw.split(';')
            .filter_map(|part| part.trim().split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case(scheme))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let host_port = pick("https")
        .or_else(|| pick("http"))
        .unwrap_or_else(|| raw.split(';').next().unwrap_or(raw).trim().to_string());
    if host_port.is_empty() {
        return None;
    }
    if host_port.starts_with("http://") || host_port.starts_with("https://") {
        Some(host_port)
    } else {
        Some(format!("http://{host_port}"))
    }
}

/// 每个主机保留的空闲连接数下限。
///
/// 旧版用 `HTTPAdapter(pool_connections=20, pool_maxsize=50)`；reqwest 默认只留 2 条，
/// 真并发下载时连接会被反复建立/关闭，这里按并发数放大。
const MIN_IDLE_PER_HOST: usize = 16;

/// 指数退避重试策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// 最大重试次数（不含首次尝试）
    pub max_retries: u32,
    /// 基础退避时长
    pub base_delay: Duration,
    /// 退避上限
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(15),
        }
    }
}

impl RetryPolicy {
    /// 由配置的重试次数构造。
    #[must_use]
    pub fn from_retry_count(retry_count: u32) -> Self {
        Self {
            max_retries: retry_count,
            ..Self::default()
        }
    }

    /// 第 `attempt` 次失败后的等待时长（`attempt` 从 0 起）。
    ///
    /// 指数退避并封顶：`min(base * 2^attempt, max)`。
    #[must_use]
    pub fn backoff(&self, attempt: u32) -> Duration {
        let factor = 2u64.saturating_pow(attempt.min(16));
        let millis = self.base_delay.as_millis() as u64;
        Duration::from_millis(millis.saturating_mul(factor)).min(self.max_delay)
    }

    /// 是否还应重试。
    #[must_use]
    pub fn should_retry(&self, attempt: u32, code: ErrorCode) -> bool {
        attempt < self.max_retries && code.is_retryable()
    }
}

/// 把 HTTP 状态码映射为错误码。
#[must_use]
pub fn map_status(status: StatusCode) -> ErrorCode {
    match status.as_u16() {
        401 => ErrorCode::Unauthorized,
        403 => ErrorCode::Forbidden,
        404 => ErrorCode::NotFound,
        429 => ErrorCode::RateLimited,
        500..=599 => ErrorCode::ServerError,
        _ => ErrorCode::Network,
    }
}

/// 解析 `Retry-After` 响应头（仅支持秒数形式）。
#[must_use]
pub fn parse_retry_after(value: Option<&reqwest::header::HeaderValue>) -> Option<Duration> {
    let raw = value?.to_str().ok()?.trim();
    raw.parse::<u64>().ok().map(Duration::from_secs)
}

/// 把 reqwest 错误映射为错误码。
#[must_use]
pub fn map_reqwest_error(err: &reqwest::Error) -> ErrorCode {
    if err.is_timeout() {
        ErrorCode::Timeout
    } else {
        ErrorCode::Network
    }
}

/// HTTP 客户端。
#[derive(Debug, Clone)]
pub struct HttpClient {
    inner: Client,
    api_key: ApiKey,
    retry: RetryPolicy,
    timeout: Duration,
}

impl HttpClient {
    /// 由下载设置构造。
    ///
    /// # Errors
    ///
    /// 客户端构建失败时返回 [`ErrorCode::Network`]。
    pub fn new(settings: &DownloadSettings) -> Result<Self, CoreError> {
        let timeout = Duration::from_secs(u64::from(settings.timeout_secs));
        // 连接超时取整体超时与 10 秒中的较小值，避免连接阶段长时间挂起
        let connect_timeout = timeout.min(Duration::from_secs(10));
        let mut headers = HeaderMap::new();
        headers.insert(UA_HEADER, HeaderValue::from_static(USER_AGENT));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,*/*;q=0.8",
            ),
        );
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("zh-CN,zh;q=0.8,en-US;q=0.5,en;q=0.3"),
        );
        headers.insert(REFERER, HeaderValue::from_static(REFERER_VALUE));

        let idle = usize::try_from(settings.concurrency.clamp(1, 10)).unwrap_or(3) * 2;
        let mut builder = Client::builder()
            .default_headers(headers)
            .pool_max_idle_per_host(idle.max(MIN_IDLE_PER_HOST))
            .timeout(timeout)
            .connect_timeout(connect_timeout);

        // 代理：reqwest 只认环境变量，**不读 Windows 系统代理**。
        // 实测直连 wallhaven.cc 会超时（WinError 10060），而系统代理可达，
        // 因此默认跟随系统的 WinINET 设置。
        builder = match settings.proxy_mode {
            ProxyMode::Off => builder.no_proxy(),
            ProxyMode::Custom => match settings.proxy_url.as_deref().map(str::trim) {
                Some(url) if !url.is_empty() => builder.proxy(Proxy::all(url).map_err(|e| {
                    CoreError::coded(ErrorCode::Network, format!("代理地址无效: {e}"))
                })?),
                // 选了自定义却没填地址：等价于关闭，避免静默走系统代理造成困惑。
                _ => builder.no_proxy(),
            },
            ProxyMode::System => match system_proxy() {
                Some(url) => {
                    tracing::info!(proxy = %url, "使用系统代理");
                    builder.proxy(Proxy::all(&url).map_err(|e| {
                        CoreError::coded(ErrorCode::Network, format!("系统代理地址无效: {e}"))
                    })?)
                }
                // 找不到系统代理时保持 reqwest 默认行为（仍会读环境变量）。
                None => builder,
            },
        };

        let inner = builder.build().map_err(|e| {
            CoreError::coded(ErrorCode::Network, format!("构建 HTTP 客户端失败: {e}"))
        })?;

        Ok(Self {
            inner,
            api_key: settings.api_key.clone(),
            retry: RetryPolicy::from_retry_count(settings.retry_count),
            timeout,
        })
    }

    /// 当前超时。
    #[must_use]
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// 重试策略。
    #[must_use]
    pub fn retry_policy(&self) -> RetryPolicy {
        self.retry
    }

    /// 是否已配置 API Key。
    #[must_use]
    pub fn has_api_key(&self) -> bool {
        !self.api_key.is_empty()
    }

    fn request(&self, url: &str) -> reqwest::RequestBuilder {
        let mut req = self.inner.get(url);
        if !self.api_key.is_empty() {
            req = req.header(API_KEY_HEADER, self.api_key.expose());
        }
        req
    }

    /// 发起请求并按策略重试，返回成功的响应体文本。
    async fn get_text(&self, url: &str) -> Result<String, CoreError> {
        // URL 永不含 API Key（走请求头），但仍经 redact 过滤以防万一
        let safe_url = redact_url(url);
        let mut attempt = 0u32;
        loop {
            let result = self.request(url).send().await;
            let (code, retry_after, detail) = match result {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        return resp.text().await.map_err(|e| {
                            CoreError::coded(
                                ErrorCode::Network,
                                format!("读取响应体失败: {e} (url={safe_url})"),
                            )
                        });
                    }
                    let retry_after =
                        parse_retry_after(resp.headers().get(reqwest::header::RETRY_AFTER));
                    (
                        map_status(status),
                        retry_after,
                        format!("HTTP {}", status.as_u16()),
                    )
                }
                Err(err) => (
                    map_reqwest_error(&err),
                    None,
                    format!(
                        "{err} (is_connect={}, is_request={})",
                        err.is_connect(),
                        err.is_request()
                    ),
                ),
            };

            if !self.retry.should_retry(attempt, code) {
                return Err(CoreError::coded(
                    code,
                    format!(
                        "请求失败（第 {attempt} 次尝试后放弃）: {} / {detail} (url={safe_url})",
                        code.as_code()
                    ),
                ));
            }

            let wait = retry_after.unwrap_or_else(|| self.retry.backoff(attempt));
            tracing::warn!(
                attempt = attempt + 1,
                max = self.retry.max_retries,
                code = code.as_code(),
                detail = %detail,
                url = %safe_url,
                wait_ms = wait.as_millis() as u64,
                "请求失败，准备重试"
            );
            tokio::time::sleep(wait).await;
            attempt += 1;
        }
    }

    /// 获取单页搜索结果。
    ///
    /// # Errors
    ///
    /// - URL 构造失败 → [`ErrorCode::InvalidStartPage`] 等校验错误
    /// - 401/403 → [`ErrorCode::Unauthorized`] / [`ErrorCode::Forbidden`]
    /// - 429/5xx/超时/网络 → 重试耗尽后返回对应错误码
    /// - 响应不是合法 JSON 或缺少 `meta`/`data` → [`ErrorCode::InvalidJson`]
    pub async fn fetch_page(
        &self,
        query: &SearchQuery,
        page: u32,
    ) -> Result<SearchResponse, CoreError> {
        let url = build_search_url(query, page)?;
        let body = self.get_text(&url).await?;
        let value: serde_json::Value = serde_json::from_str(&body).map_err(|e| {
            CoreError::coded(ErrorCode::InvalidJson, format!("响应不是合法 JSON: {e}"))
        })?;
        SearchResponse::from_json(&value)
            .ok_or_else(|| CoreError::coded(ErrorCode::InvalidJson, "响应缺少 meta 或 data 字段"))
    }

    /// 流式下载单个文件到 `dest`。
    ///
    /// 先写入同目录的 `<文件名>.part`，成功后原子改名。失败或取消时删除 `.part`。
    ///
    /// 返回写入的字节数。
    ///
    /// # Errors
    ///
    /// - 403/404 → [`ErrorCode::Forbidden`] / [`ErrorCode::NotFound`]（不重试）
    /// - 429/5xx/超时/网络 → 重试耗尽后返回对应错误码
    /// - 取消 → [`ErrorCode::Cancelled`]
    /// - 磁盘写入失败 → [`ErrorCode::Io`] 或 [`ErrorCode::DiskFull`]
    pub async fn download_to(
        &self,
        url: &str,
        dest: &Path,
        cancel: &CancellationToken,
    ) -> Result<u64, CoreError> {
        let part = part_path(dest);
        let mut attempt = 0u32;

        loop {
            if cancel.is_cancelled() {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(CoreError::validation(ErrorCode::Cancelled));
            }

            match self.download_once(url, dest, &part, cancel).await {
                Ok(bytes) => return Ok(bytes),
                Err(err) => {
                    // 无论成败都清理半成品，避免下次运行误判为「已存在」
                    let _ = tokio::fs::remove_file(&part).await;

                    let code = err.code();
                    if code == ErrorCode::Cancelled || !self.retry.should_retry(attempt, code) {
                        return Err(err);
                    }
                    let wait = self.retry.backoff(attempt);
                    tracing::warn!(
                        attempt = attempt + 1,
                        max = self.retry.max_retries,
                        code = code.as_code(),
                        wait_ms = wait.as_millis() as u64,
                        "下载失败，准备重试"
                    );
                    tokio::time::sleep(wait).await;
                    attempt += 1;
                }
            }
        }
    }

    async fn download_once(
        &self,
        url: &str,
        dest: &Path,
        part: &Path,
        cancel: &CancellationToken,
    ) -> Result<u64, CoreError> {
        let mut resp =
            self.request(url).send().await.map_err(|e| {
                CoreError::coded(map_reqwest_error(&e), format!("下载请求失败: {e}"))
            })?;

        let status = resp.status();
        if !status.is_success() {
            return Err(CoreError::coded(
                map_status(status),
                format!("下载返回 HTTP {}", status.as_u16()),
            ));
        }

        let mut file = tokio::fs::File::create(part).await.map_err(map_io_error)?;
        let mut written = 0u64;

        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => {
                    drop(file);
                    let _ = tokio::fs::remove_file(part).await;
                    return Err(CoreError::validation(ErrorCode::Cancelled));
                }
                chunk = resp.chunk() => {
                    match chunk {
                        Ok(Some(bytes)) => {
                            file.write_all(&bytes).await.map_err(map_io_error)?;
                            written += bytes.len() as u64;
                        }
                        Ok(None) => break,
                        Err(err) => {
                            return Err(CoreError::coded(
                                map_reqwest_error(&err),
                                format!("读取下载流失败: {err}"),
                            ));
                        }
                    }
                }
            }
        }

        file.flush().await.map_err(map_io_error)?;
        drop(file);

        tokio::fs::rename(part, dest).await.map_err(map_io_error)?;
        Ok(written)
    }
}

/// 计算 `.part` 临时文件路径。
#[must_use]
pub fn part_path(dest: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_string());
    dest.with_file_name(format!("{name}.part"))
}

/// 把 I/O 错误映射为带语义错误码的 [`CoreError`]。
#[must_use]
pub fn map_io_error(err: std::io::Error) -> CoreError {
    let code = match err.kind() {
        std::io::ErrorKind::PermissionDenied => ErrorCode::DirNotWritable,
        std::io::ErrorKind::StorageFull => ErrorCode::DiskFull,
        std::io::ErrorKind::NotFound => ErrorCode::DirNotWritable,
        _ => ErrorCode::Io,
    };
    CoreError::coded(code, err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn backoff_is_exponential_and_capped() {
        let policy = RetryPolicy {
            max_retries: 5,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(15),
        };
        assert_eq!(policy.backoff(0), Duration::from_secs(1));
        assert_eq!(policy.backoff(1), Duration::from_secs(2));
        assert_eq!(policy.backoff(2), Duration::from_secs(4));
        assert_eq!(policy.backoff(3), Duration::from_secs(8));
        assert_eq!(policy.backoff(4), Duration::from_secs(15), "封顶");
        assert_eq!(policy.backoff(100), Duration::from_secs(15), "不溢出");
    }

    #[test]
    fn backoff_never_exceeds_max_for_huge_attempts() {
        let policy = RetryPolicy::default();
        for attempt in [16, 31, 64, u32::MAX] {
            assert!(policy.backoff(attempt) <= policy.max_delay);
        }
    }

    #[test]
    fn retry_only_for_retryable_codes_within_budget() {
        let policy = RetryPolicy::from_retry_count(2);
        assert!(policy.should_retry(0, ErrorCode::RateLimited));
        assert!(policy.should_retry(1, ErrorCode::ServerError));
        assert!(!policy.should_retry(2, ErrorCode::ServerError), "预算耗尽");
        assert!(!policy.should_retry(0, ErrorCode::Unauthorized));
        assert!(!policy.should_retry(0, ErrorCode::Forbidden));
        assert!(!policy.should_retry(0, ErrorCode::NotFound));
        assert!(!policy.should_retry(0, ErrorCode::InvalidJson));
    }

    #[test]
    fn zero_retries_means_single_attempt() {
        let policy = RetryPolicy::from_retry_count(0);
        assert!(!policy.should_retry(0, ErrorCode::Timeout));
    }

    #[test]
    fn status_mapping_matches_documented_behaviour() {
        assert_eq!(
            map_status(StatusCode::UNAUTHORIZED),
            ErrorCode::Unauthorized
        );
        assert_eq!(map_status(StatusCode::FORBIDDEN), ErrorCode::Forbidden);
        assert_eq!(map_status(StatusCode::NOT_FOUND), ErrorCode::NotFound);
        assert_eq!(
            map_status(StatusCode::TOO_MANY_REQUESTS),
            ErrorCode::RateLimited
        );
        assert_eq!(
            map_status(StatusCode::INTERNAL_SERVER_ERROR),
            ErrorCode::ServerError
        );
        assert_eq!(map_status(StatusCode::BAD_GATEWAY), ErrorCode::ServerError);
        assert_eq!(
            map_status(StatusCode::SERVICE_UNAVAILABLE),
            ErrorCode::ServerError
        );
        assert_eq!(
            map_status(StatusCode::GATEWAY_TIMEOUT),
            ErrorCode::ServerError
        );
        assert_eq!(map_status(StatusCode::BAD_REQUEST), ErrorCode::Network);
    }

    #[test]
    fn retry_after_parses_seconds_only() {
        let ok = HeaderValue::from_static("5");
        assert_eq!(parse_retry_after(Some(&ok)), Some(Duration::from_secs(5)));

        let zero = HeaderValue::from_static("0");
        assert_eq!(parse_retry_after(Some(&zero)), Some(Duration::from_secs(0)));

        // HTTP 日期形式不支持，返回 None，由调用方回退到指数退避
        let date = HeaderValue::from_static("Wed, 21 Oct 2026 07:28:00 GMT");
        assert_eq!(parse_retry_after(Some(&date)), None);

        assert_eq!(parse_retry_after(None), None);
    }

    #[test]
    fn io_errors_map_to_semantic_codes() {
        use std::io::{Error, ErrorKind};
        assert_eq!(
            map_io_error(Error::new(ErrorKind::PermissionDenied, "x")).code(),
            ErrorCode::DirNotWritable
        );
        assert_eq!(
            map_io_error(Error::new(ErrorKind::StorageFull, "x")).code(),
            ErrorCode::DiskFull
        );
        assert_eq!(
            map_io_error(std::io::Error::other("x")).code(),
            ErrorCode::Io
        );
    }

    #[test]
    fn part_path_appends_suffix_preserving_extension() {
        let dest = Path::new("/tmp/wallhaven-abc.jpg");
        let part = part_path(dest);
        assert_eq!(part.file_name().unwrap(), "wallhaven-abc.jpg.part");
        assert_eq!(part.parent(), dest.parent());
    }

    #[test]
    fn part_path_handles_extensionless_and_unicode_names() {
        assert_eq!(
            part_path(Path::new("/tmp/无扩展名")).file_name().unwrap(),
            "无扩展名.part"
        );
    }

    #[test]
    fn client_derives_timeout_and_retry_from_settings() {
        let settings = DownloadSettings {
            timeout_secs: 45,
            retry_count: 5,
            ..DownloadSettings::default()
        };
        let client = HttpClient::new(&settings).unwrap();
        assert_eq!(client.timeout(), Duration::from_secs(45));
        assert_eq!(client.retry_policy().max_retries, 5);
        assert!(!client.has_api_key(), "默认不得内置任何 Key");
    }

    #[test]
    fn client_reports_key_presence_without_exposing_it() {
        let settings = DownloadSettings {
            api_key: ApiKey::new("testkey0000000000000000000000fake"),
            ..DownloadSettings::default()
        };
        let client = HttpClient::new(&settings).unwrap();
        assert!(client.has_api_key());
        let rendered = format!("{client:?}");
        assert!(!rendered.contains("testkey"), "{rendered}");
    }

    #[test]
    fn user_agent_is_browser_like() {
        assert!(USER_AGENT.starts_with("Mozilla/5.0"));
        assert!(USER_AGENT.contains("Chrome/"));
    }

    #[test]
    fn proxy_server_forms_are_parsed() {
        assert_eq!(
            parse_proxy_server("127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7891").as_deref(),
            Some("http://127.0.0.1:7891")
        );
        assert_eq!(
            parse_proxy_server("http://127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(parse_proxy_server(""), None);
        assert_eq!(parse_proxy_server("   "), None);
    }

    #[test]
    fn referer_points_at_wallhaven() {
        assert_eq!(REFERER_VALUE, "https://wallhaven.cc/");
    }
}
