//! 个性化设置页。
//!
//! 结构：左侧分组导航 + 右侧表单 + 底部操作条。外观组的每一项改动都会**实时预览**
//! （草稿配置 → [`crate::app::refresh_theme`]），取消则整体回滚。
//!
//! 设置项按「是什么 / 在哪个范围 / 改完会怎样」三段式呈现：标签 + 控件 + 说明，
//! 数值项一律用滑块并在右侧显示当前值与范围，避免用户在文本框里试错。

use gpui::{div, prelude::*, App};

use crate::app::{close_selects, refresh_theme, toggle_select, Inputs};
use crate::bridge;
use crate::components::feedback::{badge, BadgeTone};
use crate::components::select::{select, SelectItem, SelectProps};
use crate::components::slider::slider;
use crate::components::{chip, switch, Button, ButtonKind, ButtonSize};
use crate::icons::Icon;
use crate::state::AppState;
use crate::theme::{GlassLevel, Theme};
use crate::views::{field_row, section_hint, section_title};

use wallhaven_core::config::{ProxyMode, SettingGroup};
use wallhaven_core::model::enums::{Language, LogLevel, PreviewSize, ThemeMode};
use wallhaven_core::theme::ACCENT_SCHEMES;

/// 设置分组顺序（界面导航顺序）。
const GROUPS: [SettingGroup; 4] = [
    SettingGroup::General,
    SettingGroup::Download,
    SettingGroup::Appearance,
    SettingGroup::Advanced,
];

/// 渲染设置页。
pub fn render(inputs: &Inputs, theme: &Theme, cx: &mut App) -> impl gpui::IntoElement {
    let (group, dirty, message) = {
        let state = cx.global::<AppState>();
        (
            state.settings_group,
            state.settings_dirty,
            state.settings_message.clone(),
        )
    };

    let mut nav = crate::glass::surface(theme, GlassLevel::Panel, theme.radius.lg)
        .flex()
        .flex_col()
        .gap(theme.space.xs)
        .w(gpui::px(196.0))
        .flex_none()
        .p(theme.space.sm);

    for (index, item) in GROUPS.into_iter().enumerate() {
        nav = nav.child(crate::components::chip::nav_item(
            ("settings-group", index),
            theme,
            group_icon(item),
            cx.global::<AppState>().t(item.i18n_key()),
            group == item,
            None,
            move |_event, _window, cx| {
                cx.global_mut::<AppState>().settings_group = item;
            },
        ));
    }

    let body = match group {
        SettingGroup::General => general_group(inputs, theme, cx).into_any_element(),
        SettingGroup::Download => download_group(inputs, theme, cx).into_any_element(),
        SettingGroup::Appearance => appearance_group(inputs, theme, cx).into_any_element(),
        SettingGroup::Advanced => advanced_group(theme, cx).into_any_element(),
    };

    let footer = div()
        .flex()
        .items_center()
        .gap(theme.space.sm)
        .pt(theme.space.sm)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(theme.space.xs)
                .child(if dirty {
                    badge(
                        theme,
                        cx.global::<AppState>().t("settings.unsaved"),
                        BadgeTone::Warning,
                        false,
                    )
                    .into_any_element()
                } else {
                    div().into_any_element()
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme.font.xs)
                        .text_color(theme.text.tertiary)
                        .child(message.unwrap_or_default()),
                ),
        )
        .child(
            Button::new("settings-reset")
                .kind(ButtonKind::Danger)
                .size(ButtonSize::Sm)
                .label(cx.global::<AppState>().t("settings.reset"))
                .render(theme, |_event, _window, cx| bridge::reset_settings(cx)),
        )
        .child(
            Button::new("settings-cancel")
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Sm)
                .label(cx.global::<AppState>().t("settings.cancel"))
                .render(theme, |_event, _window, cx| bridge::cancel_settings(cx)),
        )
        .child(
            Button::new("settings-save")
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Sm)
                .icon(Icon::Check)
                .label(cx.global::<AppState>().t("settings.save"))
                .render(theme, |_event, _window, cx| bridge::save_settings(cx)),
        );

    div()
        .flex()
        .gap(theme.space.md)
        .size_full()
        .min_h_0()
        .child(nav)
        .child(
            crate::glass::surface(theme, GlassLevel::Panel, theme.radius.lg)
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .p(theme.space.lg)
                .child(
                    div()
                        .id("settings-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(body),
                )
                .child(crate::glass::divider(theme))
                .child(footer),
        )
}

