# 阶段 0：项目勘察与兼容矩阵

勘察时间：2026-12-13
工作区根：`D:/programs/wallhaven_downloader`
Python 工程根：`D:/programs/wallhaven_downloader/wallhaven_downloader`
Rust 工程根（新建，未触碰 Python 树）：`D:/programs/wallhaven_downloader/rust`

本文件为阶段 0 交付物。在其被确认前，不进行大规模改码。

---

## 1. 真实运行入口与调用链（已核验，非目录名推测）

### 1.1 入口链

```
main.py
 ├─ sys.path.insert(0, <工程根>/wallhaven_downloader)        # 第 11-19 行
 ├─ from utils.logger import setup_logger                    # 第 22 行
 ├─ from PyQt5.QtWidgets import QApplication                 # 第 26 行
 └─ from main_window import MainWindow                       # 第 90 行
      └─ <工程根>/wallhaven_downloader/main_window.py:1911  class MainWindow
```

`main.py` 的三条导入路径**全部指向内层树**：

| 顺序 | 语句 | 解析结果 |
| --- | --- | --- |
| 1 | `from main_window import MainWindow` | 命中 `sys.path[0]` = 内层树 |
| 2 | `import wallhaven_downloader.main_window` | 仍为内层树（包路径） |
| 3 | `importlib` 显式加载 `<工程根>/wallhaven_downloader/main_window.py` | 仍为内层树 |

`src/` 未出现在任何一条导入路径上。

### 1.2 两套源码树的关系

| 项 | `src/` | `wallhaven_downloader/`（内层） |
| --- | --- | --- |
| 是否在运行路径 | 否 | **是** |
| `.py` 文件数 | 18 | 78 |
| `main_window.py` | 131,146 字节 | 160,408 字节 |
| 逐文件比对 | 18 个文件**全部不同** | — |
| 缺失模块 | 缺 60 个内层独有模块 | — |

`src/` 缺失的内层独有模块包括：`core/configuration_manager.py`、`core/i18n_manager.py`、`core/enhanced_theme_manager.py`、`core/theme_transition_manager.py`、`core/apple_color_palette.py`、`ui/liquid_glass/*`（9 个）、`ui/glass_*`（12 个）、`ui/animation/*`、`utils/accessibility_manager.py`、`utils/text_scale_manager.py`、`utils/startup_optimizer.py` 等。

**结论：`src/` 是早期精简副本，不参与运行。行为基线为内层树 `wallhaven_downloader/wallhaven_downloader/`。**
处置建议：`src/` 保持原样不删（用户边界要求），仅在文档中标注为非运行副本。

### 1.3 三处「同名遮蔽」——实际生效代码与目录名不符

这是本次勘察最关键的发现，直接影响行为基线判定。

| # | 现象 | 实际生效 | 被遮蔽（死代码） |
| --- | --- | --- | --- |
| 1 | `main_window.py:63` 导入 `workers.download_thread.WallpaperDownloadThread`，随后 `main_window.py:141` **重定义同名类**。Python 模块级名称在类定义处被重新绑定 | `main_window.py:141-659` 内嵌实现 | `workers/download_thread.py`（551 行）整份不生效 |
| 2 | `core/settings_manager.py` 的 `SettingsManager` 仅被 `core/__init__.py` 导入，**无任何实例化** | `MainWindow.loadSettings/saveSettings`（`main_window.py:2029-2096`）自带的字典逻辑 | `SettingsManager.DEFAULT_SETTINGS` 与 `VALIDATION_RULES` 不参与运行 |
| 3 | `core/configuration_manager.py` 的 `ConfigurationManager` **无任何引用** | 无（`config.json` 当前不存在） | 整份不生效 |

**由此推翻的三条既有假设：**

1. 「下载线程强制至少 10 并发」——出自 `workers/download_thread.py:80` 的 `max(concurrent_downloads, 10)`，属死代码。**内嵌实现无此强制**，并发值原样使用。
2. 「主题仅保留浅色」——出自 `settings_manager.py:157-158` 的强制校验，属死代码。运行时 `MainWindow.applyTheme`（`main_window.py:2098`）接受 `浅色/深色/自动` 三值。
3. 「配置管理器默认并发 10、每页 64」——出自 `configuration_manager.py:157-158`，属死代码。

### 1.4 实际生效的配置文件路径

| 文件 | 写入方 | 路径解析 |
| --- | --- | --- |
| `settings.json` | `MainWindow.saveSettings`（`main_window.py:2085`） | `dirname(main_window.py)/../settings.json` = `<工程根>/settings.json` |
| `config.json` | 无（管理器未被引用） | 若启用则为 `<工程根>/config.json`，**当前不存在** |

现有 `settings.json` 位于 `D:/programs/wallhaven_downloader/wallhaven_downloader/settings.json`，与上述解析一致。

---

## 2. 现有核心行为（以内层树、内嵌线程实现为准）

### 2.1 三种下载模式与 URL 构造

`buildBaseUrl`（`main_window.py:3016-3086`）：

| 模式 | 触发 | 生成的 URL |
| --- | --- | --- |
| category | `category_radio` | `…/search?apikey=…&categories={ctag}&purity={ptag}{ratios}{sorting}{topRange}&page=` |
| latest | `latest_radio` | `…/search?apikey=…{ratios}{sorting}{topRange}&page=` |
| search | `search_radio` | `…/search?apikey=…&q={encoded}{ratios}{sorting}{topRange}&page=` |

**已确认的现有缺陷（重构时按「修正」处理，并在报告中标注行为变更）：**

| # | 缺陷 | 证据 | 影响 |
| --- | --- | --- | --- |
| D1 | **latest 与 search 模式不带 `categories`/`purity`** | 第 3071、3079 行 | 用户在非 category 模式下选择的类别/纯度被**静默忽略**，实际退回 API 默认 `111`/`100` |
| D2 | **完全没有 `order` 参数** | 全文无 `order=` | 排序方向不可控，恒为 API 默认 `desc` |
| D3 | **完全没有 `atleast` / `colors` / `resolutions`** | 全文无 | 分辨率下限与颜色筛选不可用 |
| D4 | `apikey` 走 **query 参数** | 第 3067/3071/3079 行 | Key 会进入日志、URL 历史与错误消息 |
| D5 | `ratios` 仅 5 个下拉项，且「自定义」实为固定 5 值组合 | 第 3029-3036 行 | `ratio_index==4` 注释写「可添加更多选项」但值为硬编码 |
| D6 | `search` 空关键词时 `return False` | 第 3081-3084 行 | 行为正确，但用 `QMessageBox` 弹窗，非内联 |

