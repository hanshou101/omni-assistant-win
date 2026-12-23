use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::core::protocol::ContextKind;

#[derive(Debug, Error)]
pub enum ActionsError {
    #[error("YAML parse error: {0}")]
    Parse(#[from] serde_yaml_ng::Error),
    #[error("validation error: {0}")]
    Validation(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionSettings {
    #[serde(default = "default_true")]
    pub long_right_click_enabled: bool,
    #[serde(default = "default_long_right_click_ms")]
    pub long_right_click_ms: u64,
    #[serde(default = "default_long_right_click_move_tolerance_px")]
    pub long_right_click_move_tolerance_px: i32,
    /// `"radial_hover_exit"` (default: unified 8-direction radial wheel — drag past outer rim to
    /// auto-fire, release in sector to fire, release in center to cancel) | `"panel"` (classic panel).
    #[serde(default = "default_long_right_click_mode")]
    pub long_right_click_mode: String,
    #[serde(default = "default_true")]
    pub middle_click_enabled: bool,
    /// `"radial_or_panel"` (default: hold/drag uses the exact same unified 8-direction wheel as
    /// long-right-click; quick stationary tap opens Compact Panel) | `"panel_only"` | `"radial_only"`.
    #[serde(default = "default_middle_button_mode")]
    pub middle_button_mode: String,
    #[serde(default)]
    pub double_tap_ctrl_enabled: bool,
    #[serde(default = "default_side_button_trigger")]
    pub side_button_trigger: String,
    /// `"radial"` (default when sideButtonTrigger != none) | `"panel"`.
    #[serde(default = "default_side_button_mode")]
    pub side_button_mode: String,
    /// `"compact_cursor_anchor"` (v0.2.0 default: Row #1 lands directly under cursor = 0px travel,
    /// smart bottom-flip reversal, wheel cycle, Space/1-6 left-hand confirm) | `"classic_full"`.
    #[serde(default = "default_panel_layout")]
    pub panel_layout: String,
    /// Circular center deadzone radius (logical px) for the 8-direction radial wheel.
    #[serde(default = "default_radial_deadzone_px")]
    pub radial_deadzone_px: i32,
    /// Auto-fire glide radius (logical px) for long-right-click hover-exit radial mode.
    #[serde(default = "default_radial_hover_trigger_px")]
    pub radial_hover_trigger_px: i32,
    /// `"hybrid_anchored"` (default) | `"fixed_global"` | `"full_context_profiles"`.
    #[serde(default = "default_radial_context_mode")]
    pub radial_context_mode: String,
    /// Optional per-context custom 8-direction slot overrides (`default`, `text`, `image`, `files`, `empty`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub radial_slots: BTreeMap<String, Vec<String>>,
    #[serde(default = "default_true")]
    pub auto_hide_on_blur: bool,
    #[serde(default = "default_clipboard_hotkey")]
    pub clipboard_hotkey: String,
    #[serde(default = "default_clipboard_window_sec")]
    pub clipboard_auto_paste_window_sec: u64,
    #[serde(default = "default_url_max_encoded_chars")]
    pub url_max_encoded_chars: usize,
    /// Normal/short URL search open mode: `"direct_url"` (default: directly open with `?q=...`)
    /// | `"ask_compose"` (open Quick Ask compose card first around selected text)
    /// | `"copy_and_open_base"` (copy text to clipboard & open blank engine page for Ctrl+V).
    #[serde(default = "default_url_open_mode")]
    pub url_open_mode: String,
    /// `"ask"` (default: ask once with a checked "remember" box) | `"copy_and_open_base"` | `"truncate"`.
    #[serde(default = "default_url_overflow_policy")]
    pub url_overflow_policy: String,
}

fn default_long_right_click_ms() -> u64 {
    260
}
fn default_long_right_click_move_tolerance_px() -> i32 {
    8
}
fn default_long_right_click_mode() -> String {
    "radial_hover_exit".to_string()
}
fn default_middle_button_mode() -> String {
    "radial_or_panel".to_string()
}
fn default_side_button_mode() -> String {
    "radial".to_string()
}
fn default_panel_layout() -> String {
    "compact_cursor_anchor".to_string()
}
fn default_radial_deadzone_px() -> i32 {
    26
}
fn default_radial_hover_trigger_px() -> i32 {
    128
}
fn default_radial_context_mode() -> String {
    "hybrid_anchored".to_string()
}
fn default_true() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}
fn default_side_button_trigger() -> String {
    "none".to_string()
}
fn default_clipboard_hotkey() -> String {
    "Alt+Q".to_string()
}
fn default_clipboard_window_sec() -> u64 {
    3
}
fn default_url_max_encoded_chars() -> usize {
    1800
}
fn default_url_open_mode() -> String {
    "direct_url".to_string()
}
fn default_url_overflow_policy() -> String {
    "ask".to_string()
}

impl Default for ActionSettings {
    fn default() -> Self {
        Self {
            long_right_click_enabled: default_true(),
            long_right_click_ms: default_long_right_click_ms(),
            long_right_click_move_tolerance_px: default_long_right_click_move_tolerance_px(),
            long_right_click_mode: default_long_right_click_mode(),
            middle_click_enabled: default_true(),
            middle_button_mode: default_middle_button_mode(),
            double_tap_ctrl_enabled: false,
            side_button_trigger: default_side_button_trigger(),
            side_button_mode: default_side_button_mode(),
            panel_layout: default_panel_layout(),
            radial_deadzone_px: default_radial_deadzone_px(),
            radial_hover_trigger_px: default_radial_hover_trigger_px(),
            radial_context_mode: default_radial_context_mode(),
            radial_slots: BTreeMap::new(),
            auto_hide_on_blur: default_true(),
            clipboard_hotkey: default_clipboard_hotkey(),
            clipboard_auto_paste_window_sec: default_clipboard_window_sec(),
            url_max_encoded_chars: default_url_max_encoded_chars(),
            url_open_mode: default_url_open_mode(),
            url_overflow_policy: default_url_overflow_policy(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionLayer {
    L1,
    L2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Url,
    UrlMulti,
    OcrLocal,
    VlmAsk,
    SnipPin,
    QrDecode,
    ColorPick,
    FileProcess,
    WinSystem,
    ObsidianInbox,
    ObsidianBuerguo,
    ObsidianArchive,
    ObsidianCockpit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionItem {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default = "default_icon")]
    pub icon: String,
    pub layer: ActionLayer,
    #[serde(default)]
    pub pin_to_super_panel: bool,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default)]
    pub contexts: Vec<ContextKind>,
    pub kind: ActionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub templates: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_text_fallback: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension_slot: Option<String>,
}

fn default_icon() -> String {
    "zap".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionsConfig {
    pub version: u32,
    #[serde(default)]
    pub settings: ActionSettings,
    pub actions: Vec<ActionItem>,
}

pub const DEFAULT_ACTIONS_YAML: &str = r#"version: 1
settings:
  longRightClickEnabled: true
  longRightClickMs: 260
  longRightClickMoveTolerancePx: 8
  # "radial_hover_exit" (默认：8 方向轮盘，与中键/侧键完全同一套规则：出虚线外圈自发 / 扇区松手发 / 中心松手取消) | "panel" (老方式直接弹面板)
  longRightClickMode: "radial_hover_exit"
  middleClickEnabled: true
  # "radial_or_panel" (默认：按住/拖出用统一 8 方向轮盘，原地轻点开紧凑面板) | "panel_only" | "radial_only"
  middleButtonMode: "radial_or_panel"
  # 默认关闭：Win10 微信输入法默认使用 Ctrl 切换中英文，避免误触发（如使用其他输入法可按需开启）
  doubleTapCtrlEnabled: false
  sideButtonTrigger: "none"
  sideButtonMode: "radial"
  # "compact_cursor_anchor" (v0.2.0 默认：指针即首项0px位移+底部自动倒序+滚轮切项) | "classic_full" (v0.1.4 经典大面板)
  panelLayout: "compact_cursor_anchor"
  radialDeadzonePx: 26
  radialHoverTriggerPx: 128
  # "hybrid_anchored" (默认：↖固定「更多」展开详细操作面板，其余按上下文适配) | "fixed_global" | "full_context_profiles"
  radialContextMode: "hybrid_anchored"
  autoHideOnBlur: true
  clipboardHotkey: "Alt+Q"
  clipboardAutoPasteWindowSec: 3
  urlMaxEncodedChars: 1800
  # "direct_url" (直接带词打开搜索页) | "ask_compose" (先弹出补充提问框再发) | "copy_and_open_base" (复制全文并开空白页直接 Ctrl+V)
  urlOpenMode: "direct_url"
  # "ask" (首次弹窗确认且默认勾选记住偏好) | "copy_and_open_base" (复制全文直开空白页) | "truncate" (自动截断直搜)
  urlOverflowPolicy: "ask"
actions:
  - id: google-ai-search
    name: "Google AI 搜索"
    description: "直开 Google AI 模式 (udm=50) 快速检索当前内容（未选字时直开搜索页）"
    prefix: "ai"
    icon: "sparkles"
    layer: L1
    pinToSuperPanel: true
    contexts: ["text", "url", "empty", "window"]
    kind: url
    template: "https://www.google.com/search?udm=50&q={{encoded_text}}"
    longTextFallback: "vlm_or_ai_bubble"

  - id: dual-ai-compare
    name: "双引擎对比 (Google AI + Perplexity)"
    description: "并发打开 Google AI (udm=50) 与 Perplexity 交叉对照"
    prefix: "dual"
    aliases: ["vs"]
    icon: "columns"
    layer: L1
    pinToSuperPanel: true
    contexts: ["text", "url"]
    kind: url_multi
    templates:
      - "https://www.google.com/search?udm=50&q={{encoded_text}}"
      - "https://www.perplexity.ai/search?q={{encoded_text}}"
    longTextFallback: "vlm_or_ai_bubble"

  - id: google-web-udm14
    name: "Google 纯网页 (udm=14)"
    description: "无 AI 摘要干扰的纯净网页检索"
    prefix: "gg"
    icon: "globe"
    layer: L1
    pinToSuperPanel: false
    contexts: ["text", "url", "empty", "window"]
    kind: url
    template: "https://www.google.com/search?udm=14&q={{encoded_text}}"

  - id: perplexity-search
    name: "Perplexity 检索"
    description: "使用 Perplexity 深度检索并附来源引用"
    prefix: "px"
    aliases: ["pp"]
    icon: "search"
    layer: L1
    pinToSuperPanel: false
    contexts: ["text", "url"]
    kind: url
    template: "https://www.perplexity.ai/search?q={{encoded_text}}"

  - id: chatgpt-search
    name: "ChatGPT 提问"
    description: "将内容直接送入 ChatGPT 对话框"
    prefix: "gpt"
    icon: "message"
    layer: L1
    pinToSuperPanel: false
    contexts: ["text", "url"]
    kind: url
    template: "https://chatgpt.com/?q={{encoded_text}}"

  - id: claude-search
    name: "Claude 提问"
    description: "将内容直接送入 Claude 新建对话"
    prefix: "cl"
    icon: "cpu"
    layer: L1
    pinToSuperPanel: false
    contexts: ["text", "url"]
    kind: url
    template: "https://claude.ai/new?q={{encoded_text}}"

  - id: grok-search
    name: "Grok 检索"
    description: "使用 Grok 检索实时资讯与技术讨论"
    prefix: "gk"
    aliases: ["gr"]
    icon: "flame"
    layer: L1
    pinToSuperPanel: false
    contexts: ["text", "url"]
    kind: url
    template: "https://grok.com/?q={{encoded_text}}"

  - id: obsidian-buerguo
    name: "查《不贰过》"
    description: "在面板内即时检索个人避坑条目（拼音首字母 beg，兼容旧别名 bg），未命中可一键转 Google AI"
    prefix: "beg"
    aliases: ["bg"]
    icon: "book"
    layer: L2
    pinToSuperPanel: true
    contexts: ["text", "url", "empty"]
    kind: obsidian_buerguo

  - id: obsidian-inbox
    name: "收入 2A-META 资讯收件箱"
    description: "Obsidian 开启走本机桥接，离线时支持直接安全追加至本地 Vault"
    prefix: "in"
    icon: "inbox"
    layer: L2
    pinToSuperPanel: true
    contexts: ["text", "url"]
    kind: obsidian_inbox

  - id: obsidian-archive
    name: "归档选中文件到 Obsidian"
    description: "复制文件到 Vault 附件目录并自动复制双链到剪贴板"
    prefix: "arc"
    icon: "archive"
    layer: L2
    pinToSuperPanel: true
    contexts: ["files"]
    kind: obsidian_archive

  - id: win-copy-path
    name: "复制选中文件完整路径"
    description: "将选中文件或文件夹的绝对路径复制到剪贴板"
    prefix: "path"
    icon: "copy"
    layer: L1
    pinToSuperPanel: true
    contexts: ["files"]
    kind: win_system
    systemAction: "copy_file_paths"

  - id: win-open-terminal
    name: "在选中目录打开终端"
    description: "优先拉起 Windows Terminal，回退 PowerShell / CMD"
    prefix: "term"
    icon: "terminal"
    layer: L1
    pinToSuperPanel: true
    contexts: ["files", "empty", "window"]
    kind: win_system
    systemAction: "open_terminal"

  - id: win-toggle-topmost
    name: "置顶 / 取消置顶当前窗口"
    description: "切换触发前前景窗口的 HWND_TOPMOST 置顶状态"
    prefix: "top"
    icon: "pin"
    layer: L1
    pinToSuperPanel: true
    contexts: ["empty", "window"]
    kind: win_system
    systemAction: "toggle_topmost"

  - id: win-clean-clipboard
    name: "洗净剪贴板纯文本"
    description: "剥离富文本与 HTML 格式，仅保留干净 UTF-8 纯文本"
    prefix: "clean"
    icon: "eraser"
    layer: L1
    pinToSuperPanel: false
    contexts: ["text", "url", "empty", "window"]
    kind: win_system
    systemAction: "clean_clipboard_text"

  - id: obsidian-cockpit-dashboard
    name: "打开 LifeCopilot 驾驶舱"
    description: "经本机桥接触发 Obsidian LifeCopilot 命令"
    prefix: "lc"
    aliases: ["cockpit"]
    icon: "compass"
    layer: L2
    pinToSuperPanel: false
    contexts: ["empty", "window"]
    kind: obsidian_cockpit
    commandId: "life-cockpit:open-dashboard"

  - id: color-pick-cursor
    name: "屏幕放大镜取色器"
    description: "启动 11×11 局部像素放大镜实时取色（HEX / RGB / HSL），单击即复制"
    prefix: "color"
    aliases: ["col"]
    icon: "palette"
    layer: L1
    pinToSuperPanel: true
    contexts: ["empty", "window", "image", "color"]
    kind: color_pick

  - id: ocr-local-slot
    name: "离线 OCR 提取文字"
    description: "Win10 原生 Windows.Media.Ocr 离线秒识（支持剪贴板/图片/框选），一键联动 udm=50/不贰过/VLM"
    prefix: "ocr"
    icon: "scan"
    layer: L1
    pinToSuperPanel: true
    contexts: ["image", "files", "empty", "window"]
    kind: ocr_local

  - id: vlm-ask-slot
    name: "AI 看图问答 / 公式转 Markdown"
    description: "多模态 VLM 流式气泡（优先继承 Obsidian AI 配置，支持报错解释/表格/LaTeX/翻译/PDF）"
    prefix: "vlm"
    icon: "eye"
    layer: L1
    pinToSuperPanel: true
    contexts: ["image", "files", "text"]
    kind: vlm_ask

  - id: snip-pin-slot
    name: "智能吸框截图并贴图"
    description: "UIA ElementFromPoint 智能吸框 + 自由拖选截图，一键置顶贴图 Pin / OCR / AI / 二维码"
    prefix: "snip"
    aliases: ["pin"]
    icon: "scissors"
    layer: L1
    pinToSuperPanel: true
    contexts: ["empty", "window", "image", "text", "files"]
    kind: snip_pin

  - id: qr-decode-slot
    name: "离线二维码识别"
    description: "纯 Rust rqrr 离线毫秒多码扫描（支持剪贴板/图片/框选与深色反色二维码）"
    prefix: "qr"
    icon: "qrcode"
    layer: L1
    pinToSuperPanel: true
    contexts: ["image", "files", "empty", "window"]
    kind: qr_decode

  - id: file-process-slot
    name: "多模态文件快处理 (图片压缩 / WebP / PDF 速览)"
    description: "图片无损/有损压缩、转 WebP、转 Base64 Data URI、PDF 速览送 VLM 与一键归档 Vault"
    prefix: "file"
    aliases: ["fp"]
    icon: "sliders"
    layer: L1
    pinToSuperPanel: true
    contexts: ["files", "image"]
    kind: file_process

  - id: media-transcribe-slot
    name: "音视频转写与多模态扩展槽"
    description: "面向 .mp3/.wav/.m4a/.mp4 的可扩展转写管线（一键对接本地 Whisper / 云端语音与多模态 API）"
    prefix: "tr"
    icon: "waveform"
    layer: L1
    pinToSuperPanel: false
    contexts: ["files", "audio", "video"]
    kind: file_process
    extensionSlot: "multimodal.media_transcribe"
"#;

pub fn default_actions_config() -> ActionsConfig {
    parse_and_validate_yaml(DEFAULT_ACTIONS_YAML)
        .expect("built-in DEFAULT_ACTIONS_YAML must always be valid")
}

pub fn parse_and_validate_yaml(raw: &str) -> Result<ActionsConfig, ActionsError> {
    let config: ActionsConfig = serde_yaml_ng::from_str(raw)?;
    validate_config(&config)?;
    Ok(config)
}

pub fn validate_config(config: &ActionsConfig) -> Result<(), ActionsError> {
    if config.version == 0 {
        return Err(ActionsError::Validation("version must be >= 1".into()));
    }
    if config.settings.long_right_click_ms < 80 || config.settings.long_right_click_ms > 3000 {
        return Err(ActionsError::Validation(
            "longRightClickMs must be between 80 and 3000".into(),
        ));
    }
    if config.settings.long_right_click_move_tolerance_px < 0
        || config.settings.long_right_click_move_tolerance_px > 200
    {
        return Err(ActionsError::Validation(
            "longRightClickMoveTolerancePx must be between 0 and 200".into(),
        ));
    }
    if config.settings.url_max_encoded_chars < 64 || config.settings.url_max_encoded_chars > 32000 {
        return Err(ActionsError::Validation(
            "urlMaxEncodedChars must be between 64 and 32000".into(),
        ));
    }
    let overflow_policy = config
        .settings
        .url_overflow_policy
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        overflow_policy.as_str(),
        "" | "ask" | "copy_and_open_base" | "truncate"
    ) {
        return Err(ActionsError::Validation(
            "urlOverflowPolicy must be one of: ask, copy_and_open_base, truncate".into(),
        ));
    }
    let side_btn = config
        .settings
        .side_button_trigger
        .trim()
        .to_ascii_lowercase();
    if !matches!(side_btn.as_str(), "" | "none" | "xbutton1" | "xbutton2") {
        return Err(ActionsError::Validation(
            "sideButtonTrigger must be one of: none, xbutton1, xbutton2".into(),
        ));
    }
    let lrc_mode = config
        .settings
        .long_right_click_mode
        .trim()
        .to_ascii_lowercase();
    if !matches!(lrc_mode.as_str(), "" | "radial_hover_exit" | "panel") {
        return Err(ActionsError::Validation(
            "longRightClickMode must be one of: radial_hover_exit, panel".into(),
        ));
    }
    let mid_mode = config
        .settings
        .middle_button_mode
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        mid_mode.as_str(),
        "" | "radial_or_panel" | "panel_only" | "radial_only"
    ) {
        return Err(ActionsError::Validation(
            "middleButtonMode must be one of: radial_or_panel, panel_only, radial_only".into(),
        ));
    }
    let side_mode = config.settings.side_button_mode.trim().to_ascii_lowercase();
    if !matches!(side_mode.as_str(), "" | "radial" | "panel") {
        return Err(ActionsError::Validation(
            "sideButtonMode must be one of: radial, panel".into(),
        ));
    }
    let layout_mode = config.settings.panel_layout.trim().to_ascii_lowercase();
    if !matches!(
        layout_mode.as_str(),
        "" | "compact_cursor_anchor" | "classic_full"
    ) {
        return Err(ActionsError::Validation(
            "panelLayout must be one of: compact_cursor_anchor, classic_full".into(),
        ));
    }
    if config.settings.radial_deadzone_px < 12 || config.settings.radial_deadzone_px > 80 {
        return Err(ActionsError::Validation(
            "radialDeadzonePx must be between 12 and 80".into(),
        ));
    }
    if config.settings.radial_hover_trigger_px < 32 || config.settings.radial_hover_trigger_px > 220
    {
        return Err(ActionsError::Validation(
            "radialHoverTriggerPx must be between 32 and 220".into(),
        ));
    }
    if config.settings.radial_hover_trigger_px <= config.settings.radial_deadzone_px {
        return Err(ActionsError::Validation(
            "radialHoverTriggerPx must be greater than radialDeadzonePx".into(),
        ));
    }
    let radial_ctx = config
        .settings
        .radial_context_mode
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        radial_ctx.as_str(),
        "" | "hybrid_anchored" | "fixed_global" | "full_context_profiles"
    ) {
        return Err(ActionsError::Validation(
            "radialContextMode must be one of: hybrid_anchored, fixed_global, full_context_profiles"
                .into(),
        ));
    }
    let url_open_mode = config.settings.url_open_mode.trim().to_ascii_lowercase();
    if !matches!(
        url_open_mode.as_str(),
        "" | "direct_url" | "ask_compose" | "copy_and_open_base"
    ) {
        return Err(ActionsError::Validation(
            "urlOpenMode must be one of: direct_url, ask_compose, copy_and_open_base".into(),
        ));
    }
    let url_overflow = config
        .settings
        .url_overflow_policy
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        url_overflow.as_str(),
        "" | "ask" | "copy_and_open_base" | "truncate"
    ) {
        return Err(ActionsError::Validation(
            "urlOverflowPolicy must be one of: ask, copy_and_open_base, truncate".into(),
        ));
    }
    if config.actions.is_empty() {
        return Err(ActionsError::Validation(
            "actions list must not be empty".into(),
        ));
    }