fn group_icon(group: SettingGroup) -> Icon {
    match group {
        SettingGroup::General => Icon::Sliders,
        SettingGroup::Download => Icon::Download,
        SettingGroup::Appearance => Icon::Palette,
        SettingGroup::Advanced => Icon::Density,
    }
}

/// 数值滑块行的数据部分。
struct NumberRow {
    label: String,
    description: Option<String>,
    value: u32,
    min: u32,
    max: u32,
    unit: &'static str,
}

impl NumberRow {
    /// 新建。
    fn new(label: impl Into<String>, value: u32, min: u32, max: u32) -> Self {
        Self {
            label: label.into(),
            description: None,
            value,
            min,
            max,
            unit: "",
        }
    }

    /// 右侧说明文案。
    fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// 数值单位。
    fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
        self
    }
}

/// 数值滑块行：标签 + 滑块 + 当前值。
fn number_row(
    theme: &Theme,
    props: NumberRow,
    on_change: impl Fn(u32, &mut App) + 'static,
) -> gpui::Div {
    let NumberRow {
        label,
        description,
        value,
        min,
        max,
        unit,
    } = props;
    let slider_id = label_hash(&label);
    field_row(
        theme,
        label,
        description.map(Into::into),
        div()
            .flex()
            .items_center()
            .gap(theme.space.sm)
            .child(div().flex_1().min_w_0().child(slider(
                ("num-slider", slider_id),
                theme,
                value as f32,
                min as f32,
                max as f32,
                false,
                move |next, _window, cx| on_change(next.round() as u32, cx),
            )))
            .child(
                div()
                    .w(gpui::px(84.0))
                    .flex_none()
                    .text_align(gpui::TextAlign::Right)
                    .text_size(theme.font.sm)
                    .text_color(theme.text.secondary)
                    .child(format!("{value}{unit}")),
            ),
    )
}

/// 给滑块生成稳定的元素 id。
fn label_hash(label: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in label.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn general_group(inputs: &Inputs, theme: &Theme, cx: &mut App) -> gpui::Div {
    let _ = inputs;
    let (language, mode, tray, start_min) = {
        let cfg = &cx.global::<AppState>().draft_config;
        (
            cfg.general.language,
            cfg.general.theme,
            cfg.general.minimize_to_tray,
            cfg.general.start_minimized,
        )
    };
    let t = |key: &'static str| cx.global::<AppState>().t(key);

    let language_items = vec![
        SelectItem::text(t("language.zh_CN")),
        SelectItem::text(t("language.en_US")),
    ];
    let theme_items = vec![
        SelectItem::text(t("theme.light")),
        SelectItem::text(t("theme.dark")),
        SelectItem::text(t("theme.system")),
    ];

    let language_index = match language {
        Language::ZhCn => 0,
        Language::EnUs => 1,
    };
    let theme_index = match mode {
        ThemeMode::Light => 0,
        ThemeMode::Dark => 1,
        ThemeMode::System => 2,
    };

    div()
        .flex()
        .flex_col()
        .gap(theme.space.sm)
        .child(section_title(theme, t("settings.group.general")))
        .child(field_row(
            theme,
            t("settings.item.general.language"),
            None,
            select(
                SelectProps::new("set-language", &language_items)
                    .selected(language_index)
                    .open(cx.global::<AppState>().open_select == Some("language")),
                theme,
                |_event, _window, cx| toggle_select("language", cx),
                |index, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.general.language = if index == 1 {
                            Language::EnUs
                        } else {
                            Language::ZhCn
                        };
                    });
                    cx.global_mut::<AppState>().open_select = None;
                },
                |_window, cx| close_selects(cx),
            ),
        ))
        .child(field_row(
            theme,
            t("settings.item.general.theme"),
            None,
            select(
                SelectProps::new("set-theme", &theme_items)
                    .selected(theme_index)
                    .open(cx.global::<AppState>().open_select == Some("theme")),
                theme,
                |_event, _window, cx| toggle_select("theme", cx),
                |index, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.general.theme = match index {
                            1 => ThemeMode::Dark,
                            2 => ThemeMode::System,
                            _ => ThemeMode::Light,
                        };
                    });
                    cx.global_mut::<AppState>().open_select = None;
                    refresh_theme(cx);
                },
                |_window, cx| close_selects(cx),
            ),
        ))
        .child(field_row(
            theme,
            t("settings.item.general.minimize_to_tray"),
            None,
            div().flex().justify_end().child(switch(
                "set-tray",
                theme,
                tray,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.general.minimize_to_tray = !cfg.general.minimize_to_tray;
                    });
                },
            )),
        ))
        .child(field_row(
            theme,
            t("settings.item.general.start_minimized"),
            None,
            div().flex().justify_end().child(switch(
                "set-start-min",
                theme,
                start_min,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.general.start_minimized = !cfg.general.start_minimized;
                    });
                },
            )),
        ))
}

