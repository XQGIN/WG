//! 按钮。
//!
//! 四种语义：
//!
//! | 变体 | 用途 | 材质 |
//! |---|---|---|
//! | [`ButtonKind::Primary`] | 主操作（开始下载） | 强调色实底 + 顶部高光 + 投影 |
//! | [`ButtonKind::Secondary`] | 次要操作（浏览、打开文件夹） | 玻璃卡片 |
//! | [`ButtonKind::Ghost`] | 工具栏图标按钮 | 透明，悬停才浮出底色 |
//! | [`ButtonKind::Danger`] | 破坏性操作（停止、重置） | 危险色描边 |

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, App, ClickEvent, ElementId, SharedString,
    Stateful, Window,
};

use crate::icons::{icon, Icon};
use crate::theme::Theme;

/// 按钮语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// 主操作。
    Primary,
    /// 次要操作。
    Secondary,
    /// 无底色，仅悬停可见。
    Ghost,
    /// 破坏性操作。
    Danger,
}

/// 按钮尺寸。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    /// 紧凑：状态栏、列表行内。
    Sm,
    /// 常规：工具栏、表单。
    Md,
    /// 强调：对话框主按钮。
    Lg,
}

impl ButtonSize {
    /// 高度。
    fn height(self, theme: &Theme) -> gpui::Pixels {
        match self {
            Self::Sm => gpui::px((26.0 * theme.density_factor()).round()),
            Self::Md => gpui::px((32.0 * theme.density_factor()).round()),
            Self::Lg => gpui::px((40.0 * theme.density_factor()).round()),
        }
    }

    /// 图标边长。
    fn icon_size(self, theme: &Theme) -> gpui::Pixels {
        match self {
            Self::Sm => theme.font.sm,
            Self::Md => theme.font.md,
            Self::Lg => theme.font.lg,
        }
    }
}

/// 按钮构造器。
pub struct Button {
    id: ElementId,
    kind: ButtonKind,
    size: ButtonSize,
    label: Option<SharedString>,
    icon: Option<Icon>,
    disabled: bool,
    active: bool,
}

impl Button {
    /// 新建按钮。`id` 必须是全局唯一的元素 id。
    #[must_use]
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            kind: ButtonKind::Secondary,
            size: ButtonSize::Md,
            label: None,
            icon: None,
            disabled: false,
            active: false,
        }
    }

    /// 设语义。
    #[must_use]
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// 设尺寸。
    #[must_use]
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// 设文字。
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// 设图标。
    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// 禁用。
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// 标记为「当前激活」（如选中态的工具按钮）。
    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// 渲染。
    #[must_use]
    pub fn render(
        self,
        theme: &Theme,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<gpui::Div> {
        let Button {
            id,
            kind,
            size,
            label,
            icon: icon_kind,
            disabled,
            active,
        } = self;

        let height = size.height(theme);
        let icon_size = size.icon_size(theme);
        let pad_x = match size {
            ButtonSize::Sm => theme.space.sm,
            ButtonSize::Md => theme.space.md,
            ButtonSize::Lg => theme.space.lg,
        };
        let gap = theme.space.xs;
        let radius = match size {
            ButtonSize::Sm => theme.radius.sm,
            ButtonSize::Md => theme.radius.md,
            ButtonSize::Lg => theme.radius.md,
        };

        let (bg, border, fg) = colors(theme, kind, active);
        let hover_bg = hover_color(theme, kind, active, bg);
        let pressed_bg = pressed_color(theme, kind, active, bg);
        // 悬停时描边提亮一档：玻璃的边缘高光跟着指针「亮」起来。
        let hover_border = crate::theme::layer(border, theme.text.primary.opacity(0.10));

        let mut content = div().flex().items_center().gap(gap);
        if let Some(kind) = icon_kind {
            content = content.child(icon(kind, icon_size, fg, 1.7));
        }
        if let Some(label) = label {
            content = content.child(
                div()
                    .text_size(match size {
                        ButtonSize::Sm => theme.font.sm,
                        ButtonSize::Md => theme.font.md,
                        ButtonSize::Lg => theme.font.lg,
                    })
                    .text_color(fg)
                    .child(label),
            );
        }

        let mut root = div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h(height)
            .px(pad_x)
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(bg)
            .child(content);

        if kind == ButtonKind::Primary && !disabled {
            // 主按钮：顶部高光 + 投影，让它从玻璃层里"浮"出来。
            root = root
                .shadow(vec![crate::theme::shadow(
                    3.0,
                    10.0,
                    theme.accent.opacity(0.35 * theme.shadow_strength),
                )])
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(radius)
                        .overflow_hidden()
                        .child(div().absolute().inset_0().bg(linear_gradient(
                            180.0,
                            linear_color_stop(gpui::white().opacity(0.28), 0.0),
                            linear_color_stop(gpui::white().opacity(0.0), 0.6),
                        ))),
                );
        }

        if disabled {
            return root.opacity(theme.disabled_opacity()).cursor_not_allowed();
        }

        root.cursor_pointer()
            .hover(move |style| style.bg(hover_bg).border_color(hover_border))
            .active(move |style| style.bg(pressed_bg))
            .on_click(on_click)
    }
}

