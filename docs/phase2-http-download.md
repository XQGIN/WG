# 阶段 2：HTTP 客户端与下载调度交付说明

完成时间：2026-12-13
工程根：`D:/programs/wallhaven_downloader/rust`
前置文档：[`phase0-compat-matrix.md`](./phase0-compat-matrix.md)、[`phase1-core.md`](./phase1-core.md)

---

## 1. 变更文件

**全部为新增或在本阶段内修改的 Rust 文件。Python 源码树、`.workbuddy`、用户配置与用户下载目录均未被修改。**

| 文件 | 状态 | 职责 |
| --- | --- | --- |
| `Cargo.toml` | 修改 | 新增 `reqwest` / `tokio` / `tokio-util` / `tracing` 工作区依赖 |
| `crates/core/Cargo.toml` | 修改 | 依赖提升为正式依赖；`blocking` 特性仅保留在 dev-dependencies |
| `crates/core/src/lib.rs` | 修改 | 导出 `http` / `download` 模块与公共类型 |
| `crates/core/src/error.rs` | 修改 | 新增 `ErrorCode::NotFound` |
| `crates/core/src/events.rs` | 修改 | 新增 `RunEvent::Fatal { code, detail }` |
| `crates/core/src/http/mod.rs` | 新增 | 客户端、重试策略、状态码映射、流式写盘、`.part` 原子改名 |
| `crates/core/src/download/mod.rs` | 新增 | 下载计划、调度器、去重、断点恢复、取消、事件推送 |
| `crates/core/tests/live_download.rs` | 新增 | 真实下载联调（4 项，需授权与 Key） |

---

## 2. 架构增量

```
crates/core
├── http/          HttpClient · RetryPolicy · map_status · parse_retry_after
│                  fetch_page() · download_to() · part_path()
├── download/      DownloadPlan · Downloader · CancelHandle
│                  scan_existing() · drain_events() · event_channel()
├── meta/          PageMeta · Wallpaper · SearchResponse · page_progress()
└── （阶段 1 既有模块）
```

依赖方向仍为单向：`app → core`。**core 不依赖任何 UI 框架**；下载在 tokio 运行时中进行，
UI 只消费 `mpsc` 事件，不参与下载与阻塞 I/O。

---

## 3. 行为修正（相对旧版）

| 项 | 旧版 | 新版 | 验证 |
| --- | --- | --- | --- |
| 并发 | `submit()` 后立即 `result()`，线程池退化为**串行** | `Semaphore` + `JoinSet` 真实并发 | 下载联调：4 并发下 5 张图 3.2 秒完成 |
| 进度分母 | 硬编码 `64` | 响应 `meta.per_page`（匿名 24 / 已认证 64） | 单测 + 真实联调 |
| 页面失败 | 重试耗尽后 `return`，**不发完成信号**，UI 永久停在「下载中」 | 任何终止路径都发出 `RunEvent::Finished` | 单测：校验失败、取消、目录不可写均发出 |
| 恢复失效 | 读另一个状态文件失败即静默从头开始 | 指纹校验；不匹配则 `FilterMismatch` | 真实联调：筛选变更后拒绝恢复 |
| 恢复页数 | 额外多跑 `page_count` 页 | 页数守恒 `current_page ..= start_page + page_count - 1` | 真实联调：`last_page=3` 与原请求一致 |
| 恢复起点 | 从计划起始页重来 | 从中断页继续 | 真实联调：恢复后首个进度页为 2，`total=64` 而非 128 |
| 写盘 | 直接写正式文件名 | `<name>.part` + 原子改名，失败/取消清理 | 真实联调：目录无 `.part` 残留 |
| 超时 | 硬编码 `(10, 30)`，从不读 `download_timeout` | 由 `timeout_secs` 派生 | 单测 |
| 403/404 | 计入 `skipped`，不重试 | 同样跳过，但带 `SkipReason::Forbidden/NotFound` | 单测 + 事件断言 |
| 致命错误 | 无统一通道 | `RunEvent::Fatal { code, detail }`，其后必发 `Finished` | 单测 |

### 3.1 新增能力

| 项 | 说明 |
| --- | --- |
| `DownloadPlan::max_items` | 可选的条目数上限，用于小批量试跑与配额保护；达到上限后停止并**保留**断点状态 |
| `CancelHandle` | 取消句柄，可在任意时刻触发；取消后仍发出 `Finished` 且终态为 `Cancelled` |
| `Retry-After` 支持 | `429` 优先遵守服务端指定的等待秒数，否则回退指数退避 |

---

## 4. 实际执行的命令与退出状态

| 命令 | 退出状态 | 结果 |
| --- | --- | --- |
| `cargo build` | 0 | 通过 |
| `cargo fmt --check` | 0 | 无差异 |
| `cargo clippy --all-targets -- -D warnings` | 0 | 无警告 |
| `cargo test` | 0 | **230 passed, 0 failed**（另有 19 项 `#[ignore]`） |
| `cargo build --release` | 0 | 通过 |
| `cargo test --test live_api -- --ignored` | 0 | **8 passed** |
| `WALLHAVEN_SETTINGS_JSON=… cargo test --test live_auth -- --ignored` | 0 | **7 passed** |
| `WALLHAVEN_SETTINGS_JSON=… cargo test --test live_download -- --ignored` | 0 | **4 passed** |

