//! 根视图与 shell 装配。
//!
//! 布局参考 FluxDown 的 chrome 分区，把窗口拆成四个互不重叠的区域：
//!
//! ```text
//! ┌──────────────────────────────────────────────────────────────┐
//! │ 顶栏 Title：标识 │ 路由标题 │ 搜索框 │ 工具按钮 │ 窗口控制 │
//! ├────┬─────────────────────────────────────────────────────────┤
//! │ 活 │                                                         │
//! │ 动 │  内容区（下载：任务列表 + 详情；设置：分组导航 + 表单）  │
//! │ 栏 │                                                         │
//! │    │                                                         │
//! ├────┴─────────────────────────────────────────────────────────┤
//! │ 状态栏 Status：进度 │ 状态文本 │ 统计徽标                    │
//! └──────────────────────────────────────────────────────────────┘
//! ```
//!
//! 活动栏只放路由（下载 / 设置），筛选与下载配置全部收进「新建下载」对话框——
//! 与旧版把筛选项塞满左侧栏相比，主界面能留出更多空间给任务列表与详情。
//!
//! 响应式：内容区用 [`gpui::container_query`] 按实际宽度切换布局
//! （见 [`views::downloads`]），不依赖窗口尺寸的外部假设。

use gpui::{
    div, prelude::*, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Window,
};

use crate::backdrop;
use crate::bridge;
use crate::components::TextInput;
use crate::state::{AppState, Route};
use crate::theme::{Theme, ThemeState};
use crate::views;

/// 界面里所有文本输入框。
///
/// 集中持有，便于在状态回滚（设置取消、配置重载）时一次性把内容同步回来。
pub struct Inputs {
    /// 顶栏的任务文件名搜索框。
    pub search: Entity<TextInput>,
    /// 新建下载对话框的关键词。
    pub keyword: Entity<TextInput>,
    /// 起始页。
    pub start_page: Entity<TextInput>,
    /// 页数。
    pub page_count: Entity<TextInput>,
    /// 下载目录。
    pub download_dir: Entity<TextInput>,
    /// 自定义分辨率。
    pub custom_resolution: Entity<TextInput>,
    /// 自定义比例。
    pub custom_ratio: Entity<TextInput>,
    /// API Key（遮罩）。
    pub api_key: Entity<TextInput>,
    /// 背景图路径。
    pub backdrop_path: Entity<TextInput>,
    /// 自定义浅色强调色。
    pub accent_light: Entity<TextInput>,
    /// 自定义深色强调色。
    pub accent_dark: Entity<TextInput>,
    /// 自定义代理地址。
    pub proxy_url: Entity<TextInput>,
}

/// 根视图。
pub struct Workspace {
    /// 文本输入框集合。
    pub inputs: Inputs,
    focus_handle: FocusHandle,
}

