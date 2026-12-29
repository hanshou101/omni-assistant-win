# 万能助手 (OmniAssistant) — Windows Native Engine

基于 **Rust + Tauri v2 + React/TypeScript/Vite** 构建的 Windows 原生桌面超级面板与多模态效率引擎，灵感源自 uTools / Quicker / Snipaste，支持 Obsidian 关闭时 100% 独立秒开与 Obsidian 开启时零切窗双向联动。

## 核心特性（v0.2.8 可选插件在线市场 + v0.2.x 极速交互 + Wave 1/2 全量能力）

### v0.2.8 薄宿主＋可选插件在线市场与通用远程强提醒接力（`omni.handoff.v1`）
- **「⚙ 设置 → 🧩 插件市场」独立分栏**：清楚区分「已安装插件」与「在线市场」，内置官方市场清单（`registry/plugins.json`）＋支持自定义额外市场源 URL＋本地离线缓存兜底，安装前强制校验 `manifest.json` / `schema.json` / 组合包 SHA-256；支持一键安装、检查更新、启停开关、卸载（可选保留本地配置）与基于 `schema.json` 的通用配置表单自动渲染。**零膨胀保证**：未安装、停用或免打扰时后台零监听、零网络开销。
- **首发官方可选插件 `remote-handoff-alert`（通用远程人工接力强提醒）**：完整实现 [`omni.handoff.v1`](./docs/PLUGIN-PROTOCOL-HANDOFF-V1.md) 通用协议（SSE 实时流＋指数退避自动重连＋轮询兜底、跨端 `ack` 自动收起、多来源并行、敏感令牌遮罩存储且 `Debug` 脱敏）；支持「📋 一键粘贴服务端 9 字段配置 JSON」「🔌 测试连接」「🔔 发送本地测试弹窗」，并在托盘「快捷开关」同步提供「远程强提醒免打扰」。
- **Windows 原生置顶强提醒大窗（`attention-alert`）**：`HWND_TOPMOST` 屏幕居中高对比四区卡片（来源/价值徽章/实时倒计时＋标题摘要＋显眼操作步骤框＋「🟢 确定，马上操作 / ⏰ 暂缓 / ⏭️ 先跳过 / 🔕 免打扰」），点「确定」默认复用 Chrome/Edge `--app=` 独立前置窗口直达操作页（继承已有登录态与代理）。

### v0.2.1 极速交互引擎（方案 A+B ＋ 补充提问常态框 ＋ URL 超长偏好记忆 ＋ AHK 零滚屏共存）
- **方案 A · 8 方向轮盘（Marking Menu / 拖出大边界自发 & 松手按区触发）**：
  - **长按右键（零改 AHK 脚本）**：按住右键原地不动满 `260ms` 弹出居中透明 8 方向轮盘（零夺焦、网页纹丝不动）——**按住拖出大边界（`≥128px` 逻辑，自动适配 DPI）即自动触发**；**松开右键时落在 8 个扇区内即触发，停在中心死区即干净取消**，松手后轮盘即关绝无残留误触陷阱。
  - **鼠标中键 / 侧键**：默认 `middleButtonMode: "radial_or_panel"`——原地轻点（`<120ms` 未弹轮盘）弹出方案 B 零距离紧凑面板；按住甩出 `≥26px` 松手 0ms 盲操发射；若已按住弹出轮盘后回到中心「取消」区松手，纯取消绝不误弹面板。
  - **围绕选中文字补充提问（常态高频：`↗ 补充提问` / 紧凑面板 `💬 提问` / 搜框 `ask <问题>`）**：选中文字后秒弹自动聚焦提问框，输入自己的疑问（或点 6 颗高频快捷模板胶囊）按 `Enter` 即可拼合 `<你的问题> + 「选中内容」` 直发 Google AI (`udm=50`) / 双引擎 / Perplexity。
- **方案 B · 「指针即首项」零距离紧凑面板（0px 位移）**：
  - 默认 `panelLayout: "compact_cursor_anchor"`，第 1 推荐项中心精准对齐当前游标（0px 位移），近底边自动上翻倒序；支持滚轮切项、原地左键 / `Space` / `1–6` 秒发，键入即展开全量搜索面板。
- **URL 超长处理一次记住偏好（效率优先免重复弹窗）**：
  - `urlOverflowPolicy` 支持 `"ask"` / `"copy_and_open_base"` / `"truncate"`，首次超长弹窗默认勾选「记住本次偏好」，选一次后以后全部 0 弹窗直发，随时可在 `⚙ 设置 → 搜索与网页` 修改偏好与安全上限（1800 / 4000 / 8000 字节）；所有弹窗均挂载全局 `window` 级 `Esc` 监听确保随时一按即关。
