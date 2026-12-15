# Wallhaven Go 部署文档

文档版本：1.0  
整理日期：2026-12-13  
适用对象：当前 Rust + GPUI 桌面端（产品名 **Wallhaven Go / WG**）  
可执行文件：`wallhaven-downloader.exe`  
工程根目录：`D:/programs/wallhaven_downloader/rust`

> 本文只描述 Rust + GPUI 版本的部署。仓库中保留的 PyQt5 / PyInstaller / Inno Setup 链路属于旧版 Python 应用，`installer.iss`、`build.py`、`WallhavenDownloader.spec` 不适用于本可执行文件，不得混用。

---

## 1. 部署结论

推荐采用**目录级部署**：将 `wallhaven-downloader.exe` 与 `locales/` 放在同一目录，按需要预置 `settings.v2.json`，然后把整个目录复制到目标 Windows 主机。目标机**无需安装 Python 或 Rust 运行时**。

最低部署包如下：

```text
WallhavenGo/
├── wallhaven-downloader.exe       # 必需：主程序
├── locales/                       # 必需：界面语言资源
│   ├── zh_CN.json
│   └── en_US.json
└── settings.v2.json               # 可选：应用配置；首次保存设置或迁移旧配置后生成
```

运行后还可能自动生成：

```text
WallhavenGo/
└── .migration_backup/             # 配置损坏、旧配置迁移、恢复默认前的备份
<下载目录>/
├── .download_state.v2.json        # 新版断点状态
├── .preview_cache/                # 缩略图缓存
├── .download_state.json           # 旧版状态，只读兼容
└── download_state.json            # 旧版状态，只读兼容
```

---

## 2. 环境要求

### 2.1 目标运行环境

| 项目 | 要求 | 说明 |
| --- | --- | --- |
| 操作系统 | Windows 10 / 11，x86_64 | 本机构建目标为 `x86_64-pc-windows-msvc` |
| 图形环境 | 具备可用图形驱动与 Direct3D 11 上下文 | GPUI 在 Windows 走 `gpui_platform_windows` + D3D11 渲染器；无 GPU / 远程桌面环境可能渲染异常 |
| 网络 | 可访问 `https://wallhaven.cc` | API 地址硬编码为 `https://wallhaven.cc/api/v1/search`，生产运行时无 override 环境变量 |
| 权限 | 应用目录、下载目录可写 | 保存设置、写断点状态与预览缓存均需要写权限 |
| 依赖运行时 | 无需 Python / Rust / Node.js | 发布产物为单个 Windows 可执行文件；系统级 VC++ 运行库由目标环境提供 |

### 2.2 构建环境（仅在需要重新构建时）

- Rust stable，本机验证版本：`1.100.1`，target：`x86_64-pc-windows-msvc`
- Windows MSVC 构建工具链（与本机 Rust target 匹配）
- `Cargo.lock` 已随工程提供，推荐使用锁定依赖构建

---

## 3. 从源码构建

在 `D:/programs/wallhaven_downloader/rust` 目录执行：

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release -p wallhaven-app
```

成功产物：

```text
D:/programs/wallhaven_downloader/rust/target/release/wallhaven-downloader.exe
```

本机验证结果（2026-12-13）：

- `cargo fmt --check`：退出码 0
- `cargo clippy --all-targets -- -D warnings`：退出码 0
- `cargo test`：275 passed，0 failed（19 项 `#[ignore]` 属需授权的实网/资源相关测试）
- `cargo build --release`：退出码 0，产物约 21 MB

`build.rs` 只负责嵌入 Windows 图标（`embed-resource`），界面代码全部编译进 exe，不随包分发任何 UI 源文件。`locales/*.json` 是运行时资源，必须随包分发。

---

## 4. 组装部署目录

以 PowerShell 为例：

```powershell
$src = "D:\programs\wallhaven_downloader"
$pkg = "D:\Apps\WallhavenGo"

New-Item -ItemType Directory -Force $pkg | Out-Null
Copy-Item "$src\rust\target\release\wallhaven-downloader.exe" $pkg -Force
Copy-Item "$src\wallhaven_downloader\locales" "$pkg\locales" -Recurse -Force
```

