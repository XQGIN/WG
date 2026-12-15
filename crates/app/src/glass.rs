//! 液态玻璃基元。
//!
//! 「液态玻璃」由四层叠加而成，缺一不可：
//!
//! 1. **折射源**（[`crate::backdrop`]）：预模糊的背景图或色晕。
//! 2. **半透明底色**：`glass.fill`，让折射源透出来。
//! 3. **高光**：一条自上而下的线性渐变 + 顶部 1px 镜面线 + 边缘内侧的一圈高光线，
//!    模拟玻璃表面的反射。
//! 4. **投影**：近层与远层两道柔和阴影把层从背景里抬起来，内发光让边缘有厚度。
//!
//! 材质参数与 LeiBox liquid-glass 组件套件的卡片一致（见 [`crate::theme::GlassMaterial`]）：
//! 浅色玻璃不画亮边、深色玻璃在边缘内侧加一条白线，最外沿只留一条极淡的描边。
//!
//! 层级自低到高：[`GlassLevel::Chrome`] → [`Panel`] → [`Card`] → [`Overlay`]，
//! 越高的层越不透明、阴影越重。
//!
//! 所有容器都从 [`surface`] 起步，再由调用方追加内容；装饰层作为首个子节点，
//! 因此调用方追加的子节点一定画在装饰之上。

use gpui::{div, linear_color_stop, linear_gradient, prelude::*, Div, Pixels};

use crate::theme::{GlassLevel, Theme};

/// 一个带完整玻璃材质的容器。
///
/// - `radius`：圆角；传 [`Theme::radius`] 的某一级。
/// - 装饰层（高光渐变、顶部镜面线、边缘高光线）已作为首个子节点加入。
#[must_use]
pub fn surface(theme: &Theme, level: GlassLevel, radius: Pixels) -> Div {
    let material = theme.glass(level);

    div()
        .relative()
        .bg(material.fill)
        .border_1()
        .border_color(material.outline)
        .rounded(radius)
        .shadow(vec![material.shadow, material.shadow_far, material.glow])
        .child(sheen(theme, level, radius))
}

/// 玻璃表面的高光层：自上而下的渐变 + 顶部 1px 镜面线 + 边缘内侧的高光线 + 下沿暗边。
///
/// 单独暴露出来，便于给已经存在的容器追加高光而不必重建。
#[must_use]
pub fn sheen(theme: &Theme, level: GlassLevel, radius: Pixels) -> Div {
    let material = theme.glass(level);
    // 内侧高光线比外沿内缩 1px，贴着容器的描边。
    let inner_radius = gpui::px((f32::from(radius) - 1.0).max(0.0));

    div()
        .absolute()
        .inset_0()
        .rounded(radius)
        // 镜面反射：顶部亮，向下迅速衰减。
        //
        // 每一层渐变都必须自带圆角：容器的裁剪只按**矩形**生效，渐变若不自带圆角就会
        // 溢出到四角，圆角越大漏得越多，看起来像四角带了一圈光晕。
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(material.specular, 0.0),
                    linear_color_stop(material.specular.opacity(0.0), 0.55),
                )),
        )
        // 下沿暗边：让层有厚度，避免看起来像一张纸。
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(material.under.opacity(0.0), 0.7),
                    linear_color_stop(material.under, 1.0),
                )),
        )
        // 边缘内侧的高光线：一圈均匀的细线，深色玻璃上最明显。
        .child(
            div()
                .absolute()
                .top(gpui::px(1.))
                .left(gpui::px(1.))
                .right(gpui::px(1.))
                .bottom(gpui::px(1.))
                .rounded(inner_radius)
                .border_1()
                .border_color(material.line),
        )
        // 顶部 1px 镜面线：左右各内缩一个圆角半径，只画圆角之间的平直段。
        .child(
            div()
                .absolute()
                .top_0()
                .left(radius)
                .right(radius)
                .h(gpui::px(1.))
                .bg(material
                    .specular
                    .alpha(material.specular.a.clamp(0.0, 0.95))),
        )
}

/// 细分隔线。
#[must_use]
pub fn divider(theme: &Theme) -> Div {
    div().h(gpui::px(1.)).w_full().bg(theme.hairline)
}
