# 万能助手 (OmniAssistant) — Windows Native Engine

基于 **Rust + Tauri v2** 构建的 Windows 原生桌面超级面板与多模态效率引擎，灵感源自 uTools / Quicker / Snipaste，支持独立秒开与 Obsidian 兄弟插件双向联动。

## 核心特性

- **多模态指针上下文感知**：独立线程 `WH_MOUSE_LL`（长按右键 / 鼠标中键）与剪贴板 3 秒自动带入快捷键，结合 UI Automation（`TextPattern` / `ElementFromPoint`）、COM `IShellWindows`（含 `SWC_DESKTOP` 桌面图标无剪贴板读取）与终端 `SIGINT` 防护。
- **Windows 10 原生右键集成**：免管理员写入 `HKCU` 注册表级联菜单（一键安装 / 卸载），支持文件、文件夹与桌面背景右键直达。
- **Obsidian 关闭时 100% 独立秒开**：L1 动作（`Google AI Search udm=50`、多 AI 快捷搜索、Win10 原生免费离线 OCR `Windows.Media.Ocr`、VLM 看图问答、吸框截图贴图 Pin、离线二维码扫描、屏幕取色、窗口置顶等）脱离 Obsidian 独立运行；Obsidian 开启时经 `127.0.0.1` Loopback API 零切窗联动知识库。
- **声明式动作注册表**：单文件 `actions.yaml` 定义所有触发上下文、URL 模板、多模态动作与知识库联动。

## 架构与协议

- 双端共享协议与数据契约见 [`docs/PROTOCOL.md`](./docs/PROTOCOL.md)。
- 配套 Obsidian 独立兄弟插件位于合集仓 `plugins/omni-assistant/`，本仓以 Git Submodule 挂载于其 `submodules/omni-assistant-win`。

## 安全与隐私说明

- 本仓为开源公有仓库，严禁提交任何个人 API Key、令牌或本地私密路径。
- 个人 AI 配置与本地桥接令牌仅存于本机运行目录（`%LOCALAPPDATA%\OmniAssistant\`）或 Obsidian 插件本机 `data.json`。

## License

AGPL-3.0-or-later（见 `LICENSE`）。
