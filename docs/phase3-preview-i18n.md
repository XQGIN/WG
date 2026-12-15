# 阶段 3：预览管线与本地化交付说明

完成时间：2026-12-13
工程根：`D:/programs/wallhaven_downloader/rust`
前置文档：[`phase0-compat-matrix.md`](./phase0-compat-matrix.md)、[`phase1-core.md`](./phase1-core.md)、[`phase2-http-download.md`](./phase2-http-download.md)

---

## 1. 变更文件

| 文件 | 状态 | 职责 |
| --- | --- | --- |
| `Cargo.toml` | 修改 | 新增 `image`（仅启用 `jpeg` / `png` 解码器） |
| `crates/core/Cargo.toml` | 修改 | 引入 `image` |
| `crates/core/src/lib.rs` | 修改 | 注册并导出 `preview` / `i18n` |
| `crates/core/src/preview/mod.rs` | 新增 | 缩略图管线：解码、缩放、编码、磁盘缓存、节流、解压炸弹防护 |
| `crates/core/src/i18n/mod.rs` | 新增 | 语言资源加载、点分键展平、占位符插值、运行时热切换 |
| `crates/core/src/events.rs` | 修改 | 新增 `RunEvent::PreviewReady { filename, path }` |
| `crates/core/src/download/mod.rs` | 修改 | `Downloader::with_preview()`；下载成功后异步生成预览 |
| `crates/core/tests/locales_compat.rs` | 新增 | 与真实 `locales/*.json` 的兼容性校验（5 项） |
| `crates/core/tests/live_download.rs` | 修改 | 新增预览生成与缓存的真实联调用例 |

---

## 2. 预览管线

### 2.1 相对旧版的改进

旧版对**每一张**成功下载的图片都执行：整文件重读 → `QPixmap.loadFromData` →
`scaled(200,200, KeepAspectRatio, SmoothTransformation)`，且在 UI 线程消费信号。
这是高负载下的主要卡顿源。

| 项 | 旧版 | 新版 |
| --- | --- | --- |
| 执行位置 | UI 线程消费信号时解码 | `spawn_blocking`，不占用异步工作线程 |
| 重复打开 | 每次重新解码 | 磁盘缓存，命中即返回 |
| 缓存失效 | 无缓存 | 源文件修改时间晚于缓存即失效 |
| 频率控制 | 无（逐张全量解码） | 内置节流，默认 120 ms |
| 写入安全 | 直接写 | 临时文件 + 原子改名，无半张缩略图 |
| 安全防护 | 无 | 源文件体积上限 128 MB；解码后像素上限 1 亿（防御解压炸弹） |
| 失败处理 | 异常被吞 | 记日志并继续，**不影响下载结果** |

### 2.2 与下载调度的关系

`Downloader::with_preview(Arc<PreviewPipeline>)` 挂载后：

- 下载成功即异步触发生成，**不阻塞下载**
- 生成完成推送 `RunEvent::PreviewReady { filename, path }`
- `ItemDone.preview_ready` 标记管线是否已挂载
- 生成失败只记录日志

缓存目录为 `<下载目录>/.preview_cache`，与图片同盘避免跨卷拷贝。
缓存文件名对 `id` 做字符净化并折叠连续 `.`，杜绝任何父目录片段逃逸。

---

## 3. 本地化

### 3.1 兼容约束（已全部验证）

- 沿用现有文件的**点分键**结构（`status.downloading` 等）
- 沿用现有**占位符风格** `{count}` / `{filename}` / `{error}`
- 缺失键回退为键本身（与旧版 `I18nManager.t` 一致）
- 切换语言**无需重启**（`I18n::set_language` 重新加载后 UI 刷新即可）

### 3.2 相对旧版的改进

| 项 | 旧版 | 新版 |
| --- | --- | --- |
| 切换语言 | 需重启 | 运行时热切换 |
| 缺失插值 | 行为不明 | 保留原占位符 `{name}`，便于暴露缺失 |
| 非字符串叶子 | 未定义 | 明确忽略 |
| 切换失败 | 未定义 | 保持原语言与原文案，不留半切换状态 |

---

## 4. 实际执行的命令与退出状态

| 命令 | 退出状态 | 结果 |
| --- | --- | --- |
| `cargo fmt --check` | 0 | 无差异 |
| `cargo clippy --all-targets -- -D warnings` | 0 | 无警告 |
| `cargo test` | 0 | **256 passed, 0 failed** |
| `cargo build --release` | 0 | 通过 |
| `WALLHAVEN_LOCALES_DIR=… cargo test --test locales_compat -- --ignored` | 0 | **5 passed** |
| `WALLHAVEN_SETTINGS_JSON=… cargo test --test live_download -- --ignored` | 0 | **5 passed**（含新增预览用例） |