impl Workspace {
    /// 新建根视图。
    pub fn new(cx: &mut Context<Self>) -> Self {
        // 先把占位文本取出来：`cx.new` 需要可变借用，不能与闭包里的不可变借用共存。
        let search_placeholder = cx.global::<AppState>().t("list.search_placeholder");
        let api_key_placeholder = cx
            .global::<AppState>()
            .t("settings_dialog.api_key_placeholder");

        let inputs = Inputs {
            search: cx.new(|cx| {
                TextInput::new(
                    cx,
                    search_placeholder,
                    false,
                    Some(std::rc::Rc::new(|text, _window, cx| {
                        cx.global_mut::<AppState>().search = text.to_string();
                    })),
                )
            }),
            keyword: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "",
                    false,
                    Some(text_setter(|cx, text| {
                        cx.global_mut::<AppState>().draft.keyword = text;
                    })),
                )
            }),
            start_page: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "1",
                    false,
                    Some(text_setter(|cx, text| {
                        cx.global_mut::<AppState>().draft.start_page = text;
                    })),
                )
            }),
            page_count: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "1",
                    false,
                    Some(text_setter(|cx, text| {
                        cx.global_mut::<AppState>().draft.page_count = text;
                    })),
                )
            }),
            download_dir: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "",
                    false,
                    Some(text_setter(|cx, text| {
                        cx.global_mut::<AppState>().draft.download_dir = text;
                    })),
                )
            }),
            custom_resolution: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "1920x1080",
                    false,
                    Some(text_setter(|cx, text| {
                        cx.global_mut::<AppState>().draft.custom_resolution = text;
                    })),
                )
            }),
            custom_ratio: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "16x9,16x10",
                    false,
                    Some(text_setter(|cx, text| {
                        cx.global_mut::<AppState>().draft.custom_ratio = text;
                    })),
                )
            }),
            api_key: cx.new(|cx| {
                TextInput::new(
                    cx,
                    api_key_placeholder,
                    true,
                    Some(text_setter(|cx, text| {
                        let state = cx.global_mut::<AppState>();
                        state.draft_config.download.api_key =
                            wallhaven_core::config::ApiKey::new(text);
                        state.settings_dirty = true;
                    })),
                )
            }),
            backdrop_path: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "",
                    false,
                    Some(text_setter(|cx, text| {
                        let state = cx.global_mut::<AppState>();
                        state.draft_config.appearance.backdrop_image =
                            (!text.trim().is_empty()).then_some(text);
                        state.settings_dirty = true;
                    })),
                )
            }),
            accent_light: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "#1f6feb",
                    false,
                    Some(text_setter(|cx, text| {
                        let state = cx.global_mut::<AppState>();
                        state.draft_config.appearance.custom_accent_light =
                            (!text.trim().is_empty()).then_some(text);
                        state.settings_dirty = true;
                    })),
                )
            }),
            proxy_url: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "http://127.0.0.1:7890",
                    false,
                    Some(text_setter(|cx, text| {
                        let state = cx.global_mut::<AppState>();
                        state.draft_config.download.proxy_url =
                            (!text.trim().is_empty()).then_some(text);
                        state.settings_dirty = true;
                    })),
                )
            }),
            accent_dark: cx.new(|cx| {
                TextInput::new(
                    cx,
                    "#58a6ff",
                    false,
                    Some(text_setter(|cx, text| {
                        let state = cx.global_mut::<AppState>();
                        state.draft_config.appearance.custom_accent_dark =
                            (!text.trim().is_empty()).then_some(text);
                        state.settings_dirty = true;
                    })),
                )
            }),
        };

        // 状态变化 → 同步输入框内容（设置取消、配置重载等回滚场景）并重绘。
        //
        // 必须显式 `cx.notify()`：`observe_global` 的回调只负责通知，不会自动触发
        // 本视图的重绘，漏掉这一句界面就会对所有状态变化「视而不见」。
        cx.observe_global::<AppState>(|this, cx| {
            this.sync_inputs(cx);
            cx.notify();
        })
        .detach();

        // 图片 / 背景图就绪 → 重绘。
        cx.observe_global::<crate::images::ImageStore>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<backdrop::Backdrop>(|_, cx| cx.notify())
            .detach();

        let mut this = Self {
            inputs,
            focus_handle: cx.focus_handle(),
        };
        this.sync_inputs(cx);
        this
    }

    /// 把状态里的文本值同步到输入框（只在内容不同时写入，避免打断正在输入的用户）。
    pub fn sync_inputs(&mut self, cx: &mut Context<Self>) {
        let (
            search,
            keyword,
            start_page,
            page_count,
            download_dir,
            custom_resolution,
            custom_ratio,
            api_key,
            backdrop_path,
            accent_light,
            accent_dark,
            proxy_url,
            in_settings,
        ) = {
            let state = cx.global::<AppState>();
            (
                state.search.clone(),
                state.draft.keyword.clone(),
                state.draft.start_page.clone(),
                state.draft.page_count.clone(),
                state.draft.download_dir.clone(),
                state.draft.custom_resolution.clone(),
                state.draft.custom_ratio.clone(),
                state.draft_config.download.api_key.expose().to_string(),
                state
                    .draft_config
                    .appearance
                    .backdrop_image
                    .clone()
                    .unwrap_or_default(),
                state
                    .draft_config
                    .appearance
                    .custom_accent_light
                    .clone()
                    .unwrap_or_default(),
                state
                    .draft_config
                    .appearance
                    .custom_accent_dark
                    .clone()
                    .unwrap_or_default(),
                state
                    .draft_config
                    .download
                    .proxy_url
                    .clone()
                    .unwrap_or_default(),
                state.route == Route::Settings,
            )
        };

        // 设置页关闭时，草稿应与已保存配置一致，避免下次打开看到残留。
        let _ = in_settings;

        let pairs: [(&Entity<TextInput>, String); 12] = [
            (&self.inputs.search, search),
            (&self.inputs.keyword, keyword),
            (&self.inputs.start_page, start_page),
            (&self.inputs.page_count, page_count),
            (&self.inputs.download_dir, download_dir),
            (&self.inputs.custom_resolution, custom_resolution),
            (&self.inputs.custom_ratio, custom_ratio),
            (&self.inputs.api_key, api_key),
            (&self.inputs.backdrop_path, backdrop_path),
            (&self.inputs.accent_light, accent_light),
            (&self.inputs.accent_dark, accent_dark),
            (&self.inputs.proxy_url, proxy_url),
        ];

        for (entity, value) in pairs {
            let current = entity.read(cx).content();
            if current.as_ref() != value {
                entity.update(cx, |input, cx| {
                    input.set_content(value.clone(), cx);
                });
            }
        }

        // 字段级错误随状态同步：页码非法时输入框变红并显示角标。
        let (start_error, count_error) = {
            let state = cx.global::<AppState>();
            (
                bridge::page_field_error(state, &state.draft.start_page, true),
                bridge::page_field_error(state, &state.draft.page_count, false),
            )
        };
        self.inputs.start_page.update(cx, |input, cx| {
            input.set_error(non_empty(start_error), cx);
        });
        self.inputs.page_count.update(cx, |input, cx| {
            input.set_error(non_empty(count_error), cx);
        });
    }
}

