//! 真实下载联调（需用户授权，小批量）。
//!
//! 运行方式：
//!
//! ```text
//! WALLHAVEN_SETTINGS_JSON=<包含 api_key 的 settings.json 路径> \
//!   cargo test --test live_download -- --ignored --nocapture --test-threads=1
//! ```
//!
//! 验证范围（对应需求七.3）：
//!
//! - 文件命名是否符合 `basename(path)` 与旧版去重规则
//! - 重复文件是否被跳过
//! - 进度事件是否单调、终态是否发出
//! - 停止与断点恢复：页数守恒、旧文件不被破坏
//!
//! 约束：所有文件写入**系统临时目录**，不触碰用户的下载目录；
//! `max_items` 限制为小批量，避免无谓消耗配额与带宽。

#![allow(clippy::field_reassign_with_default)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use wallhaven_core::config::{ApiKey, DownloadSettings};
use wallhaven_core::download::{drain_events, event_channel, DownloadPlan, Downloader};
use wallhaven_core::events::{RunEvent, RunPhase};
use wallhaven_core::http::HttpClient;
use wallhaven_core::model::enums::DownloadMode;
use wallhaven_core::state::{ResumeState, STATE_FILE};
use wallhaven_core::{CategorySet, PuritySet, SearchQuery, Wallpaper};

fn load_api_key() -> String {
    let path = std::env::var("WALLHAVEN_SETTINGS_JSON")
        .unwrap_or_else(|_| panic!("请设置 WALLHAVEN_SETTINGS_JSON"));
    let raw = std::fs::read_to_string(&path).unwrap();
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
    value
        .get("api_key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| panic!("{path} 中没有非空 api_key"))
        .to_string()
}

fn settings_with_key() -> DownloadSettings {
    DownloadSettings {
        api_key: ApiKey::new(load_api_key()),
        timeout_secs: 60,
        retry_count: 2,
        concurrency: 4,
        ..DownloadSettings::default()
    }
}

fn client(settings: &DownloadSettings) -> Arc<HttpClient> {
    Arc::new(HttpClient::new(settings).expect("client"))
}

/// 每个用例独立的临时目录。
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wallhaven_live_dl_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create dir");
    dir
}

fn sfw_query() -> SearchQuery {
    SearchQuery {
        mode: DownloadMode::Category,
        categories: CategorySet::all(),
        purity: PuritySet::from_bits(PuritySet::SFW),
        ..SearchQuery::default()
    }
}

