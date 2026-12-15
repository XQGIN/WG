# 阶段 5：GPUI 界面迁移 + 液态玻璃

适用对象：当前 Rust + GPUI 桌面端（产品名 **Wallhaven Go / WG**）

> 本阶段把 `crates/app` 的 UI 框架从 Slint 1.19 换成 **GPUI 0.3.0**（Zed 的 GPU 加速 UI 框架），  
> 并按 FluxDown 的界面结构重做布局。`crates/core` 的领域层保持不变，275 项单测全部继续通过。  
> Slint 实现已备份在 `rust/legacy-slint/`，未删除。

## 1. 为什么是 GPUI

FluxDown 的桌面端就是 GPUI 写的。要「参考并学习它的 UI 布局」并落地同一套结构，  
直接用同一套框架是最省事也最不容易走样的路径。

GPUI 0.3.0 起拆成两个 crate：

| crate           | 作用                                                       |
| --------------- | -------------------------------------------------------- |
| `gpui`          | 框架本体：元素树、布局、文本、事件、窗口抽象                                   |
| `gpui_platform` | 按目标平台选择后端（Windows 走 `gpui_platform_windows` + D3D11 渲染器） |

`gpui-component`（60+ 现成组件）不在考虑范围内：它依赖 `gpui-pre` 这个 fork，与 gpui 0.3.0 不兼容。

## 2. 界面结构（参考 FluxDown）

FluxDown 把窗口拆成互不重叠的 chrome 分区（`ChromeZone`）：`RailTop` / `RailBottom` /  
`TitleLeading` / `TitleTrailing` / `StatusLeading` / `StatusTrailing`。本项目按同一思路收敛为四个区域：

```text
┌──────────────────────────────────────────────────────────────┐
│ 顶栏：标识 │ 路由标题 │ 状态徽标 │ 搜索框 │ 工具按钮 │ 窗口控制 │
├────┬─────────────────────────────────────────────────────────┤
│ 活 │                                                         │
│ 动 │  内容区（下载：任务列表 + 详情；设置：分组导航 + 表单）  │
│ 栏 │                                                         │
├────┴─────────────────────────────────────────────────────────┤
│ 状态栏：进度条 │ 状态文本 │ 总/成/跳/败 徽标                 │
└──────────────────────────────────────────────────────────────┘
```

与旧版 Slint 界面的关键差异：

- **活动栏只放路由**（下载 / 设置）。筛选与下载配置全部收进「新建下载」对话框，主界面不再被筛选项挤占。
- **自定义标题栏**（`TitlebarOptions::appears_transparent`），拖动区、最小化 / 最大化 / 关闭自己绘制。
- **详情面板**在选中任务时出现，窄窗口下改为浮层盖在右侧。

## 3. 液态玻璃

### 3.1 GPUI 没有 `backdrop-filter`

GPUI 0.3.0 **不提供 CSS 的 `backdrop-filter: blur()`**，只有 `BoxShadow` 的模糊。  
也就是说无法在绘制时对「某个元素背后的内容」做实时模糊——纯色背景上的半透明层只会是一块灰。

解决办法与 FluxDown 一致：**把模糊提前算好**。背景图在加载时按用户设置的模糊强度做一次高斯模糊，  
所有玻璃层叠在这张已经模糊的图上，视觉结果与实时毛玻璃等价，代价只是换图时解码一次。  
没有设置背景图时用三道低透明度色晕代替，保证玻璃层后面始终有可折射的色彩变化。

### 3.2 四个层级

| 层   | 作用            | 实现                             |
| --- | ------------- | ------------------------------ |
| 折射源 | 让半透明层后面有东西可透  | `backdrop.rs`：预模糊背景图 / 色晕      |
| 底色  | 半透明填充         | `theme.glass(level).fill`      |
| 高光  | 顶部镜面反射 + 边缘反光 | 线性渐变 + 1px 亮边（`glass::sheen`）  |
| 投影  | 把层从背景里抬出来     | `BoxShadow`（外阴影 + `inset` 内发光） |

层级自低到高：`Chrome`（栏）< `Panel`（容器）< `Card`（卡片）< `Overlay`（弹层），  
越高的层越不透明、阴影越重。所有容器从 `glass::surface(theme, level, radius)` 起步。

## 4. 个性化设置

设置页结构：左侧分组导航（常规 / 下载 / 外观 / 高级）+ 右侧表单 + 底部操作条。

- 数值项一律用滑块，右侧显示当前值与单位，避免在文本框里试错。
- 外观组的每一项改动都**实时预览**（草稿配置 → `app::refresh_theme`），取消整体回滚。
- 新增背景图与背景压暗两项（core `AppearanceSettings`），并把此前只在结构里、没进规格表的  
  `accent_scheme` / `custom_accent_*` / `text_scale_percent` / `density_percent` 补进 `SETTINGS`。

