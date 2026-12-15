//! 矢量图标。
//!
//! 用 [`gpui::canvas`] + [`PathBuilder`] 现场绘制，不依赖字体字形，也不依赖 SVG 资源源
//! （本应用未注册 `AssetSource`，`svg()` 无从加载）。
//!
//! 所有图标都在 24×24 的设计网格里描述，绘制时按目标尺寸等比缩放，因此任意尺寸下
//! 线宽与比例保持一致。

use gpui::{
    canvas, point, prelude::*, px, App, Bounds, Hsla, IntoElement, LineCap, LineJoin, PathBuilder,
    PathStyle, Pixels, Point, StrokeOptions, Window,
};

/// 图标种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// 下载（箭头落入托盘）
    Download,
    /// 新建 / 加号
    Plus,
    /// 停止（实心方块）
    Stop,
    /// 设置（推子）
    Sliders,
    /// 浅色主题（太阳）
    Sun,
    /// 深色主题（月亮）
    Moon,
    /// 搜索
    Search,
    /// 对勾
    Check,
    /// 关闭
    Close,
    /// 向下箭头
    ChevronDown,
    /// 向上箭头
    ChevronUp,
    /// 文件夹
    Folder,
    /// 链接
    Link,
    /// 复制（两个重叠的圆角矩形）
    Copy,
    /// 最小化
    Minimize,
    /// 最大化
    Maximize,
    /// 还原
    Restore,
    /// 图片占位
    Image,
    /// 警告
    Alert,
    /// 实心圆点
    Dot,
    /// 调色板
    Palette,
    /// 密度（横线组）
    Density,
}

/// 设计网格边长。
const GRID: f32 = 24.0;

/// 画一个图标。
///
/// - `size`：图标边长。
/// - `color`：描边/填充色。
/// - `stroke`：线宽（按 24 网格计，绘制时等比缩放）。
#[must_use]
pub fn icon(kind: Icon, size: Pixels, color: Hsla, stroke: f32) -> impl IntoElement {
    canvas(
        move |_bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| (kind, color, stroke),
        move |bounds: Bounds<Pixels>, (kind, color, stroke), window: &mut Window, _cx: &mut App| {
            let unit = bounds.size.width.as_f32() / GRID;
            if unit <= 0.0 {
                return;
            }
            let origin = bounds.origin;
            for path in build(kind, origin, unit, stroke * unit) {
                window.paint_path(path, color);
            }
        },
    )
    .size(size)
}

fn p(origin: Point<Pixels>, unit: f32, x: f32, y: f32) -> Point<Pixels> {
    point(origin.x + px(x * unit), origin.y + px(y * unit))
}

fn stroke_builder(width: f32) -> PathBuilder {
    let mut builder = PathBuilder::stroke(px(width));
    builder.style = PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        miter_limit: 4.0,
    });
    builder
}

/// 用两段圆弧画圆（闭合）。
fn circle(builder: &mut PathBuilder, origin: Point<Pixels>, unit: f32, cx: f32, cy: f32, r: f32) {
    let center = p(origin, unit, cx, cy);
    let radius = px(r * unit);
    builder.move_to(point(center.x + radius, center.y));
    builder.arc_to(
        point(radius, radius),
        px(0.),
        false,
        false,
        point(center.x - radius, center.y),
    );
    builder.arc_to(
        point(radius, radius),
        px(0.),
        false,
        false,
        point(center.x + radius, center.y),
    );
    builder.close();
}

/// 在圆弧上按角度采样点（角度为度，屏幕坐标系：0° 朝右，90° 朝下）。
fn arc_points(
    origin: Point<Pixels>,
    unit: f32,
    center: (f32, f32),
    radius: f32,
    angles: (f32, f32),
    steps: usize,
) -> Vec<Point<Pixels>> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let angle = (angles.0 + (angles.1 - angles.0) * t).to_radians();
            p(
                origin,
                unit,
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
        .collect()
}

