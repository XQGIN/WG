# 阶段 1：core 领域层交付说明

完成时间：2026-12-13
工程根：`D:/programs/wallhaven_downloader/rust`
前置文档：[`phase0-compat-matrix.md`](./phase0-compat-matrix.md)

---

## 1. 变更文件

**全部为新增文件。Python 源码树、`.workbuddy`、用户配置与下载目录均未被修改。**

| 文件 | 行数 | 职责 |
| --- | --- | --- |
| `Cargo.toml` | 21 | workspace 根，依赖版本集中管理 |
| `crates/core/Cargo.toml` | 24 | core 包；`reqwest` 仅作 dev-dependency |
| `crates/core/src/lib.rs` | 40 | 模块边界与公共重导出 |
| `crates/core/src/error.rs` | 300 | `ErrorCode`（27 个错误码）、`CoreError`、本地化键、可重试/阻止开始/引导设置分类 |
| `crates/core/src/model/mod.rs` | 21 | 模型模块组织 |
| `crates/core/src/model/bits.rs` | 380 | `CategorySet` / `PuritySet` 三位位掩码 |
| `crates/core/src/model/enums.rs` | 400 | `Sorting` / `Order` / `TopRange` / `DownloadMode` / `ThemeMode` / `Language` / `LogLevel` / `PreviewSize` |
| `crates/core/src/model/filters.rs` | 700 | `Resolution` / `Ratio` / `Color` 与三个筛选器 |
| `crates/core/src/model/query.rs` | 300 | `SearchQuery` 与校验 |
| `crates/core/src/query.rs` | 690 | URL 构造纯函数、查询指纹、URL 脱敏、分页区间 |
| `crates/core/src/meta.rs` | 480 | 响应模型（`PageMeta` / `Wallpaper` / `SearchResponse`）与进度计算 |
| `crates/core/src/config/mod.rs` | 900 | `AppConfig`、四组设置、设置项规格表、加载/保存/重置 |
| `crates/core/src/config/secret.rs` | 130 | `ApiKey` 安全封装 |
| `crates/core/src/config/migrate.rs` | 430 | 旧版 `settings.json` 只读迁移 |
| `crates/core/src/state.rs` | 620 | `ResumeState` v2 与旧版双状态文件合并 |
| `crates/core/src/events.rs` | 340 | `RunPhase`（10 态）、`RunEvent`、`RunOutcome`、`FailedItem` |
| `crates/core/tests/live_api.rs` | 190 | 真实 API 联调（无 Key，默认 `#[ignore]`） |
| `crates/core/tests/live_auth.rs` | 230 | 真实凭据联调（需用户授权与 Key，默认 `#[ignore]`） |
| `crates/core/examples/migrate_check.rs` | 150 | 旧配置只读迁移演练工具 |
| `docs/phase0-compat-matrix.md` | — | 阶段 0 交付物（含 §11 截图分析） |

---

## 2. 架构

```
crates/core                      ← 不依赖任何 UI 框架
├── model/                       领域模型
│   ├── bits      CategorySet / PuritySet（三位位掩码）
│   ├── enums     Sorting / Order / TopRange / DownloadMode / ThemeMode / …
│   ├── filters   Resolution / Ratio / Color + 三个筛选器
│   └── query     SearchQuery + validate()
├── query          build_search_url() · fingerprint_of() · redact_url() · page_range()
├── config/        AppConfig v2 · ApiKey · 设置项规格表 · migrate_legacy()
├── state          ResumeState v2 · 旧版双文件合并
├── events         RunPhase / RunEvent / RunOutcome / FailedItem
└── error          ErrorCode · CoreError

crates/app                       ← 阶段 2（未开始）
└── Slint UI + channel 事件消费
```

依赖方向单向：`app → core`。core 无 UI、无 tokio、无 reqwest（dev-dependency 除外）。

### 关键设计约束

1. **API Key 永不进入 URL**，统一走 `X-API-Key` 请求头（`query::API_KEY_HEADER`）。
2. `ApiKey` 的 `Debug`/`Display` 恒为 `***`；仅 `Serialize` 写明文（持久化必需）。
   因此整份 `AppConfig` 的 `{:?}` 输出也是安全的。
3. URL 构造是纯函数：不含时间、随机数、I/O 与 Key。
4. 未知枚举值反序列化回退默认值，避免单个脏值导致整份配置不可用。

