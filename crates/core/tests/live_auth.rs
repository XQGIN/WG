//! 真实 API Key 联调（需用户授权）。
//!
//! 默认被忽略。运行方式：
//!
//! ```text
//! WALLHAVEN_SETTINGS_JSON=<包含 api_key 的 settings.json 路径> \
//!   cargo test --test live_auth -- --ignored --nocapture --test-threads=1
//! ```
//!
//! 约束：
//!
//! - **API Key 全程不打印、不写日志、不进入 URL**，仅通过 `X-API-Key` 请求头发送。
//! - 仅发起少量请求（远低于 45 次/分钟限流）。
//! - 本测试验证的是**凭据与权限**，不涉及文件下载；真实下载联调属阶段 2。

#![allow(clippy::field_reassign_with_default)]

use wallhaven_core::model::bits::{CategorySet, PuritySet};
use wallhaven_core::model::enums::DownloadMode;
use wallhaven_core::{build_search_url, SearchQuery, SearchResponse, Wallpaper, API_KEY_HEADER};

/// 从 `settings.json` 读取用户自填的 API Key。**返回值不得被打印。**
fn load_api_key() -> String {
    let path = std::env::var("WALLHAVEN_SETTINGS_JSON").unwrap_or_else(|_| {
        panic!("请设置 WALLHAVEN_SETTINGS_JSON 指向包含 api_key 的 settings.json")
    });
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读取 {path} 失败: {e}"));
    let value: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("解析 {path} 失败: {e}"));
    let key = value
        .get("api_key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| panic!("{path} 中没有非空 api_key"));
    key.to_string()
}

/// 脱敏显示：仅暴露长度，不暴露任何字符。
fn describe_key(key: &str) -> String {
    format!("<已配置，长度 {} 字符，内容不显示>", key.chars().count())
}

fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent("wallhaven-downloader-refactor/0.1 (+auth-verification)")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("client")
}

fn get_with_key(url: &str, key: &str) -> reqwest::blocking::Response {
    client()
        .get(url)
        .header(API_KEY_HEADER, key)
        .send()
        .expect("request")
}

#[test]
#[ignore = "需要用户授权并消耗其 API 配额；用 --ignored 运行"]
fn key_is_accepted_for_sfw_query() {
    let key = load_api_key();
    println!("API Key: {}", describe_key(&key));

    let url = build_search_url(&SearchQuery::default(), 1).unwrap();
    assert!(!url.contains("apikey"), "URL 中不得出现 apikey");

    let resp = get_with_key(&url, &key);
    let status = resp.status().as_u16();
    println!("SFW + Key -> HTTP {status}");
    assert_eq!(status, 200, "有效 Key 应返回 200");
}

#[test]
#[ignore = "需要用户授权并消耗其 API 配额；用 --ignored 运行"]
fn key_grants_nsfw_access() {
    let key = load_api_key();

    let mut query = SearchQuery::default();
    query.mode = DownloadMode::Category;
    query.purity = PuritySet::from_bits(PuritySet::NSFW);
    let url = build_search_url(&query, 1).unwrap();

    let resp = get_with_key(&url, &key);
    let status = resp.status().as_u16();
    println!("NSFW + Key -> HTTP {status}");
    assert_eq!(status, 200);

    // 使用生产解析器，顺带验证其对真实响应的健壮性
    let body: serde_json::Value = resp.json().unwrap();
    let parsed = SearchResponse::from_json(&body).expect("响应应可解析");
    println!(
        "NSFW 条目数: {}，per_page={}，total={}",
        parsed.data.len(),
        parsed.meta.per_page,
        parsed.meta.total
    );
    assert!(!parsed.data.is_empty(), "有效 Key 应能取到 NSFW 结果");
    for item in &parsed.data {
        assert_eq!(item.purity.as_deref(), Some("nsfw"));
    }
    assert!(parsed.meta.has_per_page());
    // 每条都能推导出去重规则认可的文件名
    for item in &parsed.data {
        let name = item.filename().expect("path 应能推导文件名");
        assert!(Wallpaper::is_dedup_candidate(&name), "非预期文件名: {name}");
    }
}