### 2.2 类别/纯度映射（与官方文档一致，保留）

```
categories: all=111  general=100  anime=010  people=001  ga=110  gp=101
purity:     sfw=100  sketchy=010   nsfw=001   ws=110    wn=101  sn=011  all=111
```

注：现有 UI 的 category 下拉只有 4 项（`all/general/anime/people`），`ga/gp` 无入口；purity 下拉只有 3 项（`sfw/sketchy/nsfw`），`ws/wn/sn/all` 无入口。需求要求的多选 chip 可覆盖全部 7+7 组合。

### 2.3 排序

`sorting_combo`（`main_window.py:2568-2575`）7 项：`relevance / random / date_added / views / favorites / toplist / hot`。
`topRange=1M` 仅在 `sorting == "toplist"` 时附加（第 3024 行）——**该规则正确**。

**实测结论（见 §5）：`hot` 官方文档未收录但服务端实际生效。**

### 2.4 分页、并发、流式写盘

| 项 | 现状 | 证据 |
| --- | --- | --- |
| 分页 | `url = base_url + str(page_id)`，`range(start_page, start_page + page_count)` | 第 389、384 行 |
| 并发 | `ThreadPoolExecutor(max_workers=concurrent_downloads)` | 第 380-382 行 |
| **并发实际效果** | **退化为串行**：`executor.submit(...)` 后**立即** `future.result()` 阻塞等待 | 第 430-438 行 |
| 流式写盘 | `stream=True` + `iter_content(chunk_size=8192)` | 第 262-278 行 |
| 中断清理 | 写盘循环内检查 `is_running`，中断时删除不完整文件 | 第 269-276 行 |
| 连接超时 | `timeout=(10, 30)`（连接 10s / 读取 30s），**硬编码**，未读 `download_timeout` 设置 | 第 261、401 行 |
| 重试 | 页面与图片均 `max_retries = 3`；`urllib3.Retry(total=3, status_forcelist=[429,500,502,503,504], backoff_factor=1)` | 第 206-212、252、391 行 |
| 429 处理 | 由 `Retry` 自动退避；单图另有指数退避 | 第 206-212 行 |
| 403/404 | 计入 `skipped_count`，不重试 | 第 308 行 |
| 重复跳过 | 启动时扫描 `wallhaven-*` 且 `.jpg/.png` 建立集合；命中则 `duplicate_images += 1` | 第 358-364、425-428、470-472 行 |

**D7：`download_timeout` 设置项（范围 5-300）从未被读取，下载超时恒为硬编码 (10,30)。**

### 2.5 进度计算

```python
progress = min(100, int(((current_relative_page - 1) * 64 + processed_images)
                        / (self.page_count * 64) * 100))
```
（`main_window.py:480-490`）

**D8：硬编码 64，而 API 实际 `per_page` 固定为 24（见 §5）。进度系统性偏低。**

### 2.6 预览生成

每张成功下载的图片**都**执行：重新从磁盘整文件读取 → `QPixmap.loadFromData` → `scaled(200,200, KeepAspectRatio, SmoothTransformation)`（第 284-301 行）。无间隔节流（`workers/` 版本的「每 10 张」优化不生效）。

**D9：预览为逐张全量解码 + 平滑缩放，在 UI 线程消费信号，高负载下是主要卡顿源。**

### 2.7 停止与断点恢复（双状态文件，链路断裂）

存在**两个**状态文件，职责错位：

| 文件 | 写入方 | 读取方 | 触发 |
| --- | --- | --- | --- |
| `.download_state.json` | `stop()`（第 592 行） | `startDownload()`（第 3126 行） | 用户点击停止 |
| `download_state.json` | `save_download_state()`（第 620 行） | `load_download_state()`（第 630 行） | 每页结束、每 10 张下载 |

删除时机：`run()` 结束删 `download_state.json`（第 560 行）；`downloadCompleted()` 删 `.download_state.json`（第 3237 行）。

恢复链路（`startDownload` → 线程 `run()`）：

```
startDownload: 读 .download_state.json → resume_state → is_resuming = True
run():         if is_resuming: load_download_state()   # 读 download_state.json（另一个文件）
                  成功 → 覆盖 start_page / current_page / 计数器
                  失败 → is_resuming = False          # 计数器清零
               start_page = current_page if is_resuming else self.start_page
```

**已确认缺陷：**

| # | 缺陷 | 后果 |
| --- | --- | --- |
| D10 | `.download_state.json` 存在但 `download_state.json` 缺失时，`load_download_state()` 返回 `False` | `is_resuming` 被置 False，计数器清零，`start_page` 回退为 UI 值 → **恢复完全失效，从头开始** |
| D11 | 恢复成功后循环为 `range(current_page, current_page + page_count)` | **总页数 = 已完成页 + page_count，超出原始请求范围** |
| D12 | `startDownload` **不校验** `resume_state.base_url` 与当前筛选是否一致 | 恢复状态与当前筛选不匹配时静默混用（需求第六条明确要求报错） |
| D13 | 页面获取 3 次重试失败后 `return`（第 545-549 行），**不发出 `download_completed`** | 需核对 `downloadFailed` 是否恢复按钮状态，否则 UI 停在「下载中」 |

### 2.8 系统托盘与退出清理

| 项 | 行为 | 证据 |
| --- | --- | --- |
| 托盘可用性检查 | `QSystemTrayIcon.isSystemTrayAvailable()`，不可用则直接返回 | 第 2301-2304 行 |
| 托盘菜单 | 显示窗口 / 最小化到托盘 / 退出 | 第 2319-2336 行 |
| 激活 | 单击与双击**都**切换显示/隐藏 | 第 2349-2360 行 |
| 图标 | `resource_path("icon/logo.png")`，缺失时回退系统图标 | 第 2311-2317 行 |
| Windows 关闭 | **隐藏到托盘 + `event.ignore()`**；下载中额外弹气泡提示 | 第 3494-3509 行 |
| 非 Windows 关闭 | 下载中询问是否停止，`stop()` + `wait(5000)` | 第 3511-3530 行 |
| 进程清理 | `atexit` 注册 `cleanup()`，用 `psutil` 终止子进程，缺失时 `taskkill /F /T` | `main.py:38-62` |

---

## 3. 持久化数据清单

### 3.1 `settings.json`（唯一实际生效的配置文件）

读写位置：`main_window.py:2029`（`loadSettings`）、`main_window.py:2085`（`saveSettings`）、`main_window.py:3675`（`saveCurrentDownloadSettings`）。JSON，`indent=4`，`ensure_ascii=False`。