- **彻底修复「选字后长按右键弹出面板时网页误向下滚一大屏」**：
  - 根因定位：部分 AHK 右键拖拽滚轮脚本使用默认的活动窗口相对坐标（`CoordMode, Mouse, Window`），在右键按住未松时切换前台窗口会造成坐标突变并触发单次大幅 `{wheeldown}` 注入。
  - `v0.2.0` 实施三层防护：① 长按右键弹窗期间采用 `SW_SHOWNOACTIVATE` + `WS_EX_NOACTIVATE` 零抢焦点展示（轮盘全程不抢焦点、经典面板延后至物理松开右键 + 24ms 后再聚焦，使 AHK 坐标系零跳变）；② `WH_MOUSE_LL` 钩子层在长按触发期 + 松手后 450ms 内仅吞噬 `LLMHF_INJECTED` 注入滚轮（不影响正常右键拖拽滚屏与物理滚轮）；③ 轮盘与零距离面板直接落于游标正下方吸收残留滚轮。**全程零修改用户任何 AHK 代码**。
- **100% 保留 v0.1.4 老方式**：设置页（`⚙ 设置 → 唤起与面板`）与托盘右键菜单均支持一键切回经典直接弹面板与完整大面板。

### 原生触发与系统内核（Wave 1）
- **低开销托盘常驻与 WebView2 内存降载**：关闭窗口自动隐藏至系统托盘；隐藏超过 60 秒主动调用 `ICoreWebView2_19::SetMemoryUsageTargetLevel(Low)`，唤起前切回 `Normal`。
- **独立 OS 线程 `WH_MOUSE_LL` 钩子**：默认长按右键（≥260ms、移动容差 ≤8px）或点击鼠标中键唤起游标旁高 DPI 多屏超级面板；短按右键与右键拖拽原样放行，回调微秒级非阻塞返回。
- **分层多模态上下文捕获（`ContextPayload` v1.0）**：
  - 桌面图标与资源管理器选定文件：COM `IShellWindows`（含 `SWC_DESKTOP = 8`）零剪贴板读取路径与分类。
  - 跨软件选中文本：优先 `IUIAutomation` `TextPattern.GetSelection()`；终端黑名单（`wt.exe`/`cmd.exe`/`powershell.exe`/`pwsh.exe`/`bash.exe`/`ssh.exe` 等）**严格禁止模拟 `Ctrl+C`** 防发 `SIGINT`；非终端窗口采用 `GetClipboardSequenceNumber()` + 纯 `CF_UNICODETEXT` 备份还原。
  - 剪贴板 3 秒自动带入全局快捷键（默认 `Alt+Q`），支持文本 / URL / 位图 / 文件列表多格式感知。
- **Win10 原生 `HKCU` 级联右键菜单（免管理员权限）**：一键写入 / 干净卸载 `HKCU\Software\Classes\{*,Directory,Directory\Background,DesktopBackground}\shell\OmniAssistant`。
- **声明式 `actions.yaml` 与 L1/L2 动作执行器**：内置 Google AI (`udm=50`)、Google 纯网页 (`udm=14`)、Perplexity、ChatGPT、Claude、Grok、双引擎并发对比、窗口置顶 (`HWND_TOPMOST`)、洗净剪贴板纯文本、复制文件路径、选中目录开终端，以及 Obsidian 本机 Loopback 桥接（收件箱、查《不贰过》、归档文件、驾驶舱命令）。

### 六大多模态招牌功能与未来扩展管线（Wave 2）
1. **Win10 原生免费离线 OCR（`Windows.Media.Ocr`）＋ 一键联动**：
   - 通过 `windows-rs` 调用系统内置 `Windows::Media::Ocr::OcrEngine`（自动优先用户语言 / `zh-Hans` / `en-US`，自动处理 4K 图像缩放与中文冗余空格清理，零外部模型下载）。
   - 支持剪贴板图像、选中图片文件、屏幕框选区域，结果浮窗一键「复制文本」「Google AI (`udm=50`) 搜索」「查《不贰过》」「丢进 2A-META 收件箱」「转交 VLM 精修公式/表格」。
2. **多模态 AI 看图问答 / 公式转 Markdown / 图片翻译（VLM 流式气泡）**：
   - 原生 `reqwest` + `tokio` HTTP SSE 流式客户端，兼容 OpenAI Vision (`image_url` base64) 与 Google Gemini Multimodal (`inlineData` + `x-goog-api-key`)。
   - **零重复配 Key 优先级**：优先从本地 Obsidian 兄弟插件 `GET /api/ai-config` 实时继承 `life-cockpit` AI 配置与 VLM 覆写模型；Obsidian 未运行时自动回退 `%LOCALAPPDATA%\OmniAssistant\settings.json` 独立 VLM 配置（无配置时弹出清晰一步引导）。
   - 内置流式 Markdown / 代码块 / 表格 / LaTeX 公式渲染、4 项多模态快捷预设（「解释报错截图」「转为 Markdown 表格」「提取 LaTeX 公式」「中英翻译图片」）、多轮追问、一键复制与存入 2A-META 收件箱。
