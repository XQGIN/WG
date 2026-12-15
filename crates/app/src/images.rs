//! 图片解码与缓存。
//!
//! GPUI 的 `img()` 支持 `Resource::Path`，但那条路径依赖应用显式提供的
//! [`gpui::AssetSource`]；本项目不注册资源源，因此统一走
//! [`gpui::ImageSource::Render`]：自己解码成 [`RenderImage`] 再交给 `img()`。
//!
//! 解码在后台线程完成（[`gpui::App::background_spawn`]），完成后写入缓存并递增代数，
//! 订阅了 [`ImageStore`] 全局的视图会收到通知并重绘。视图在解码期间先画占位块。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use gpui::{
    div, img, linear_color_stop, linear_gradient, prelude::*, App, Global, ImageSource, ObjectFit,
    Pixels, RenderImage,
};

use crate::theme::Theme;

/// 内嵌的应用标识（`assets/icon.png`，512×512）。
///
/// 与旧 Python 工程的 `icon/logo.png` 是同一份图案，随可执行文件一起编译，
/// 因此打包后的 exe 不依赖任何外部资源文件。
const LOGO_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// 内嵌标识的解码结果；`None` 表示解码失败（此时界面回退到文字标识）。
static LOGO: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();

/// 单张图片的解码状态。
enum Entry {
    /// 正在后台解码。
    Loading,
    /// 解码完成。
    Ready(Arc<RenderImage>),
    /// 解码失败；不重试（同一路径反复失败没有意义）。
    Failed,
}

/// 进程级图片缓存。
#[derive(Default)]
pub struct ImageStore {
    cache: HashMap<PathBuf, Entry>,
    /// 每次有图片就绪时递增，供订阅者判断是否需要重绘。
    generation: u64,
}

impl Global for ImageStore {}

impl ImageStore {
    /// 取出已就绪的图片；未就绪时返回 `None` 并在必要时触发后台解码。
    pub fn get_or_load(path: &Path, cx: &mut App) -> Option<Arc<RenderImage>> {
        if let Some(entry) = cx.global::<ImageStore>().cache.get(path) {
            return match entry {
                Entry::Ready(image) => Some(Arc::clone(image)),
                Entry::Loading | Entry::Failed => None,
            };
        }

        cx.global_mut::<ImageStore>()
            .cache
            .insert(path.to_path_buf(), Entry::Loading);

        let key = path.to_path_buf();
        let task = cx.background_spawn({
            let key = key.clone();
            async move { decode(&key) }
        });
        cx.spawn(async move |cx| {
            let decoded = task.await;
            cx.update(|cx| {
                let store = cx.global_mut::<ImageStore>();
                match decoded {
                    Ok(image) => {
                        store.cache.insert(key, Entry::Ready(Arc::new(image)));
                        store.generation += 1;
                    }
                    Err(err) => {
                        tracing::debug!(path = %key.display(), "图片解码失败: {err}");
                        store.cache.insert(key, Entry::Failed);
                    }
                }
            });
        })
        .detach();

        None
    }
}

/// 把 `image` 的 RGBA 缓冲解码为 GPUI 需要的 BGRA [`RenderImage`]。
pub fn render_image_from_rgba(pixels: image::RgbaImage) -> RenderImage {
    let mut pixels = pixels;
    // GPUI 期望 BGRA；与 gpui 自带解码路径保持一致。
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RenderImage::new(vec![image::Frame::new(pixels)])
}

/// 从磁盘解码图片。
fn decode(path: &Path) -> Result<RenderImage, image::ImageError> {
    let reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    use image::ImageDecoder as _;
    // 尊重 EXIF 方向，避免缩略图横竖颠倒。
    let orientation = decoder.orientation()?;
    let mut image = image::DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(render_image_from_rgba(image.into_rgba8()))
}

/// 取出内嵌的应用标识；进程内只解码一次。
pub fn logo() -> Option<Arc<RenderImage>> {
    LOGO.get_or_init(|| {
        image::load_from_memory(LOGO_PNG)
            .ok()
            .map(|image| Arc::new(render_image_from_rgba(image.into_rgba8())))
    })
    .clone()
}

/// 应用标识块：顶栏与关于页共用，保证两处图案一致。
///
/// 正常情况下渲染内嵌图标（透明底，图案自适应明暗主题）；仅当解码失败时回退到
/// 渐变底 + 「WG」字样，避免界面出现空白方块。
pub fn brand_mark(theme: &Theme, size: Pixels, radius: Pixels) -> gpui::Div {
    let container = div()
        .flex()
        .items_center()
        .justify_center()
        .size(size)
        .flex_none()
        .rounded(radius)
        .overflow_hidden();

    match logo() {
        Some(image) => container.child(
            img(ImageSource::Render(image))
                .size_full()
                .object_fit(ObjectFit::Contain),
        ),
        None => container
            .bg(linear_gradient(
                135.0,
                linear_color_stop(theme.accent, 0.0),
                linear_color_stop(theme.accent.opacity(0.72), 1.0),
            ))
            .child(
                div()
                    .text_size(theme.font.sm)
                    .text_color(theme.text.on_accent)
                    .child("WG"),
            ),
    }
}