    let mut seen_ids = HashSet::new();
    for action in &config.actions {
        if action.id.trim().is_empty() {
            return Err(ActionsError::Validation(
                "action id must not be empty".into(),
            ));
        }
        if !seen_ids.insert(action.id.as_str()) {
            return Err(ActionsError::Validation(format!(
                "duplicate action id: {}",
                action.id
            )));
        }
        if action.name.trim().is_empty() {
            return Err(ActionsError::Validation(format!(
                "action {} has empty name",
                action.id
            )));
        }
        match action.kind {
            ActionKind::Url => {
                if action
                    .template
                    .as_deref()
                    .map(|s| s.trim().is_empty())
                    .unwrap_or(true)
                {
                    return Err(ActionsError::Validation(format!(
                        "url action {} requires non-empty template",
                        action.id
                    )));
                }
            }
            ActionKind::UrlMulti => {
                let valid = action
                    .templates
                    .as_ref()
                    .map(|list| !list.is_empty() && list.iter().all(|s| !s.trim().is_empty()))
                    .unwrap_or(false);
                if !valid {
                    return Err(ActionsError::Validation(format!(
                        "url_multi action {} requires non-empty templates list",
                        action.id
                    )));
                }
            }
            ActionKind::WinSystem => {
                if action
                    .system_action
                    .as_deref()
                    .map(|s| s.trim().is_empty())
                    .unwrap_or(true)
                {
                    return Err(ActionsError::Validation(format!(
                        "win_system action {} requires systemAction",
                        action.id
                    )));
                }
            }
            ActionKind::ObsidianCockpit
                if action
                    .command_id
                    .as_deref()
                    .map(|s| s.trim().is_empty())
                    .unwrap_or(true) =>
            {
                return Err(ActionsError::Validation(format!(
                    "obsidian_cockpit action {} requires commandId",
                    action.id
                )));
            }
            _ => {}
        }
    }