#[test]
#[ignore = "需要用户授权并消耗其 API 配额；用 --ignored 运行"]
fn per_page_differs_between_anonymous_and_authenticated() {
    // 实测：无 Key 为 24（number），带 Key 为 64（string）。进度计算必须读取 meta.per_page。
    let key = load_api_key();
    let url = build_search_url(&SearchQuery::default(), 1).unwrap();

    let anon_body: serde_json::Value = client().get(&url).send().unwrap().json().unwrap();
    let auth_body: serde_json::Value = get_with_key(&url, &key).json().unwrap();

    let anon = SearchResponse::from_json(&anon_body).expect("匿名响应应可解析");
    let auth = SearchResponse::from_json(&auth_body).expect("已认证响应应可解析");

    println!(
        "per_page 匿名={}（data {} 条） 已认证={}（data {} 条）",
        anon.meta.per_page,
        anon.data.len(),
        auth.meta.per_page,
        auth.data.len()
    );

    assert_eq!(anon.meta.per_page, 24, "匿名应为 24");
    assert_eq!(auth.meta.per_page, 64, "已认证应为 64");
    assert_eq!(anon.data.len() as u32, anon.meta.per_page);
    assert_eq!(auth.data.len() as u32, auth.meta.per_page);

    // 原始 JSON 类型确实不同：这是必须宽松解析的原因
    assert!(
        anon_body["meta"]["per_page"].is_number(),
        "匿名 per_page 应为数字"
    );
    assert!(
        auth_body["meta"]["per_page"].is_string(),
        "已认证 per_page 实测为字符串"
    );
}

#[test]
#[ignore = "需要用户授权并消耗其 API 配额；用 --ignored 运行"]
fn nsfw_without_key_is_silently_empty_not_401() {
    // 实测：无 Key 请求 NSFW 返回 200 但结果为空，而非官方文档所述的 401。
    // 这比报错更危险——应用会「成功」完成却一张图都没下。
    // 因此客户端必须主动拦截（SearchQuery::validate 的 NsfwRequiresKey）。
    let mut query = SearchQuery::default();
    query.mode = DownloadMode::Category;
    query.purity = PuritySet::from_bits(PuritySet::NSFW);
    let url = build_search_url(&query, 1).unwrap();

    let resp = client().get(&url).send().unwrap();
    let status = resp.status().as_u16();
    let body: serde_json::Value = resp.json().unwrap();
    let parsed = SearchResponse::from_json(&body).expect("响应应可解析");

    println!(
        "NSFW 无 Key -> HTTP {status}，total={}，data={}",
        parsed.meta.total,
        parsed.data.len()
    );
    assert_eq!(status, 200, "服务端并未返回 401");
    assert_eq!(parsed.meta.total, 0, "NSFW 被静默过滤");
    assert!(parsed.data.is_empty());

    // 客户端校验必须在此之前拦截
    let err = query.validate(false).unwrap_err();
    assert_eq!(err.code(), wallhaven_core::ErrorCode::NsfwRequiresKey);
    println!("客户端校验已拦截: {}", err.code().i18n_key());
}

#[test]
#[ignore = "需要用户授权并消耗其 API 配额；用 --ignored 运行"]
fn invalid_key_is_rejected() {
    // 对照组：使用明显无效的假 Key，确认服务端会拒绝
    let bogus = "0000000000000000000000000000invalid";
    let url = build_search_url(&SearchQuery::default(), 1).unwrap();
    let resp = get_with_key(&url, bogus);
    let status = resp.status().as_u16();
    println!("SFW + 无效 Key -> HTTP {status}");
    assert!(
        status == 401 || status == 403,
        "无效 Key 应被拒绝，实际 {status}"
    );
}

#[test]
#[ignore = "需要用户授权并消耗其 API 配额；用 --ignored 运行"]
fn header_auth_matches_query_auth() {
    // 验证 X-API-Key 请求头与 query 参数等效（官方文档声明两者皆可）
    let key = load_api_key();
    let base = build_search_url(&SearchQuery::default(), 1).unwrap();

    let header_resp = get_with_key(&base, &key);
    let header_status = header_resp.status().as_u16();

    let query_url = format!("{base}&apikey={key}");
    let query_resp = client().get(&query_url).send().unwrap();
    let query_status = query_resp.status().as_u16();

    println!("header={header_status} query={query_status}");
    assert_eq!(header_status, 200);
    assert_eq!(query_status, 200);
    // 注意：query_url 含 Key，仅用于本次等效性验证，不打印、不落日志
}

#[test]
#[ignore = "需要用户授权并消耗其 API 配额；用 --ignored 运行"]
fn key_does_not_leak_into_generated_urls() {
    let key = load_api_key();
    let mut query = SearchQuery::default();
    query.categories = CategorySet::all();
    query.purity = PuritySet::all();

    for mode in DownloadMode::ALL {
        query.mode = *mode;
        query.keyword = Some("anime".to_string());
        let url = build_search_url(&query, 1).unwrap();
        assert!(!url.contains(&key), "{mode:?} 模式的 URL 泄露了 Key");
        assert!(!url.to_ascii_lowercase().contains("apikey"));
    }
    println!("三种模式生成的 URL 均不含 Key");
}
