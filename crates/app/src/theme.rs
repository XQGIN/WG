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
#[derive(Debug, Clone)]
pub struct GlassMaterial {
    /// 半透明底色。
    pub fill: Hsla,
    /// 顶部高光（镜面反射），用于渐变上沿。
    pub specular: Hsla,
    /// 边缘反光边。
    pub rim: Hsla,
    /// 下沿的暗边，让层有厚度。
    pub under: Hsla,
    /// 外投影。
    pub shadow: BoxShadow,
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

        // 玻璃底色：浅色用白，深色用偏蓝的深灰。越高的层级越接近不透明。
        let base = if self.dark {
            hsla(0.62, 0.22, 0.13, alpha)
        } else {
            hsla(0.0, 0.0, 1.0, alpha)
        };

        // 镜面高光：浅色玻璃反射的是亮白，深色玻璃反射的是淡蓝。
        let specular = if self.dark {
            hsla(0.6, 0.3, 1.0, 0.10 * level.specular_factor())
        } else {
            hsla(0.0, 0.0, 1.0, 0.75 * level.specular_factor())
        };

        // 边缘反光边：比底色亮一档。
        let rim = if self.dark {
            hsla(0.0, 0.0, 1.0, 0.14)
        } else {
            hsla(0.0, 0.0, 1.0, 0.85)
        };

        // 下沿暗边：让层有厚度，避免看起来像一张纸。
        let under = if self.dark {
            hsla(0.0, 0.0, 0.0, 0.35)
        } else {
            hsla(0.62, 0.3, 0.2, 0.16)
        };

        let strength = self.shadow_strength * level.shadow_factor();
        let shadow_color = if self.dark {
            hsla(0.62, 0.4, 0.0, 0.55 * strength)
        } else {
            hsla(0.62, 0.35, 0.25, 0.30 * strength)
        };
        let glow_color = if self.dark {
            hsla(0.0, 0.0, 1.0, 0.06 * strength)
        } else {
            hsla(0.0, 0.0, 1.0, 0.55 * strength)
        };

        GlassMaterial {
            fill: base,
            specular,
            rim,
            under,
            shadow: BoxShadow::new(px(0.), px(2.0 + 8.0 * strength), shadow_color)
                .blur_radius(px(8.0 + 22.0 * strength))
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

/// 当前生效主题的全局句柄。
///
/// 实体组件（如 [`crate::components::TextInput`]）在 `render` 里需要主题，但它们的渲染
/// 不经过父视图的参数传递，因此从这里取。**只在主题真正变化时**（配置保存、设置页实时
/// 预览、主题切换）由 [`crate::app::refresh_theme`] 更新，不要在 `render` 里写全局。
#[derive(Debug, Clone)]
pub struct ThemeState(pub Theme);

impl gpui::Global for ThemeState {}