    Ok(())
}

/// Match actions against a context kind.
/// If an action declares empty `contexts`, it matches every context.
pub fn action_matches_context(action: &ActionItem, kind: ContextKind) -> bool {
    action.contexts.is_empty() || action.contexts.contains(&kind)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixMatch<'a> {
    pub action: &'a ActionItem,
    pub argument: String,
}

/// Return all effective prefix tokens (primary prefix + aliases + v0.1.1 upgrade fallback `beg` for `obsidian-buerguo`).
pub fn effective_prefixes(action: &ActionItem) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    if let Some(p) = action
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push(p);
    }
    for alias in &action.aliases {
        let trimmed = alias.trim();
        if !trimmed.is_empty() && !out.iter().any(|e| e.eq_ignore_ascii_case(trimmed)) {
            out.push(trimmed);
        }
    }
    // Smooth v0.1.1 -> v0.1.2 upgrade: users with an older actions.yaml containing `prefix: "bg"`
    // still get intuitive `beg` ("不贰过" pinyin initials) automatically without editing YAML.
    if action.kind == ActionKind::ObsidianBuerguo
        && !out.iter().any(|e| e.eq_ignore_ascii_case("beg"))
    {
        out.push("beg");
    }
    out
}

/// Parse prefix command syntax such as `ai rust tauri`, `beg git rebase`, or legacy `bg git rebase`.
pub fn match_prefix_command<'a>(config: &'a ActionsConfig, input: &str) -> Option<PrefixMatch<'a>> {
    let trimmed = input.trim_start();
    let (prefix_token, rest) = trimmed.split_once(char::is_whitespace)?;
    let prefix_lower = prefix_token.to_ascii_lowercase();
    let action = config.actions.iter().find(|a| {
        a.enabled
            && effective_prefixes(a)
                .into_iter()
                .any(|p| p.eq_ignore_ascii_case(&prefix_lower))
    })?;
    Some(PrefixMatch {
        action,
        argument: rest.trim().to_string(),
    })
}