fn download_group(inputs: &Inputs, theme: &Theme, cx: &mut App) -> gpui::Div {
    let cfg = cx.global::<AppState>().draft_config.download.clone();
    let t = |key: &'static str| cx.global::<AppState>().t(key);

    let proxy_items: Vec<SelectItem> = ProxyMode::ALL
        .iter()
        .map(|m| SelectItem::text(t(m.i18n_key())))
        .collect();
    let proxy_index = ProxyMode::ALL
        .iter()
        .position(|m| *m == cfg.proxy_mode)
        .unwrap_or(0);

    div()
        .flex()
        .flex_col()
        .gap(theme.space.sm)
        .child(section_title(theme, t("settings.group.download")))
        .child(field_row(
            theme,
            t("settings.item.download.api_key"),
            Some(t("settings_dialog.api_key_desc").into()),
            div().w_full().child(inputs.api_key.clone()),
        ))
        .child(field_row(
            theme,
            t("settings.item.download.download_dir"),
            None,
            div()
                .flex()
                .items_center()
                .gap(theme.space.xs)
                .child(
                    div().flex_1().min_w_0().child(
                        div()
                            .text_size(theme.font.sm)
                            .text_color(theme.text.secondary)
                            .child(
                                cx.global::<AppState>()
                                    .draft_config
                                    .effective_download_dir()
                                    .to_string_lossy()
                                    .into_owned(),
                            ),
                    ),
                )
                .child(
                    Button::new("set-dir-browse")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .icon(Icon::Folder)
                        .label(t("download.browse"))
                        .render(theme, |_event, _window, cx| {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                bridge::mutate_draft_config(cx, |cfg| {
                                    cfg.download.download_dir = Some(dir);
                                });
                            }
                        }),
                ),
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.download.concurrency"),
                cfg.concurrency,
                1,
                10,
            ),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.download.concurrency = value);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.download.timeout_secs"),
                cfg.timeout_secs,
                5,
                300,
            )
            .unit("s"),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.download.timeout_secs = value);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.download.retry_count"),
                cfg.retry_count,
                0,
                10,
            ),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.download.retry_count = value);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.download.preview_page_size"),
                cfg.preview_page_size,
                1,
                100,
            )
            .description(t("settings.item.download.preview_page_size.desc")),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.download.preview_page_size = value);
            },
        ))
        // —— 代理 ——
        .child(section_title(theme, t("settings.proxy.title")))
        .child(section_hint(theme, t("settings.proxy.hint")))
        .child(field_row(
            theme,
            t("settings.item.download.proxy_mode"),
            None,
            select(
                SelectProps::new("set-proxy-mode", &proxy_items)
                    .selected(proxy_index)
                    .open(cx.global::<AppState>().open_select == Some("proxy-mode")),
                theme,
                |_event, _window, cx| toggle_select("proxy-mode", cx),
                |index, _window, cx| {
                    if let Some(mode) = ProxyMode::ALL.get(index).copied() {
                        bridge::mutate_draft_config(cx, |cfg| cfg.download.proxy_mode = mode);
                    }
                    cx.global_mut::<AppState>().open_select = None;
                },
                |_window, cx| close_selects(cx),
            ),
        ))
        .when(cfg.proxy_mode == ProxyMode::Custom, |this| {
            this.child(field_row(
                theme,
                t("settings.item.download.proxy_url"),
                Some(t("settings.proxy.url_hint").into()),
                div().w_full().child(inputs.proxy_url.clone()),
            ))
        })
        .child(field_row(
            theme,
            t("settings.item.download.skip_duplicates"),
            None,
            div().flex().justify_end().child(switch(
                "set-skip-dup",
                theme,
                cfg.skip_duplicates,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.download.skip_duplicates = !cfg.download.skip_duplicates;
                    });
                },
            )),
        ))
        .child(field_row(
            theme,
            t("settings.item.download.resume_enabled"),
            None,
            div().flex().justify_end().child(switch(
                "set-resume",
                theme,
                cfg.resume_enabled,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.download.resume_enabled = !cfg.download.resume_enabled;
                    });
                },
            )),
        ))
}