| 键 | 类型 | 代码默认值 | 当前实际值 | 读写位置 | 备注 |
| --- | --- | --- | --- | --- | --- |
| `api_key` | str | **内嵌 32 位字面量**（`main_window.py:2037`、`3019`） | 用户自填 32 位 | load/save；`buildBaseUrl` 读取 | **见 §4.5，必须移除内嵌值** |
| `theme` | str | `浅色` | `浅色` | load/save；`applyTheme` | 运行时接受 `浅色/深色/自动` |
| `glass_transparency` | int | 200 | 200 | load/save；`applyTheme` | 范围 100-255 |
| `images_per_page` | int | 64 | 64 | load/save | **下载逻辑从未读取**，仅设置面板 spinbox |
| `download_timeout` | int | 30 | 30 | load/save | **从未被下载逻辑读取（D7）** |
| `concurrent_downloads` | int | 3 | 3 | load/save；`startDownload` 第 3175 行 | 传入线程；实际并发退化为 1（D7/并发缺陷） |
| `preview_size` | str | `中 (200x200)` | `中 (200x200)` | load/save | 枚举 `小 (150x150)`/`中 (200x200)`/`大 (300x300)` |
| `download_dir` | str | `~/Pictures/Wallhaven` | `D:/图片/test` | load/save；`browseDownloadDir` | |
| `download_method` | str | `latest` | `category` | load/save | 枚举 `latest/category/search` |
| `category` | str | `all` | `people` | `saveCurrentDownloadSettings` | 枚举 4 项（缺 `ga/gp`） |
| `purity` | str | `sfw` | `nsfw` | `saveCurrentDownloadSettings` | 枚举 3 项（缺 `ws/wn/sn/all`） |
| `search_query` | str | `""` | `""` | `saveCurrentDownloadSettings` | |
| `page_count` | int | 1 | 100 | `saveCurrentDownloadSettings` | 范围 1-999999 |
| `wallpaper_ratio` | str | `全部` | `全部` | `saveCurrentDownloadSettings` | **中文显示文本，非 API 编码** |
| `sorting` | str | `date_added` | `favorites` | `saveCurrentDownloadSettings` | 存 `currentData()`（API 编码） |
| `start_page` | int | 1 | 1 | `saveCurrentDownloadSettings` | 范围 1-999999 |
| `show_filename` | bool | `False` | **未写入** | `SettingsManager` 声明，运行时不写 | 死键 |
| `log_level` | str | `INFO` | **未写入** | `SettingsManager` 声明 | 死键；`main.py` 硬编码 `INFO` |
| `language` | str | `zh_CN` | **未写入** | `SettingsManager` 声明 | 运行时 `get_i18n_manager()` 默认 `zh_CN`，无持久化 |

**关键观察：`wallpaper_ratio` 存的是中文显示文本（`全部`），`sorting` 存的是 API 编码。两者编码策略不一致，迁移时必须分别处理。**

### 3.2 `config.json`

- 路径：`<工程根>/config.json`（`configuration_manager.py:171-172`）
- **当前不存在**；`ConfigurationManager` 无任何引用（§1.3 第 3 条）
- 若启用，其结构为 `version` / `theme` / `glass_effect` / `animation` / `window` / `user_settings` 六段
- 备份目录：`<工程根>/config_backups/`，命名 `config_corrupted_{YYYYmmdd_HHMMSS}.json` 与 `config_before_reset_{timestamp}.json`
- **处置：不迁移其内容（无实际数据），但保留备份目录约定，用于新的配置备份机制。**

### 3.3 断点状态文件

| 文件 | 位置 | 字段 | 兼容要求 |
| --- | --- | --- | --- |
| `.download_state.json` | `<download_dir>/` | `start_page, current_page, processed_urls[], downloaded_files[], base_url, page_count, download_dir, total_images, downloaded_images, duplicate_images, unique_images_to_download, concurrent_downloads` | **只读迁移**：旧文件不得覆盖；读取后按新模型转换 |
| `download_state.json` | `<download_dir>/` | `start_page, current_page, downloaded_files[], success_count, failed_count, skipped_count, total_images, downloaded_images, duplicate_images, unique_images_to_download, timestamp(ISO8601)` | 同上 |

两者字段高度重叠但**不完全相同**（前者有 `base_url`/`processed_urls`/`download_dir`/`concurrent_downloads`，后者有 `success_count`/`failed_count`/`skipped_count`/`timestamp`）。新模型需能**合并读取**两者。

### 3.4 `locales/*.json`

- 位置：`<工程根>/locales/zh_CN.json`、`en_US.json`
- 读取：`core/i18n_manager.py`，`t(key, **kwargs)`，按 `当前语言.json` 加载，失败回退
- 顶层键（两语言**完全一致**，21 个）：`about_dialog, app, category, common, download, empty_state, fullscreen_preview, image_card, language, main_window, message, preview, preview_size, purity, ratio, search, settings_dialog, sorting, status, theme, tray, window`
- 现有键规模：`settings_dialog` 24 项、`preview` 16 项、`message` 14 项、`main_window` 14 项、`download` 12 项、`about_dialog` 11 项、`sorting` 9 项、`status` 8 项、`ratio` 7 项
- 占位符风格：`{count}`、`{filename}`、`{error}`（Python `str.format` 风格）
- **兼容要求：新文案沿用 `a.b.c` 点分键与 `{name}` 占位符；新增键追加，不改旧键语义；旧键若废弃需保留至少一个版本。**

### 3.5 icon 资源

`<工程根>/icon/logo.png`（40,346 字节）、`logo.ico`（67,646 字节）。
读取：`resource_path("icon/logo.png")`（`main_window.py:2311`）、`main.py:86,112`。
打包后路径：`<exe_dir>/resources/icon/logo.png`。
**兼容要求：Rust 版复用同一份文件，不重新生成。**

### 3.6 迁移策略总则

1. 旧文件**只读**。任何写入前先复制到 `<同级>/.migration_backup/{文件名}.{YYYYmmdd_HHMMSS}.bak`。
2. 新配置增加 `schema_version`（初始 `2`）；读到 `1` 或缺失时执行迁移函数，迁移结果**写新文件**，旧文件保留。
3. 迁移失败（JSON 损坏）→ 备份原文件 → 回退默认值 → 记录 `config_corrupted` 并在 UI 提示。
4. 断点状态迁移：优先读 `.download_state.json`（含 `base_url` 可校验筛选一致性），缺失则读 `download_state.json`，两者都存在时按 `timestamp`/字段完整度择新，并在报告中标注。
5. 迁移**不得**修改 `download_dir` 内已下载的图片文件。