## 5. 响应式

内容区用 `gpui::container_query` 按**实际宽度**（而不是窗口宽度）切换布局：

| 内容区宽度    | 布局                        |
| -------- | ------------------------- |
| ≥ 1000px | 列表 + 详情并排                 |
| < 1000px | 只显示列表；选中条目时详情以浮层盖在右侧      |
| < 640px  | 隐藏「进度」列，只保留缩略图 / 文件名 / 状态 |

## 6. 模块划分

```text
crates/app/src/
├── main.rs          入口：tracing、应用根目录、配置、i18n、tokio 运行时、窗口
├── app.rs           根视图 Workspace：shell 装配、输入框集合、主题刷新
├── state.rs         AppState（GPUI 全局）：配置、草稿、任务列表、运行状态
├── bridge.rs        core ↔ 界面：查询构造、下载启停、事件转译、设置动作
├── theme.rs         设计 token：色板、玻璃层级、间距、圆角、字号
├── glass.rs         液态玻璃基元
├── backdrop.rs      折射源：预模糊背景图 / 色晕
├── images.rs        图片解码与缓存（走 ImageSource::Render，不依赖 AssetSource）
├── icons.rs         canvas + PathBuilder 绘制的矢量图标
├── components/      button / chip / feedback / input / select / slider / toggle
└── views/           titlebar / rail / statusbar / downloads / settings / dialog
```

视图是「给定主题与上下文，返回元素」的纯函数，不持有状态；状态全部在 `AppState` 全局里，  
视图通过 `cx.observe_global::<AppState>` 订阅变化。

## 7. 实现要点与踩过的坑

- **必须显式 `cx.notify()`**：`observe_global` 的回调不会自动触发视图重绘，漏掉这一句界面会对所有  
  状态变化「视而不见」（点击看似无效）。
- **顶栏拖动区不能覆盖按钮**：整条顶栏绑定 `start_window_move` 会让点击进入系统模态移动循环，  
  鼠标抬起被吞掉，点击永远不触发。拖动只绑定在空白处（`views::titlebar::drag_area`）。
- **`.child()` 链的归属**：`div().flex().child(a).child(b)` 中 `b` 与 `a` 同级；  
  写成 `div().flex().child(div().child(a).child(b))` 会让 `a`、`b` 在内层块级容器里纵向堆叠。
- **`uniform_list` 需要确定高度**：它自身只设置 `overflow`，必须由外层给 `w_full().h_full()`。
- **图片不注册 `AssetSource`**：统一用 `image` crate 解码成 `RenderImage` 再交给 `img()`。
- **文本输入框自行实现**：基于 `EntityInputHandler` + 自定义 `Element`（GPUI 0.3.0 无内置输入控件）。  
  |  |  |  |  
  | --- | --- | --- |
- **`.child()` 不接受 `Option<T>`**：条件子节点用 `.when(cond, |this| ...)`。

## 8. 验证

| 项目                                              | 结果                 |
| ----------------------------------------------- | ------------------ |
| `cargo fmt --all --check`                       | 通过                 |
| `cargo clippy --all-targets -- -D warnings`     | 通过（0 警告）           |
| `cargo test --workspace`                        | 275 passed         |
| `cargo test --test locales_compat -- --ignored` | 5 passed（两语言键集合一致） |
| `cargo build --release`                         | 通过，产物约 23 MB       |

界面截图（`rust/docs/`）：

- `gpui_final_main.png`：主界面（任务列表 + 详情面板）
- `gpui_final_dialog.png`：新建下载对话框
- `gpui_settings_appearance.png`：设置 → 外观（配色色块 / 玻璃与密度滑块 / 背景图）
- `gpui_settings_dark.png`：深色主题下的设置页
- `gpui_narrow.png`：900×700 窄窗口

交互通过**真实鼠标点击**验证（`tools/shot_seq.py`，SendInput 绝对坐标）：  
打开对话框、切换设置分组、切换明暗主题、选中任务行、关闭窗口均生效。

## 9. 未验证与已知限制

- **真实下载未在 GPUI 界面里跑通**：本环境没有 API Key（`live_auth` 需要 `WALLHAVEN_SETTINGS_JSON`），  
  下载链路本身仍由 core 的 `live_download` 联调覆盖，但「GPUI 界面 → 事件流 → 列表上屏」这条完整  
  路径尚未端到端验证。