fn colors(theme: &Theme, kind: ButtonKind, active: bool) -> (gpui::Hsla, gpui::Hsla, gpui::Hsla) {
    match kind {
        ButtonKind::Primary => (
            theme.accent,
            theme.accent.opacity(0.9),
            theme.text.on_accent,
        ),
        ButtonKind::Secondary => {
            let material = theme.glass(crate::theme::GlassLevel::Card);
            (
                material.fill,
                if active {
                    theme.accent_soft()
                } else {
                    material.rim
                },
                if active {
                    theme.accent
                } else {
                    theme.text.primary
                },
            )
        }
        ButtonKind::Ghost => (
            if active {
                theme.selected()
            } else {
                gpui::transparent_black()
            },
            gpui::transparent_black(),
            if active {
                theme.accent
            } else {
                theme.text.secondary
            },
        ),
        ButtonKind::Danger => (
            theme
                .semantic
                .danger
                .opacity(if theme.dark { 0.18 } else { 0.10 }),
            theme.semantic.danger.opacity(0.45),
            theme.semantic.danger,
        ),
    }
}

/// 悬停色：把悬停叠加层**叠在**原有底色上。
///
/// `.hover(|style| style.bg(..))` 是替换背景色，所以必须先合并（`theme::layer`），
/// 否则玻璃按钮一悬停就丢掉底色、变成一块几乎透明的色片。
fn hover_color(theme: &Theme, kind: ButtonKind, active: bool, base: gpui::Hsla) -> gpui::Hsla {
    match kind {
        ButtonKind::Primary => crate::theme::layer(base, gpui::white().opacity(0.14)),
        ButtonKind::Secondary | ButtonKind::Ghost => crate::theme::layer(
            base,
            if active {
                theme.selected()
            } else {
                theme.hover()
            },
        ),
        ButtonKind::Danger => crate::theme::layer(
            base,
            theme
                .semantic
                .danger
                .opacity(if theme.dark { 0.14 } else { 0.10 }),
        ),
    }
}

/// 按下色：同样叠在原有底色上，并比悬停更实一档。
fn pressed_color(theme: &Theme, kind: ButtonKind, active: bool, base: gpui::Hsla) -> gpui::Hsla {
    match kind {
        ButtonKind::Primary => crate::theme::layer(base, gpui::black().opacity(0.12)),
        ButtonKind::Secondary | ButtonKind::Ghost => crate::theme::layer(
            base,
            if active {
                theme.selected()
            } else {
                theme.pressed()
            },
        ),
        ButtonKind::Danger => crate::theme::layer(
            base,
            theme
                .semantic
                .danger
                .opacity(if theme.dark { 0.22 } else { 0.16 }),
        ),
    }
}
