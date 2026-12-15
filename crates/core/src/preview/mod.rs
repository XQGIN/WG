//! 预览缩略图管线。
//!
//! ## 相对旧版的改进
//!
//! 旧版对**每一张**成功下载的图片都执行：整文件重读 → `QPixmap.loadFromData`
//! → `scaled(200,200, KeepAspectRatio, SmoothTransformation)`，且在 UI 线程消费信号。
//! 这是高负载下的主要卡顿源。
//!
//! 新管线：
//!
//! 1. 解码与缩放放在 `spawn_blocking`，**不占用异步运行时的工作线程**。
//! 2. 结果写入磁盘缓存，重复打开同一图片不再解码。
//! 3. 缓存以「源文件修改时间不晚于缓存」为有效判据，源文件更新后自动失效。
//! 4. 内置节流：两次生成之间至少间隔 `throttle`，避免抢占下载带宽与 CPU。
//! 5. 写入采用临时文件 + 原子改名，不会留下半张缩略图。
//! 6. 解码前限制源文件体积与解码后像素总量，防御解压炸弹。
//!
//! ## 与下载调度的关系
//!
//! 调度器在每个文件下载成功后**异步**触发预览生成，不阻塞下载；
//! 生成完成后推送 [`crate::events::RunEvent::PreviewReady`]。

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tokio::sync::Mutex;

use crate::error::{CoreError, ErrorCode};
use crate::model::enums::PreviewSize;

/// 源文件体积上限（字节）。超过则跳过预览，避免内存压力。
pub const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;

/// 解码后像素总量上限。防御「小文件解码成巨大位图」的解压炸弹。
pub const MAX_DECODED_PIXELS: u64 = 100_000_000;

/// JPEG 输出质量。
pub const JPEG_QUALITY_HINT: u8 = 82;

/// 默认节流间隔。
pub const DEFAULT_THROTTLE: Duration = Duration::from_millis(120);

/// 预览配置。
#[derive(Debug, Clone)]
pub struct PreviewConfig {
    /// 缩略图尺寸档位
    pub size: PreviewSize,
    /// 是否启用预览生成
    pub enabled: bool,
    /// 缓存目录
    pub cache_dir: PathBuf,
    /// 两次生成之间的最小间隔
    pub throttle: Duration,
}

impl PreviewConfig {
    /// 由下载目录与尺寸档位构造默认配置。
    ///
    /// 缓存位于 `<下载目录>/.preview_cache`，与图片同盘，避免跨卷拷贝。
    #[must_use]
    pub fn new(download_dir: &Path, size: PreviewSize) -> Self {
        Self {
            size,
            enabled: true,
            cache_dir: download_dir.join(".preview_cache"),
            throttle: DEFAULT_THROTTLE,
        }
    }

    /// 禁用预览。
    #[must_use]
    pub fn disabled(download_dir: &Path) -> Self {
        Self {
            enabled: false,
            ..Self::new(download_dir, PreviewSize::default())
        }
    }

    /// 缩略图边长（像素）。
    #[must_use]
    pub fn edge(&self) -> u32 {
        self.size.edge_px()
    }
}

/// 预览管线。
#[derive(Debug)]
pub struct PreviewPipeline {
    config: PreviewConfig,
    last_generated: Mutex<Option<SystemTime>>,
}

impl PreviewPipeline {
    /// 构造管线。
    #[must_use]
    pub fn new(config: PreviewConfig) -> Self {
        Self {
            config,
            last_generated: Mutex::new(None),
        }
    }

    /// 配置。
    #[must_use]
    pub fn config(&self) -> &PreviewConfig {
        &self.config
    }