- **动画设置暂无效果**：`animations_enabled` / `reduce_motion` 会持久化并在设置页显示，  
  但 GPUI 版尚未接入过渡动画。
- **托盘未实现**：`minimize_to_tray` / `start_minimized` 仅持久化与显示。
- **预览缓存只增不减**（继承自 core）。
- **下拉展开层**已在代码里实现，但未在截图中验证展开态与「点击外部收起」。
- **背景压暗**只在设置了背景图时生效（见 §10.2）；未设置背景图时该滑块不会有可见效果。
- 缩略图在演示数据下显示为占位图标（演示条目没有真实文件），真实下载后的上屏未验证。

## 10. 后续修复记录

### 10.1 无法下载：断点状态与筛选不一致

**现象**：改了筛选后点「开始下载」，状态栏只显示「有 1 项失败，可重试」，计数全为 0。

**根因**（两层）：

1. 下载目录里残留的 `.download_state.v2.json` 记录的是上一轮筛选的 `query_fingerprint`，
   core 判定不一致后以 `error.filter_mismatch` **致命终止**，并把 `outcome.failed` 记为 1。
2. 界面在 `RunEvent::Finished` 里用笼统的「有 N 项失败」**覆盖**了 `Fatal` 写入的真实原因，
   用户因此看不到任何有用信息。

**修复**：

- `RunEvent::Finished` 只在 `state.error` 为空时才写「有 N 项失败」，致命错误不再被覆盖。
- `bridge::start` 增加预检：若 v2 断点状态的指纹与当前查询不一致，先丢弃它再开始。
  **只动 `.download_state.v2.json`**，旧版状态文件保持只读；若不一致来自旧版状态，
  仍由 core 报错，但界面现在会如实展示 `error.filter_mismatch`。

验证：写入一份指纹不匹配的状态后启动下载，日志出现
`断点状态与当前筛选不一致，已丢弃并重新开始`，随后 64/64 全部成功。

### 10.2 圆角 32px 时四角出现「阴影」

**现象**：圆角半径调到 32px，组件四角出现一圈深色。

**根因**：不是阴影，而是两个叠加问题：

1. **全局「背景压暗」层**（默认 35%）把面板之间的缝隙整圈压暗，圆角越大四角露出的
   压暗区域越大。压暗本意是让背景图上的文字可读，程序生成的色晕并不需要。
2. **玻璃高光层的渐变没有被圆角裁剪**：容器的裁剪只按矩形生效，渐变溢出到四角。

**修复**：压暗层改为**只在有背景图时生效**；高光层的每层渐变自带圆角，
顶部 1px 镜面线左右各内缩一个圆角半径。

### 10.3 高级设置本地化缺失

`settings.item.advanced.nsfw_confirmed` 与 `settings.item.download.show_filename` 在
`SETTINGS` 规格表里存在但 locales 没有对应键，界面直接显示原始键名。

已为两语言各补 3 个键（另加 `status.stale_state_discarded`），
`locales_compat` 的「两语言键集合一致」测试继续通过。

## 11. 下载优化（对照旧版 `workers/download_thread.py`）

旧版 Python 下载线程（`wallhaven_downloader/src/workers/download_thread.py`，530 行）在本项目里其实是
**死代码**——`main_window.py:141` 重新定义了同名类，把它遮蔽了。但它的工程经验值得吸收。

### 11.1 采纳

| 旧版做法 | 新版实现 |
|---|---|
| 浏览器 UA + `Accept` / `Accept-Language` / `Referer` | `http` 模块的 `default_headers`，UA 改为浏览器 UA |
| `HTTPAdapter(pool_connections=20, pool_maxsize=50)` | reqwest `pool_max_idle_per_host`（按并发数放大，下限 16） |
| 每 10 张保存一次断点状态 | 新增 `STATE_SAVE_INTERVAL = 10`；此前只在每页结束时保存 |

UA 是本次改动的重点：旧版用浏览器 UA 长期稳定可用，而新版用 `wallhaven-downloader/0.1.0 (+rust-refactor)`
这种自定义 UA。同一把 Key、同一个查询，旧版能下、新版偶发整页失败——这是最可能的差异来源。
（该文件同时被 core 的 `user_agent_is_browser_like` 测试覆盖。）

### 11.2 新版已优于旧版

| 旧版缺陷 | 新版 |
|---|---|
| 直接写目标文件，中断会留下残缺文件 | `.part` + 原子改名，失败/取消清理半成品 |
| `future.result()` 逐个等待，并发形同虚设 | `Semaphore` 真并发 + `JoinSet` |
| 进度按 64 硬编码 | 取自响应 `meta.per_page` |
| `max(concurrent_downloads, 5)` 强制下限 | 尊重配置（1–10） |
| 状态文件双份且职责错位 | 单一 v2 状态文件，旧文件只读 |

