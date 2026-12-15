//! 设计 token：颜色、玻璃层级、间距、圆角、字号与动效。
//!
//! 所有视觉常量都从 [`wallhaven_core::theme::ThemeTokens`] 派生，因此用户在设置里改动的
//! 主题模式、配色方案、玻璃透明度、模糊强度、阴影强度、圆角、字号缩放与间距密度
//! 都能实时反映到界面上，界面代码里不出现任何硬编码颜色或尺寸。
//!
//! ## 液态玻璃的层级模型
//!
//! GPUI 0.3.0 **没有 `backdrop-filter`**（见 `backdrop.rs` 的说明），因此玻璃感由四层叠加构成：
//!
//! | 层 | 作用 | 实现 |
//! |---|---|---|
//! | 折射源 | 让半透明层后面有东西可透 | 预模糊的背景图 / 色晕 |
//! | 底色 | 半透明填充 | `glass[level].fill` |
//! | 高光 | 顶部镜面反射 + 边缘反光 | 线性渐变 + 1px 亮边 |
//! | 投影 | 把层从背景里"抬"出来 | `BoxShadow`（含 `inset` 内发光） |
//!
//! 层级越高越不透明、阴影越重：chrome（栏）< panel（容器）< card（卡片）< overlay（弹层）。

use gpui::{hsla, px, BoxShadow, Hsla, Pixels};

use wallhaven_core::config::AppearanceSettings;
use wallhaven_core::theme::ThemeTokens;
use wallhaven_core::ThemeMode;

/// 玻璃层级。自低到高对应界面从外到内的嵌套深度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassLevel {
    /// 活动栏 / 顶栏 / 状态栏：最外层，透明度最高。
    Chrome,
    /// 主内容容器（任务列表、详情面板）。
    Panel,
    /// 容器内的卡片、行悬停态。
    Card,
    /// 弹层：下拉、对话框、菜单。
    Overlay,
}

impl GlassLevel {
    /// 相对玻璃透明度的倍率。数值越大越不透明。
    const fn opacity_factor(self) -> f32 {
        match self {
            Self::Chrome => 0.50,
            Self::Panel => 0.62,
            Self::Card => 0.78,
            Self::Overlay => 1.18,
        }
    }

    /// 阴影强度倍率。
    const fn shadow_factor(self) -> f32 {
        match self {
            Self::Chrome => 0.35,
            Self::Panel => 0.6,
            Self::Card => 0.8,
            Self::Overlay => 1.0,
        }
    }

    /// 顶部高光条的不透明度倍率。
    const fn specular_factor(self) -> f32 {
        match self {
            Self::Chrome => 0.55,
            Self::Panel => 0.8,
            Self::Card => 1.0,
            Self::Overlay => 1.0,
        }
    }
}

/// 单个玻璃层级的材质参数。
///
/// 参数取自 LeiBox liquid-glass 组件套件的卡片材质（`glass-card.tsx` 的 `CARD_OPTICS`）：
/// 浅色玻璃不画亮边、只靠两层柔和投影抬起；深色玻璃在边缘内侧加一条 45% 的白线，
/// 最外沿再压一条极淡的黑描边。GPUI 没有 `backdrop-filter`，所以「磨砂」由预模糊的
/// 折射源承担（见 [`crate::backdrop`]），这里只描述玻璃本身。
#[derive(Debug, Clone)]
pub struct GlassMaterial {
    /// 半透明底色。
    pub fill: Hsla,
    /// 顶部高光（镜面反射），用于渐变上沿。
    pub specular: Hsla,
    /// 边缘内侧的高光线（贴着边缘的一圈细线）。
    pub line: Hsla,
    /// 最外沿的描边（极淡，用来在亮背景上界定边缘）。
    pub outline: Hsla,
    /// 交互控件（按钮、标签、输入框）使用的描边色。
    pub rim: Hsla,
    /// 下沿的暗边，让层有厚度。
    pub under: Hsla,
    /// 近层投影。
    pub shadow: BoxShadow,
    /// 远层投影（与 [`Self::shadow`] 组成两层柔和阴影）。
    pub shadow_far: BoxShadow,
    /// 内发光（模拟玻璃内部散射）。
    pub glow: BoxShadow,
}

/// 文字与图标的三级色阶。
#[derive(Debug, Clone, Copy)]
pub struct TextColors {
    /// 主文字。
    pub primary: Hsla,
    /// 次要文字（标签、说明）。
    pub secondary: Hsla,
    /// 三级文字（占位、禁用）。
    pub tertiary: Hsla,
    /// 强调色上的文字。
    pub on_accent: Hsla,
}