---

## 4. 冲突标记与统一规范值

### 4.1 并发数

| 来源 | 值 | 是否生效 |
| --- | --- | --- |
| `README.md:12,27,88` | 默认 10 | 文档 |
| `configuration_manager.py:157` | 10 | **死代码** |
| `settings_manager.py:35` | 3 | **死代码** |
| `main_window.py:2042`（`loadSettings` 默认） | 3 | **生效** |
| `main_window.py:3175`（`startDownload` 回退） | 3 | **生效** |
| `main_window.py:160`（内嵌线程形参） | 3 | **生效** |
| `glass_settings_panel*.py` 回显默认 | 3 | 生效（仅当键缺失） |
| `workers/download_thread.py:80` `max(x,10)` | 强制 ≥10 | **死代码** |
| 现有 `settings.json` | 3 | 生效 |

**统一规范值：`concurrent_downloads` 范围 1-10，默认 3，取消任何强制下限。**
理由：唯一实际生效的运行时基线是 3；「强制 ≥10」出自死代码；README 的 10 属文档漂移。
**待确认：是否改为默认 10 以对齐 README。**（本项不阻塞 core 层实现，仅影响常量。）

### 4.2 `images_per_page`（64 vs 24）

| 来源 | 值 | 是否生效 |
| --- | --- | --- |
| `main_window.py:2040` | 64 | 生效（仅持久化） |
| `settings_manager.py:33` | 64 | 死代码 |
| `configuration_manager.py:158` | 64 | 死代码 |
| `glass_settings_panel.py:588,1054,1181` | 24 | 生效（面板初始值与回显默认） |
| 进度公式硬编码 | 64 | 生效（`main_window.py:484,487`） |

**关键事实（2026-12-13 授权实测后修正）：Wallhaven API 无 `per_page` 参数，但每页条数并非常量——**

| 请求 | `meta.per_page` | JSON 类型 |
| --- | --- | --- |
| 匿名（无 Key） | 24 | number |
| 带有效 API Key | **64** | **string（`"64"`）** |

**这解释了 64 与 24 两个默认值的真实来源：64 = 已认证每页条数，24 = 匿名每页条数。**
旧版进度公式硬编码 64（`main_window.py:484,487`）因此**只在有 Key 时正确**，无 Key 时系统性偏低。

**统一规范值：`images_per_page` 语义重定义为「预览列表每页显示条数」，默认 24，范围 1-100；明确不作为 API 参数。**
- 旧值 64 → 保留为 UI 分页值（合法范围内），**不静默改写**
- 旧值 24 → 原样
- 进度计算改为使用响应 `meta.per_page`（**运行时取值**），不再硬编码；解析器必须同时接受 number 与 string
- 新增本地化键说明「此设置仅影响预览分页；API 每页条数由服务端决定（匿名 24 / 已认证 64）」

**待确认：是否接受语义重定义，或直接移除该设置项。**

### 4.3 主题值

| 来源 | 接受值 | 是否生效 |
| --- | --- | --- |
| `settings_manager.py:157-158` | 仅 `浅色`（强制） | **死代码** |
| `configuration_manager.py:297` | `浅色/深色/自动` | 死代码 |
| `main_window.py:2101` → `applyTheme` | `浅色/深色/自动` | **生效** |
| 现有 `settings.json` | `浅色` | 生效 |

**统一规范值：内部枚举 `Light / Dark / System`；持久化继续写中文字符串 `浅色/深色/自动` 以保持与旧文件双向兼容；读取时接受中英文与 `light/dark/system/auto` 别名。**
- `自动` → `System`（跟随系统），对应需求「跟随系统」
- 未知值 → 回退 `浅色` 并记录告警，不静默丢弃

### 4.4 `wallpaper_ratio` 编码不一致

现状存中文显示文本（`全部`/`横向壁纸`/`纵向壁纸`/`正方形壁纸`/`自定义比例`），而 `sorting` 存 API 编码。

**统一规范值：内部一律用 API 编码；持久化新增 `wallpaper_ratio_code`（如 `landscape`/`portrait`/`square`/`custom`/`any`），旧 `wallpaper_ratio` 中文值在读取时映射，迁移时写新键并保留旧键一个版本。**

### 4.5 内嵌默认 API Key（安全项）

**位置（仅记录行号，不复述其值）：**

| 文件 | 行 | 形式 |
| --- | --- | --- |
| `main_window.py` | 2037 | `loadSettings` 默认字典中的 `api_key` 字面量 |
| `main_window.py` | 3019 | `self.settings.get("api_key", <字面量>)` 的回退默认值 |

`core/settings_manager.py:30` 已是空字符串并注明「移除硬编码的 API Key」——说明该清理只做了一半。

**处置要求：**
1. Rust 新实现**不得包含任何默认 Key**，默认值为空字符串。
2. 迁移时若 `settings.json` 中 `api_key` 为空或缺失 → 保持为空，UI 提示「未配置 API Key」。
3. **兼容：现有 `settings.json` 中用户自填的 32 位 Key 必须被原样读取并继续可用。**
4. 日志、错误消息、测试输出、报告、URL 中**一律脱敏**（`apikey=***`）。
5. 优先改用 `X-API-Key` 请求头传递（官方文档支持），避免 Key 出现在 URL 中。
6. 任何输出中**不得复述**该内嵌值或用户自填值。

---

## 5. Wallhaven API 实测核验（权威依据）

核验方式：官方文档 `https://wallhaven.cc/help/api` + 对 `https://wallhaven.cc/api/v1/search` 的实测请求。

### 5.1 参数支持矩阵