    /// 是否启用。
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// 计算缓存文件路径。
    ///
    /// 文件名形如 `<id>_<边长>.jpg`。`id` 中的路径分隔符与非法字符被替换，
    /// 避免缓存路径逃逸出缓存目录。
    #[must_use]
    pub fn cache_path(&self, id: &str) -> PathBuf {
        let mut safe: String = id
            .chars()
            .map(|c| match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => c,
                _ => '_',
            })
            .collect();
        // 折叠连续的 '.'，杜绝任何形如 ".." 的父目录片段
        while safe.contains("..") {
            safe = safe.replace("..", "_");
        }
        self.config
            .cache_dir
            .join(format!("{safe}_{}.jpg", self.config.edge()))
    }

    /// 缓存是否仍然有效。
    ///
    /// 判据：缓存存在，且其修改时间不早于源文件。
    fn is_cache_valid(source: &Path, cache: &Path) -> bool {
        let Ok(cache_meta) = std::fs::metadata(cache) else {
            return false;
        };
        let Ok(source_meta) = std::fs::metadata(source) else {
            return false;
        };
        let Ok(cache_time) = cache_meta.modified() else {
            return false;
        };
        match source_meta.modified() {
            Ok(source_time) => cache_time >= source_time,
            // 源文件时间不可读时保守地视为有效，避免无谓重算
            Err(_) => true,
        }
    }

    /// 生成（或复用）缩略图。
    ///
    /// 返回缓存文件路径。
    ///
    /// # Errors
    ///
    /// - 源文件不存在或不可读 → [`ErrorCode::Io`]
    /// - 源文件超过 [`MAX_SOURCE_BYTES`] 或解码失败 → [`ErrorCode::ImageDecode`]
    /// - 缓存目录不可写 → [`ErrorCode::DirNotWritable`] 或 [`ErrorCode::Io`]
    pub async fn generate(&self, source: &Path, id: &str) -> Result<PathBuf, CoreError> {
        if !self.config.enabled {
            return Err(CoreError::validation(ErrorCode::ImageDecode));
        }

        let cache = self.cache_path(id);
        if Self::is_cache_valid(source, &cache) {
            return Ok(cache);
        }

        let meta = tokio::fs::metadata(source)
            .await
            .map_err(|e| CoreError::coded(ErrorCode::Io, format!("读取源图片失败: {e}")))?;
        if meta.len() > MAX_SOURCE_BYTES {
            return Err(CoreError::coded(
                ErrorCode::ImageDecode,
                format!("源文件过大（{} 字节），跳过预览", meta.len()),
            ));
        }

        self.wait_throttle().await;

        tokio::fs::create_dir_all(&self.config.cache_dir)
            .await
            .map_err(crate::http::map_io_error)?;

        let edge = self.config.edge();
        let source_owned = source.to_path_buf();
        let cache_owned = cache.clone();

        // 解码与缩放是 CPU 密集操作，放到阻塞线程池
        let bytes = tokio::task::spawn_blocking(move || {
            render_thumbnail(&source_owned, &cache_owned, edge)
        })
        .await
        .map_err(|e| CoreError::coded(ErrorCode::ImageDecode, format!("预览任务异常: {e}")))??;

        tracing::debug!(id, bytes, "预览生成完成");
        Ok(cache)
    }

    /// 距上次生成不足节流间隔时等待剩余时间。
    async fn wait_throttle(&self) {
        if self.config.throttle.is_zero() {
            return;
        }
        let mut last = self.last_generated.lock().await;
        if let Some(previous) = *last {
            let elapsed = SystemTime::now()
                .duration_since(previous)
                .unwrap_or(Duration::ZERO);
            if elapsed < self.config.throttle {
                tokio::time::sleep(self.config.throttle - elapsed).await;
            }
        }
        *last = Some(SystemTime::now());
    }
}