/// 间距栅格。单位为逻辑像素，已按「间距密度」缩放。
#[derive(Debug, Clone, Copy)]
pub struct Spacing {
    /// 2px 级：行内紧凑间距。
    pub xxs: Pixels,
    /// 4px 级。
    pub xs: Pixels,
    /// 8px 级。
    pub sm: Pixels,
    /// 12px 级。
    pub md: Pixels,
    /// 16px 级。
    pub lg: Pixels,
    /// 24px 级。
    pub xl: Pixels,
    /// 32px 级。
    pub xxl: Pixels,
}

impl Spacing {
    fn new(density: f32) -> Self {
        let u = |base: f32| px((base * density).round().max(1.0));
        Self {
            xxs: u(2.0),
            xs: u(4.0),
            sm: u(8.0),
            md: u(12.0),
            lg: u(16.0),
            xl: u(24.0),
            xxl: u(32.0),
        }
    }
}

/// 圆角。已按「圆角半径」设置缩放。
#[derive(Debug, Clone, Copy)]
pub struct Radius {
    /// 小圆角：chip、徽标、进度条。
    pub sm: Pixels,
    /// 中圆角：按钮、输入框。
    pub md: Pixels,
    /// 大圆角：卡片、面板。
    pub lg: Pixels,
    /// 超大圆角：对话框。
    pub xl: Pixels,
    /// 胶囊形。
    pub pill: Pixels,
}

impl Radius {
    fn new(corner: f32) -> Self {
        // 小元件不宜用大圆角：按比例收敛，避免 chip 被圆成圆形。
        let s = corner / 12.0;
        Self {
            sm: px((4.0 * s).round().clamp(0.0, 10.0)),
            md: px((8.0 * s).round().clamp(0.0, 18.0)),
            lg: px(corner.round().clamp(0.0, 32.0)),
            xl: px((corner * 1.5).round().clamp(0.0, 40.0)),
            pill: px(999.0),
        }
    }
}

/// 字号。已按「字号缩放」缩放。
#[derive(Debug, Clone, Copy)]
pub struct Fonts {
    /// 徽标、辅助说明。
    pub xs: Pixels,
    /// 正文次要。
    pub sm: Pixels,
    /// 正文。
    pub md: Pixels,
    /// 小标题。
    pub lg: Pixels,
    /// 大标题。
    pub xxl: Pixels,
}

impl Fonts {
    fn new(scale: f32) -> Self {
        let f = |base: f32| px((base * scale).round().max(9.0));
        Self {
            xs: f(11.0),
            sm: f(12.0),
            md: f(13.0),
            lg: f(15.0),
            xxl: f(22.0),
        }
    }
}

/// 语义色。
#[derive(Debug, Clone, Copy)]
pub struct Semantic {
    /// 成功 / 已完成。
    pub success: Hsla,
    /// 警告 / 跳过。
    pub warning: Hsla,
    /// 错误 / 失败。
    pub danger: Hsla,
}

/// 完整主题。所有界面元素从这里取色与取尺寸。
#[derive(Debug, Clone)]
pub struct Theme {
    /// 是否深色。
    pub dark: bool,
    /// 强调色。
    pub accent: Hsla,
    /// 窗口底色（玻璃后面的不透明层）。
    pub window_bg: Hsla,
    /// 文字色阶。
    pub text: TextColors,
    /// 语义色。
    pub semantic: Semantic,
    /// 细分隔线。
    pub hairline: Hsla,
    /// 输入框等凹陷控件的底色。
    pub sunken: Hsla,
    /// 间距栅格。
    pub space: Spacing,
    /// 圆角。
    pub radius: Radius,
    /// 字号。
    pub font: Fonts,
    /// 玻璃透明度（0.0–1.0），由「玻璃透明度」设置派生。
    pub glass_alpha: f32,
    /// 阴影强度（0.0–1.0）。
    pub shadow_strength: f32,
    /// 间距密度倍率（0.85–1.25）。控件高度等未走 [`Spacing`] 栅格的尺寸按它缩放。
    pub density: f32,
}

/// 解析 `#rrggbb`；非法值回退到传入的默认值。
#[must_use]
pub fn hex_color(raw: &str, fallback: Hsla) -> Hsla {
    let body = raw.trim().trim_start_matches('#');
    if body.len() != 6 {
        return fallback;
    }
    let parse = |i: usize| u8::from_str_radix(&body[i..i + 2], 16).unwrap_or(0);
    gpui::rgb(u32::from_be_bytes([0, parse(0), parse(2), parse(4)])).into()
}