| 参数 | 官方文档 | 实测 | 结论 |
| --- | --- | --- | --- |
| `q` | 支持（含 `-tag`/`+tag`/`@user`/`id:`/`type:`/`like:` 语法） | 生效 | 支持 |
| `categories` | 三位 g/a/p 位掩码，默认 `111` | 生效 | 支持 |
| `purity` | 三位 s/k/n 位掩码，默认 `100` | 生效 | 支持；NSFW 需有效 Key。**实测无 Key 时返回 200 且结果为空，而非文档所述的 401** |
| `sorting` | `date_added`(默认)/`relevance`/`random`/`views`/`favorites`/`toplist` | 全部生效 | 支持 |
| `sorting=hot` | **文档未收录** | **生效**（total=638，结果集与 `date_added` 完全不同） | **保留但标注「未文档化」** |
| `order` | `desc`(默认)/`asc` | 生效（asc/desc 首项不同） | 支持 |
| `topRange` | `1d/3d/1w/1M/3M/6M/1y`，默认 `1M`，**仅 `sorting=toplist` 有意义** | toplist 下 7 值全部生效（total 126→24545）；`date_added` 下附加后 total 不变 | **仅 toplist 附加** |
| `atleast` | 最小分辨率 `WxH` | 生效（`1920x1080` → total 631134→483819） | 支持 |
| `resolutions` | 精确分辨率，可多值 | 未单独实测 | 支持（文档） |
| `ratios` | 宽高比，可多值 | **任意 `WxH` 均被真实遵守**（含 `99x77`、`7x5`；`21x9` 有近似匹配） | 支持，**无需固定枚举** |
| `colors` | 29 个固定十六进制值（**不带 `#`**） | 生效（`660000` → total 45849） | 支持，枚举固定 |
| `page` | 页码 | 生效 | 支持 |
| `seed` | `sorting=random` 分页种子，`[a-zA-Z0-9]{6}` | 未实测 | 支持（文档）；**现有实现完全未处理** |
| `apikey` | query 参数或 `X-API-Key` 请求头 | — | 两者均可 |
| `dateAdded` | **文档无此参数** | **静默忽略**（`dateAdded=1d` 结果与默认 `date_added` 完全一致） | **不支持，见 §6 冲突 C1** |
| `per_page` | **文档明确无此参数** | 文档称「每页固定 24」，**实测仅对匿名请求成立**；带 Key 为 64 | **不支持该参数**；但 `meta.per_page` 必须运行时读取，见 §4.2 |

### 5.2 其他实测事实

- 每页条数**不是常量**：匿名 **24**、已认证 **64**。`meta.per_page` 在匿名时为 number，
  **已认证时为 string（`"64"`）**；其余字段（`current_page`/`last_page`/`total` 与条目数值）恒为 number。
  `meta` = `{current_page, last_page, per_page, total, query, seed}`
- 限流：**45 次/分钟**，超限 `429`
- **NSFW 无有效 Key → HTTP 200，但 `total=0`、`data` 为空**（非文档所述的 401）。
  这比报错更危险：应用会「成功」完成却一张图都没下，因此**必须由客户端主动拦截**。
- **无效 Key → HTTP 401**（与文档一致）
- API Key 走 `apikey` query 参数或 `X-API-Key` 请求头，实测两者等效（均返回 200）
- **未知/非法参数一律返回 `200` 并静默忽略**——不会报错。`ratios=99x77` 返回的是真实按该比例过滤的结果（total=644），而非未过滤全集。
  → **实现必须做客户端校验，绝不能依赖服务端报错。**
- 响应条目字段：`id, url, short_url, views, favorites, source, purity, category, dimension_x, dimension_y, resolution, ratio, file_size, file_type, created_at, colors, path, thumbs`
- 图片直链形如 `https://w.wallhaven.cc/full/w5/wallhaven-w5wzk7.jpg`；文件名取 `basename(path)`

### 5.3 官方 `colors` 允许值（29 个，不带 `#`）

```
660000 990000 cc0000 cc3333 ea4c88 993399 663399 333399
0066cc 0099cc 66cccc 77cc33 669900 336600 666600 999900
cccc33 ffff00 ffcc33 ff9900 ff6600 cc6633 996633 663300
000000 999999 cccccc ffffff 424153
```

---

## 6. 需求与现实的冲突（需用户裁决）

### C1 — `dateAdded` 参数不存在（截图已澄清控件归属）

需求表要求：`Date Added | dateAdded | 任意、1d、1w、1M、3M、6M、1y | 任意（省略参数）`。

**实测：该参数被 API 静默忽略，添加后结果与不添加完全相同。**

**截图取证（见 §11）已澄清控件归属**：筛选栏中只有一个下拉 + 方向箭头组合，
其标签为「Date Added ▾」+「↓」。经核对 wallhaven.cc 官网，
**「Date Added」是排序选项**（与 Relevance / Random / Views / Favorites / Toplist / Hot 并列），
因此该组合即 **`sorting` 下拉（当前值 date_added）+ `order` 方向按钮**，
**界面上并不存在独立的 `dateAdded` 筛选控件**。需求表把它拆成两行属误读。

| 结论 | 做法 |
| --- | --- |
| **A（已采纳）** | 该下拉绑定 `sorting`（7 个选项），右侧箭头绑定 `order` |
| **B（已采纳）** | `topRange` 不设常驻控件；仅当 `sorting=toplist` 时，在同组内出现「时间范围」子选择（1d/3d/1w/1M/3M/6M/1y），其他排序下不显示 |

`topRange` 仅在 `sorting=toplist` 时生效（实测 `date_added` + `topRange=1d` 无效果），
因此 B 与 API 语义一致，无静默失效。

### C2 — 需求表中的 `hot` 排序

需求表列出 `hot`，官方文档未收录，但**实测生效**（结果集独立，total=638）。

**建议：保留，UI 标注「未文档化」，并加开关允许隐藏。** 若服务端行为变化，客户端可无感降级为 `date_added` 并提示。

### C3 — 需求表未列出的 `seed`

`sorting=random` 时 API 生成 6 位 `seed`，后续分页需回传同一 `seed` 才能保证翻页结果不重复。现有实现完全未处理 → 随机排序下多页下载会**出现跨页重复**。

**建议：新增 `seed` 内部状态（不作为 UI 控件），随机排序时自动从 `meta.seed` 捕获并回传。** 属行为修正，需在报告中标注。

### C4 — 需求表未列出的 `resolutions`

API 支持精确分辨率筛选（`resolutions`，可多值），与 `atleast`（下限）互补。

**建议：`Resolution` 控件提供「最小分辨率（atleast）」与「精确分辨率（resolutions）」两档，默认仅用 `atleast`。** 若不需要可省略。

### C5 — 最右侧圆形箭头：判定为「刷新结果」（截图已到位）

截图已由用户提供（见 §11）。经放大取证，该图标字形为**两个箭头首尾相接成环**
（Material `autorenew` / `sync`，即 🔄），**不是**单箭头逆时针的 `restore` / `undo`（↺），
也**不是**橡皮擦、垃圾桶等「清除」类字形。

**判定：刷新结果**——按当前筛选重新请求结果列表。