不要直接复制 `rust/target/release/` 整个目录作为交付物；该目录包含大量构建中间产物，不属于运行时资源。

如需预置配置，可执行：

```powershell
Copy-Item "$src\rust\settings.v2.json" "$pkg\settings.v2.json" -Force
```

预置前必须确认该文件未包含他人 API Key。更安全的做法是**不预置配置**：首次启动使用默认值，用户在设置窗口自行填写；或按第 5 节手工创建仅含必需字段的最小配置。

启动：

```powershell
& "$pkg\wallhaven-downloader.exe"
```

---

## 5. 应用根目录与配置解析

### 5.1 应用根目录

应用根目录是同时承载 `locales/`、`settings.v2.json`、`.migration_backup/` 的目录。启动时的解析顺序为：

1. 环境变量 `WALLHAVEN_APP_ROOT` 指向的目录，且该目录下存在 `locales/`；
2. 可执行文件所在目录（若含 `locales/`）；
3. 可执行文件父目录、父目录的父目录（若含 `locales/`）；
4. 当前工作目录。

**运维建议**：始终保持 `locales/` 与 exe 同级，避免依赖当前工作目录。若必须使用非常规布局，显式设置：

```powershell
$env:WALLHAVEN_APP_ROOT = "D:\Apps\WallhavenGo"
```

注意：配置读写发生在解析出的应用根目录，而不一定与 exe 同级。若把 exe 放在 `WallhavenGo/bin/`，而 `locales/` 在 `WallhavenGo/`，配置将写入 `WallhavenGo/settings.v2.json`。

### 5.2 配置文件策略

| 文件 | 位置 | 读写策略 |
| --- | --- | --- |
| `settings.v2.json` | 应用根目录 | 新版配置，读写；保存设置时采用临时文件 + 原子改名 |
| `settings.json` | 应用根目录 | 旧版配置，只读；仅当 v2 不存在时迁移，迁移后不改写原文件 |
| `.migration_backup/` | 应用根目录 | 迁移、配置损坏、恢复默认前的备份目录 |
| `.download_state.v2.json` | 下载目录 | 新版断点状态，运行时写入 |
| `.download_state.json` / `download_state.json` | 下载目录 | 旧版断点状态，合并读取，不改写 |

关键行为：

- 存在 `settings.v2.json` 时，直接读取；即使同目录存在旧 `settings.json`，后者也会被忽略。
- 仅存在旧 `settings.json` 时，首次启动会先备份到 `.migration_backup/`，再迁移并写出 `settings.v2.json`；旧文件保持原样。
- 配置损坏或不可读时，应用不会启动失败：原文件备份后回退默认值，并在日志中记录告警。
- 设置窗口点击「恢复默认」会先备份当前 `settings.v2.json` 再重置。
- 下载中断状态与筛选条件绑定；筛选条件变化后恢复会被拒绝，避免混用不同查询的结果。

### 5.3 最小配置示例

`AppConfig` 对缺失字段使用默认值。如需预置，可使用以下最小结构，再在界面中完善：

```json
{
  "schema_version": 2,
  "general": {
    "language": "zh_CN",
    "theme": "浅色"
  },
  "download": {
    "api_key": "",
    "download_dir": "D:\\Wallpapers",
    "concurrency": 3,
    "timeout_secs": 30,
    "retry_count": 3
  },
  "filters": {
    "start_page": 1,
    "page_count": 1
  }
}
```

主要配置项范围与默认值：

| 配置键 | 默认值 | 有效范围 | 说明 |
| --- | --- | --- | --- |
| `download.api_key` | 空 | — | 无内置默认 Key；明文存储，需限制文件访问权限 |
| `download.download_dir` | `<用户目录>\Pictures\Wallhaven` | — | 为空时使用默认目录 |
| `download.concurrency` | 3 | 1–10 | 真实并发数，由 Tokio Semaphore 控制 |
| `download.timeout_secs` | 30 | 5–300 | 单次请求超时秒数 |
| `download.retry_count` | 3 | 0–10 | 失败重试次数 |
| `download.preview_page_size` | 24 | 1–100 | 仅控制预览列表分页；不是 API 参数 |
| `filters.start_page` | 1 | 1–999999 | 起始页 |
| `filters.page_count` | 1 | 1–999999 | 下载页数 |
| `general.language` | `zh_CN` | `zh_CN` / `en_US` | 运行时热切换，无需重启 |
| `general.theme` | `浅色` | `浅色` / `深色` / `自动` | 持久化使用中文值 |