impl Theme {
    /// 由 core 的主题 token 构造。
    #[must_use]
    pub fn from_tokens(tokens: &ThemeTokens) -> Self {
        let dark = matches!(tokens.mode, ThemeMode::Dark);
        let scale = f32::from(u16::try_from(tokens.text_scale_percent).unwrap_or(100)) / 100.0;
        let density = f32::from(u16::try_from(tokens.density_percent).unwrap_or(100)) / 100.0;

        let accent_fallback = if dark {
            hsla(0.6, 0.8, 0.62, 1.0)
        } else {
            hsla(0.6, 0.8, 0.45, 1.0)
        };
        let accent_hex = if dark {
            tokens.accent_dark()
        } else {
            tokens.accent_light()
        };
        let accent = hex_color(&accent_hex, accent_fallback);
        let on_accent_hex = tokens.on_accent();
        let on_accent = hex_color(&on_accent_hex, gpui::white());

        Self {
            dark,
            accent,
            window_bg: if dark {
                hex_color("#0b0e14", hsla(0.62, 0.3, 0.05, 1.0))
            } else {
                hex_color("#dfe5f0", hsla(0.6, 0.25, 0.91, 1.0))
            },
            text: TextColors {
                primary: if dark {
                    hex_color("#eef2f9", hsla(0.6, 0.3, 0.95, 1.0))
                } else {
                    hex_color("#0f1320", hsla(0.62, 0.35, 0.09, 1.0))
                },
                secondary: if dark {
                    hex_color("#9ba5b8", hsla(0.6, 0.15, 0.66, 1.0))
                } else {
                    hex_color("#566074", hsla(0.6, 0.12, 0.39, 1.0))
                },
                tertiary: if dark {
                    hex_color("#6c7689", hsla(0.6, 0.12, 0.48, 1.0))
                } else {
                    hex_color("#8a93a6", hsla(0.6, 0.1, 0.6, 1.0))
                },
                on_accent,
            },
            semantic: Semantic {
                success: hex_color(
                    if dark { "#3fb950" } else { "#2ea043" },
                    hsla(0.38, 0.6, 0.4, 1.0),
                ),
                warning: hex_color(
                    if dark { "#e3b341" } else { "#bf8700" },
                    hsla(0.11, 0.7, 0.5, 1.0),
                ),
                danger: hex_color(
                    if dark { "#f85149" } else { "#d1242f" },
                    hsla(0.0, 0.8, 0.55, 1.0),
                ),
            },
            hairline: if dark {
                hsla(0.0, 0.0, 1.0, 0.08)
            } else {
                hsla(0.62, 0.3, 0.1, 0.09)
            },
            sunken: if dark {
                hsla(0.62, 0.25, 0.0, 0.38)
            } else {
                hsla(0.6, 0.2, 0.2, 0.10)
            },
            space: Spacing::new(density),
            radius: Radius::new(tokens.corner_radius as f32),
            font: Fonts::new(scale),
            glass_alpha: (tokens.glass_transparency as f32 / 255.0).clamp(0.2, 1.0),
            shadow_strength: (tokens.shadow_strength as f32 / 100.0).clamp(0.0, 1.0),
            density,
        }
    }

    /// 由配置直接构造（便捷入口）。
    #[must_use]
    pub fn from_settings(mode: ThemeMode, appearance: &AppearanceSettings) -> Self {
        Self::from_tokens(&ThemeTokens::from_settings(mode, appearance))
    }