环境：`rustc 1.100.1` / `cargo 1.100.1` / `stable-x86_64-pc-windows-msvc`。

---

## 5. 已验证项

### 5.1 单元测试（230 项，本阶段新增 24 项）

| 领域 | 覆盖内容 |
| --- | --- |
| 重试策略 | 指数退避与封顶；超大 `attempt` 不溢出；仅对可重试错误且在预算内重试；`retry_count=0` 表示单次尝试 |
| 状态码映射 | 401/403/404/429/5xx 全覆盖；4xx 非可重试 |
| `Retry-After` | 秒数形式可解析；HTTP 日期形式返回 `None` 并回退退避；缺失返回 `None` |
| I/O 映射 | `PermissionDenied` → `DirNotWritable`；`StorageFull` → `DiskFull` |
| `.part` 路径 | 保留原扩展名；支持无扩展名与中文文件名 |
| 客户端构造 | 超时与重试由配置派生；默认**不含任何 Key**；`Debug` 输出不泄露 Key |
| 去重扫描 | 严格套用旧版规则（`wallhaven-` 前缀 + `.jpg`/`.png`）；缺失目录返回空集 |
| 不完整文件 | 阈值 1024 字节，与旧版一致 |
| 终止路径 | 校验失败 / NSFW 无 Key / 预取消 / 目录不可写 均发出 `Finished` |
| 旧版状态 | 筛选不匹配时拒绝恢复，且**旧文件保持原样** |
| 恢复开关 | `resume_enabled=false` 时忽略状态，不报 `FilterMismatch` |

**本阶段单测全部离线**（预取消或校验前置拦截），`cargo test` 耗时 0.03 秒。

### 5.2 真实下载联调（4 项，使用用户授权的 Key）

所有文件写入系统临时目录，**未触碰用户下载目录**。

| 用例 | 结果 |
| --- | --- |
| 小批量下载（`max_items=5`） | `total=5 downloaded=5 failed=0`，终态 `Completed`，34,350,450 字节 |
| 文件命名 | 5 个文件名均为 `wallhaven-*.jpg`，符合旧版去重规则 |
| `.part` 清理 | 目录内无 `.part` 残留 |
| 进度事件 | 单调不减，且 `done <= total` |
| `ItemDone` 路径 | 每个报告完成的文件都真实存在 |
| 达到上限 | 断点状态文件被保留 |
| 重复跳过 | 二次运行 `downloaded=0 duplicates=4 skipped=4`，目录内容与图片字节数不变 |
| 取消 | 进入第 2 页后取消，终态 `Cancelled`，`Finished` 正常发出 |
| 断点状态 | `start_page=1 current_page=2 page_count=3 last_page=3`——**页数守恒** |
| 恢复 | 首个进度页为 2，`total=64`（未重扫第 1 页的 128 条），原有 126 张全部保留，新增 2 张 |
| 旧文件保护 | 未创建或修改 `.download_state.json` / `download_state.json` |
| 筛选不匹配 | 换排序后恢复被拒，报 `FilterMismatch`，`downloaded=0` |

### 5.3 阶段 1 的真实联调回归（15 项）

`live_api` 8 项与 `live_auth` 7 项在本阶段改动后全部重跑通过。

---

## 6. 未验证项

| 项 | 原因 |
| --- | --- |
| **真实并发度量化** | 4 并发下 5 张图 3.2 秒完成，但未做「并发 1 vs 10」的对照基准 |
| 429 限流与 `Retry-After` 实际触发 | 需主动压测，会消耗配额，未做；逻辑有单测覆盖 |
| 磁盘空间不足（`StorageFull`） | 需构造满盘环境，未做；错误映射有单测 |
| 图片解码与预览管线 | 属阶段 3，尚未实现 |
| GUI 截图、1280x800 / 1024x768 布局 | 属阶段 4（Slint UI） |
| 重启后配置回显一致性 | 需 app 层读写循环 |
| 大批量长时稳定性（多页、数百张） | 本阶段仅做小批量验证 |

---

## 7. 下一步

1. **预览管线**：异步缩略图生成 + 磁盘缓存 + 节流，替代旧版逐张全量解码；
   `RunEvent::ItemDone.preview_ready` 已预留该标志。
2. **i18n**：加载现有 `locales/*.json`，运行时热切换；新增键追加。
3. **Slint UI**（`crates/app`）：设计 token、顶部筛选栏（按阶段 0 §11 截图分析）、
   左侧下载配置/进度、右侧图片预览、独立设置窗口；list model + channel 事件；
   1280x800 无溢出、1024x768 可滚动。
4. **验收**：浅色/深色/设置页/下载中/错误态截图；重启回显；旧配置与旧断点状态回归。

### 仍待用户确认

- 阶段 0 §11.4：截图中类别 chip 灰色代表「选中」还是「未选中」（建议按「选中」实现）。
- 截图左缘是否还有搜索关键词输入框。
