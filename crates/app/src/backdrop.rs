//! 液态玻璃的「折射源」：预模糊背景图 + 程序化色晕。
//!
//! ## 为什么需要这一层
//!
//! GPUI 0.3.0 **不提供 `backdrop-filter`**（CSS 的 `backdrop-filter: blur()`），
//! 因此无法在绘制时对「某个元素背后的内容」做实时模糊。纯色背景上的半透明层看起来
//! 只是一块灰色，玻璃感无从谈起。
//!
//! 解决办法与 FluxDown 的桌面端一致：**把模糊提前算好**。背景图在加载时按用户设置的
//! 模糊强度做一次高斯模糊，之后所有玻璃层都叠在这张已经模糊的图上——视觉结果与实时
//! 毛玻璃等价，代价只是每次换图时解码一次。
//!
//! 没有设置背景图时，用三道低透明度的强调色晕代替，保证玻璃层后面始终有可折射的
//! 色彩变化。
//!
//! ## 加载策略
//!
//! - 文件大小上限 [`MAX_FILE_BYTES`]，超过直接拒绝（不读入内存）。
//! - 解码后最长边缩到 [`MAX_WIDTH`] × [`MAX_HEIGHT`]，**只缩不放**。
//! - 需要模糊时先缩小一半再模糊（模糊后细节本就丢失，可省一半算力）。
//! - 加载在后台线程完成；期间再次换图，旧结果按代数丢弃，不会出现闪烁回退。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    div, img, linear_color_stop, linear_gradient, prelude::*, App, Global, ImageSource,
    IntoElement, ObjectFit, RenderImage,
};

use image::ImageDecoder as _;

use crate::images::render_image_from_rgba;
use crate::theme::Theme;

/// 背景图文件大小上限；更大的文件不读入内存。
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// 解码后的最长边界（超出按比例缩小，从不放大）。
const MAX_WIDTH: u32 = 2560;
const MAX_HEIGHT: u32 = 1600;
/// 模糊半径的基准宽度：偏好里的百分比按 1920px 宽计。
const BLUR_REFERENCE_WIDTH: f32 = 1920.;
/// 模糊下限（半分辨率上的 sigma）。
///
/// 玻璃的「磨砂」由这一层承担：即使把模糊强度设为 0，也保留一层很轻的柔化，
/// 否则锐利的背景图会直接透出半透明面板，各层玻璃的质感就不统一了。
const MIN_BLUR_SIGMA: f32 = 1.2;

/// 背景层状态（应用私有全局）。
#[derive(Default)]
pub struct Backdrop {
    /// 最近一次请求的（路径, 模糊强度）。
    requested: Option<(String, u32)>,
    /// 请求代数，用于丢弃过期的加载结果。
    generation: u64,
    /// 当前生效的背景图。
    image: Option<Arc<RenderImage>>,
}

impl Global for Backdrop {}

impl Backdrop {
    /// 当前背景图。
    #[must_use]
    pub fn image(&self) -> Option<Arc<RenderImage>> {
        self.image.clone()
    }
}

/// 把偏好投影到背景图：期望图片不变则什么都不做。
pub fn apply(path: Option<&str>, blur_strength: u32, cx: &mut App) {
    let wanted = path
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| (p.to_string(), blur_strength));

    {
        let backdrop = cx.global_mut::<Backdrop>();
        if backdrop.requested == wanted {
            return;
        }
        backdrop.requested.clone_from(&wanted);
        backdrop.generation += 1;
    }
    let generation = cx.global::<Backdrop>().generation;

    let Some((path, blur)) = wanted else {
        cx.global_mut::<Backdrop>().image = None;
        return;
    };

    let path = PathBuf::from(path);
    let task = cx.background_spawn({
        let path = path.clone();
        async move { load(&path, blur) }
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            if cx.global::<Backdrop>().generation != generation {
                return;
            }
            let backdrop = cx.global_mut::<Backdrop>();
            match result {
                Ok(image) => backdrop.image = Some(Arc::new(image)),
                Err(err) => {
                    tracing::warn!(path = %path.display(), "背景图加载失败: {err}");
                    backdrop.image = None;
                }
            }
        });
    })
    .detach();
}