| 证据 | 说明 |
| --- | --- |
| 字形 | 双箭头闭环 = 循环/同步语义；「重置」惯例字形是 ↺ 或清除图标 |
| 配色 | 使用强调色（青色），是筛选栏中唯一的主动作入口 |
| 缺失的「应用」按钮 | 筛选栏没有任何其它「应用 / 搜索」按钮，该按钮承担提交动作 |
| 官网对照 | wallhaven.cc 筛选栏**没有**此按钮，故非官网镜像，语义由本应用自身定义 |

**实现要求：**
- 不需要二次确认（二次确认仅适用于破坏性的「重置」）
- 校验失败时禁用并给出文字原因（与「开始下载」共用同一套校验）
- 运行时状态为「请求中 / 下载中」时禁用
- 若用户实际意图是「重置筛选」，改动范围仅限该按钮与其回调，模型层不受影响

### C6 — 恢复语义

现有实现在恢复后会额外多跑 `page_count` 页（D11）。需求要求「恢复状态与当前筛选不匹配」报错，但未定义匹配时的页数语义。

**建议：恢复时总目标页数 = 原请求 `page_count`，从 `current_page` 续跑到 `start_page + page_count - 1`；`base_url` 不一致时拒绝恢复并提示。**

---

## 7. 兼容矩阵：旧字段/旧行为 → Rust 新模型 → 兼容处理 → 验证方式

### 7.1 配置字段

| 旧字段/旧行为 | Rust 新模型 | 兼容处理 | 验证方式 |
| --- | --- | --- | --- |
| `settings.json` 无版本号 | `AppConfig { schema_version: u32 = 2, .. }` | 读到 `schema_version` 缺失或为 1 → 走 `migrate_v1_to_v2` | 单测：v1 样本 → v2 输出逐字段断言 |
| `api_key: str`（内嵌默认值） | `ApiKey(SecretString)`，默认空 | 空/缺失保持空；用户自填值原样读取；`Debug`/`Display`/`Serialize` 全脱敏 | 单测：序列化输出不含明文；`{:?}` 不含明文 |
| `theme: "浅色"/"深色"/"自动"` | `ThemeMode::{Light,Dark,System}` | 读中文/英文/别名；写回中文以保持双向兼容；未知值回退 `Light` 并告警 | 单测：全部别名往返；未知值回退 |
| `glass_transparency: int` | `u8`（100-255） | 越界钳制到范围；非数字回退 200 | 单测：边界值 99/100/255/256 |
| `images_per_page: int`（64/24） | `preview_page_size: u32`（1-100，默认 24） | 旧键读入后映射到新键；**不静默改写用户值**；不再作为 API 参数 | 单测：64 与 24 均原样保留；URL 中不出现该参数 |
| `download_timeout: int` | `timeout_secs: u32`（5-300，默认 30） | **开始真正生效**（旧实现从未读取）；旧值原样迁移 | 单测：超时配置传入 HTTP 客户端 |
| `concurrent_downloads: int` | `concurrency: u8`（1-10，默认 3） | 移除 `max(x,10)` 强制；越界钳制 | 单测：1/3/10/0/11 钳制结果 |
| `preview_size: "中 (200x200)"` | `PreviewSize::{Small,Medium,Large}` | 中文文本映射；未知回退 `Medium` | 单测：三值往返 |
| `download_dir: str` | `PathBuf` | 原样；空值回退 `~/Pictures/Wallhaven` | 单测：空值回退 |
| `download_method: latest/category/search` | `DownloadMode::{Latest,Category,Search}` | 未知回退 `Latest` | 单测 |
| `category: all/general/anime/people` | `CategorySet`（三位位掩码） | 旧单值 → 对应掩码；**新增 `ga/gp` 可选** | 单测：单值→掩码映射 |
| `purity: sfw/sketchy/nsfw` | `PuritySet`（三位位掩码） | 旧单值 → 对应掩码；**新增 `ws/wn/sn/all`** | 单测 |
| `search_query: str` | `Option<String>` | 空串 → `None` | 单测 |
| `page_count: int` | `u32`（1-999999） | 钳制 | 单测：边界 |
| `wallpaper_ratio: "全部"`（中文） | `RatioFilter`（API 编码） | 中文 → 编码映射；新增 `wallpaper_ratio_code` 键；旧键保留一版 | 单测：5 个中文值映射 |
| `sorting: date_added`（编码） | `Sorting` 枚举 | 原样；`hot` 标注未文档化 | 单测：7 值往返 |
| `start_page: int` | `u32`（1-999999） | 钳制 | 单测 |
| `show_filename` / `log_level` / `language`（死键） | `log_level`、`language` 纳入新模型；`show_filename` 保留为兼容键 | 旧文件有则读，无则默认 | 单测：含死键的旧文件可解析 |
| `config.json`（不存在） | 不迁移 | 若存在则备份后忽略 | 手工：放置旧 config.json 验证不被改写 |

### 7.2 下载行为