/// Rank actions for a given context kind into the 3-tier funnel order:
/// 1) Pinned + matching context (specialized actions rank ahead of broad catch-all actions for
///    specific contexts like `image`/`files`/`text`/`url`/`color`, even on legacy actions.yaml)
/// 2) Matching context (non-Wave2-slot before Wave2-slot)
/// 3) Optional query substring/prefix filter across all actions when user types
pub fn filter_and_rank_actions<'a>(
    config: &'a ActionsConfig,
    kind: ContextKind,
    query: &str,
) -> Vec<&'a ActionItem> {
    let q = query.trim().to_ascii_lowercase();
    if !q.is_empty() {
        if let Some(pm) = match_prefix_command(config, query) {
            return vec![pm.action];
        }
    }

    let is_specific_ctx = !matches!(kind, ContextKind::Empty | ContextKind::Window);
    let mut matched: Vec<(&ActionItem, u8, u8, usize)> = config
        .actions
        .iter()
        .enumerate()
        .filter_map(|(idx, action)| {
            if !action.enabled {
                return None;
            }
            let ctx_ok = action_matches_context(action, kind);
            if q.is_empty() {
                if !ctx_ok {
                    return None;
                }
                let tier = if action.pin_to_super_panel {
                    0
                } else if action.extension_slot.is_none() {
                    1
                } else {
                    2
                };
                let specificity = if is_specific_ctx {
                    if action.contexts.is_empty() || action.contexts.len() >= 5 {
                        1
                    } else {
                        0
                    }
                } else {
                    0
                };
                Some((action, tier, specificity, idx))
            } else {
                let prefix_hit = effective_prefixes(action)
                    .into_iter()
                    .any(|p| p.to_ascii_lowercase().starts_with(&q));
                let name_hit = action.name.to_ascii_lowercase().contains(&q);
                let id_hit = action.id.to_ascii_lowercase().contains(&q);
                let desc_hit = action
                    .description
                    .as_deref()
                    .map(|d| d.to_ascii_lowercase().contains(&q))
                    .unwrap_or(false);
                if !(prefix_hit || name_hit || id_hit || desc_hit) {
                    return None;
                }
                let tier = if prefix_hit {
                    0
                } else if ctx_ok && action.pin_to_super_panel {
                    1
                } else if ctx_ok {
                    2
                } else {
                    3
                };
                Some((action, tier, 0, idx))
            }
        })
        .collect();

    matched.sort_by_key(|(_, tier, specificity, idx)| (*tier, *specificity, *idx));
    matched.into_iter().map(|(a, _, _, _)| a).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn default_yaml_parses_and_contains_required_l1_l2_and_wave2_actions() {
        let cfg = default_actions_config();
        assert_eq!(cfg.version, 1);
        assert_eq!(cfg.settings.long_right_click_ms, 260);
        assert_eq!(cfg.settings.long_right_click_move_tolerance_px, 8);
        assert_eq!(cfg.settings.url_max_encoded_chars, 1800);

        let ids: HashSet<&str> = cfg.actions.iter().map(|a| a.id.as_str()).collect();
        for required in [
            "google-ai-search",
            "google-web-udm14",
            "perplexity-search",
            "chatgpt-search",
            "claude-search",
            "grok-search",
            "dual-ai-compare",
            "win-toggle-topmost",
            "win-clean-clipboard",
            "win-copy-path",
            "win-open-terminal",
            "obsidian-inbox",
            "obsidian-buerguo",
            "obsidian-archive",
            "obsidian-cockpit-dashboard",
            "ocr-local-slot",
            "vlm-ask-slot",
            "snip-pin-slot",
            "qr-decode-slot",
            "color-pick-cursor",
            "file-process-slot",
        ] {
            assert!(ids.contains(required), "missing required action {required}");
        }
    }

    #[test]
    fn prefix_dispatch_matches_ai_beg_and_legacy_bg_aliases() {
        let cfg = default_actions_config();
        let m = match_prefix_command(&cfg, "ai Rust Tauri v2").unwrap();
        assert_eq!(m.action.id, "google-ai-search");
        assert_eq!(m.argument, "Rust Tauri v2");

        let beg = match_prefix_command(&cfg, "beg 权限报错").unwrap();
        assert_eq!(beg.action.id, "obsidian-buerguo");
        assert_eq!(beg.argument, "权限报错");

        let bg = match_prefix_command(&cfg, "BG 权限报错").unwrap();
        assert_eq!(bg.action.id, "obsidian-buerguo");
        assert_eq!(bg.argument, "权限报错");

        let vs = match_prefix_command(&cfg, "vs rust vs go").unwrap();
        assert_eq!(vs.action.id, "dual-ai-compare");
        assert_eq!(vs.argument, "rust vs go");

        // Legacy v0.1.1 YAML without aliases still resolves `beg` automatically
        let legacy_yaml = r#"
version: 1
actions:
  - id: obsidian-buerguo
    name: "查《不贰过》"
    prefix: "bg"
    layer: L2
    pinToSuperPanel: true
    contexts: ["text", "empty"]
    kind: obsidian_buerguo
"#;
        let legacy = parse_and_validate_yaml(legacy_yaml).unwrap();
        assert!(legacy.settings.long_right_click_enabled);
        assert!(!legacy.settings.double_tap_ctrl_enabled);
        assert!(legacy.settings.auto_hide_on_blur);
        let legacy_beg = match_prefix_command(&legacy, "beg 卡死排查").unwrap();
        assert_eq!(legacy_beg.action.id, "obsidian-buerguo");
        assert_eq!(legacy_beg.argument, "卡死排查");
    }

    #[test]
    fn duplicate_ids_and_missing_templates_fail_validation() {
        let bad = r#"
version: 1
actions:
  - id: dup
    name: A
    layer: L1
    kind: url
    template: "https://example.com/?q={{encoded_text}}"
  - id: dup
    name: B
    layer: L1
    kind: url
    template: "https://example.com/?q={{encoded_text}}"
"#;
        assert!(parse_and_validate_yaml(bad).is_err());

        let missing_tpl = r#"
version: 1
actions:
  - id: broken-url
    name: Broken
    layer: L1
    kind: url
"#;
        assert!(parse_and_validate_yaml(missing_tpl).is_err());
    }

    #[test]
    fn funnel_puts_pinned_actions_before_unpinned_for_text_context() {
        let cfg = default_actions_config();
        let ranked = filter_and_rank_actions(&cfg, ContextKind::Text, "");
        assert!(!ranked.is_empty());
        assert_eq!(ranked[0].id, "google-ai-search");
        let first_unpinned = ranked.iter().position(|a| !a.pin_to_super_panel).unwrap();
        let last_pinned = ranked.iter().rposition(|a| a.pin_to_super_panel).unwrap();
        assert!(last_pinned < first_unpinned);
    }

    #[test]
    fn image_context_ranks_ocr_and_vlm_ahead_of_legacy_broad_topmost() {
        let legacy_yaml = r#"
version: 1
actions:
  - id: win-toggle-topmost
    name: "置顶 / 取消置顶当前窗口"
    layer: L1
    pinToSuperPanel: true
    contexts: ["empty", "window", "text", "url", "files", "image"]
    kind: win_system
    systemAction: "toggle_topmost"
  - id: ocr-local-slot
    name: "离线 OCR 提取文字"
    layer: L1
    pinToSuperPanel: true
    contexts: ["image", "files", "empty", "window"]
    kind: ocr_local
  - id: vlm-ask-slot
    name: "AI 看图问答"
    layer: L1
    pinToSuperPanel: true
    contexts: ["image", "files", "text"]
    kind: vlm_ask
"#;
        let cfg = parse_and_validate_yaml(legacy_yaml).unwrap();
        let ranked = filter_and_rank_actions(&cfg, ContextKind::Image, "");
        assert_eq!(ranked[0].id, "ocr-local-slot");
        assert_eq!(ranked[1].id, "vlm-ask-slot");
        assert_eq!(ranked[2].id, "win-toggle-topmost");
    }

    #[test]
    fn disabled_actions_are_excluded_and_prompt_field_roundtrips() {
        let yaml = r#"
version: 1
settings:
  longRightClickMs: 260
  longRightClickMoveTolerancePx: 8
  middleClickEnabled: true
  clipboardHotkey: "Alt+Q"
  clipboardAutoPasteWindowSec: 5
  urlMaxEncodedChars: 1800
actions:
  - id: disabled-ai
    name: "已停用搜索"
    prefix: "off"
    layer: L1
    pinToSuperPanel: true
    enabled: false
    contexts: ["text"]
    kind: url
    template: "https://example.com/?q={{encoded_text}}"
  - id: custom-vlm
    name: "自定义 VLM"
    prefix: "vlm"
    layer: L1
    pinToSuperPanel: true
    contexts: ["image", "files"]
    kind: vlm_ask
    prompt: "请提取图片中的核心表格为 Markdown"
"#;
        let cfg = parse_and_validate_yaml(yaml).unwrap();
        assert!(!cfg.actions[0].enabled);
        assert!(cfg.actions[1].enabled);
        assert_eq!(
            cfg.actions[1].prompt.as_deref(),
            Some("请提取图片中的核心表格为 Markdown")
        );

        assert!(match_prefix_command(&cfg, "off hello").is_none());
        let ranked = filter_and_rank_actions(&cfg, ContextKind::Text, "");
        assert!(ranked.iter().all(|a| a.id != "disabled-ai"));

        let reserialized = serde_yaml_ng::to_string(&cfg).unwrap();
        assert!(reserialized.contains("enabled: false"));
        assert!(reserialized.contains("prompt:"));
        let reparsed = parse_and_validate_yaml(&reserialized).unwrap();
        assert_eq!(reparsed, cfg);
    }

    proptest! {
        #[test]
        fn default_config_yaml_roundtrip_is_lossless(
            long_ms in 80u64..3000u64,
            tol in 0i32..200i32,
            max_chars in 64usize..8000usize,
        ) {
            let mut cfg = default_actions_config();
            cfg.settings.long_right_click_ms = long_ms;
            cfg.settings.long_right_click_move_tolerance_px = tol;
            cfg.settings.url_max_encoded_chars = max_chars;
            let yaml = serde_yaml_ng::to_string(&cfg).unwrap();
            let parsed = parse_and_validate_yaml(&yaml).unwrap();
            prop_assert_eq!(parsed, cfg);
        }
    }
}