    /// 取某一层级的玻璃材质。
    #[must_use]
    pub fn glass(&self, level: GlassLevel) -> GlassMaterial {
        let alpha = (self.glass_alpha * level.opacity_factor()).clamp(0.12, 0.98);
        let level_shadow = level.shadow_factor();

        // 玻璃底色：浅色用白，深色用偏蓝的深灰（对应套件深色卡片的 rgb(40 40 40)）。
        // 越高的层级越接近不透明。
        let base = if self.dark {
            hsla(0.62, 0.18, 0.16, alpha)
        } else {
            hsla(0.0, 0.0, 1.0, alpha)
        };

        // 镜面高光：浅色玻璃反射的是亮白，深色玻璃反射的是淡蓝。
        let specular = if self.dark {
            hsla(0.6, 0.3, 1.0, 0.10 * level.specular_factor())
        } else {
            hsla(0.0, 0.0, 1.0, 0.75 * level.specular_factor())
        };

        // 边缘内侧的高光线：浅色玻璃在白底上本就看不出线（与套件一致：浅色不画线），
        // 深色玻璃用 45% 的白线，越靠外的层越亮一点。
        let line = if self.dark {
            hsla(0.0, 0.0, 1.0, 0.45 * level.specular_factor().max(0.7))
        } else {
            hsla(0.0, 0.0, 1.0, 0.60)
        };

        // 最外沿描边：极淡，只负责在亮背景上界定边缘。
        let outline = if self.dark {
            hsla(0.0, 0.0, 0.0, 0.17)
        } else {
            hsla(0.62, 0.3, 0.1, 0.07)
        };

        // 交互控件的描边：比面板描边明显一档，保证可点击区域读得出来。
        let rim = if self.dark {
            hsla(0.0, 0.0, 1.0, 0.22)
        } else {
            hsla(0.62, 0.3, 0.1, 0.12)
        };

        // 下沿暗边：让层有厚度，避免看起来像一张纸。
        let under = if self.dark {
            hsla(0.0, 0.0, 0.0, 0.35)
        } else {
            hsla(0.62, 0.3, 0.2, 0.16)
        };

        // 两层柔和投影：近层负责「贴地」，远层负责「抬起」。
        // 强度随层级与「阴影强度」设置变化；浅色用低透明度的黑，深色用更实的黑。
        let (near_alpha, far_alpha) = if self.dark {
            (
                (0.25 + 0.30 * self.shadow_strength) * level_shadow,
                (0.20 + 0.25 * self.shadow_strength) * level_shadow,
            )
        } else {
            (
                (0.05 + 0.10 * self.shadow_strength) * level_shadow,
                (0.04 + 0.08 * self.shadow_strength) * level_shadow,
            )
        };
        let shadow_color = |a: f32| {
            if self.dark {
                hsla(0.62, 0.4, 0.0, a)
            } else {
                hsla(0.62, 0.35, 0.25, a)
            }
        };

        let strength = self.shadow_strength * level_shadow;
        let glow_color = if self.dark {
            hsla(0.0, 0.0, 1.0, 0.06 * strength)
        } else {
            hsla(0.0, 0.0, 1.0, 0.55 * strength)
        };

        GlassMaterial {
            fill: base,
            specular,
            line,
            outline,
            rim,
            under,
            shadow: BoxShadow::new(
                px(0.),
                px(4.0 + 6.0 * level_shadow),
                shadow_color(near_alpha),
            )
            .blur_radius(px(12.0 + 14.0 * level_shadow))
            .spread_radius(px(-1.0)),
            shadow_far: BoxShadow::new(
                px(0.),
                px(10.0 + 12.0 * level_shadow),
                shadow_color(far_alpha),
            )
            .blur_radius(px(28.0 + 24.0 * level_shadow))
            .spread_radius(px(-2.0)),
            glow: BoxShadow::new(px(0.), px(1.), glow_color)
                .blur_radius(px(6.))
                .spread_radius(px(0.))
                .inset(),
        }
    }

    /// 悬停态叠加色。
    #[must_use]
    pub fn hover(&self) -> Hsla {
        if self.dark {
            hsla(0.0, 0.0, 1.0, 0.07)
        } else {
            hsla(0.62, 0.3, 0.2, 0.06)
        }
    }

    /// 按下态叠加色。
    #[must_use]
    pub fn pressed(&self) -> Hsla {
        if self.dark {
            hsla(0.0, 0.0, 1.0, 0.12)
        } else {
            hsla(0.62, 0.3, 0.2, 0.11)
        }
    }

    /// 选中态底色：强调色的低饱和版本。
    #[must_use]
    pub fn selected(&self) -> Hsla {
        self.accent.opacity(if self.dark { 0.26 } else { 0.16 })
    }

    /// 强调色的弱化版本（用于描边、次要强调）。
    #[must_use]
    pub fn accent_soft(&self) -> Hsla {
        self.accent.opacity(if self.dark { 0.45 } else { 0.35 })
    }

    /// 禁用态透明度。
    #[must_use]
    pub fn disabled_opacity(&self) -> f32 {
        0.45
    }

    /// 间距密度倍率。控件高度等固定尺寸按它缩放，保证「布局密度」对整界面生效。
    #[must_use]
    pub fn density_factor(&self) -> f32 {
        self.density
    }
}

/// `BoxShadow` 的便捷构造：只给偏移与颜色。
#[must_use]
pub fn shadow(offset_y: f32, blur: f32, color: Hsla) -> BoxShadow {
    BoxShadow::new(px(0.), px(offset_y), color)
        .blur_radius(px(blur))
        .spread_radius(px(0.))
}

/// HSL → RGB（三个分量都在 0.0–1.0）。
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        } else if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0))
}

/// RGB → HSL（三个分量都在 0.0–1.0）。
fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() <= f32::EPSILON {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max - g).abs() <= f32::EPSILON {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, l)
}

