# 万能助手 (OmniAssistant) 双端共享协议与契约 v1.0

本文档是 **Windows 原生引擎 (`omni-assistant-win`, Rust + Tauri v2)** 与 **Obsidian 独立兄弟插件 (`plugins/omni-assistant`, TypeScript + React)** 的权威共享契约。任何跨端字段修改必须先更新本文档并在双端同步覆盖单元测试。

---

## 1. 本地状态目录与文件布局

Windows 本机运行时目录：`%LOCALAPPDATA%\OmniAssistant\`（开发测试可通过环境变量 `OMNI_ASSISTANT_HOME` 覆写）。

| 文件路径 | 写入方 | 读取方 | 用途 |
| :--- | :--- | :--- | :--- |
| `actions.yaml` | Obsidian 插件（可视化编辑）或用户手改；首次启动由引擎生成默认模板 | 双端共享读取＋热重载 | 声明式动作注册表（单事实源；若配置了 Vault 路径，可同步镜像至 Vault 内指定路径） |
| `bridge.json` | Obsidian 插件启动时写入，卸载时清理 | Windows 原生引擎 | 本地 Loopback 服务发现文件（含 `port`、`token`、`vaultName`、`vaultPath`、`pid`、`updatedAt`、`pluginVersion`） |
| `settings.json` | Windows 原生引擎 | Windows 原生引擎 | 触发手势阈值、快捷键、WebView2 内存策略、独立 VLM 兜底配置等本机偏好 |

> **安全硬红线**：
> 1. Obsidian 插件 HTTP 服务 **必须仅绑定 `127.0.0.1`**（随机可用端口或固定端口回退），绝不监听 `0.0.0.0`。
> 2. 所有非 `/api/health` 写操作或读取隐私数据的请求必须携带 `Authorization: Bearer <token>`（来自 `bridge.json`，每次启动生成 32 字节加密随机 hex）。
> 3. `bridge.json` 与日志严禁打印明文 API Key。

---

## 2. 统一多模态上下文契约 (`ContextPayload`)

无论由「长按右键 / 鼠标中键」「剪贴板 3 秒热键」「Win10 原生右键 `--context-file`」还是未来「语音 / 视频 / Chrome 扩展」触发，引擎均组装同一结构：

```json
{
  "version": "1.0",
  "capturedAt": "2026-12-21T04:00:00Z",
  "trigger": "long_right_click | middle_click | double_tap_ctrl | side_button | hotkey_clipboard | shell_context_menu | cli | audio_hotkey",
  "kind": "text | url | image | files | audio | video | color | window | empty",
  "text": "选中的纯文本或剪贴板文本（可选）",
  "url": "若 text 为合法 http(s) URL 则提取（可选）",
  "image": {
    "mime": "image/png",
    "base64": "<可选，传输大图像时可用 tempPath 替代>",
    "tempPath": "<可选，%TEMP% 临时 PNG 路径>",
    "width": 800,
    "height": 600,
    "source": "clipboard | file | region_capture | uia_element"
  },
  "files": [
    {
      "path": "C:\\Users\\...\\demo.png",
      "name": "demo.png",
      "ext": ".png",
      "isDir": false,
      "category": "image | pdf | audio | video | text | code | folder | other"
    }
  ],
  "cursor": { "x": 1200, "y": 640 },
  "targetRect": { "x": 900, "y": 400, "width": 600, "height": 420 },
  "pixelHex": "#2F81F7",
  "foregroundApp": {
    "exe": "chrome.exe",
    "title": "Page Title",
    "pid": 12345,
    "isTerminal": false
  }
}
```

### 2.1 文本捕获与终端 `SIGINT` 防护不变量

1. 优先尝试 Windows UI Automation (`IUIAutomation` `TextPattern.GetSelection()`)。
2. 若 UIA 返回空，检查前景进程 `foregroundApp.exe`（大小写不敏感）是否命中终端黑名单：
   - 默认黑名单：`wt.exe`, `windowsterminal.exe`, `cmd.exe`, `powershell.exe`, `pwsh.exe`, `bash.exe`, `mintty.exe`, `conhost.exe`, `alacritty.exe`, `wezterm-gui.exe`, `kitty.exe`, `putty.exe`, `xshell.exe`, `tabby.exe`, `hyper.exe`, `ssh.exe`。
   - **命中黑名单时严禁模拟 `Ctrl+C`**（防止发送 `SIGINT` 中断运行中命令），仅回退读取现有剪贴板或标记 `kind: "empty"` 并提示原因。
3. 非终端窗口执行模拟 `Ctrl+C` 前记录 `GetClipboardSequenceNumber()`，且备份与还原仅处理标准 `CF_UNICODETEXT`（绝不触碰 Office 私有 OLE 句柄以防宿主机崩溃）。
4. 桌面图标与资源管理器选定文件优先走 COM `IShellWindows`（含 `SWC_DESKTOP = 8`），完全不碰剪贴板。

---

## 3. 声明式动作注册表 (`actions.yaml`)

```yaml
version: 1
settings:
  longRightClickEnabled: true
  longRightClickMs: 260
  longRightClickMoveTolerancePx: 8
  middleClickEnabled: true
  doubleTapCtrlEnabled: false # 默认关闭（微信输入法等默认单按 Ctrl 切中英文易误触）
  sideButtonTrigger: "none"   # "none" | "xbutton1" | "xbutton2"
  autoHideOnBlur: true
  clipboardHotkey: "Alt+Q"
  clipboardAutoPasteWindowSec: 5
  urlMaxEncodedChars: 1800
  urlOverflowPolicy: "ask"                 # "ask" (首次弹窗确认且默认记住) | "copy_and_open_base" | "truncate"
  # v0.2.0/v0.2.1 极速交互字段（可选，缺省按以下推荐默认值回填，完全兼容 v0.1.x 配置）
  longRightClickMode: "radial_hover_exit"  # "radial_hover_exit" (长按弹轮盘：出大边界自发，松手按区发，中心取消) | "panel"
  middleButtonMode: "radial_or_panel"      # "radial_or_panel" (甩轮盘/短点面板，轮盘中心松手纯取消) | "panel_only" | "radial_only"
  sideButtonMode: "radial"                 # "radial" | "panel"
  panelLayout: "compact_cursor_anchor"     # "compact_cursor_anchor" | "classic_full"
  radialDeadzonePx: 26                     # 12..80，中心死区半径（逻辑 px，按 DPI 自动缩放）
  radialHoverTriggerPx: 128                # 32..220（且须 > radialDeadzonePx），长按右键拖出大边界自动触发半径（逻辑 px）
  radialContextMode: "hybrid_anchored"     # "hybrid_anchored" | "fixed_global" | "full_context_profiles"
  radialSlots:                             # 可选：自定义 8 方向动作 ID（按 ↑↗→↘↓↙←↖ 顺时针 8 槽）
    global: []                             # "__open_full_panel__" 展开全量面板；"__ask_google_ai__" 打开带选字补充提问框
    text: []
    image: []
    files: []
    empty: []