### 11.3 界面侧

- 页面获取失败时**显示真实原因**（限流 / Key 失效 / 网络），不再只是「第 N 页获取失败」。
- 运行中但列表为空时显示「正在获取壁纸列表」，不再误显示「暂无内容」。
- 结束后清掉「正在下载 xxx」，避免与「完成」徽标自相矛盾。

## 12. 网络代理（下载失败的真正根因）

**现象**：用户运行 `target/release/wallhaven-downloader.exe` 后稳定失败，状态栏显示
「第 1 页获取失败：网络超时」。而同一把 Key、同一筛选在开发环境下连续多次 64/64 成功。

**根因**：**reqwest 只读环境变量，不读 Windows 系统代理**。

开发环境的 shell 里有 `HTTPS_PROXY=http://127.0.0.1:58687`（代理沙箱注入），
reqwest 默认会读它，所以「看起来一切正常」；用户双击运行 exe 时没有这些环境变量，
而 `wallhaven.cc` 从该网络直连不可达。实测对照：

| 方式 | 结果 |
|---|---|
| 走代理 | HTTP 200，42797 字节，3.7s |
| 直连 | `WinError 10060` 连接超时，21.1s |

系统代理实际是 `127.0.0.1:7890`（WinINET `ProxyEnable=1`），浏览器能正常访问，但应用读不到。

**修复**：

- core 新增 `ProxyMode { System / Custom / Off }` 与 `DownloadSettings::proxy_url`。
- `ProxyMode::System`（默认）用 `winreg` 读取 WinINET 注册表
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`，
  兼容 `host:port` 与 `http=..;https=..` 两种 `ProxyServer` 形式；找不到时回退到环境变量。
- `ProxyMode::Custom` 使用显式地址；`ProxyMode::Off` 强制 `no_proxy()`。
- 设置 → 下载 新增「网络代理」分组。

**验证**：清空 `HTTP_PROXY` / `HTTPS_PROXY` 后运行，日志出现
`使用系统代理 proxy=http://127.0.0.1:7890`，随后 64/64 全部成功。

> **教训**：开发环境与用户环境的差异（这里是沙箱注入的代理变量）会掩盖真实缺陷。
> 验证网络相关功能时必须显式清空相关环境变量去模拟用户环境，而不是「我这儿能跑」就收工。

## 13. 关于页

结构参考 FluxDown 的 `crates/settings/src/sections/about.rs`。它的关于页**不是一张居中卡片**，
而是与设置页同构的**分区列表**：每个分区有标题，每一行左侧是名称（可带说明）、右侧是控件或链接按钮。
链接一律以行内按钮呈现，而不是裸露的 URL。

本页分区：

| 分区 | 内容 |
|---|---|
| 顶部标识 | 图标 + 名称 + 简介 |
| Wallhaven Go | 当前版本 + 「复制诊断信息」、界面框架、许可证 |
| 项目 | 项目地址 / 问题反馈 / Wallhaven 官网（各带「打开」按钮） |
| 运行环境 | 操作系统、配置文件 + 打开目录、下载目录 + 打开目录、代理模式、日志级别 |
| 开源致谢 | GPUI / reqwest / tokio / image / arboard / rfd，各带主页链接 |

- 项目地址：`https://github.com/XQGIN/WG`（常量 `views::about::PROJECT_URL`）
- 「复制诊断信息」把版本、系统、根目录、下载目录、代理模式、并发/超时/重试、主题、日志级别
  一次性写进剪贴板——回报问题时直接粘贴即可，不必逐项询问。

## 14. 实时显示

下载时列表逐条追加：`RunEvent::ItemDone` 立即入列并触发重绘，缩略图在 `PreviewReady` 到达后补上。
实测 t=6.5s 时 64 行已全部出现、部分缩略图仍是占位图；t=8s 时缩略图全部就绪。

页面获取阶段（约 5s）列表为空，显示「正在获取壁纸列表」而非「暂无内容」。

## 15. 自测钩子

仅在设置了环境变量时生效，不设置时行为完全不变：

| 环境变量                                                                | 作用                                    |
| ------------------------------------------------------------------- | ------------------------------------- |
| `WALLHAVEN_UI_SNAPSHOT=dialog\|settings\|settings-appearance\|dark` | 预置界面状态，便于截图                           |
| `WALLHAVEN_UI_DEMO=1`                                               | 注入 24 条**虚构**任务条目，用于验证列表 / 详情 / 响应式布局 |

演示条目不对应任何真实文件，也不触发下载。