/// 把 `over` 叠在 `base` 上，返回合并后的**单层**颜色。
///
/// 交互状态（悬停 / 按下）必须叠在原有底色之上：GPUI 的 `.hover(|style| style.bg(..))`
/// 与 `.active(..)` 是**替换**背景色，直接写叠加色会让按钮、标签、输入框在悬停时
/// 丢掉玻璃底色、变成一块几乎透明的色片。统一用这个函数先合并再替换。
#[must_use]
pub fn layer(base: Hsla, over: Hsla) -> Hsla {
    let alpha = over.a + base.a * (1.0 - over.a);
    if alpha <= f32::EPSILON {
        return hsla(0.0, 0.0, 0.0, 0.0);
    }
    let (br, bg, bb) = hsl_to_rgb(base.h, base.s, base.l);
    let (or, og, ob) = hsl_to_rgb(over.h, over.s, over.l);
    let mix = |b: f32, o: f32| (o * over.a + b * base.a * (1.0 - over.a)) / alpha;
    let (h, s, l) = rgb_to_hsl(mix(br, or), mix(bg, og), mix(bb, ob));
    hsla(h, s, l, alpha)
}

/// 当前生效主题的全局句柄。
///
/// 实体组件（如 [`crate::components::TextInput`]）在 `render` 里需要主题，但它们的渲染
/// 不经过父视图的参数传递，因此从这里取。**只在主题真正变化时**（配置保存、设置页实时
/// 预览、主题切换）由 [`crate::app::refresh_theme`] 更新，不要在 `render` 里写全局。
#[derive(Debug, Clone)]
pub struct ThemeState(pub Theme);

impl gpui::Global for ThemeState {}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(dark: bool) -> Theme {
        let tokens = ThemeTokens::from_settings(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            &AppearanceSettings::default(),
        );
        Theme::from_tokens(&tokens)
    }

    #[test]
    fn layer_keeps_base_when_overlay_is_transparent() {
        let base = hsla(0.6, 0.2, 0.5, 0.6);
        let merged = layer(base, hsla(0.0, 0.0, 1.0, 0.0));
        assert!((merged.h - base.h).abs() < 1e-4);
        assert!((merged.s - base.s).abs() < 1e-4);
        assert!((merged.l - base.l).abs() < 1e-4);
        assert!((merged.a - base.a).abs() < 1e-4);
    }

    #[test]
    fn layer_raises_alpha_and_keeps_hue_of_an_opaque_base() {
        // 白色底 + 12% 的黑：结果接近白、alpha 仍为 1。
        let merged = layer(hsla(0.0, 0.0, 1.0, 1.0), hsla(0.0, 0.0, 0.0, 0.12));
        assert!((merged.a - 1.0).abs() < 1e-4);
        assert!(merged.l < 1.0 && merged.l > 0.8);
        // 半透明底 + 叠加层：alpha 只会变大，不会把底色「替换」掉。
        let translucent = layer(hsla(0.0, 0.0, 1.0, 0.6), hsla(0.0, 0.0, 1.0, 0.06));
        assert!(translucent.a > 0.6);
    }

    #[test]
    fn glass_levels_get_more_opaque_and_heavier() {
        let t = theme(false);
        let chrome = t.glass(GlassLevel::Chrome);
        let overlay = t.glass(GlassLevel::Overlay);
        assert!(overlay.fill.a > chrome.fill.a);
        assert!(overlay.shadow.blur_radius > chrome.shadow.blur_radius);
        assert!(overlay.shadow_far.blur_radius > chrome.shadow_far.blur_radius);
    }

    #[test]
    fn outline_is_fainter_than_interactive_rim() {
        for dark in [false, true] {
            let t = theme(dark);
            let m = t.glass(GlassLevel::Card);
            assert!(m.outline.a < m.rim.a, "dark={dark}");
        }
    }

    #[test]
    fn inner_line_is_white_and_matches_the_reference_alpha() {
        let dark = theme(true).glass(GlassLevel::Card);
        let light = theme(false).glass(GlassLevel::Card);
        // 两者都是白线；浅色玻璃上它落在白底里看不见，深色玻璃上才显形。
        assert!(dark.line.l > 0.9 && light.line.l > 0.9);
        assert!((0.40..=0.50).contains(&dark.line.a));
        assert!(light.line.a <= 0.70);
    }

    #[test]
    fn shadows_follow_the_strength_setting() {
        let mut t = theme(false);
        let soft = t.glass(GlassLevel::Panel).shadow;
        t.shadow_strength = 1.0;
        let strong = t.glass(GlassLevel::Panel).shadow;
        assert!(strong.color.a > soft.color.a);
    }
}
