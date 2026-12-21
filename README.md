# 万能助手 (OmniAssistant) — Windows Native Engine

基于 **Rust + Tauri v2 + React/TypeScript/Vite** 构建的 Windows 原生桌面超级面板与多模态效率引擎，灵感源自 uTools / Quicker / Snipaste，支持 Obsidian 关闭时 100% 独立秒开与 Obsidian 开启时零切窗双向联动。

## 核心特性（Wave 1-A）

- **低开销托盘常驻与 WebView2 内存降载**：关闭窗口自动隐藏至系统托盘；隐藏超过 60 秒主动调用 `ICoreWebView2_19::SetMemoryUsageTargetLevel(Low)`，唤起前切回 `Normal`。
- **独立 OS 线程 `WH_MOUSE_LL` 钩子**：默认长按右键（≥260ms、移动容差 ≤8px）或点击鼠标中键唤起游标旁高 DPI 多屏超级面板；短按右键与右键拖拽原样放行，回调微秒级非阻塞返回。
- **分层多模态上下文捕获（`ContextPayload` v1.0）**：
  - 桌面图标与资源管理器选定文件：COM `IShellWindows`（含 `SWC_DESKTOP = 8`）零剪贴板读取路径与分类。
  - 跨软件选中文本：优先 `IUIAutomation` `TextPattern.GetSelection()`；终端黑名单（`wt.exe`/`cmd.exe`/`powershell.exe`/`pwsh.exe`/`bash.exe`/`ssh.exe` 等）**严格禁止模拟 `Ctrl+C`** 防发 `SIGINT`；非终端窗口采用 `GetClipboardSequenceNumber()` + 纯 `CF_UNICODETEXT` 备份还原。
  - 剪贴板 3 秒自动带入全局快捷键（默认 `Alt+Q`），支持文本 / URL / 位图 / 文件列表多格式感知。
  - 预探游标处 `IUIAutomation::ElementFromPoint` 元素矩形与像素色值（`targetRect` / `pixelHex`），供 Wave 2 多模态无缝消费。
- **Win10 原生 `HKCU` 级联右键菜单（免管理员权限）**：托盘或面板一键写入 / 干净卸载 `HKCU\Software\Classes\{*,Directory,Directory\Background,DesktopBackground}\shell\OmniAssistant`。
- **声明式 `actions.yaml` 与 L1/L2 动作执行器**：
  - 首次启动自动在 `%LOCALAPPDATA%\OmniAssistant\actions.yaml`（可通过 `OMNI_ASSISTANT_HOME` 覆写）生成默认动作表，支持文件监听热重载。
  - **L1 独立秒开**：Google AI 搜索 (`udm=50`)、Google 纯网页 (`udm=14`)、Perplexity、ChatGPT、Claude、Grok、双引擎并发对比、窗口置顶 (`HWND_TOPMOST`)、洗净剪贴板纯文本、复制选中文件完整路径、选中目录开终端；超 `urlMaxEncodedChars` 显式弹窗确认，严禁静默丢字。
  - **L2 Obsidian 桥接**：仅连 `127.0.0.1` + Bearer Token，支持收入 2A-META 收件箱（离线可直写本地 Vault）、面板内嵌查《不贰过》（未命中一键转 `udm=50`）、文件归档与驾驶舱命令。
  - 预留 Wave 2 六大多模态扩展槽（离线 OCR、VLM 看图问答、吸框贴图、二维码识别、取色放大镜、多模态文件处理）。

## 本地开发与验证

```bash
# 前端类型检查、单元测试与构建
npm ci
npm run typecheck
npm test
npm run build

# Rust 格式检查、Clippy 与单元测试 / 属性测试 (PBT)
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml

# Windows 本地打包（NSIS 安装包 + 便携 .exe）
npx tauri build --bundles nsis
```

## 架构与协议

- 双端共享协议与数据契约见 [`docs/PROTOCOL.md`](./docs/PROTOCOL.md)。
- 配套 Obsidian 独立兄弟插件位于合集仓 `plugins/omni-assistant/`，本仓以 Git Submodule 挂载于其 `submodules/omni-assistant-win`。

## 安全与隐私说明

- 本仓为开源公有仓库，严禁提交任何个人 API Key、令牌或本地私密路径。
- 个人 AI 配置与本地桥接令牌仅存于本机运行目录（`%LOCALAPPDATA%\OmniAssistant\`）或 Obsidian 插件本机 `data.json`。

## License

AGPL-3.0-or-later（见 `LICENSE`）。
