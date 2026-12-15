//! 旧版配置迁移演练（只读）。
//!
//! 用法：
//!
//! ```text
//! cargo run --example migrate_check -- <包含 settings.json 的目录>
//! ```
//!
//! 该工具**不会修改传入目录**：它先把旧文件复制到系统临时目录，再在副本上执行
//! 迁移，因此可以安全地对用户的真实配置做验证。
//!
//! 输出中的 API Key 恒为脱敏形式（`ApiKey` 的 `Debug`/`Display` 已内建脱敏）。

use std::path::{Path, PathBuf};

use wallhaven_core::config::{AppConfig, ConfigSource};
use wallhaven_core::state::{ResumeState, StateSource};
use wallhaven_core::{build_search_url, redact_url};

fn copy_if_exists(src_dir: &Path, name: &str, dst_dir: &Path) -> bool {
    let src = src_dir.join(name);
    if !src.exists() {
        return false;
    }
    std::fs::copy(&src, dst_dir.join(name)).expect("copy");
    true
}

fn main() {
    let arg = std::env::args()
        .nth(1)
        .expect("用法: migrate_check <包含 settings.json 的目录>");
    let src_dir = PathBuf::from(arg);
    assert!(src_dir.is_dir(), "目录不存在: {}", src_dir.display());

    // 在临时目录中建立副本，避免触碰用户文件
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let work = std::env::temp_dir().join(format!("wallhaven_migrate_check_{stamp}"));
    std::fs::create_dir_all(&work).expect("create temp dir");

    let mut copied = Vec::new();
    for name in [
        "settings.json",
        ".download_state.json",
        "download_state.json",
    ] {
        if copy_if_exists(&src_dir, name, &work) {
            copied.push(name);
        }
    }
    println!("== 输入 ==");
    println!("源目录   : {}", src_dir.display());
    println!("工作副本 : {}", work.display());
    println!("已复制   : {copied:?}");
    if copied.is_empty() {
        println!("（未找到任何旧版文件，将验证默认值路径）");
    }

    println!("\n== 配置加载 ==");
    let outcome = AppConfig::load(&work);
    let source = match outcome.source {
        ConfigSource::Default => "默认值",
        ConfigSource::V2File => "settings.v2.json",
        ConfigSource::MigratedFromLegacy => "由旧版 settings.json 迁移",
    };
    println!("来源     : {source}");
    println!("损坏     : {}", outcome.corrupted);
    println!("备份     : {:?}", outcome.backup_path);
    if outcome.warnings.is_empty() {
        println!("告警     : 无");
    } else {
        println!("告警     :");
        for w in &outcome.warnings {
            println!("  - {w}");
        }
    }

    let cfg = &outcome.config;
    println!("\n== 迁移结果 ==");
    println!("schema_version      : {}", cfg.schema_version);
    println!("general.language    : {}", cfg.general.language);
    println!("general.theme       : {}", cfg.general.theme);
    println!("download.api_key    : {}（已脱敏）", cfg.download.api_key);
    println!("已配置 API Key      : {}", cfg.has_api_key());
    println!("download.dir        : {:?}", cfg.effective_download_dir());
    println!("download.concurrency: {}", cfg.download.concurrency);
    println!("download.timeout    : {}s", cfg.download.timeout_secs);
    println!("download.retry      : {}", cfg.download.retry_count);
    println!("download.page_size  : {}", cfg.download.preview_page_size);
    println!("filters.mode        : {}", cfg.filters.mode);
    println!("filters.categories  : {}", cfg.filters.categories);
    println!("filters.purity      : {}", cfg.filters.purity);
    println!("filters.sorting     : {}", cfg.filters.sorting);
    println!("filters.order       : {}", cfg.filters.order);
    println!("filters.ratios      : {:?}", cfg.filters.ratios);
    println!("filters.start_page  : {}", cfg.filters.start_page);
    println!("filters.page_count  : {}", cfg.filters.page_count);

    println!("\n== 生成的 API URL（不含 apikey）==");
    let query = cfg.query();
    match build_search_url(&query, cfg.filters.start_page) {
        Ok(url) => {
            assert!(!url.contains("apikey"), "URL 中不应出现 apikey");
            println!("{}", redact_url(&url));
        }
        Err(err) => println!("构造失败: {err}"),
    }

    println!("\n== 校验 ==");
    match cfg.validate_for_download() {
        Ok(()) => println!("可发起下载: 是"),
        Err(err) => println!("可发起下载: 否（{}）", err.code().i18n_key()),
    }

    println!("\n== 断点状态 ==");
    let state = ResumeState::load(&work);
    let source = match state.source {
        StateSource::None => "无",
        StateSource::V2 => "v2",
        StateSource::LegacyDot => "旧版 .download_state.json",
        StateSource::LegacyPlain => "旧版 download_state.json",
        StateSource::LegacyMerged => "旧版双文件合并",
    };
    println!("来源   : {source}");
    println!("损坏   : {}", state.corrupted);
    for w in &state.warnings {
        println!("  - {w}");
    }
    if let Some(s) = &state.state {
        println!("页区间 : {}..={}", s.current_page, s.last_page());
        println!("剩余页 : {}", s.remaining_pages());
        println!("与当前筛选匹配: {}", s.matches_query(&query));
        if let Some(fp) = &s.query_fingerprint {
            println!("指纹   : {fp}");
        }
    }

    println!("\n== 旧文件完整性 ==");
    for name in [
        "settings.json",
        ".download_state.json",
        "download_state.json",
    ] {
        let src = src_dir.join(name);
        if src.exists() {
            let meta = std::fs::metadata(&src).unwrap();
            println!(
                "{name}: 仍存在于源目录，大小 {} 字节（未被修改）",
                meta.len()
            );
        }
    }

    println!("\n完成。工作副本位于 {}，可手动删除。", work.display());
}