3. **UIA 智能吸框截图 ＋ 屏幕置顶贴图（Pin on Screen）**：
   - 跨多屏高 DPI 全屏冻结截图遮罩（Win32 GDI `BitBlt` + `Windows.Graphics.Capture` 能力探测），悬停自动基于 `IUIAutomation::ElementFromPoint` 与 Z 序窗口智能吸框（单击即截），按住拖动无缝切自由框选。
   - 截完 6 键工具条直通：「贴图 Pin」「离线 OCR」「AI 看图」「识别二维码」「复制图片 (`CF_DIB`)」「归档到 Vault 并复制 `![[双链]]`」。
   - **置顶贴图窗口**：无边框透明置顶浮窗，支持左键拖动、滚轮缩放、`Ctrl+滚轮` 调透明度、双击/Esc 关闭、右键菜单二次 OCR / VLM / 二维码 / 复制 / 归档 / 另存 PNG。
4. **离线二维码秒识（`rqrr` 纯 Rust）**：
   - 支持多码同框识别与深色反色二维码自动兜底；网页链接提供一键打开与复制。
5. **游标屏幕取色器（Eyedropper）**：
   - 全屏 11×11 局部像素放大镜实时显示像素网格与 HEX / RGB / HSL，`Tab` 切换复制格式，单击即复制并收起。
6. **多模态文件快处理 ＋ 面向未来的 PDF / 音视频扩展槽**：
   - 图片文件（`.png/.jpg/.webp/.bmp`）：非破坏性无损压缩 PNG、有损压缩 JPEG（可调质量）、纯 Rust 转 WebP、转 Data URI Base64 复制、一键归档 Vault 复制 `![[双链]]`。
   - PDF / 音视频扩展路由（`.pdf`/`.mp3`/`.wav`/`.m4a`/`.mp4`）：内置 PDF 结构速览与一键送 VLM 总结；内置 WAV/MP4/MP3 容器速览与一键可配置的音视频转写扩展模板（对接本地 Whisper / OpenAI Whisper / Gemini 原生音视频）。

## Windows 10/11 一步安装与更新

### 方式一：PowerShell 一步安装 / 更新便携版并启动（推荐）

打开普通 Windows PowerShell（无需管理员权限，支持 Win10 自带 PowerShell 5.1 与 PowerShell 7），直接复制粘贴整行回车：

```powershell
$s = Join-Path $env:TEMP "install-omni-assistant.ps1"; irm https://raw.githubusercontent.com/hanshou101/omni-assistant-win/main/scripts/install-win10.ps1 -OutFile $s; & $s -CreateDesktopShortcut -Launch
```

如偏好标准安装程序（带开始菜单快捷方式与控制面板卸载项），把参数改为 `-Mode setup`：

```powershell
$s = Join-Path $env:TEMP "install-omni-assistant.ps1"; irm https://raw.githubusercontent.com/hanshou101/omni-assistant-win/main/scripts/install-win10.ps1 -OutFile $s; & $s -Mode setup
```

### Windows Defender 白名单添加（可选，仅在遇到误报/拦截时执行）

本仓库为开源自编译、未购买商业代码签名证书的二进制程序。若 SmartScreen / Defender 拦截：

- **命令行（需以管理员身份打开 PowerShell，一次性配置，配完可关窗）**：
  ```powershell
  Add-MpPreference -ExclusionPath "$env:LOCALAPPDATA\OmniAssistant"
  ```
- **图形界面（备选）**：打开「Windows 安全中心 → 病毒和威胁防护 → 病毒和威胁防护设置（管理设置）→ 排除项（添加或删除排除项）→ 添加排除项 → 文件夹」，选择 `%LOCALAPPDATA%\OmniAssistant`。

### 方式二：手动下载 GitHub Release

前往 [Releases 页面](https://github.com/hanshou101/omni-assistant-win/releases) 下载：
- 免安装便携版：`OmniAssistant-<version>-x64-portable.exe`
- 标准安装程序：`OmniAssistant_<version>_x64-setup.exe`
- 哈希校验文件：`SHA256SUMS.txt`

## 发布流水线

- 推送 `v*` tag（如 `git tag v0.1.0 && git push origin v0.1.0`）或在 GitHub Actions 手动运行 `Release Windows Installer & Portable`（`.github/workflows/release.yml`），自动在 `windows-latest` 执行全套测试、构建便携 `.exe` + NSIS 安装包 + `SHA256SUMS.txt` 并发布 GitHub Release。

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