API 相关运行事实：

- 每页条数由服务端决定：匿名请求为 24 条，带有效 Key 为 64 条；进度使用响应 `meta.per_page` 计算。
- 限流为约 45 次/分钟；出现 429 时降低并发或等待后重试。
- NSFW 需要有效 API Key 且用户显式确认；无 Key 时服务端可能返回 HTTP 200 + 空结果，客户端会主动拦截。
- API Key 通过 `X-API-Key` 请求头发送，不进入 URL。

---

## 6. 环境变量

| 变量 | 用途 | 生产环境建议 |
| --- | --- | --- |
| `WALLHAVEN_APP_ROOT` | 覆盖应用根目录；目录必须含 `locales/` | 仅当部署布局非常规时设置 |
| `WALLHAVEN_LOG` | 设置 tracing 过滤表达式 | 排障时设置为 `debug` 或 `debug,wallhaven_core=trace`；默认 `info,wallhaven_core=debug` |
| `WALLHAVEN_SETTINGS_JSON` | 仅用于 `live_auth` / `live_download` 测试 | 不要在生产环境设置 |
| `WALLHAVEN_LOCALES_DIR` | 仅用于 `locales_compat` 测试 | 不要在生产环境设置 |

Release 版本为 Windows GUI 子系统，控制台窗口不可见。需要收集日志时，从 PowerShell 重定向输出：

```powershell
$env:WALLHAVEN_APP_ROOT = "D:\Apps\WallhavenGo"
$env:WALLHAVEN_LOG = "debug,wallhaven_core=trace"
& "D:\Apps\WallhavenGo\wallhaven-downloader.exe" *> "$env:TEMP\wallhaven-go.log"
```

---

## 7. 部署验收清单

按顺序执行，任一项失败即停止发布并排查。

| # | 检查项 | 预期结果 |
| --- | --- | --- |
| 1 | 双击 `wallhaven-downloader.exe` | 窗口正常显示，顶栏出现 WG 标识，无白屏/闪退 |
| 2 | 切换主题与语言 | 浅/深色即时生效；中英文切换无需重启 |
| 3 | 打开设置并保存一次 | 应用根目录生成/更新 `settings.v2.json`；重启后设置保持 |
| 4 | 配置有效 API Key 或保持匿名 | 界面 Key 状态正确；日志中不出现明文 Key |
| 5 | 选择 1 页小批量下载 | 任务列表出现条目，进度推进到 100%，统计数正确 |
| 6 | 检查下载目录 | 文件名符合 `wallhaven-*.jpg/png`；无 `.part` 残留；`.preview_cache/` 生成缩略图 |
| 7 | 中途停止并重启程序 | 新版状态文件保留；相同筛选条件下可从中断页恢复 |
| 8 | 修改筛选后尝试恢复 | 系统拒绝恢复并提示筛选不匹配，不混用旧结果 |
| 9 | 查看日志 | 无 `ERROR`；配置来源、应用根目录与备份路径符合预期 |

---

## 8. 升级与回滚

### 8.1 升级

1. 关闭应用，确认任务列表无进行中的下载。
2. 备份 `settings.v2.json` 与 `.download_state.v2.json`。
3. 仅替换 `wallhaven-downloader.exe`；保留 `locales/`、`settings.v2.json`、`.migration_backup/` 与下载目录。
4. 执行第 7 节验收清单。
5. 若升级涉及配置结构变化，保留旧版 exe 与配置备份，直至新版本完成一次完整的保存→重启→回显验证。

### 8.2 回滚

1. 停止新版本进程。
2. 恢复旧版 `wallhaven-downloader.exe`。
3. 如需恢复配置，从 `.migration_backup/` 中选择对应时间戳的备份文件覆盖 `settings.v2.json`。
4. 下载目录中的图片与 `.download_state.v2.json` 通常无需回滚；若新版状态与旧版筛选不兼容，删除新版状态文件后重新开始任务。