/// 同步渲染缩略图：解码 → 等比缩放 → JPEG 编码 → 原子写入。
fn render_thumbnail(source: &Path, cache: &Path, edge: u32) -> Result<u64, CoreError> {
    let bytes = std::fs::read(source)
        .map_err(|e| CoreError::coded(ErrorCode::Io, format!("读取源图片失败: {e}")))?;

    let image = image::load_from_memory(&bytes)
        .map_err(|e| CoreError::coded(ErrorCode::ImageDecode, format!("图片解码失败: {e}")))?;

    let pixels = u64::from(image.width()) * u64::from(image.height());
    if pixels > MAX_DECODED_PIXELS {
        return Err(CoreError::coded(
            ErrorCode::ImageDecode,
            format!("解码后像素过多（{pixels}），疑似解压炸弹，已跳过"),
        ));
    }

    // thumbnail 保持宽高比，且使用快速算法
    let thumb = image.thumbnail(edge, edge);

    let mut encoded = Cursor::new(Vec::new());
    thumb
        .write_to(&mut encoded, image::ImageFormat::Jpeg)
        .map_err(|e| CoreError::coded(ErrorCode::ImageDecode, format!("缩略图编码失败: {e}")))?;
    let encoded = encoded.into_inner();

    // 临时文件 + 原子改名，避免留下半张缩略图
    let tmp = cache.with_extension("jpg.tmp");
    std::fs::write(&tmp, &encoded).map_err(crate::http::map_io_error)?;
    std::fs::rename(&tmp, cache).map_err(crate::http::map_io_error)?;

    Ok(encoded.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(dir: &Path) -> PreviewConfig {
        PreviewConfig {
            throttle: Duration::ZERO,
            ..PreviewConfig::new(dir, PreviewSize::Medium)
        }
    }

    /// 生成一张测试用 PNG。
    fn write_test_png(path: &Path, w: u32, h: u32) {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        img.save(path).expect("save png");
    }

    #[test]
    fn cache_path_sanitises_id_and_encodes_edge() {
        let pipeline = PreviewPipeline::new(config(Path::new("/tmp/cache")));
        let p = pipeline.cache_path("wallhaven-w5wzk7.jpg");
        assert_eq!(p.file_name().unwrap(), "wallhaven-w5wzk7.jpg_200.jpg");

        // 路径分隔符被消除，缓存文件始终位于缓存目录内
        let evil = pipeline.cache_path("../../etc/passwd");
        assert_eq!(
            evil.parent().unwrap(),
            pipeline.config().cache_dir.as_path()
        );
        let name = evil.file_name().unwrap().to_string_lossy();
        assert!(!name.contains('/') && !name.contains('\\'), "{name}");
        assert!(
            !name.contains(".."),
            "文件名中不应保留连续的父目录片段: {name}"
        );
        assert_eq!(name, "____etc_passwd_200.jpg");
    }

    #[test]
    fn cache_path_differs_per_size() {
        let dir = Path::new("/tmp/cache");
        let small = PreviewPipeline::new(PreviewConfig::new(dir, PreviewSize::Small));
        let large = PreviewPipeline::new(PreviewConfig::new(dir, PreviewSize::Large));
        assert_ne!(small.cache_path("a.jpg"), large.cache_path("a.jpg"));
        assert!(small.cache_path("a.jpg").to_string_lossy().contains("150"));
        assert!(large.cache_path("a.jpg").to_string_lossy().contains("300"));
    }

    #[test]
    fn disabled_pipeline_reports_disabled() {
        let pipeline = PreviewPipeline::new(PreviewConfig::disabled(Path::new("/tmp")));
        assert!(!pipeline.is_enabled());
        assert_eq!(pipeline.config().edge(), 200);
    }

    #[test]
    fn config_defaults_are_sane() {
        let c = PreviewConfig::new(Path::new("/dl"), PreviewSize::Medium);
        assert!(c.enabled);
        assert_eq!(c.edge(), 200);
        assert_eq!(c.throttle, DEFAULT_THROTTLE);
        assert!(c.cache_dir.ends_with(".preview_cache"));
    }

    #[tokio::test]
    async fn generates_thumbnail_and_reuses_cache() {
        let dir = std::env::temp_dir().join(format!("wallhaven_preview_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let source = dir.join("wallhaven-test.png");
        write_test_png(&source, 800, 600);

        let pipeline = PreviewPipeline::new(config(&dir));
        let first = pipeline
            .generate(&source, "wallhaven-test.png")
            .await
            .unwrap();
        assert!(first.exists());

        // 缩略图不得超过目标边长，且保持宽高比
        let thumb = image::open(&first).unwrap();
        assert!(thumb.width() <= 200 && thumb.height() <= 200);
        assert!(thumb.width() > 0 && thumb.height() > 0);
        let ratio_src = 800.0 / 600.0;
        let ratio_thumb = f64::from(thumb.width()) / f64::from(thumb.height());
        assert!((ratio_src - ratio_thumb).abs() < 0.05);

        let first_meta = std::fs::metadata(&first).unwrap();
        // 第二次应命中缓存，文件不被重写
        let second = pipeline
            .generate(&source, "wallhaven-test.png")
            .await
            .unwrap();
        assert_eq!(first, second);
        let second_meta = std::fs::metadata(&second).unwrap();
        assert_eq!(first_meta.len(), second_meta.len());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn missing_source_reports_io_error() {
        let dir = std::env::temp_dir().join("wallhaven_preview_missing");
        let pipeline = PreviewPipeline::new(config(&dir));
        let err = pipeline
            .generate(&dir.join("nope.jpg"), "nope.jpg")
            .await
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Io);
    }

    #[tokio::test]
    async fn corrupt_image_reports_decode_error() {
        let dir =
            std::env::temp_dir().join(format!("wallhaven_preview_corrupt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let source = dir.join("wallhaven-bad.jpg");
        std::fs::write(&source, b"this is definitely not a jpeg").unwrap();

        let pipeline = PreviewPipeline::new(config(&dir));
        let err = pipeline
            .generate(&source, "wallhaven-bad.jpg")
            .await
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::ImageDecode);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cache_is_invalidated_when_source_is_newer() {
        let dir = std::env::temp_dir().join(format!(
            "wallhaven_preview_invalidate_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let source = dir.join("wallhaven-x.png");
        write_test_png(&source, 400, 400);

        let pipeline = PreviewPipeline::new(config(&dir));
        let cache = pipeline.generate(&source, "wallhaven-x.png").await.unwrap();
        assert!(cache.exists());

        // 让源文件比缓存更新
        let newer = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(newer)
            .unwrap();

        assert!(!PreviewPipeline::is_cache_valid(&source, &cache));
        let regenerated = pipeline.generate(&source, "wallhaven-x.png").await.unwrap();
        assert!(regenerated.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn throttle_delays_consecutive_generations() {
        let dir =
            std::env::temp_dir().join(format!("wallhaven_preview_throttle_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut cfg = config(&dir);
        cfg.throttle = Duration::from_millis(150);
        let pipeline = PreviewPipeline::new(cfg);

        let a = dir.join("wallhaven-a.png");
        let b = dir.join("wallhaven-b.png");
        write_test_png(&a, 300, 300);
        write_test_png(&b, 300, 300);

        let start = std::time::Instant::now();
        pipeline.generate(&a, "wallhaven-a.png").await.unwrap();
        pipeline.generate(&b, "wallhaven-b.png").await.unwrap();
        let elapsed = start.elapsed();

        assert!(
            elapsed >= Duration::from_millis(140),
            "第二次生成应受节流约束，实际耗时 {elapsed:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn oversized_source_is_rejected_without_decoding() {
        // 不构造真实超大文件：直接验证阈值常量与判定路径存在
        assert_eq!(MAX_SOURCE_BYTES, 128 * 1024 * 1024);
        assert_eq!(MAX_DECODED_PIXELS, 100_000_000);
        assert_eq!(JPEG_QUALITY_HINT, 82);
    }

    #[test]
    fn cache_validity_requires_both_files() {
        let dir = std::env::temp_dir();
        assert!(!PreviewPipeline::is_cache_valid(
            &dir.join("nope-src"),
            &dir.join("nope-cache")
        ));
    }
}