/// 切换某个下拉的展开态（同一时刻只展开一个）。
pub fn toggle_select(id: &'static str, cx: &mut App) {
    let state = cx.global_mut::<AppState>();
    state.open_select = if state.open_select == Some(id) {
        None
    } else {
        Some(id)
    };
}

/// 收起所有下拉。
pub fn close_selects(cx: &mut App) {
    let state = cx.global_mut::<AppState>();
    if state.open_select.is_some() {
        state.open_select = None;
    }
}

/// 空串转 `None`，供输入框的错误角标使用。
fn non_empty(text: String) -> Option<gpui::SharedString> {
    (!text.is_empty()).then(|| gpui::SharedString::from(text))
}

/// 输入框内容变更回调。
pub type TextSetter = std::rc::Rc<dyn Fn(gpui::SharedString, &mut Window, &mut App)>;

/// 构造一个把文本写回状态的 `on_change` 回调。
fn text_setter(apply: impl Fn(&mut App, String) + 'static) -> TextSetter {
    std::rc::Rc::new(move |text, _window, cx| apply(cx, text.to_string()))
}

/// 按当前配置重算主题并写入全局；同时把背景图偏好投影到 [`backdrop`]。
///
/// 主题变化只发生在少数时机（启动、设置实时预览、保存、主题切换），因此不需要在
/// `render` 里重复计算。
pub fn refresh_theme(cx: &mut App) {
    let (theme, backdrop_path, blur) = {
        let state = cx.global::<AppState>();
        let cfg = state.themed_config();
        (
            Theme::from_settings(cfg.general.theme, &cfg.appearance),
            cfg.appearance.backdrop_image.clone(),
            cfg.appearance.blur_strength,
        )
    };
    cx.set_global(ThemeState(theme));
    backdrop::apply(backdrop_path.as_deref(), blur, cx);
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<ThemeState>().0.clone();
        let dim = {
            let state = cx.global::<AppState>();
            state.themed_config().appearance.backdrop_dim as f32 / 100.0
        };
        let route = cx.global::<AppState>().route;
        let dialog_open = cx.global::<AppState>().dialog_open;

        let inputs = &self.inputs;
        let content = match route {
            Route::Downloads => views::downloads::render(inputs, &theme, cx).into_any_element(),
            Route::Settings => views::settings::render(inputs, &theme, cx).into_any_element(),
            Route::About => views::about::render(&theme, cx).into_any_element(),
        };

        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(backdrop::render(&theme, dim, cx))
            .child(views::titlebar::render(inputs, &theme, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(views::rail::render(&theme, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .p(theme.space.md)
                            .child(content),
                    ),
            )
            .child(views::statusbar::render(&theme, cx));

        if dialog_open {
            root = root.child(views::dialog::render(inputs, &theme, cx));
        }

        root
    }
}