actions:
  - id: google-ai-search
    name: "Google AI 搜索"
    description: "直开 Google AI 模式 (udm=50) 快速检索当前内容"
    prefix: "ai"
    aliases: []               # 可选，额外前缀别名数组（如《不贰过》主前缀 beg，别名 ["bg"]）
    icon: "sparkles"
    layer: "L1"               # L1=引擎可独立秒开执行 | L2=优先走 Obsidian 插件联动
    pinToSuperPanel: true
    enabled: true             # 可选，默认 true；设为 false 时双端均隐藏且不参与前缀触发
    contexts: ["text", "url"] # 空数组 [] 表示匹配任意上下文
    kind: "url"
    template: "https://www.google.com/search?udm=50&q={{encoded_text}}"
    longTextFallback: "vlm_or_ai_bubble"
```

> **动作项可选扩展字段（双端无损往返）**：`description`、`prefix`、`aliases`（字符串数组）、`icon`、`enabled`（默认 `true`）、`template`（`kind: url` 必填）、`templates`（`kind: url_multi` 必填）、`longTextFallback`、`systemAction`（`kind: win_system` 必填）、`commandId`（`kind: obsidian_cockpit` 必填）、`prompt`（`kind: vlm_ask` 默认提示词）、`extensionSlot`（`kind: file_process` 未来模态扩展槽）。
> **URL 模板占位符**：`{{encoded_text}}`（严格 `encodeURIComponent`）、`{{encoded_url}}`、`{{url}}`，原始文本同时兼容 `{{text}}` 与 `{{raw_text}}`。
> **设置数值校验区间**：`longRightClickMs` `80..3000`、`longRightClickMoveTolerancePx` `0..200`、`clipboardAutoPasteWindowSec` `0..60`、`urlMaxEncodedChars` `64..32000`、`radialDeadzonePx` `10..120`、`radialHoverTriggerPx` `24..220`（且 `radialHoverTriggerPx > radialDeadzonePx`）；`actions` 列表不可为空。
> **v0.2.0 / v0.2.1 交互与效率枚举校验**：
> - `urlOverflowPolicy`: `"ask"`（默认，首次超长弹窗确认且默认勾选「记住本次偏好」）| `"copy_and_open_base"`（自动复制全文并直开目标空白页，零丢字免弹窗）| `"truncate"`（自动安全截断并直搜）
> - `longRightClickMode`: `"radial_hover_exit"`（默认：长按满 260ms 弹居中透明轮盘，拖出大边界 ≥128px 自动触发；松开右键落在扇区即触发、停在中心死区即取消）| `"panel"`（v0.1.4 经典直接弹面板）
> - `middleButtonMode`: `"radial_or_panel"`（默认，按住甩动 ≥ 死区 0ms 盲操触发，原地短按弹面板）| `"panel_only"` | `"radial_only"`
> - `sideButtonMode`: `"radial"` | `"panel"`
> - `panelLayout`: `"compact_cursor_anchor"`（默认，指针即首项 0px 位移紧凑面板，近底边自动翻转且列表倒序）| `"classic_full"`（经典 620×540 大面板）
> - `radialContextMode`: `"hybrid_anchored"`（默认，`↖` 固定为 `__open_full_panel__`，其余 7 方位按上下文自适应）| `"fixed_global"` | `"full_context_profiles"`

### 3.1 支持的 `kind` 枚举

- `url`：打开外部浏览器 URL（严格 `encodeURIComponent`，超过 `urlMaxEncodedChars` 时触发 `longTextFallback` 或截断提示，禁止静默丢字）。
- `url_multi`：批量并发打开多个 URL（如双引擎对比 `udm=50` + Perplexity）。
- `ocr_local`：调用 Win10 原生 `Windows.Media.Ocr` 离线提取文字（支持后续一键复制 / 送 `udm=50` / 搜不贰过）。
- `vlm_ask`：多模态看图问答 / 公式转 Markdown / 图片翻译（直传图片 + 提示词至 VLM API，流式气泡展示）。
- `snip_pin`：智能吸框（UIA `ElementFromPoint`）/ 自由拉框截图并置顶贴图（Pin）。
- `qr_decode`：离线扫描解码图片或屏幕区域中的二维码。
- `color_pick`：游标像素取色（HEX / RGB）。
- `file_process`：图片压缩 / 转 WebP / 转 Base64 / 音视频与 PDF 扩展槽位。
- `win_system`：窗口置顶切换、剪贴板洗净纯文本、复制文件路径、当前目录开终端等系统动作。
- `obsidian_inbox`（L2）：写入 2A-META 资讯收件箱（Obsidian 运行时走 Loopback API；关闭时按配置可直写本地 Vault 路径或唤起 `obsidian://`）。
- `obsidian_buerguo`（L2）：检索《不贰过》条目库，命中结果直接内嵌展示于面板，未命中可一键转送 `udm=50`。
- `obsidian_archive`（L2）：归档右键选中的桌面/本地文件至 Vault 附件目录并复制 `[[双链]]` / `![[图片]]` 到剪贴板。
- `obsidian_cockpit`（L2）：经 Obsidian 命令面板执行 `life-cockpit` 已注册命令（开/停番茄、F1 大页、免打扰/客户现场切换）。