| 旧行为 | Rust 新模型 | 兼容处理 | 验证方式 |
| --- | --- | --- | --- |
| `base_url` 字符串拼接 + `+ str(page_id)` | `QueryBuilder::build(&Query) -> String` 纯函数 | 集中构造；`page` 由调度器追加 | 单测：参数组合快照测试 |
| latest/search 模式丢 `categories`/`purity`（D1） | 所有模式统一携带完整筛选 | **行为修正**，报告中标注 | 单测：三种模式 URL 均含 categories/purity |
| 无 `order`（D2） | `order: Order::{Desc,Asc}` | **新增**，默认 `desc` 与旧行为一致 | 单测 |
| 无 `atleast`/`colors`/`resolutions`（D3） | 三个可选参数 | **新增**，默认省略 → 与旧行为一致 | 单测：省略时不出现该参数 |
| `apikey` 走 query（D4） | `X-API-Key` 请求头 | 旧 URL 仍可解析（保留 query 回退读取）；新请求走 header | 单测：URL 中不含 apikey；日志脱敏 |
| `ratios` 5 个硬编码组合（D5） | 预设组 + 任意 `WxH` 自定义 | 预设组保持与旧值一致：`16x9,32x9,21x9` / `9x16,9x18` / `1x1` | 单测：预设组字符串与旧值逐字符相等 |
| `topRange=1M` 仅 toplist | 同规则 | 保持 | 单测：非 toplist 时不出现 topRange |
| 无 `seed`（C3） | 随机排序自动捕获并回传 `seed` | **新增**；非 random 时不发送 | 单测 |
| 并发退化为串行 | `tokio` + `Semaphore` 真实并发 | **行为修正**；并发度受配置约束 | 单测：信号量限流；集成：并发计数 |
| 硬编码 `timeout=(10,30)`（D7） | 连接/读取超时由配置派生 | **行为修正**；默认值保持 10/30 语义 | 单测 |
| `Retry(total=3, [429,500,502,503,504], backoff=1)` | `RetryPolicy` 显式建模 | 保持状态码集合与退避语义；`429` 额外遵守 `Retry-After` | 单测：429 退避序列 |
| 403/404 → `skipped` | `SkipReason::NotFound/Forbidden` | 保持不重试 | 单测 |
| 重复跳过（`wallhaven-*` + `.jpg/.png`） | 启动扫描 + 运行时集合 | 保持文件名规则；新增可配置「跳过重复」开关 | 单测 |
| 流式写盘 8KB 块 | `tokio::io::copy` / 64KB 块 | 块大小为实现细节，不影响产物 | 集成：下载文件字节一致 |
| 中断删除不完整文件 | 同（写入 `.part` 后原子 rename） | **改进**：避免半成品被误判为已完成 | 集成：中断后无残留 |
| 进度硬编码 64（D8） | `meta::page_progress()`，读取响应 `meta.per_page` | **行为修正**；解析器同时接受 number 与 string（已认证时为 string） | 单测：两种 `per_page` 下进度不同；单调且终值 100 |
| 每张全量解码预览（D9） | 异步缩略图管线 + 节流 + 磁盘缓存 | **行为修正**；`preview_size` 生效 | 集成：UI 线程无阻塞 |
| 双状态文件（D10） | 单一 `ResumeState` v2 | **合并读取**两个旧文件；写入仅新文件；旧文件备份后保留 | 单测：仅 `.download_state.json` / 仅 `download_state.json` / 两者并存 三种情形 |
| 恢复后多跑 `page_count` 页（D11） | 总页数守恒 | **行为修正**（C6 待确认） | 单测 |
| 不校验 `base_url`（D12） | 恢复前比对规范化查询指纹 | 不匹配 → 拒绝恢复 + 本地化错误 | 单测：指纹比对 |
| 页面失败后 `return` 不发完成信号（D13） | 统一 `RunOutcome` 状态机 | 任何终止路径都发终态事件 | 单测：状态机终态覆盖 |
| Windows 关闭 → 隐藏到托盘 | 同 | 保持；新增「启动/托盘行为」设置项 | 手工：Windows 实机 |
| `atexit` + `psutil`/`taskkill` 清理子进程 | `CancellationToken` + 优雅关闭 | 保持「退出必清理」语义 | 集成：退出后无残留进程 |

### 7.3 本地化与资源

| 旧项 | 新模型 | 兼容处理 | 验证方式 |
| --- | --- | --- | --- |
| `locales/{zh_CN,en_US}.json` 21 个顶层键 | 同一文件、同一键结构 | 新增键追加；旧键语义不变；占位符沿用 `{name}` | 单测：两语言键集合相等；旧键全部存在 |
| `i18n_manager.t(key, **kwargs)` | `I18n::t(key, &params)` | 缺失键回退到 key 本身（与旧行为一致） | 单测 |
| 切换语言需重启（现状） | 运行时热切换 | **改进**；通过回调刷新当前窗口 | 集成：切换后文案立即变化 |
| `icon/logo.png`、`logo.ico` | 复用同一文件 | 不重新生成 | 手工：窗口与托盘图标 |

### 7.4 错误与恢复（需求第六条）

| 场景 | 新模型错误码 | 恢复入口 | 验证方式 |
| --- | --- | --- | --- |
| 空搜索词 | `Validation::EmptyQuery` | 内联提示，禁用开始 | 单测 |
| 类别/纯度空选 | `Validation::NoCategory` / `NoPurity` | 内联提示「至少选择一个类别」 | 单测 |
| NSFW 无权限 | `Auth::NsfwRequiresKey` | **客户端主动拦截**（服务端仅静默返回空结果，不报错）；引导到设置页填 Key | 单测 + 真实联调：验证无 Key 时客户端拒绝发送 |
| API Key 缺失/失效 | `Auth::MissingKey` / `InvalidKey` | 引导到设置页 | 单测 |
| 401/403 | `Http::Unauthorized` / `Forbidden` | 不发下载，内联提示 | 单测 |
| 429 限流 | `Http::RateLimited { retry_after }` | 自动退避 + 手动重试入口 | 单测 |
| 5xx | `Http::ServerError` | 指数退避重试 | 单测 |
| 网络超时 | `Net::Timeout` | 重试 | 单测 |
| JSON 解析失败 | `Parse::InvalidJson` | 保留响应片段（脱敏）供排查 | 单测 |
| 目录不可写 | `Io::DirNotWritable` | 引导重新选择目录 | 单测 |
| 磁盘空间不足 | `Io::DiskFull` | 停止并保留已完成文件 | 单测 |
| 配置/断点状态损坏 | `Config::Corrupted` | **先备份再回退默认值** | 单测 |
| 图片解码失败 | `Image::DecodeFailed` | 该条计入失败，不影响整体 | 单测 |
| 用户取消 | `Cancelled` | 保留失败计数与可重试列表 | 单测 |
| 恢复状态与筛选不匹配 | `Resume::FilterMismatch` | 拒绝恢复，提供「放弃旧状态重新开始」 | 单测 |

**通用约束：错误不得清空用户输入；失败项保留计数与可重试列表。**

---

## 8. 目标架构（阶段 1 起执行）

```
D:/programs/wallhaven_downloader/rust/
├── Cargo.toml                 # workspace
├── crates/
│   ├── core/                  # 不依赖任何 UI 框架
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── model/         # 领域模型：CategorySet/PuritySet/Query/RatioFilter/...
│   │   │   ├── query.rs       # URL 构造纯函数（集中、单元测试）
│   │   │   ├── config/        # serde 配置 + schema_version + 迁移
│   │   │   ├── http/          # reqwest + tokio 客户端、RetryPolicy、脱敏
│   │   │   ├── download/      # 调度、Semaphore 并发、取消/恢复、流式写盘
│   │   │   ├── state/         # ResumeState v2、事件枚举
│   │   │   ├── i18n/          # locales 加载、热切换
│   │   │   └── error.rs       # 错误码 + 本地化键映射
│   │   └── tests/
│   └── app/                   # Slint UI
│       ├── build.rs           # slint-build
│       ├── ui/*.slint
│       └── src/main.rs        # 回调/属性绑定，channel → UI
└── docs/
```

技术选型：`reqwest` + `tokio`（网络）、`serde`/`serde_json`（配置与状态）、`tracing`（日志）、`slint`（UI）。
约束：core 不依赖 UI；UI 线程不做下载与阻塞 I/O；异步任务经 channel/event 推送；list model 承载预览与任务状态。