fn build(kind: Icon, origin: Point<Pixels>, unit: f32, width: f32) -> Vec<gpui::Path> {
    let mut b = stroke_builder(width.max(0.75));

    match kind {
        Icon::Download => {
            b.move_to(p(origin, unit, 12.0, 3.5));
            b.line_to(p(origin, unit, 12.0, 15.0));
            b.move_to(p(origin, unit, 7.5, 10.5));
            b.line_to(p(origin, unit, 12.0, 15.0));
            b.line_to(p(origin, unit, 16.5, 10.5));
            b.move_to(p(origin, unit, 4.5, 18.0));
            b.line_to(p(origin, unit, 4.5, 20.5));
            b.line_to(p(origin, unit, 19.5, 20.5));
            b.line_to(p(origin, unit, 19.5, 18.0));
        }
        Icon::Plus => {
            b.move_to(p(origin, unit, 12.0, 5.0));
            b.line_to(p(origin, unit, 12.0, 19.0));
            b.move_to(p(origin, unit, 5.0, 12.0));
            b.line_to(p(origin, unit, 19.0, 12.0));
        }
        Icon::Stop => {
            let mut fill = PathBuilder::fill();
            fill.add_polygon(
                &[
                    p(origin, unit, 6.5, 6.5),
                    p(origin, unit, 17.5, 6.5),
                    p(origin, unit, 17.5, 17.5),
                    p(origin, unit, 6.5, 17.5),
                ],
                true,
            );
            return fill.build().into_iter().collect();
        }
        Icon::Sliders => {
            for (y, _knob) in [(7.0, 9.0), (12.0, 15.0), (17.0, 10.0)] {
                b.move_to(p(origin, unit, 4.0, y));
                b.line_to(p(origin, unit, 20.0, y));
            }
            // 推子用实心圆点，描边圆环在细线宽下会糊成一团。
            let mut fill = PathBuilder::fill();
            for (y, knob) in [(7.0, 9.0), (12.0, 15.0), (17.0, 10.0)] {
                circle(&mut fill, origin, unit, knob, y, 2.6);
            }
            return [b.build(), fill.build()].into_iter().flatten().collect();
        }
        Icon::Sun => {
            circle(&mut b, origin, unit, 12.0, 12.0, 4.0);
            for i in 0..8 {
                let angle = std::f32::consts::TAU * i as f32 / 8.0;
                let (sin, cos) = angle.sin_cos();
                b.move_to(p(origin, unit, 12.0 + cos * 6.6, 12.0 + sin * 6.6));
                b.line_to(p(origin, unit, 12.0 + cos * 9.0, 12.0 + sin * 9.0));
            }
        }
        Icon::Moon => {
            // 月牙：外圆弧（左侧） + 内圆弧（右侧偏移的圆），用多边形近似以保证形状确定。
            //
            // 外圆心 (11.5, 12)、半径 8.2，尖端在 θ = ∓70°；
            // 内圆心 (16, 12)、半径 7.89，恰好经过同一对尖端。
            let mut fill = PathBuilder::fill();
            let mut points = arc_points(origin, unit, (11.5, 12.0), 8.2, (-70.0, -290.0), 28);
            points.extend(arc_points(
                origin,
                unit,
                (16.0, 12.0),
                7.89,
                (102.4, 257.6),
                20,
            ));
            fill.add_polygon(&points, true);
            return fill.build().into_iter().collect();
        }
        Icon::Search => {
            circle(&mut b, origin, unit, 10.5, 10.5, 6.0);
            b.move_to(p(origin, unit, 15.0, 15.0));
            b.line_to(p(origin, unit, 20.0, 20.0));
        }
        Icon::Check => {
            b.move_to(p(origin, unit, 5.0, 12.5));
            b.line_to(p(origin, unit, 10.0, 17.5));
            b.line_to(p(origin, unit, 19.0, 6.5));
        }
        Icon::Close => {
            b.move_to(p(origin, unit, 6.0, 6.0));
            b.line_to(p(origin, unit, 18.0, 18.0));
            b.move_to(p(origin, unit, 18.0, 6.0));
            b.line_to(p(origin, unit, 6.0, 18.0));
        }
        Icon::ChevronDown => {
            b.move_to(p(origin, unit, 6.0, 9.5));
            b.line_to(p(origin, unit, 12.0, 15.5));
            b.line_to(p(origin, unit, 18.0, 9.5));
        }
        Icon::ChevronUp => {
            b.move_to(p(origin, unit, 6.0, 14.5));
            b.line_to(p(origin, unit, 12.0, 8.5));
            b.line_to(p(origin, unit, 18.0, 14.5));
        }
        Icon::Folder => {
            b.move_to(p(origin, unit, 3.5, 7.0));
            b.line_to(p(origin, unit, 3.5, 18.5));
            b.line_to(p(origin, unit, 20.5, 18.5));
            b.line_to(p(origin, unit, 20.5, 9.0));
            b.line_to(p(origin, unit, 12.5, 9.0));
            b.line_to(p(origin, unit, 10.0, 6.0));
            b.line_to(p(origin, unit, 3.5, 6.0));
            b.close();
        }
        Icon::Copy => {
            // 前面的矩形完整画出，后面的矩形只画露出来的两条边。
            b.move_to(p(origin, unit, 8.5, 8.5));
            b.line_to(p(origin, unit, 8.5, 19.5));
            b.line_to(p(origin, unit, 19.5, 19.5));
            b.line_to(p(origin, unit, 19.5, 8.5));
            b.close();
            b.move_to(p(origin, unit, 5.0, 15.5));
            b.line_to(p(origin, unit, 5.0, 5.0));
            b.line_to(p(origin, unit, 15.5, 5.0));
        }
        Icon::Link => {
            b.move_to(p(origin, unit, 10.0, 14.0));
            b.line_to(p(origin, unit, 14.0, 10.0));
            b.move_to(p(origin, unit, 13.5, 16.5));
            b.line_to(p(origin, unit, 11.0, 19.0));
            b.curve_to(p(origin, unit, 6.0, 14.0), p(origin, unit, 7.5, 19.5));
            b.curve_to(p(origin, unit, 11.0, 14.0), p(origin, unit, 5.0, 15.5));
            b.move_to(p(origin, unit, 10.5, 7.5));
            b.line_to(p(origin, unit, 13.0, 5.0));
            b.curve_to(p(origin, unit, 18.0, 10.0), p(origin, unit, 16.5, 4.5));
            b.curve_to(p(origin, unit, 13.0, 10.0), p(origin, unit, 19.0, 8.5));
        }
        Icon::Minimize => {
            b.move_to(p(origin, unit, 5.0, 12.0));
            b.line_to(p(origin, unit, 19.0, 12.0));
        }
        Icon::Maximize => {
            b.move_to(p(origin, unit, 5.5, 5.5));
            b.line_to(p(origin, unit, 18.5, 5.5));
            b.line_to(p(origin, unit, 18.5, 18.5));
            b.line_to(p(origin, unit, 5.5, 18.5));
            b.close();
        }
        Icon::Restore => {
            b.move_to(p(origin, unit, 5.0, 9.0));
            b.line_to(p(origin, unit, 5.0, 19.0));
            b.line_to(p(origin, unit, 15.0, 19.0));
            b.line_to(p(origin, unit, 15.0, 9.0));
            b.close();
            b.move_to(p(origin, unit, 9.0, 9.0));
            b.line_to(p(origin, unit, 9.0, 5.0));
            b.line_to(p(origin, unit, 19.0, 5.0));
            b.line_to(p(origin, unit, 19.0, 15.0));
            b.line_to(p(origin, unit, 15.0, 15.0));
        }
        Icon::Image => {
            b.move_to(p(origin, unit, 4.0, 5.5));
            b.line_to(p(origin, unit, 20.0, 5.5));
            b.line_to(p(origin, unit, 20.0, 18.5));
            b.line_to(p(origin, unit, 4.0, 18.5));
            b.close();
            b.move_to(p(origin, unit, 4.5, 16.5));
            b.line_to(p(origin, unit, 9.5, 11.5));
            b.line_to(p(origin, unit, 13.5, 15.0));
            b.line_to(p(origin, unit, 16.0, 12.5));
            b.line_to(p(origin, unit, 19.5, 16.0));
            circle(&mut b, origin, unit, 9.0, 9.0, 1.4);
        }
        Icon::Alert => {
            b.move_to(p(origin, unit, 12.0, 4.5));
            b.line_to(p(origin, unit, 21.0, 19.5));
            b.line_to(p(origin, unit, 3.0, 19.5));
            b.close();
            b.move_to(p(origin, unit, 12.0, 10.0));
            b.line_to(p(origin, unit, 12.0, 14.0));
            b.move_to(p(origin, unit, 12.0, 16.8));
            b.line_to(p(origin, unit, 12.0, 17.0));
        }
        Icon::Dot => {
            let mut fill = PathBuilder::fill();
            circle(&mut fill, origin, unit, 12.0, 12.0, 5.0);
            return fill.build().into_iter().collect();
        }
        Icon::Palette => {
            circle(&mut b, origin, unit, 12.0, 12.0, 8.5);
            circle(&mut b, origin, unit, 8.5, 10.0, 1.2);
            circle(&mut b, origin, unit, 12.0, 7.8, 1.2);
            circle(&mut b, origin, unit, 15.5, 10.0, 1.2);
            b.move_to(p(origin, unit, 12.0, 20.5));
            b.curve_to(p(origin, unit, 14.5, 17.0), p(origin, unit, 12.0, 17.5));
            b.curve_to(p(origin, unit, 12.0, 20.5), p(origin, unit, 14.0, 19.5));
        }
        Icon::Density => {
            for (i, y) in [6.5, 10.2, 13.8, 17.5].iter().enumerate() {
                let inset = if i % 2 == 0 { 4.5 } else { 7.5 };
                b.move_to(p(origin, unit, inset, *y));
                b.line_to(p(origin, unit, 24.0 - inset, *y));
            }
        }
    }

    b.build().into_iter().collect()
}
