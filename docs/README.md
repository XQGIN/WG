# docs/

各阶段的设计与部署文档。

- `phase0-compat-matrix.md`：与旧版 Python 应用的兼容矩阵（行为差异、文件策略、API 参数）。
- `phase1-core.md` ~ `phase3-preview-i18n.md`：领域层（配置 / 查询 / 下载 / 断点 / 预览 / i18n）。
- `phase4-slint-ui.md`：早期 Slint 界面（已备份在 `legacy-slint/`，不再维护）。
- `phase5-gpui-ui.md`：当前 GPUI 界面与液态玻璃实现。
- `DEPLOYMENT.md`：部署与配置说明。
- `RELEASE_NOTES.md`：**发布版说明**——产物、校验值、安装与便携版用法、托盘行为、已知限制。

## 关于截图

文档里引用的截图（`docs/*.png`）**不纳入版本控制**：它们是在本机录制的，
画面中带有临时目录与 Windows 账户名等机器相关信息。截图仍保留在本地工作区，
需要时可重新生成（`tools/ui_shots.py`、`tools/shot_seq.py`）。