---

## 9. 待确认事项汇总

| # | 事项 | 建议 | 阻塞范围 |
| --- | --- | --- | --- |
| Q1 | 并发默认值 3 还是 10 | 3（对齐实际运行基线） | 仅常量，不阻塞 |
| Q2 | `images_per_page` 语义重定义为「预览每页条数」是否接受 | 接受（**已裁决**） | 已落地 |
| Q3 | C1：`dateAdded` 不存在 | **已裁决**：下拉绑 `sorting`、箭头绑 `order`；`topRange` 仅 toplist 时出现 | 已落地 |
| Q4 | C2：`hot` 保留并标注未文档化 | 保留 | 仅文案 |
| Q5 | C3：新增 `seed` 自动处理（修随机排序跨页重复） | 接受 | 已落地 |
| Q6 | C6：恢复时总页数守恒 | 接受（**已裁决**） | 已落地 |
| Q7 | C5：参考截图 | **已提供**；判定为「刷新结果」 | 已落地 |
| Q8 | 真实联调是否使用用户自填 Key | **已授权**；凭据联调已完成（7 项通过） | 下载联调仍待调度层 |

---

## 10. 阶段 0 已执行的核验命令

| 命令 | 目的 | 结果 |
| --- | --- | --- |
| `find . -maxdepth 3 -name "*.py"` | 枚举源码树 | 确认两套树 |
| 逐文件 `diff -q src/… wallhaven_downloader/…` | 判定基线 | 18 文件全不同，内层多 60 模块 |
| `grep -n "WallpaperDownloadThread" main_window.py` | 判定同名遮蔽 | 第 63 行导入、第 141 行重定义 |
| `grep -rn "import.*SettingsManager\|ConfigurationManager"` | 判定死代码 | 仅 `core/__init__.py` 引用，无实例化 |
| `python -c "json.load(settings.json)"`（脱敏输出） | 读取现有配置 | 18 键，Key 已掩码 |
| `rustc --version` / `cargo --version` | 工具链 | 1.100.1 / stable-x86_64-pc-windows-msvc |
| `curl index.crates.io/config.json` | 依赖可达性 | 200 |
| `curl wallhaven.cc/api/v1/search?...` | API 可达性与结构 | 200，`meta.per_page=24` |
| 7 组 `sorting` 实测 | 枚举有效性 | 全部生效（含未文档化的 `hot`） |
| 7 组 `topRange` × toplist 实测 | 语义确认 | 生效；非 toplist 下无效 |
| 22 组 `ratios` 实测 + 实际比例校验 | 比例集合 | 任意 `WxH` 均被遵守 |
| `dateAdded=1d` 实测 | 冲突 C1 | 静默忽略 |
| `order=asc/desc` 实测 | 方向有效性 | 生效 |
| `atleast` / `colors` 实测 | 参数有效性 | 生效 |
| 检索工作区图片文件 | 查找参考截图 | 未找到 |

**未执行**：真实下载联调（待下载调度层实现）、Windows GUI 截图（待 UI 实现）。

---

## 11. 筛选栏截图分析

来源：`D:\图片\Screenshots\屏幕截图 2026-12-12 221719.png`（1892×82，RGBA，深色主题）。
已用项目虚拟环境的 PIL 按颜色定位并放大 8 倍取证（临时产物 `_icon_zoom.png`、`_sort_zoom.png`）。

### 11.1 控件布局（自左至右）

| # | 控件组 | 视觉 | 映射 |
| --- | --- | --- | --- |
| 1 | `General` / `Anime` / `People` | 三个**独立** chip，统一灰色渐变 | `categories` 位掩码三位，**多选**（非 7 项预设下拉） |
| 2 | `SFW` / `Sketchy` / `NSFW` | 三个 chip，分别绿 / 黄 / 红 | `purity` 位掩码三位，多选；颜色承载**语义**而非仅状态 |
| 3 | `Resolution ▾` | 下拉，深色描边 | `atleast`（+ `resolutions`） |
| 4 | `Ratio ▾` | 下拉 | `ratios` |
| 5 | `Color ▾` | 下拉 | `colors` |
| 6 | `Date Added ▾` + `↓` | **同一容器内**的下拉与方向按钮 | `sorting`（当前值 `date_added`）+ `order` |
| 7 | 圆形双箭头（青色底） | 强调色按钮 | **刷新结果**（见 C5） |

### 11.2 关键判定

1. **「Date Added ▾」是排序下拉，不是 `dateAdded` 筛选。**
   经核对 wallhaven.cc 官网，「Date Added」与 Relevance / Random / Views / Favorites / Toplist / Hot
   并列出现于排序区域。故第 6 组 = `sorting` + `order`，界面上**不存在** `dateAdded` 控件（见 C1）。
2. **最右侧图标是双箭头闭环（🔄 / `autorenew`），判定为「刷新结果」**，非「重置筛选」（见 C5）。
3. **类别为三个独立 chip**，印证需求表「多选 chip；至少一个选中」的要求，
   同时说明旧版 4 项下拉（`all/general/anime/people`）无法表达 `ga/gp/ap` 组合。
4. **纯度三色**（绿/黄/红）承载语义。需求要求「选中 / 未选中 / 禁用三态清晰可辨」，
   因此实现时**不能只靠颜色**：需叠加勾选标记、描边样式与文字原因。

### 11.3 截图中未出现、需另行安排的控件

| 控件 | 说明 |
| --- | --- |
| 搜索关键词输入框 | 截图左缘即从 `General` 开始，搜索框可能位于其左侧未截入，或属主界面其它区域；需在 UI 阶段确认位置 |
| 排序时间范围（`topRange`） | 无常驻控件；按 C1 方案 B，仅 `sorting=toplist` 时在第 6 组内出现 |
| 起始页 / 页数 / 下载目录 | 属左侧「下载配置」区，不在顶部筛选栏 |

### 11.4 视觉状态待确认

截图中三个类别 chip **均为灰色**。两种可能：

- 灰色即「选中」的中性样式（类别无语义色，纯度有语义色）
- 灰色为「未选中」，截图处于全不选状态（与默认值 `111` 冲突）

**建议按前者实现**：类别选中态采用中性灰底 + 亮字 + 左侧勾选标记；
未选中态采用深色描边 + 次要文字色；禁用态降透明度 + 锁定图标 + 文字原因。
默认值仍为全选（`111`）。**若实际意图是后者，请指出，改动仅限 token 与默认值。**
