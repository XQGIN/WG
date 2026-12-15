# Wallhaven Go

用 Rust 编写、GPUI 渲染的 Wallhaven 壁纸批量下载桌面应用（Windows 10 / 11，x86_64）。

设定一次筛选条件，按页批量下载；中断后可以按原条件续传，重复文件自动跳过。
交付物是单个 Windows 可执行文件，目标机不需要 Python、Rust 或 Node.js 运行时。

> 本项目是第三方桌面工具，与 wallhaven.cc 无隶属关系。壁纸与 API 由 wallhaven.cc 提供，
> 使用时需遵守其服务条款。程序**不内置 API Key**，匿名请求每页 24 条，填入自己的 Key 后每页 64 条。

## 功能

- **三种下载方式**：最新壁纸、按类别、按搜索词；三种方式都携带完整筛选参数。
- **完整筛选**：类别（general / anime / people 组合）、纯度（sfw / sketchy / nsfw 组合）、
  比例（横向 16x9·32x9·21x9、纵向 9x16·9x18、正方形 1x1、自定义）、分辨率（最小 / 精确）、颜色。
- **排序**：相关度、随机（回传 seed 保证分页一致）、最新添加、浏览量、收藏数、排行榜（1 天 ~ 1 年）、热门；升降序显式发送。
- **真实并发**：1–10 路并发可调（默认 3），由信号量控制。
- **断点续传**：每成功 10 张写一次状态；恢复前校验查询指纹，筛选变了会拒绝恢复；恢复区间页数守恒。
- **去重与完整性**：已存在文件跳过；≤ 1 KB 的同名残留视为半成品并重下；先写 `.part`，成功后原子改名。
- **有针对性的重试**：仅对 429 / 5xx / 超时 / 网络错误重试（0–10 次），401 / 403 / 404 立即失败；429 遵守 `Retry-After`；超时 5–300 秒。
- **界面**：液态玻璃（折射源 / 底色 / 高光 / 投影四层）、浅色 / 深色 / 跟随系统主题、配色与玻璃参数实时预览、
  任务列表 + 详情面板、状态筛选与文件名搜索、简体中文 / English 运行时热切换。
- **窗口与托盘**：自定义标题栏；可开启「关闭时最小化到托盘」与「启动时最小化」。
  最小化到托盘后左键 / 双击托盘图标恢复窗口，右键菜单提供「显示窗口」与「退出」；
  托盘不可用时自动退回「最小化到任务栏」，不会因为关闭窗口而中断正在进行的下载。
- **网络与安全**：代理可跟随系统 / 自定义 / 关闭；API Key 只走请求头，日志与报错脱敏。

## 系统要求

| 项目 | 要求 |
| --- | --- |
| 操作系统 | Windows 10 / 11，x86_64 |
| 图形环境 | 可用的图形驱动与 Direct3D 11 上下文（界面由 GPUI 经 D3D11 渲染） |
| 网络 | 可访问 `https://wallhaven.cc` |
| 权限 | 安装目录与下载目录可写 |

## 构建

需要 Rust stable 与 Windows MSVC 工具链。

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release -p wallhaven-app
```

产物：`target/release/wallhaven-downloader.exe`。

与真实 `locales/` 的兼容性测试需要显式指定目录：

```powershell
$env:WALLHAVEN_LOCALES_DIR = "$PWD"
cargo test --test locales_compat -- --ignored
```

## 打包（安装包与便携版）

```powershell
powershell -ExecutionPolicy Bypass -File scripts/package.ps1
```

脚本会读取 `Cargo.toml` 里的版本号，构建 release，然后在 `dist/` 生成：

| 产物 | 说明 |
| --- | --- |
| `Wallhaven Go_<版本号>_Setup.exe` | NSIS 安装包，简体中文界面，安装位置可自定义 |
| `Wallhaven Go_<版本号>.exe` | 单文件便携版，无需安装 |
| `SHA256SUMS.txt` | 两个产物的 SHA-256 |

需要 NSIS（`winget install NSIS.NSIS`），或把便携版 NSIS 解压到 `packaging/.tools/nsis/`，
或用 `-NsisHome` / 环境变量 `NSIS_HOME` 指定目录。常用参数：`-SkipBuild`（复用已有构建）、
`-SkipInstaller`（只出便携版）。

## 安装版使用方法

1. 运行 `Wallhaven Go_<版本号>_Setup.exe`，按向导完成安装。
   默认装到 `%LOCALAPPDATA%\Programs\Wallhaven Go`（当前用户，无需管理员权限），
   也可以在「选择安装位置」页改到任意目录——程序会把配置写在安装目录里，所以该目录必须可写。
2. 启动「Wallhaven Go」，在「设置 → 下载」填入自己的 Wallhaven API Key（可选）。
3. 点击「新建下载」设定方式、筛选条件、起始页与页数、下载目录，开始下载。

卸载：开始菜单 →「卸载 Wallhaven Go」，或「设置 → 应用」里卸载。卸载时会询问是否一并删除配置，默认保留。

## 便携版使用方法

1. 把 `Wallhaven Go_<版本号>.exe` 放到任意可写目录（U 盘、桌面、工具目录均可）。
2. 直接双击运行。不需要安装，也不需要 `locales/` 目录——语言资源已编译进可执行文件。
3. 配置（`settings.v2.json`）、迁移备份（`.migration_backup/`）都写在 exe 所在目录；
   断点状态（`.download_state.v2.json`）与缩略图缓存写在下载目录。

同一目录下若存在 `locales/`，程序优先使用其中的语言文件（便于不改语言资源就增改翻译）。

## 目录结构

```text
rust/
├── crates/
│   ├── core/            领域层：配置、查询、下载调度、断点状态、预览、i18n、主题
│   └── app/             GPUI 界面：视图、组件、液态玻璃基元、桥接、系统托盘
├── locales/             界面语言资源（zh_CN.json、en_US.json），同时编译进可执行文件
├── packaging/nsis/      NSIS 安装包脚本
├── scripts/package.ps1  构建 + 打包脚本
├── docs/                设计、部署与发布文档（见 docs/README.md）
└── settings.v2.json     本机配置（不纳入版本控制）
```

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/RELEASE_NOTES.md](docs/RELEASE_NOTES.md) | 发布版说明：产物、校验值、安装与便携版用法、已知限制 |
| [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) | 部署细节：目录布局、配置解析、状态文件、升级与卸载 |
| [docs/phase0-compat-matrix.md](docs/phase0-compat-matrix.md) | 与旧版 Python 应用的行为差异 |
| [docs/phase5-gpui-ui.md](docs/phase5-gpui-ui.md) | GPUI 界面与液态玻璃实现 |

## 许可证

本项目及其分发内容（可执行文件、安装包、便携版）统一采用 **GPL-3.0-only**，全文见 [LICENSE](LICENSE)。

第三方组件保留各自许可证：GPUI（Zed）、reqwest、tokio、image、arboard、rfd 等，详见 `Cargo.lock`。