---

## 3. 字段映射（已实现部分）

完整映射见阶段 0 文档 §7。阶段 1 已落地：

| 旧字段 | 新位置 | 处理 |
| --- | --- | --- |
| `api_key` | `download.api_key: ApiKey` | 用户自填值原样保留；默认空，**无任何内置默认值** |
| `theme`（中文） | `general.theme: ThemeMode` | 中文双向兼容，另接受 `light/dark/system/auto` |
| `glass_transparency` | `appearance.glass_transparency` | 钳制 100-255 |
| `images_per_page` | `download.preview_page_size` | 语义重定义为预览分页；旧值 64/24 原样保留，不静默改写 |
| `download_timeout` | `download.timeout_secs` | 首次真正生效（旧版从未读取） |
| `concurrent_downloads` | `download.concurrency` | 范围 1-10，默认 3；移除死代码中的 `max(x,10)` |
| `preview_size`（中文） | `appearance.preview_size` | 中文双向兼容 |
| `download_dir` | `download.download_dir` | 空串 → `None` → 默认 `~/Pictures/Wallhaven` |
| `download_method` | `filters.mode` | |
| `category`（单值） | `filters.categories: CategorySet` | 单值 → 位掩码；新增 `ga/gp/ap` |
| `purity`（单值） | `filters.purity: PuritySet` | 单值 → 位掩码；新增 `ws/wn/sn/all` |
| `search_query` | `filters.keyword: Option<String>` | 空串 → `None` |
| `page_count` / `start_page` | `filters.*` | 钳制 1-999999 |
| `wallpaper_ratio`（中文文本） | `filters.ratios: RatioFilter` | 中文 → 预设编码；预设比例串与旧版逐字符一致 |
| `sorting` | `filters.sorting` | 7 值；`hot` 标记为未文档化 |
| `show_filename` / `log_level` / `language` | `download.show_filename` / `advanced.log_level` / `general.language` | 旧版死键，迁移时读取 |
| `config.json` | 不迁移 | 该文件当前不存在，管理器亦无引用 |
| `.download_state.json` + `download_state.json` | `ResumeState` v2 | 合并读取；旧文件只读 |

### 新增（需求要求但旧版没有）

| 项 | 说明 |
| --- | --- |
| `order` | 旧版完全未发送；现显式发送 |
| `atleast` / `resolutions` | 分辨率筛选 |
| `colors` | 官方 29 色，客户端强校验 |
| `seed` | `sorting=random` 时从 `meta.seed` 捕获并回传，修正跨页重复 |
| `schema_version` | 配置版本号，当前为 2 |
| 设置项规格表 | 每个设置项有唯一 key、类型、范围、默认值、本地化键 |

---

## 4. 实际执行的命令与退出状态

| 命令 | 退出状态 | 结果 |
| --- | --- | --- |
| `cargo build` | 0 | 通过 |
| `cargo fmt` | 0 | 已应用 |
| `cargo fmt --check` | 0 | 无差异 |
| `cargo clippy --all-targets -- -D warnings` | 0 | 无警告 |
| `cargo test` | 0 | **206 passed, 0 failed**（另有 15 项 `#[ignore]`） |
| `cargo build --release` | 0 | 通过 |
| `cargo test --test live_api -- --ignored --test-threads=1` | 0 | **8 passed, 0 failed**（真实 API，无 Key） |
| `WALLHAVEN_SETTINGS_JSON=… cargo test --test live_auth -- --ignored --test-threads=1` | 0 | **7 passed, 0 failed**（真实 Key，已授权） |
| `cargo run --example migrate_check -- <工程根>` | 0 | 真实 `settings.json` 迁移演练通过 |

环境：`rustc 1.100.1` / `cargo 1.100.1` / `stable-x86_64-pc-windows-msvc`。

---

## 4.1 授权联调后对阶段 0 的两处更正

授权使用用户 Key 做真实联调后，发现两条与官方文档不符的事实，已回写阶段 0 文档并修正 core：

### 更正 1：`per_page` 不是常量，且类型随认证状态变化

| 请求 | `meta.per_page` | JSON 类型 | `data` 长度 |
| --- | --- | --- | --- |
| 匿名 | 24 | number | 24 |
| 带有效 Key | **64** | **string（`"64"`）** | 64 |