/// 背景层元素：窗口底色 + 背景图（或色晕）+ 压暗层。
///
/// 必须铺满整个窗口并置于所有玻璃层之下。`dim` 为压暗比例（0.0–1.0）。
pub fn render(theme: &Theme, dim: f32, cx: &mut App) -> impl IntoElement {
    let image = cx.global::<Backdrop>().image();
    let has_image = image.is_some();
    let dim = dim.clamp(0.0, 0.9);

    let mut layer = div().absolute().inset_0().bg(theme.window_bg);

    match image {
        Some(image) => {
            layer = layer.child(
                img(ImageSource::Render(image))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
            // 背景图上叠一层极淡的底色，避免图片与玻璃色阶冲突。
            layer = layer.child(div().absolute().inset_0().bg(theme.window_bg.opacity(0.18)));
        }
        None => {
            // 三道对角色晕：强调色在左上、成功色在右下、警告色在中下。
            layer = layer
                .child(div().absolute().inset_0().bg(linear_gradient(
                    135.0,
                    linear_color_stop(theme.accent.opacity(0.34), 0.0),
                    linear_color_stop(theme.accent.opacity(0.0), 0.72),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    315.0,
                    linear_color_stop(theme.semantic.success.opacity(0.26), 0.0),
                    linear_color_stop(theme.semantic.success.opacity(0.0), 0.68),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    200.0,
                    linear_color_stop(theme.semantic.warning.opacity(0.18), 0.0),
                    linear_color_stop(theme.semantic.warning.opacity(0.0), 0.6),
                )));
        }
    }

    // 压暗层：只在有背景图时生效。
    //
    // 背景图内容不可控，玻璃上的文字需要压暗才能保证可读；而程序生成的色晕本身
    // 就是浅色、对比度足够的，再叠一层压暗只会让**面板之间的缝隙**变成一圈深色描边——
    // 圆角越大，四角露出的压暗区域越大，看起来就像组件四角带了一圈阴影。
    if dim > 0.0 && has_image {
        layer = layer.child(
            div()
                .absolute()
                .inset_0()
                .bg(gpui::hsla(0.62, 0.3, 0.02, dim)),
        );
    }

    layer
}

/// 读取、解码并预处理背景图（BGRA，已按需缩小与模糊）。
fn load(path: &Path, blur: u32) -> Result<RenderImage, BackdropError> {
    let size = std::fs::metadata(path).map_err(BackdropError::Read)?.len();
    if size > MAX_FILE_BYTES {
        return Err(BackdropError::TooLarge {
            size,
            limit: MAX_FILE_BYTES,
        });
    }
    let reader = image::ImageReader::open(path)
        .map_err(BackdropError::Read)?
        .with_guessed_format()
        .map_err(BackdropError::Read)?;
    let mut decoder = reader.into_decoder().map_err(BackdropError::Decode)?;
    let orientation = decoder.orientation()?;
    let mut decoded = image::DynamicImage::from_decoder(decoder).map_err(BackdropError::Decode)?;
    decoded.apply_orientation(orientation);
    Ok(render_image_from_rgba(prepare(decoded.into_rgba8(), blur)))
}

/// 背景图加载失败。
#[derive(Debug, thiserror::Error)]
pub enum BackdropError {
    /// 读文件失败。
    #[error("cannot read image file: {0}")]
    Read(std::io::Error),
    /// 文件超过大小上限。
    #[error("image file is {size} bytes, larger than the {limit} byte limit")]
    TooLarge {
        /// 实际大小。
        size: u64,
        /// 上限。
        limit: u64,
    },
    /// 解码失败。
    #[error("cannot decode image: {0}")]
    Decode(#[from] image::ImageError),
}

/// 缩小到界限内；按模糊强度模糊（强度为 0 时仍保留 [`MIN_BLUR_SIGMA`] 的下限）。
fn prepare(image: image::RgbaImage, blur: u32) -> image::RgbaImage {
    let (width, height) = fit_within(image.width(), image.height(), MAX_WIDTH, MAX_HEIGHT);
    let mut image = resize_to(image, width, height);
    // 先缩小一半再模糊（模糊后细节本就丢失，可省一半算力）。
    image = resize_to(image, (width / 2).max(1), (height / 2).max(1));
    // 模糊强度 0-100 映射到 sigma：100% 时在 1920px 宽的图上约 32px。
    let sigma =
        (blur as f32 * 0.32 * image.width() as f32 / BLUR_REFERENCE_WIDTH).max(MIN_BLUR_SIGMA);
    image::imageops::fast_blur(&image, sigma)
}

fn resize_to(image: image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    if image.dimensions() == (width, height) {
        image
    } else {
        image::imageops::resize(&image, width, height, image::imageops::FilterType::Triangle)
    }
}

/// 等比缩小到 `max_width × max_height` 内；已在界限内则原样返回（从不放大）。
fn fit_within(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let scale = (max_width as f32 / width as f32).min(max_height as f32 / height as f32);
    let scaled = |side: u32| ((side as f32 * scale).round() as u32).clamp(1, u32::MAX);
    (scaled(width).min(max_width), scaled(height).min(max_height))
}