fn appearance_group(inputs: &Inputs, theme: &Theme, cx: &mut App) -> gpui::Div {
    let a = cx.global::<AppState>().draft_config.appearance.clone();
    let preview_token = cx.global::<AppState>().preview_token.clone();
    let preview_texts = PreviewTexts {
        title: cx.global::<AppState>().t("settings.preview"),
        hint: cx.global::<AppState>().t("settings.preview.desc"),
        card: cx.global::<AppState>().t("settings.preview.card"),
        text: cx.global::<AppState>().t("settings.preview.text"),
        button: cx.global::<AppState>().t("settings.preview.button"),
        secondary: cx.global::<AppState>().t("settings.preview.secondary"),
        tokens: cx.global::<AppState>().t("settings.preview.tokens"),
        chip: cx.global::<AppState>().t("category.general"),
    };
    let theme_import_label = cx.global::<AppState>().t("settings.theme_import");
    let theme_export_label = cx.global::<AppState>().t("settings.theme_export");
    let t = |key: &'static str| cx.global::<AppState>().t(key);

    // —— 配色方案色块 ——
    let mut swatches = div().flex().flex_wrap().gap(theme.space.xs);
    for (index, scheme) in ACCENT_SCHEMES.iter().enumerate() {
        let selected = a.accent_scheme == scheme.id;
        let id = scheme.id;
        let color = crate::theme::hex_color(
            if theme.dark {
                scheme.dark
            } else {
                scheme.light
            },
            theme.accent,
        );
        swatches = swatches.child(
            div()
                .id(("scheme", index))
                .size(gpui::px(26.0))
                .rounded_full()
                .bg(color)
                .border_2()
                .border_color(if selected {
                    theme.text.primary
                } else {
                    gpui::transparent_black()
                })
                .shadow(vec![crate::theme::shadow(
                    1.0,
                    4.0,
                    color.opacity(0.4 * theme.shadow_strength),
                )])
                .cursor_pointer()
                .hover(move |style| style.border_color(theme.accent_soft()))
                .on_click(move |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.appearance.accent_scheme = id.to_string();
                        cfg.appearance.custom_accent_light = None;
                        cfg.appearance.custom_accent_dark = None;
                    });
                    refresh_theme(cx);
                }),
        );
    }

    let preview_size_items = vec![
        SelectItem::text(t("preview_size.small")),
        SelectItem::text(t("preview_size.medium")),
        SelectItem::text(t("preview_size.large")),
    ];
    let preview_index = match a.preview_size {
        PreviewSize::Small => 0,
        PreviewSize::Medium => 1,
        PreviewSize::Large => 2,
    };

    div()
        .flex()
        .flex_col()
        .gap(theme.space.sm)
        .child(section_title(theme, t("settings.group.appearance")))
        .child(section_hint(
            theme,
            t("settings.item.appearance.accent_scheme.desc"),
        ))
        .child(field_row(
            theme,
            t("settings.item.appearance.accent_scheme"),
            None,
            swatches,
        ))
        .child(field_row(
            theme,
            t("settings.item.appearance.custom_accent_light"),
            None,
            div().w_full().child(inputs.accent_light.clone()),
        ))
        .child(field_row(
            theme,
            t("settings.item.appearance.custom_accent_dark"),
            None,
            div().w_full().child(inputs.accent_dark.clone()),
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.appearance.glass_transparency"),
                a.glass_transparency,
                100,
                255,
            ),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.appearance.glass_transparency = value);
                refresh_theme(cx);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.appearance.blur_strength"),
                a.blur_strength,
                0,
                100,
            )
            .unit("%"),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.appearance.blur_strength = value);
                refresh_theme(cx);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.appearance.shadow_strength"),
                a.shadow_strength,
                0,
                100,
            )
            .unit("%"),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.appearance.shadow_strength = value);
                refresh_theme(cx);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.appearance.corner_radius"),
                a.corner_radius,
                0,
                32,
            )
            .unit("px"),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.appearance.corner_radius = value);
                refresh_theme(cx);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.appearance.text_scale_percent"),
                a.text_scale_percent,
                80,
                150,
            )
            .unit("%"),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.appearance.text_scale_percent = value);
                refresh_theme(cx);
            },
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.appearance.density_percent"),
                a.density_percent,
                85,
                125,
            )
            .unit("%"),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.appearance.density_percent = value);
                refresh_theme(cx);
            },
        ))
        .child(field_row(
            theme,
            t("settings.item.appearance.preview_size"),
            None,
            select(
                SelectProps::new("set-preview-size", &preview_size_items)
                    .selected(preview_index)
                    .open(cx.global::<AppState>().open_select == Some("preview-size")),
                theme,
                |_event, _window, cx| toggle_select("preview-size", cx),
                |index, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.appearance.preview_size = match index {
                            0 => PreviewSize::Small,
                            2 => PreviewSize::Large,
                            _ => PreviewSize::Medium,
                        };
                    });
                    cx.global_mut::<AppState>().open_select = None;
                },
                |_window, cx| close_selects(cx),
            ),
        ))
        // —— 背景图（液态玻璃的折射源）——
        .child(field_row(
            theme,
            t("settings.item.appearance.backdrop_image"),
            Some(t("settings.item.appearance.backdrop_image.desc").into()),
            div()
                .flex()
                .items_center()
                .gap(theme.space.xs)
                .child(div().flex_1().min_w_0().child(inputs.backdrop_path.clone()))
                .child(
                    Button::new("set-backdrop-browse")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .icon(Icon::Image)
                        .label(t("download.browse"))
                        .render(theme, |_event, _window, cx| bridge::browse_backdrop(cx)),
                )
                .child(
                    Button::new("set-backdrop-clear")
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::Sm)
                        .icon(Icon::Close)
                        .render(theme, |_event, _window, cx| bridge::clear_backdrop(cx)),
                ),
        ))
        .child(number_row(
            theme,
            NumberRow::new(
                t("settings.item.appearance.backdrop_dim"),
                a.backdrop_dim,
                0,
                90,
            )
            .unit("%"),
            |value, cx| {
                bridge::mutate_draft_config(cx, |cfg| cfg.appearance.backdrop_dim = value);
                refresh_theme(cx);
            },
        ))
        .child(field_row(
            theme,
            t("settings.item.appearance.animations_enabled"),
            None,
            div().flex().justify_end().child(switch(
                "set-anim",
                theme,
                a.animations_enabled,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.appearance.animations_enabled = !cfg.appearance.animations_enabled;
                    });
                    refresh_theme(cx);
                },
            )),
        ))
        .child(field_row(
            theme,
            t("settings.item.appearance.reduce_motion"),
            None,
            div().flex().justify_end().child(switch(
                "set-reduce-motion",
                theme,
                a.reduce_motion,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.appearance.reduce_motion = !cfg.appearance.reduce_motion;
                    });
                    refresh_theme(cx);
                },
            )),
        ))
        .child(field_row(
            theme,
            t("settings.item.appearance.performance_mode"),
            None,
            div().flex().justify_end().child(switch(
                "set-perf",
                theme,
                a.performance_mode,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.appearance.performance_mode = !cfg.appearance.performance_mode;
                    });
                },
            )),
        ))
        // —— 实时预览 ——
        .child(section_title(theme, preview_texts.title.clone()))
        .child(section_hint(theme, preview_texts.hint.clone()))
        .child(preview_panel(theme, cx, preview_token, &preview_texts))
        // —— 主题导入导出 ——
        .child(
            div()
                .flex()
                .gap(theme.space.sm)
                .pt(theme.space.sm)
                .child(
                    Button::new("set-theme-import")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .label(theme_import_label.clone())
                        .render(theme, |_event, _window, cx| bridge::import_theme(cx)),
                )
                .child(
                    Button::new("set-theme-export")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .label(theme_export_label.clone())
                        .render(theme, |_event, _window, cx| bridge::export_theme(cx)),
                ),
        )
}