- 官方文档「每页固定 24」**仅对匿名请求成立**。
- 这解释了 `images_per_page` 的 64 与 24 两个默认值：**64 = 已认证每页条数，24 = 匿名每页条数**；
  旧版进度公式硬编码 64 因此只在有 Key 时正确。
- core 已移除 `API_PER_PAGE` 常量，改为 [`meta::PageMeta`] 运行时读取；
  解析器对 `per_page` / `total` / 条目数值统一接受 number 与 string。
- 新增 `meta::page_progress(pages_done, items_done_in_page, per_page, total_pages)`，
  `per_page` 由调用方从响应传入。

### 更正 2：NSFW 无 Key 时服务端返回 200 + 空结果，而非 401

- 实测：无 Key 请求 `purity=001` → **HTTP 200，`total=0`，`data` 为空**。
- 这比报错更危险——应用会「成功」完成却一张图都没下。
- 因此 NSFW 门禁**必须由客户端主动拦截**（`SearchQuery::validate` 的 `NsfwRequiresKey`），
  不能依赖服务端报错。真实联调已验证该拦截生效。
- 相对地，**无效 Key 确实返回 401**（与文档一致）。
- `X-API-Key` 请求头与 `apikey` query 参数实测等效（均 200）；新实现统一走请求头。

---

## 5. 已验证项

### 5.1 单元测试（181 项）

| 领域 | 覆盖内容 |
| --- | --- |
| 位掩码 | 全部 8 种组合往返；旧版名称映射逐项对齐 `main_window.py:3044-3062`；溢出位丢弃；非法编码拒绝；宽松回退；serde 往返 |
| 枚举 | 7 个排序值与旧版 `currentData()` 对齐；`topRange` 大小写敏感写出、宽松读入；主题中文双向兼容；未知值回退 |
| 筛选器 | 分辨率/比例解析与非法输入拒绝；比例预设串与旧版**逐字符相等**；官方色板恰 29 项且拒绝色板外值 |
| URL 构造 | **URL 永不出现 apikey**；三种模式**统一携带** `categories`/`purity`（修正 D1）；`order` 恒发送（修正 D2）；`topRange` 仅 toplist；`seed` 仅 random；「任意」省略参数而非空值；`q` form 编码与 `quote_plus` 一致；颜色不带 `#` |
| 指纹 | 忽略 `apikey`/`page`/`seed`；旧版 latest 模式（缺 `categories`/`purity`）与新版显式默认值**指纹相同**；真实筛选变更可检出 |
| 脱敏 | `redact_url` 仅掩码 `apikey`（大小写不敏感）；`ApiKey` 的 `Debug`/`Display` 不含明文；整份配置 `{:?}` 不泄露 |
| 分页 | 闭区间；页数守恒；越界拒绝 |
| 配置 | 设置项 key 唯一、i18n 键唯一、四个分组非空；范围钳制 10 项；JSON 往返；缺失字段默认值填充；未知字段容忍；API Key 默认必须为空 |
| 迁移 | 真实键集合全覆盖；Key 原样保留；`images_per_page` 64 不被静默改写；中文比例文本映射；单值 → 位掩码；死键迁移；类型不符回退并告警 |
| 状态 | 页数守恒（修正 D11）；筛选不匹配拒绝（修正 D12）；仅 `.download_state.json` 可迁移；仅 `download_state.json` 因缺 `page_count` 被拒；双文件合并优先级；旧状态不含 Key |
| 事件 | 10 个阶段齐备且 i18n 键唯一；终态判定；`derive_phase`；错误码 27 个编码与 i18n 键均唯一且可序列化往返；未知编码回退 |

### 5.2 真实 API 联调（8 项，无 Key，仅 SFW）
| 验证点 | 结果 |
| --- | --- |
| 默认查询返回 200，`meta.per_page=24`，`data` 长度 24 | 通过 |
| 文件名以 `wallhaven-` 开头 | 通过 |
| `categories=010` 全部返回 `anime` | 通过 |
| `purity=100` 全部返回 `sfw` | 通过 |
| 横向比例预设全部返回横向图 | 通过 |
| `order=asc` 与 `desc` 首项不同 | 通过（`w5wzk7` vs `m0j541`） |
| `atleast=3840x2160` 全部满足下限 | 通过 |
| 搜索词生效 | 通过 |
| `toplist` + `topRange` 1M 与 1y 结果规模不同 | 通过 |
| `sorting=random` 返回 6 位 `seed` | 通过（`zLAo2W`） |