---

## 5. 已验证项

### 5.1 单元测试（本阶段新增 26 项，累计 256 项）

**预览**

| 覆盖内容 | 结果 |
| --- | --- |
| 缓存路径净化与尺寸标记 | 通过 |
| 父目录片段逃逸防护 | 通过（`../../etc/passwd` → `____etc_passwd_200.jpg`） |
| 不同尺寸档位缓存互不冲突 | 通过 |
| 禁用管线行为 | 通过 |
| 缩略图生成与宽高比保持 | 通过（800×600 → ≤200 边长，比例误差 < 0.05） |
| 缓存复用 | 通过（文件不被重写） |
| 源文件更新后缓存失效 | 通过 |
| 缺失源文件 → `Io` | 通过 |
| 损坏图片 → `ImageDecode` | 通过 |
| 节流生效 | 通过（连续两次生成间隔 ≥ 140 ms） |
| 安全阈值常量 | 通过 |

**本地化**

| 覆盖内容 | 结果 |
| --- | --- |
| 嵌套键展平为点分键 | 通过 |
| 非字符串叶子被忽略 | 通过 |
| 缺失键回退为键本身 | 通过 |
| 单参数 / 多参数插值 | 通过 |
| 缺失参数保留占位符 | 通过 |
| 未闭合 `{` 不 panic | 通过 |
| 非法 JSON → `InvalidJson` | 通过 |
| 缺失语言文件 → `Io` | 通过 |
| 热切换 | 通过 |
| 切换失败保持原状态 | 通过 |

### 5.2 与真实 `locales/*.json` 的兼容性（5 项）

对 `D:/programs/wallhaven_downloader/wallhaven_downloader/locales/` 实测：

- `zh_CN` 与 `en_US` **各 156 键，键集合完全一致**
- 旧版 22 个顶层键全部存在
- 占位符插值正确：
  - `status.downloading` → `正在下载: wallhaven-a.jpg`
  - `status.fetching_with_duplicates` → `正在获取图片列表... (检测到 7 个重复文件)`
  - `message.download_failed_msg` → `下载失败: timeout`
- 切换语言无需重启：`sorting.date_added` 由 `最新添加` 立即变为 `Date Added`
- 新增错误码键（`error.*`、`status.phase.*`）尚未写入 locales，回退为键本身——**待 UI 阶段补齐**

### 5.3 真实下载 + 预览联调

- 3 张图下载完成后，预览缓存生成 `wallhaven-d821zj.jpg_200.jpg`、`wallhaven-vp3818.jpg_200.jpg`
- 无 `.tmp` 残留
- 缓存命中时文件不被重写
- 接入预览后下载结果不受影响（`total=5 downloaded=5 failed=0`）

---

## 6. 未验证项

| 项 | 原因 |
| --- | --- |
| 预览生成的全量成功率 | 实测 3 张中生成 2 张后即超时退出等待窗口；未逐一确认第 3 张是失败还是仍在生成 |
| 预览在 UI 中的实际呈现与滚动性能 | 需 Slint UI |
| 大批量预览的磁盘占用与缓存清理策略 | 尚无淘汰策略；当前缓存只增不减 |
| 429 限流、`Retry-After` 实际触发 | 需主动压测，未做 |
| GUI 截图、1280x800 / 1024x768 布局 | 属阶段 4 |
| 重启后配置回显一致性 | 需 app 层读写循环 |

---

## 7. 下一步：阶段 4（Slint UI）

1. `crates/app`：Slint 工程骨架，`build.rs` 接入 `slint-build`
2. 设计 token：间距栅格、字号层级、圆角、阴影、主色/强调色、状态色；深浅模式对比度达 WCAG AA
3. 主界面：顶部筛选栏（按阶段 0 §11 截图分析）、左侧下载配置/进度、右侧图片预览
4. 独立设置窗口：左侧分组导航、右侧表单；保存 / 取消 / 恢复默认 / 未保存变更提示；
   实时预览只改内存状态，取消必须回滚
5. 事件消费：`mpsc` → UI list model；UI 线程不做下载与阻塞 I/O
6. 状态覆盖：10 个运行阶段；按钮禁用必须配合文字原因
7. 补齐 locales：新增 `error.*`、`status.phase.*`、`settings.group.*`、`settings.item.*` 等键
8. 验收：浅色/深色、设置页、下载中、错误态截图；1280x800 无溢出、1024x768 可滚动

### 仍待用户确认

- 阶段 0 §11.4：截图中类别 chip 灰色代表「选中」还是「未选中」（建议按「选中」实现）。
- 截图左缘是否还有搜索关键词输入框。