fn advanced_group(theme: &Theme, cx: &mut App) -> gpui::Div {
    let (log_level, debug, nsfw) = {
        let cfg = &cx.global::<AppState>().draft_config;
        (
            cfg.advanced.log_level,
            cfg.advanced.debug_mode,
            cfg.advanced.nsfw_confirmed,
        )
    };
    let t = |key: &'static str| cx.global::<AppState>().t(key);

    let items: Vec<SelectItem> = LogLevel::ALL
        .iter()
        .map(|l| SelectItem::text(l.as_str().to_string()))
        .collect();
    let index = LogLevel::ALL
        .iter()
        .position(|l| *l == log_level)
        .unwrap_or(2);

    div()
        .flex()
        .flex_col()
        .gap(theme.space.sm)
        .child(section_title(theme, t("settings.group.advanced")))
        .child(field_row(
            theme,
            t("settings.item.advanced.log_level"),
            None,
            select(
                SelectProps::new("set-log-level", &items)
                    .selected(index)
                    .open(cx.global::<AppState>().open_select == Some("log-level")),
                theme,
                |_event, _window, cx| toggle_select("log-level", cx),
                |index, _window, cx| {
                    if let Some(level) = LogLevel::ALL.get(index).copied() {
                        bridge::mutate_draft_config(cx, |cfg| cfg.advanced.log_level = level);
                    }
                    cx.global_mut::<AppState>().open_select = None;
                },
                |_window, cx| close_selects(cx),
            ),
        ))
        .child(field_row(
            theme,
            t("settings.item.advanced.debug_mode"),
            None,
            div().flex().justify_end().child(switch(
                "set-debug",
                theme,
                debug,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.advanced.debug_mode = !cfg.advanced.debug_mode;
                    });
                },
            )),
        ))
        .child(field_row(
            theme,
            t("settings.item.advanced.nsfw_confirmed"),
            None,
            div().flex().justify_end().child(switch(
                "set-nsfw",
                theme,
                nsfw,
                false,
                |_event, _window, cx| {
                    bridge::mutate_draft_config(cx, |cfg| {
                        cfg.advanced.nsfw_confirmed = !cfg.advanced.nsfw_confirmed;
                    });
                },
            )),
        ))
}