不要删除用户下载目录中的图片文件。断点状态迁移与配置迁移均被设计为只读兼容，不得通过清空下载目录“修复”状态问题。

---

## 9. 故障排查

| 现象 | 可能原因 | 处置 |
| --- | --- | --- |
| 启动白屏或窗口创建失败 | 图形驱动 / 远程桌面无法提供有效 Direct3D 11 上下文 | 切换本地图形会话或更新显卡驱动；检查日志中的 `gpui_renderer_d3d11` 报错 |
| 界面文案显示为键名或空白 | `locales/` 未随包部署，或 `WALLHAVEN_APP_ROOT` 指向错误目录 | 将 `zh_CN.json`、`en_US.json` 放到应用根目录的 `locales/` 下；检查启动日志中的 `root` 字段 |
| 配置每次启动都恢复默认 | `settings.v2.json` 损坏，应用已备份并回退 | 查看日志 `配置: ... 已备份并回退默认值`；从 `.migration_backup/` 恢复或重新设置 |
| 设置保存失败 | 应用根目录不可写 | 为部署目录授予当前用户写权限；不要部署到 `C:\Program Files` 等默认受限目录 |
| NSFW 任务无法开始 | 未配置 Key 或未显式确认 | 在设置中填写有效 API Key，并确认 NSFW 风险提示 |
| 下载结果为空但无报错 | 匿名请求下 NSFW 会返回 200 + 空结果 | 使用有效 Key，或改用 SFW 筛选 |
| 频繁 429 | 并发过高或短时间请求过多 | 将 `download.concurrency` 降至 1–3，等待限流窗口后重试 |
| 恢复被拒绝 | 当前筛选与断点状态指纹不一致 | 使用原筛选条件恢复，或放弃旧状态重新开始 |
| 下载中途窗口宽度回落到 1024 | 已知窗口尺寸覆盖问题 | 功能不受影响；筛选栏在该宽度下可横向滚动 |

---

## 10. 已知限制与风险

1. **API Key 明文存储**：`settings.v2.json` 中 `download.api_key` 为明文；应限制该文件 ACL，禁止随日志、截图或工单外发。
2. **预览缓存只增不减**：`.preview_cache/` 目前无淘汰策略；磁盘空间紧张时可在应用关闭后手动删除，下次使用会按需重建。
3. **动画设置暂无效果**：`animations_enabled` / `reduce_motion` 会持久化并在设置界面显示，但 GPUI 版尚未接入过渡动画。
4. **窗口尺寸覆盖问题**：下载开始后窗口可能从 1280×800 回落到最小宽度 1024；筛选栏仍可滚动使用。
5. **托盘依赖资源管理器**：`minimize_to_tray` / `start_minimized` 依赖系统托盘；托盘不可用时自动退回「最小化到任务栏」。
6. **部署验证范围**：验证主要在本机完成；目标主机必须执行第 7 节全部验收项后再正式交付。

---

## 11. 交付信息

- 主程序：`wallhaven-downloader.exe`（安装包内改名为 `Wallhaven Go.exe`）
- 应用名：Wallhaven Go（WG）
- Cargo workspace 版本：`0.1.0`
- 许可证：GPL-3.0-only
- 项目地址：`https://github.com/XQGIN/WG`
- 发布产物（`scripts/package.ps1` 生成，位于 `dist/`）：
  - `Wallhaven Go_<版本>_Setup.exe`：NSIS 安装包（`packaging/nsis/installer.nsi`）
  - `Wallhaven Go_<版本>.exe`：单文件便携版（语言资源已内嵌，无需 `locales/`）
  - `SHA256SUMS.txt`
- 发布说明：`RELEASE_NOTES.md`
- 相关阶段文档：`phase0-compat-matrix.md`、`phase1-core.md`、`phase2-http-download.md`、`phase3-preview-i18n.md`、`phase4-slint-ui.md`（旧 Slint 实现）、`phase5-gpui-ui.md`（当前实现）