### 5.3 真实凭据联调（7 项，使用用户授权的 Key）

运行方式：`WALLHAVEN_SETTINGS_JSON=<settings.json> cargo test --test live_auth -- --ignored --test-threads=1`

| 验证点 | 结果 |
| --- | --- |
| Key 有效，SFW 查询 | HTTP 200 |
| Key 有效，NSFW 查询 | HTTP 200，取到 64 条 `purity=nsfw` 条目 |
| 无 Key 请求 NSFW | HTTP 200，`total=0`，`data` 为空（**非 401**） |
| 无效 Key | HTTP 401 |
| `X-API-Key` 请求头 vs `apikey` query | 均 200，等效 |
| 三种模式生成的 URL | 均不含 Key |
| `per_page` 匿名 vs 已认证 | 24（number）vs 64（string） |

Key 全程仅通过请求头发送，输出中只显示长度，不显示任何字符。
每条 NSFW 条目都能推导出符合旧版去重规则（`wallhaven-` 前缀 + `.jpg`/`.png`）的文件名。

### 5.4 真实配置迁移演练（只读）
对 `D:/programs/wallhaven_downloader/wallhaven_downloader/settings.json` 执行：

- 源文件复制到系统临时目录后迁移，**源文件保持 497 字节未被修改**
- 来源判定为「由旧版迁移」，已生成备份
- 用户自填 API Key 被保留（输出中显示为 `***`）
- `category=people` → `001`，`purity=nsfw` → `001`，`sorting=favorites`，`images_per_page=64` 原样保留
- 生成的 URL 不含 `apikey`
- 校验正确拦截：`error.nsfw_requires_key`（NSFW 未显式确认）

---

## 6. 未验证项

| 项 | 原因 |
| --- | --- |
| **真实下载联调**（文件命名落盘、重复跳过、进度、停止/恢复） | 需下载调度层（阶段 2）。凭据与权限已验证，但**字节落盘仍未验证** |
| Windows GUI 截图（浅色/深色、设置页、下载中、错误态） | UI 尚未实现 |
| `cargo build --release` 产出可执行文件并运行 | core 是库，无可执行入口；需 app crate |
| 重启后 `settings.json` / `config.json` 回显一致性 | 需 app 层实际读写循环 |
| `resolutions`（精确分辨率）参数 | 仅依据官方文档实现，未单独实测 |
| 429 限流与 `Retry-After` 行为 | 需 HTTP 层；主动压测会消耗配额，未做 |
| `sorting=hot` 的长期稳定性 | 未文档化，服务端可能变更 |
| 截图左缘是否还有搜索框 | 截图从 `General` 开始，搜索框位置待 UI 阶段确认 |
| 类别 chip 灰色代表「选中」还是「未选中」 | 见阶段 0 §11.4；建议按「选中」实现 |

---

## 7. 下一步（阶段 2 建议顺序）

1. **HTTP 客户端**（`core/src/http`）：`reqwest` + `tokio`，`X-API-Key` 请求头，超时由 `download.timeout_secs` 派生，重试策略显式建模（429/5xx 指数退避 + `Retry-After`），响应解析与 `meta` 提取，日志脱敏。
2. **下载调度**（`core/src/download`）：`Semaphore` 真实并发（修正串行退化）、流式写盘到 `.part` 后原子改名、取消令牌、状态保存、重复跳过、失败项保留、`RunEvent` 经 channel 推送。
3. **预览管线**：异步缩略图生成 + 磁盘缓存 + 节流，替代旧版逐张全量解码。
4. **i18n**：加载现有 `locales/*.json`，运行时热切换，新增键追加。
5. **Slint UI**（`crates/app`）：设计 token、顶部筛选栏、左侧配置/进度、右侧预览、独立设置窗口；list model + channel 事件；1280x800 无溢出、1024x768 可滚动。
6. **验收**：真实 Key 小批量联调、截图、重启回显、旧断点状态验证。

### 待用户输入

- 阶段 0 §11.4：**类别 chip 灰色代表「选中」还是「未选中」**——建议按「选中」实现，若实际为「未选中」请指出。
- 截图左缘是否还有搜索关键词输入框（截图从 `General` 开始）。

授权与裁决状态：Q1–Q8 全部已裁决或已授权；凭据联调已完成。