---

## 4. Obsidian 插件 Loopback HTTP API 契约

基址：`http://127.0.0.1:<port>`（来自 `bridge.json`），所有请求/响应均为 UTF-8 JSON。

| 方法与路径 | 鉴权 | 请求体要点 | 响应体要点 |
| :--- | :--- | :--- | :--- |
| `GET /api/health` | 无 | — | `{ "ok": true, "plugin": "omni-assistant", "version": "0.1.0", "vaultName": "...", "hasLifeCockpit": true, "hasBuErGuo": true, "hasAiConfig": true }` |
| `POST /api/inbox` | Bearer | `{ "text": "...", "url"?: "...", "sourceTitle"?: "...", "sourceApp"?: "...", "tags"?: [] }` | `{ "ok": true, "path": "驾驶舱运行区/资讯收件箱/...", "mode": "appended" }` |
| `POST /api/search-buerguo` | Bearer | `{ "query": "...", "limit"?: 10 }` | `{ "ok": true, "hits": [{ "title": "...", "path": "...", "snippet": "...", "obsidianUri": "obsidian://open?..." }] }` |
| `POST /api/archive-file` | Bearer | `{ "sourcePath": "C:\\...\\a.png", "targetDir"?: "..." }` | `{ "ok": true, "vaultPath": "...", "wikiLink": "![[...]]" }` |
| `POST /api/cockpit-action` | Bearer | `{ "commandId": "life-cockpit:..." }` | `{ "ok": true, "executed": true }` 或 `{ "ok": false, "error": "command_not_found" }` |
| `GET /api/ai-config` | Bearer | — | `{ "ok": true, "available": true, "baseUrl": "...", "model": "...", "vlmModel": "...", "apiKey": "..." }`（仅允许带正确 Bearer Token 的本机引擎读取，遵循 `D-hugerepo/E1` 读取 `life-cockpit/data.json` 顶层字段 + `omni-assistant` VLM 覆写） |
| `POST /api/sync-actions` | Bearer | `{ "yaml": "..." }` | `{ "ok": true }`（双向同步校验合法的 `actions.yaml`） |

### 4.1 统一错误响应格式

```json
{ "ok": false, "code": "unauthorized | invalid_payload | not_found | io_error", "message": "..." }
```