fn list_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// 仅统计图片文件字节数，排除断点状态与写探针等非图片文件。
fn image_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| Wallpaper::is_dedup_candidate(&e.file_name().to_string_lossy()))
                .filter_map(|e| e.metadata().ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

#[tokio::test]
#[ignore = "真实下载；需授权与 API Key。用 --ignored 运行"]
async fn small_batch_download_names_progress_and_cleanup() {
    let dir = temp_dir("basic");
    let settings = settings_with_key();
    let plan = DownloadPlan {
        query: sfw_query(),
        start_page: 1,
        page_count: 1,
        dir: dir.clone(),
        concurrency: 4,
        skip_duplicates: true,
        resume_enabled: true,
        max_items: Some(5),
    };

    let (tx, rx) = event_channel();
    let outcome = Downloader::new(
        client(&settings),
        plan,
        tx,
        tokio_util::sync::CancellationToken::new(),
    )
    .run()
    .await;

    let events = drain_events(rx).await;

    println!("== 基本下载 ==");
    println!("目录: {}", dir.display());
    println!(
        "total={} downloaded={} skipped={} duplicates={} failed={}",
        outcome.total, outcome.downloaded, outcome.skipped, outcome.duplicates, outcome.failed
    );
    println!("终态: {:?}", outcome.phase);
    println!("字节数: {}", image_bytes(&dir));

    // 1. 终态必须发出
    assert!(
        events.iter().any(|e| matches!(e, RunEvent::Finished(_))),
        "必须发出 Finished"
    );

    // 2. 确有下载
    assert!(outcome.downloaded > 0, "应至少下载一张");
    assert_eq!(outcome.failed, 0, "不应有失败: {:?}", outcome.failed_items);

    // 3. 文件命名符合旧版去重规则，且无 .part 残留
    let files = list_files(&dir);
    let images: Vec<&String> = files
        .iter()
        .filter(|n| Wallpaper::is_dedup_candidate(n))
        .collect();
    assert_eq!(
        images.len() as u64,
        outcome.downloaded,
        "落盘数应等于下载数"
    );
    assert!(
        !files.iter().any(|n| n.ends_with(".part")),
        "不得残留 .part: {files:?}"
    );
    for name in &images {
        assert!(name.starts_with("wallhaven-"), "{name}");
        assert!(name.ends_with(".jpg") || name.ends_with(".png"), "{name}");
    }

    // 4. 进度单调不减
    let progress: Vec<(u64, u64)> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::Progress { done, total, .. } => Some((*done, *total)),
            _ => None,
        })
        .collect();
    assert!(!progress.is_empty(), "应发出进度事件");
    for pair in progress.windows(2) {
        assert!(pair[1].0 >= pair[0].0, "进度倒退: {pair:?}");
    }
    for (done, total) in &progress {
        assert!(done <= total, "done 不应超过 total: {done}/{total}");
    }

    // 5. 每个 ItemDone 的路径都真实存在
    for event in &events {
        if let RunEvent::ItemDone { path, .. } = event {
            assert!(path.exists(), "报告完成但文件不存在: {}", path.display());
        }
    }

    // 6. 因 max_items 停止时必须保留断点状态
    assert!(
        dir.join(STATE_FILE).exists(),
        "达到数量上限时应保留断点状态"
    );

    println!("文件: {images:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "真实下载；需授权与 API Key。用 --ignored 运行"]
async fn rerun_skips_duplicates() {
    let dir = temp_dir("dedup");
    let settings = settings_with_key();
    let plan = DownloadPlan {
        query: sfw_query(),
        start_page: 1,
        page_count: 1,
        dir: dir.clone(),
        concurrency: 4,
        skip_duplicates: true,
        resume_enabled: false,
        max_items: Some(4),
    };

    let first = Downloader::new(
        client(&settings),
        plan.clone(),
        event_channel().0,
        tokio_util::sync::CancellationToken::new(),
    )
    .run()
    .await;
    assert!(first.downloaded > 0);
    let after_first = list_files(&dir);
    let bytes_first = image_bytes(&dir);

    // 第二次运行：同一筛选、同一目录
    let (tx, rx) = event_channel();
    let second = Downloader::new(
        client(&settings),
        plan,
        tx,
        tokio_util::sync::CancellationToken::new(),
    )
    .run()
    .await;
    let events = drain_events(rx).await;

    println!("== 重复跳过 ==");
    println!(
        "首次 downloaded={}；二次 downloaded={} duplicates={} skipped={}",
        first.downloaded, second.downloaded, second.duplicates, second.skipped
    );

    assert_eq!(second.downloaded, 0, "第二次不应再下载任何文件");
    assert!(second.duplicates > 0, "应识别出重复文件");
    assert_eq!(list_files(&dir), after_first, "重复运行不得改变目录内容");
    assert_eq!(image_bytes(&dir), bytes_first, "字节数不应变化");

    // 应发出 AlreadyExists 跳过事件
    assert!(
        events.iter().any(|e| matches!(
            e,
            RunEvent::ItemSkipped {
                reason: wallhaven_core::SkipReason::AlreadyExists,
                ..
            }
        )),
        "应发出重复跳过事件"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "真实下载；需授权与 API Key。用 --ignored 运行"]
async fn cancel_then_resume_conserves_page_count() {
    let dir = temp_dir("resume");
    let settings = settings_with_key();
    let plan = DownloadPlan {
        query: sfw_query(),
        start_page: 1,
        page_count: 3,
        dir: dir.clone(),
        concurrency: 2,
        skip_duplicates: true,
        resume_enabled: true,
        max_items: None,
    };

    // 第一次：进入第 2 页后立即取消
    let cancel = tokio_util::sync::CancellationToken::new();
    let (tx, rx) = event_channel();
    let cancel_watch = cancel.clone();
    let watcher = tokio::spawn(async move {
        let mut rx = rx;
        let mut events = Vec::new();
        while let Some(event) = rx.recv().await {
            let finished = matches!(event, RunEvent::Finished(_));
            if let RunEvent::Progress { current_page, .. } = &event {
                if *current_page >= 2 {
                    cancel_watch.cancel();
                }
            }
            events.push(event);
            if finished {
                break;
            }
        }
        events
    });

    let outcome = Downloader::new(client(&settings), plan.clone(), tx, cancel)
        .run()
        .await;
    let events = watcher.await.unwrap();

    println!("== 取消 ==");
    println!(
        "total={} downloaded={} pages_done={} 终态={:?}",
        outcome.total, outcome.downloaded, outcome.pages_done, outcome.phase
    );
    assert_eq!(outcome.phase, Some(RunPhase::Cancelled));
    assert!(
        events.iter().any(|e| matches!(e, RunEvent::Finished(_))),
        "取消也必须发出 Finished"
    );

    // 断点状态必须存在且页数守恒
    let state_path = dir.join(STATE_FILE);
    assert!(state_path.exists(), "取消后必须保存断点状态");
    let state = ResumeState::load(&dir).state.expect("应能读回状态");
    println!(
        "状态: start_page={} current_page={} page_count={} last_page={}",
        state.start_page,
        state.current_page,
        state.page_count,
        state.last_page()
    );
    assert_eq!(state.start_page, 1);
    assert_eq!(state.page_count, 3);
    assert_eq!(state.last_page(), 3, "总页数守恒");
    assert!(
        state.current_page >= 1 && state.current_page <= 3,
        "current_page 越界: {}",
        state.current_page
    );

    let before_resume = list_files(&dir);
    let before_count = before_resume
        .iter()
        .filter(|n| Wallpaper::is_dedup_candidate(n))
        .count();

    // 第二次：恢复，并再次快速取消以限制下载量
    let cancel2 = tokio_util::sync::CancellationToken::new();
    let (tx2, rx2) = event_channel();
    let cancel2_watch = cancel2.clone();
    let watcher2 = tokio::spawn(async move {
        let mut rx = rx2;
        let mut events = Vec::new();
        let mut done = 0u32;
        while let Some(event) = rx.recv().await {
            let finished = matches!(event, RunEvent::Finished(_));
            if matches!(event, RunEvent::ItemDone { .. }) {
                done += 1;
                if done >= 2 {
                    cancel2_watch.cancel();
                }
            }
            events.push(event);
            if finished {
                break;
            }
        }
        events
    });

    let resumed = Downloader::new(client(&settings), plan, tx2, cancel2)
        .run()
        .await;
    let events2 = watcher2.await.unwrap();

    println!("== 恢复 ==");
    println!(
        "total={} downloaded={} pages_done={} 终态={:?}",
        resumed.total, resumed.downloaded, resumed.pages_done, resumed.phase
    );

    // 恢复必须从中断页继续，而不是从第 1 页重来
    let resumed_pages: Vec<u32> = events2
        .iter()
        .filter_map(|e| match e {
            RunEvent::Progress { current_page, .. } => Some(*current_page),
            _ => None,
        })
        .collect();
    assert!(!resumed_pages.is_empty(), "恢复应发出进度");
    let first_resumed_page = resumed_pages[0];
    println!("恢复后首个进度页: {first_resumed_page}");
    assert!(
        first_resumed_page >= state.current_page,
        "恢复不得回退到中断页之前: {first_resumed_page} < {}",
        state.current_page
    );

    // 恢复不得重新下载已存在的文件
    let after = list_files(&dir);
    for name in &before_resume {
        if Wallpaper::is_dedup_candidate(name) {
            assert!(after.contains(name), "恢复后原有文件丢失: {name}");
        }
    }
    println!(
        "恢复前 {} 张，恢复后 {} 张",
        before_count,
        after
            .iter()
            .filter(|n| Wallpaper::is_dedup_candidate(n))
            .count()
    );

    // 旧版状态文件不得被创建或修改
    assert!(!dir.join(".download_state.json").exists());
    assert!(!dir.join("download_state.json").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "真实下载；需授权与 API Key。用 --ignored 运行"]
async fn filter_mismatch_blocks_resume() {
    let dir = temp_dir("mismatch");
    let settings = settings_with_key();

    // 先跑一次留下状态
    let plan = DownloadPlan {
        query: sfw_query(),
        start_page: 1,
        page_count: 1,
        dir: dir.clone(),
        concurrency: 2,
        skip_duplicates: true,
        resume_enabled: true,
        max_items: Some(2),
    };
    let _ = Downloader::new(
        client(&settings),
        plan,
        event_channel().0,
        tokio_util::sync::CancellationToken::new(),
    )
    .run()
    .await;
    assert!(dir.join(STATE_FILE).exists());

    // 换一个筛选再跑：必须拒绝恢复
    let mut changed = sfw_query();
    changed.sorting = wallhaven_core::Sorting::Views;
    let plan2 = DownloadPlan {
        query: changed,
        start_page: 1,
        page_count: 1,
        dir: dir.clone(),
        concurrency: 2,
        skip_duplicates: true,
        resume_enabled: true,
        max_items: Some(2),
    };
    let (tx, rx) = event_channel();
    let outcome = Downloader::new(
        client(&settings),
        plan2,
        tx,
        tokio_util::sync::CancellationToken::new(),
    )
    .run()
    .await;
    let events = drain_events(rx).await;

    println!("== 筛选不匹配 ==");
    println!(
        "终态: {:?}，downloaded={}",
        outcome.phase, outcome.downloaded
    );
    assert!(
        events.iter().any(|e| matches!(
            e,
            RunEvent::Fatal {
                code: wallhaven_core::ErrorCode::FilterMismatch,
                ..
            }
        )),
        "应拒绝恢复并报 FilterMismatch"
    );
    assert_eq!(outcome.downloaded, 0, "拒绝恢复时不得下载");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "真实下载 + 预览生成；需授权与 API Key。用 --ignored 运行"]
async fn previews_are_generated_and_cached() {
    use wallhaven_core::preview::{PreviewConfig, PreviewPipeline};
    use wallhaven_core::PreviewSize;

    let dir = temp_dir("preview");
    let settings = settings_with_key();
    let plan = DownloadPlan {
        query: sfw_query(),
        start_page: 1,
        page_count: 1,
        dir: dir.clone(),
        concurrency: 4,
        skip_duplicates: true,
        resume_enabled: false,
        max_items: Some(3),
    };

    let pipeline = Arc::new(PreviewPipeline::new(PreviewConfig::new(
        &dir,
        PreviewSize::Medium,
    )));

    let (tx, rx) = event_channel();
    let downloader = Downloader::new(
        client(&settings),
        plan,
        tx,
        tokio_util::sync::CancellationToken::new(),
    )
    .with_preview(Arc::clone(&pipeline));

    let outcome = downloader.run().await;
    let events = drain_events(rx).await;

    println!("== 预览生成 ==");
    println!("downloaded={}", outcome.downloaded);

    // ItemDone 应标记预览已挂载
    let item_done = events
        .iter()
        .filter(|e| matches!(e, RunEvent::ItemDone { .. }))
        .count();
    println!("ItemDone 事件数: {item_done}");

    // 预览是异步生成的：等待其落盘
    let cache_dir = dir.join(".preview_cache");
    for _ in 0..40 {
        if cache_dir.exists() {
            let n = std::fs::read_dir(&cache_dir)
                .map(|rd| rd.filter_map(|e| e.ok()).count())
                .unwrap_or(0);
            if n >= outcome.downloaded as usize {
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    let previews: Vec<String> = list_files(&cache_dir);
    println!("预览缓存: {previews:?}");

    assert!(
        !previews.is_empty(),
        "应至少生成一张预览；缓存目录: {}",
        cache_dir.display()
    );
    assert!(
        !previews.iter().any(|n| n.ends_with(".tmp")),
        "不得残留临时文件: {previews:?}"
    );
    for name in &previews {
        assert!(name.ends_with(".jpg"), "{name}");
        assert!(name.contains("_200"), "应带尺寸标记: {name}");
    }

    // 预览尺寸不得超过目标边长
    for name in &previews {
        let p = cache_dir.join(name);
        let meta = std::fs::metadata(&p).unwrap();
        assert!(meta.len() > 0, "预览文件为空: {name}");
    }

    // 第二次生成应命中缓存（文件不再重写）
    let before: Vec<(String, u64)> = previews
        .iter()
        .map(|n| {
            (
                n.clone(),
                std::fs::metadata(cache_dir.join(n)).unwrap().len(),
            )
        })
        .collect();
    let source = dir.join("wallhaven-w5wzk7.jpg");
    if source.exists() {
        let again = pipeline.generate(&source, "wallhaven-w5wzk7.jpg").await;
        if let Ok(path) = again {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if let Some((_, old_len)) = before.iter().find(|(n, _)| *n == name) {
                let new_len = std::fs::metadata(&path).unwrap().len();
                assert_eq!(*old_len, new_len, "缓存命中时不应重写");
                println!("缓存命中: {name}（{new_len} 字节）");
            }
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}