/// 外观实时预览：把当前主题的四个层级各画一块，点选可查看对应 token。
/// 预览面板用到的文案（预先取出，避免闭包持有 `&mut App` 的借用）。
struct PreviewTexts {
    title: String,
    hint: String,
    card: String,
    text: String,
    button: String,
    secondary: String,
    tokens: String,
    chip: String,
}

fn preview_panel(
    theme: &Theme,
    _cx: &mut App,
    token: Option<String>,
    texts: &PreviewTexts,
) -> gpui::Div {
    let hint = token.unwrap_or_else(|| texts.tokens.clone());

    let block = |id: &'static str, level: GlassLevel, label: String| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h(gpui::px(56.0))
            .rounded(theme.radius.md)
            .cursor_pointer()
            .child(crate::glass::surface(theme, level, theme.radius.md))
            .child(
                div()
                    .text_size(theme.font.xs)
                    .text_color(theme.text.secondary)
                    .child(label),
            )
    };

    div()
        .flex()
        .flex_col()
        .gap(theme.space.sm)
        .p(theme.space.md)
        .rounded(theme.radius.lg)
        .bg(theme.sunken)
        .child(
            div()
                .flex()
                .gap(theme.space.sm)
                .child(block("pv-chrome", GlassLevel::Chrome, texts.card.clone()))
                .child(block("pv-panel", GlassLevel::Panel, texts.text.clone()))
                .child(block("pv-card", GlassLevel::Card, texts.button.clone())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.space.sm)
                .child(
                    Button::new("pv-primary")
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Sm)
                        .label(texts.button.clone())
                        .render(theme, |_event, _window, cx| {
                            cx.global_mut::<AppState>().preview_token = Some("accent".to_string());
                        }),
                )
                .child(
                    Button::new("pv-secondary")
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Sm)
                        .label(texts.secondary.clone())
                        .render(theme, |_event, _window, cx| {
                            cx.global_mut::<AppState>().preview_token = Some("surface".to_string());
                        }),
                )
                .child(chip(
                    "pv-chip",
                    theme,
                    texts.chip.clone(),
                    true,
                    None,
                    |_event, _window, cx| {
                        cx.global_mut::<AppState>().preview_token = Some("selected".to_string());
                    },
                )),
        )
        .child(
            div()
                .text_size(theme.font.xs)
                .text_color(theme.text.tertiary)
                .child(hint),
        )
}
