use std::fmt;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::core::topmost::{normalize_topmost_border_color, DEFAULT_TOPMOST_BORDER_COLOR};

/// Standalone VLM configuration stored locally in `%LOCALAPPDATA%\OmniAssistant\settings.json`.
/// Used automatically as a fallback when Obsidian is closed or has no AI config.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandaloneVlmConfig {
    /// `"auto" | "openai" | "gemini"`
    #[serde(default = "default_vlm_provider")]
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

fn default_vlm_provider() -> String {
    "auto".to_string()
}

/// Redact `api_key` in Debug output so secrets never appear in logs.
impl fmt::Debug for StandaloneVlmConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StandaloneVlmConfig")
            .field("provider", &self.provider)
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("model", &self.model)
            .finish()
    }
}

/// Extensible audio/video transcription endpoint configuration (local Whisper, cloud Whisper, or Gemini).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaTranscribeConfig {
    /// `"openai_whisper" | "gemini_multimodal" | "custom_http"`
    #[serde(default = "default_transcribe_provider")]
    pub provider: String,
    pub endpoint_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default = "default_transcribe_model")]
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

fn default_transcribe_provider() -> String {
    "openai_whisper".to_string()
}

fn default_transcribe_model() -> String {
    "whisper-1".to_string()
}

impl fmt::Debug for MediaTranscribeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaTranscribeConfig")
            .field("provider", &self.provider)
            .field("endpoint_url", &self.endpoint_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("model", &self.model)
            .field("language", &self.language)
            .finish()
    }
}

/// Local or remote source configuration for one-click Obsidian sibling plugin sync from inside
/// the Windows native engine (never hardcoded to any private repository; optional bearer token
/// stays strictly on local disk and is redacted in Debug & SafeView).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianPluginSourceConfig {
    /// `"local_dir" | "remote_base_url"`
    #[serde(default = "default_plugin_source_kind")]
    pub kind: String,
    /// Local directory containing `manifest.json`, `main.js`, `styles.css`, OR remote base URL
    /// serving those three files.
    pub location: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_token: Option<String>,
    /// When true, automatically checks & syncs newer plugin versions from `location` on startup.
    #[serde(default)]
    pub auto_sync_on_startup: bool,
}

fn default_plugin_source_kind() -> String {
    "local_dir".to_string()
}

impl fmt::Debug for ObsidianPluginSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObsidianPluginSourceConfig")
            .field("kind", &self.kind)
            .field("location", &self.location)
            .field(
                "auth_token",
                &self.auth_token.as_ref().map(|_| "<redacted>"),
            )
            .field("auto_sync_on_startup", &self.auto_sync_on_startup)
            .finish()
    }
}

/// Customizable quick prompt preset for the "围绕选中内容补充提问" (AskCompose) panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskQuickPrompt {
    pub id: String,
    pub label: String,
    pub prompt: String,
}

/// Built-in default quick prompts (fully editable, reorderable, and deletable by the user).
pub fn default_ask_quick_prompts() -> Vec<AskQuickPrompt> {
    vec![
        AskQuickPrompt {
            id: "explain-plain".to_string(),
            label: "通俗解释".to_string(),
            prompt: "请用通俗易懂的大白话解释下面这段内容的核心意思与背景：".to_string(),
        },
        AskQuickPrompt {
            id: "summarize-points".to_string(),
            label: "总结要点".to_string(),
            prompt: "请提炼下面这段内容最核心的 3-5 条关键要点：".to_string(),
        },
        AskQuickPrompt {
            id: "translate-zh".to_string(),
            label: "翻译成中文".to_string(),
            prompt: "请将下面这段内容准确、自然地翻译为中文，并解释关键专业术语：".to_string(),
        },
        AskQuickPrompt {
            id: "debug-error".to_string(),
            label: "排查报错".to_string(),
            prompt: "请直接定位下面这段报错或现象的根因，并给出最快的排查与修复步骤：".to_string(),
        },
        AskQuickPrompt {
            id: "concrete-examples".to_string(),
            label: "举具体例子".to_string(),
            prompt: "请结合实际场景，举 2 个具体例子帮我直观理解下面这段话：".to_string(),
        },
        AskQuickPrompt {
            id: "critical-review".to_string(),
            label: "批判性审视".to_string(),
            prompt: "请客观看待下面这段观点：它的前提假设、潜在漏洞与反例是什么？".to_string(),
        },
    ]
}

/// Normalize & deduplicate user-edited quick prompts while preserving exact ordering (including
/// intentionally empty lists).
pub fn normalize_ask_quick_prompts(items: Vec<AskQuickPrompt>) -> Vec<AskQuickPrompt> {
    let mut seen_ids = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let mut label = item.label.trim().to_string();
        let mut prompt = item.prompt.trim().to_string();
        if label.is_empty() && prompt.is_empty() {
            continue;
        }
        if label.is_empty() {
            let derived: String = prompt.chars().take(12).collect();
            label = derived;
        }
        if prompt.is_empty() {
            prompt = label.clone();
        }
        let base_id = {
            let trimmed = item.id.trim();
            if trimmed.is_empty() {
                format!("custom-{}", idx + 1)
            } else {
                trimmed.to_string()
            }
        };
        let mut unique_id = base_id.clone();
        let mut suffix = 2usize;
        while !seen_ids.insert(unique_id.clone()) {
            unique_id = format!("{base_id}-{suffix}");
            suffix += 1;
        }
        out.push(AskQuickPrompt {
            id: unique_id,
            label,
            prompt,
        });
    }
    out
}

pub fn normalize_ask_chip_click_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "fill" => "fill".to_string(),
        _ => "send".to_string(),
    }
}

fn default_ask_chip_click_mode() -> String {
    "send".to_string()
}

fn default_ask_default_target() -> String {
    "last_used".to_string()
}

pub const DEFAULT_QUICK_POPUP_WIDTH: u32 = 540;
pub const DEFAULT_QUICK_POPUP_HEIGHT: u32 = 640;
pub const DEFAULT_OCR_POPUP_WIDTH: u32 = 468;
pub const DEFAULT_OCR_POPUP_HEIGHT: u32 = 340;

pub fn normalize_url_open_container(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "popup" => "popup".to_string(),
        _ => "tab".to_string(),
    }
}

pub fn normalize_quick_popup_engine(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "webview" => "webview".to_string(),
        _ => "browser_app".to_string(),
    }
}

pub fn normalize_ocr_popup_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "classic_panel" => "classic_panel".to_string(),
        _ => "side_popup".to_string(),
    }
}

pub fn clamp_quick_popup_size(width: u32, height: u32) -> (u32, u32) {
    (width.clamp(360, 1400), height.clamp(320, 1200))
}

pub fn clamp_ocr_popup_size(width: u32, height: u32) -> (u32, u32) {
    (width.clamp(320, 960), height.clamp(220, 800))
}

fn default_url_open_container() -> String {
    "tab".to_string()
}

fn default_quick_popup_engine() -> String {
    "browser_app".to_string()
}

fn default_quick_popup_width() -> u32 {
    DEFAULT_QUICK_POPUP_WIDTH
}

fn default_quick_popup_height() -> u32 {
    DEFAULT_QUICK_POPUP_HEIGHT
}

fn default_ocr_popup_mode() -> String {
    "side_popup".to_string()
}

fn default_ocr_popup_width() -> u32 {
    DEFAULT_OCR_POPUP_WIDTH
}

fn default_ocr_popup_height() -> u32 {
    DEFAULT_OCR_POPUP_HEIGHT
}

fn default_topmost_border_color() -> String {
    DEFAULT_TOPMOST_BORDER_COLOR.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSettings {
    /// Theme mode: "system" | "light" | "dark".
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Optional local Vault path used for offline `obsidian_inbox` fallback and one-click plugin sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
    /// Automatically check GitHub Releases for newer Windows engine versions on startup & periodically.
    #[serde(default = "default_true")]
    pub auto_check_update: bool,
    /// When true, automatically download, SHA256-verify, replace, and relaunch when a newer release exists.
    #[serde(default)]
    pub auto_install_update: bool,
    /// Opt-in aggressive WebView2 Low memory target level when hidden.
    /// Disabled by default (v0.1.2+) to prevent Win10 WebView2 compositor/scroll freezes on wake.
    #[serde(default)]
    pub enable_webview_low_memory: bool,
    /// Seconds the panel stays hidden before lowering WebView2 memory target level to Low
    /// (only active when `enable_webview_low_memory` is explicitly set to `true`).
    #[serde(default = "default_memory_idle_secs")]
    pub webview_low_memory_delay_secs: u64,
    /// Extra process names to block from simulated Ctrl+C in addition to PROTOCOL.md §2.1 defaults.
    #[serde(default)]
    pub extra_terminal_blacklist: Vec<String>,
    /// Optional standalone VLM fallback configuration (used only when Obsidian bridge has no AI config).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vlm: Option<StandaloneVlmConfig>,
    /// Optional audio/video transcription extension endpoint (local Whisper / cloud API).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_transcribe: Option<MediaTranscribeConfig>,
    /// Browser used to open external HTTP(S) URLs: `"system"` (default) | `"chrome"` | `"edge"` | `"firefox"` | `"custom"`.
    #[serde(default = "default_url_browser")]
    pub url_browser: String,
    /// Optional custom browser executable path when `url_browser == "custom"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_browser_path: Option<String>,
    /// Optional Obsidian plugin source for one-click install/sync into a Vault from the Windows engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obsidian_plugin_source: Option<ObsidianPluginSourceConfig>,
    /// Customizable quick prompt chips for AskComposePanel (single source of truth; empty Vec is preserved).
    #[serde(default = "default_ask_quick_prompts")]
    pub ask_quick_prompts: Vec<AskQuickPrompt>,
    /// Click behavior on Ask quick prompt chips: `"send"` (instant 1-click send, default) | `"fill"` (insert to edit).
    #[serde(default = "default_ask_chip_click_mode")]
    pub ask_chip_click_mode: String,
    /// Preferred target engine in AskComposePanel: `"last_used"` (default) or an explicit action ID.
    #[serde(default = "default_ask_default_target")]
    pub ask_default_target: String,
    /// Remembered last-used target AI action ID in AskComposePanel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_last_target_action_id: Option<String>,
    /// Container for opening search/URL actions: `"tab"` (default: main browser tab, zero regression)
    /// | `"popup"` (lightweight dismiss-on-blur side popup).
    #[serde(default = "default_url_open_container")]
    pub url_open_container: String,
    /// Underlying engine for quick-search popup mode: `"browser_app"` (default: Chrome/Edge `--app=`,
    /// inherits cookies/login/proxy, falls back to `"webview"` if Chromium not installed)
    /// | `"webview"` (Tauri v2 built-in multi-webview2).
    #[serde(default = "default_quick_popup_engine")]
    pub quick_popup_engine: String,
    /// Remembered logical width (px) of the quick-search popup window.
    #[serde(default = "default_quick_popup_width")]
    pub quick_popup_width: u32,
    /// Remembered logical height (px) of the quick-search popup window.
    #[serde(default = "default_quick_popup_height")]
    pub quick_popup_height: u32,
    /// Display mode for snipped OCR/QR tool results: `"side_popup"` (default: compact floating
    /// result popup anchored beside the snipped region without covering source text)
    /// | `"classic_panel"` (legacy 620x540 super panel).
    #[serde(default = "default_ocr_popup_mode")]
    pub ocr_popup_mode: String,
    /// Optional automatic clipboard copy right after region OCR finishes with non-empty text.
    #[serde(default)]
    pub ocr_auto_copy: bool,
    /// Remembered logical width (px) of the OCR/QR side tool result popup.
    #[serde(default = "default_ocr_popup_width")]
    pub ocr_popup_width: u32,
    /// Remembered logical height (px) of the OCR/QR side tool result popup.
    #[serde(default = "default_ocr_popup_height")]
    pub ocr_popup_height: u32,
    /// Show non-activating floating undo HUD whenever window TopMost is toggled.
    #[serde(default = "default_true")]
    pub topmost_hud_enabled: bool,
    /// Draw crisp click-through accent border around every pinned TopMost user window.
    #[serde(default = "default_true")]
    pub topmost_border_enabled: bool,
    /// Show clickable `📌 已置顶` badge pill on the top edge of every pinned TopMost user window.
    #[serde(default = "default_true")]
    pub topmost_badge_enabled: bool,
    /// Accent color (`#RRGGBB`) for TopMost window border & badge.
    #[serde(default = "default_topmost_border_color")]
    pub topmost_border_color: String,
    /// Optional custom extra plugin marketplace registry JSON URLs (added alongside official registry).
    #[serde(default)]
    pub plugin_market_sources: Vec<String>,
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_url_browser() -> String {
    "system".to_string()
}

fn default_true() -> bool {
    true
}

fn default_memory_idle_secs() -> u64 {
    60
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            vault_path: None,
            auto_check_update: true,
            auto_install_update: false,
            enable_webview_low_memory: false,
            webview_low_memory_delay_secs: default_memory_idle_secs(),
            extra_terminal_blacklist: Vec::new(),
            vlm: None,
            media_transcribe: None,
            url_browser: default_url_browser(),
            url_browser_path: None,
            obsidian_plugin_source: None,
            ask_quick_prompts: default_ask_quick_prompts(),
            ask_chip_click_mode: default_ask_chip_click_mode(),
            ask_default_target: default_ask_default_target(),
            ask_last_target_action_id: None,
            url_open_container: default_url_open_container(),
            quick_popup_engine: default_quick_popup_engine(),
            quick_popup_width: default_quick_popup_width(),
            quick_popup_height: default_quick_popup_height(),
            ocr_popup_mode: default_ocr_popup_mode(),
            ocr_auto_copy: false,
            ocr_popup_width: default_ocr_popup_width(),
            ocr_popup_height: default_ocr_popup_height(),
            topmost_hud_enabled: true,
            topmost_border_enabled: true,
            topmost_badge_enabled: true,
            topmost_border_color: default_topmost_border_color(),
            plugin_market_sources: Vec::new(),
        }
    }
}

/// Frontend-safe sanitized copy of LocalSettings (strips raw API keys / tokens before sending to UI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeLocalSettingsView {
    pub theme: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
    pub auto_check_update: bool,
    pub auto_install_update: bool,
    pub enable_webview_low_memory: bool,
    pub webview_low_memory_delay_secs: u64,
    pub extra_terminal_blacklist: Vec<String>,
    pub url_browser: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_browser_path: Option<String>,
    pub has_standalone_vlm: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlm_provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlm_base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlm_model: Option<String>,
    pub has_media_transcribe: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_transcribe_provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_transcribe_endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_transcribe_model: Option<String>,
    pub has_plugin_source: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_source_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_source_location: Option<String>,
    pub plugin_source_has_token: bool,
    pub plugin_source_auto_sync: bool,
    pub ask_quick_prompts: Vec<AskQuickPrompt>,
    pub ask_chip_click_mode: String,
    pub ask_default_target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask_last_target_action_id: Option<String>,
    pub url_open_container: String,
    pub quick_popup_engine: String,
    pub quick_popup_width: u32,
    pub quick_popup_height: u32,
    pub ocr_popup_mode: String,
    pub ocr_auto_copy: bool,
    pub ocr_popup_width: u32,
    pub ocr_popup_height: u32,
    pub topmost_hud_enabled: bool,
    pub topmost_border_enabled: bool,
    pub topmost_badge_enabled: bool,
    pub topmost_border_color: String,
    pub plugin_market_sources: Vec<String>,
}

impl LocalSettings {
    pub fn to_safe_view(&self) -> SafeLocalSettingsView {
        SafeLocalSettingsView {
            theme: self.theme.clone(),
            vault_path: self.vault_path.clone(),
            auto_check_update: self.auto_check_update,
            auto_install_update: self.auto_install_update,
            enable_webview_low_memory: self.enable_webview_low_memory,
            webview_low_memory_delay_secs: self.webview_low_memory_delay_secs,
            extra_terminal_blacklist: self.extra_terminal_blacklist.clone(),
            url_browser: self.url_browser.clone(),
            url_browser_path: self.url_browser_path.clone(),
            has_standalone_vlm: self
                .vlm
                .as_ref()
                .map(|v| !v.api_key.trim().is_empty() && !v.model.trim().is_empty())
                .unwrap_or(false),
            vlm_provider: self.vlm.as_ref().map(|v| v.provider.clone()),
            vlm_base_url: self.vlm.as_ref().map(|v| v.base_url.clone()),
            vlm_model: self.vlm.as_ref().map(|v| v.model.clone()),
            has_media_transcribe: self
                .media_transcribe
                .as_ref()
                .map(|m| !m.endpoint_url.trim().is_empty())
                .unwrap_or(false),
            media_transcribe_provider: self.media_transcribe.as_ref().map(|m| m.provider.clone()),
            media_transcribe_endpoint: self
                .media_transcribe
                .as_ref()
                .map(|m| m.endpoint_url.clone()),
            media_transcribe_model: self.media_transcribe.as_ref().map(|m| m.model.clone()),
            has_plugin_source: self
                .obsidian_plugin_source
                .as_ref()
                .map(|p| !p.location.trim().is_empty())
                .unwrap_or(false),
            plugin_source_kind: self.obsidian_plugin_source.as_ref().map(|p| p.kind.clone()),
            plugin_source_location: self
                .obsidian_plugin_source
                .as_ref()
                .map(|p| p.location.clone()),
            plugin_source_has_token: self
                .obsidian_plugin_source
                .as_ref()
                .and_then(|p| p.auth_token.as_ref())
                .map(|t| !t.trim().is_empty())
                .unwrap_or(false),
            plugin_source_auto_sync: self
                .obsidian_plugin_source
                .as_ref()
                .map(|p| p.auto_sync_on_startup)
                .unwrap_or(false),
            ask_quick_prompts: self.ask_quick_prompts.clone(),
            ask_chip_click_mode: normalize_ask_chip_click_mode(&self.ask_chip_click_mode),
            ask_default_target: if self.ask_default_target.trim().is_empty() {
                default_ask_default_target()
            } else {
                self.ask_default_target.clone()
            },
            ask_last_target_action_id: self.ask_last_target_action_id.clone(),
            url_open_container: normalize_url_open_container(&self.url_open_container),
            quick_popup_engine: normalize_quick_popup_engine(&self.quick_popup_engine),
            quick_popup_width: clamp_quick_popup_size(
                self.quick_popup_width,
                self.quick_popup_height,
            )
            .0,
            quick_popup_height: clamp_quick_popup_size(
                self.quick_popup_width,
                self.quick_popup_height,
            )
            .1,
            ocr_popup_mode: normalize_ocr_popup_mode(&self.ocr_popup_mode),
            ocr_auto_copy: self.ocr_auto_copy,
            ocr_popup_width: clamp_ocr_popup_size(self.ocr_popup_width, self.ocr_popup_height).0,
            ocr_popup_height: clamp_ocr_popup_size(self.ocr_popup_width, self.ocr_popup_height).1,
            topmost_hud_enabled: self.topmost_hud_enabled,
            topmost_border_enabled: self.topmost_border_enabled,
            topmost_badge_enabled: self.topmost_badge_enabled,
            topmost_border_color: normalize_topmost_border_color(&self.topmost_border_color),
            plugin_market_sources: self.plugin_market_sources.clone(),
        }
    }
}

pub fn load_or_create_settings(path: &Path) -> LocalSettings {
    if path.exists() {
        match fs::read_to_string(path) {
            Ok(raw) => {
                let cleaned = raw.trim_start_matches('\u{feff}');
                match serde_json::from_str::<LocalSettings>(cleaned) {
                    Ok(parsed) => return parsed,
                    Err(err) => {
                        tracing::warn!(
                            "settings.json at {} failed to parse ({err}); using defaults in memory without overwriting user file",
                            path.display()
                        );
                        return LocalSettings::default();
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    "failed to read settings.json at {} ({err}); using defaults in memory",
                    path.display()
                );
                return LocalSettings::default();
            }
        }
    }
    let defaults = LocalSettings::default();
    let _ = save_settings(path, &defaults);
    defaults
}

pub fn save_settings(path: &Path, settings: &LocalSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create settings dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("failed to serialize settings: {e}"))?;
    fs::write(path, json).map_err(|e| format!("failed to write settings: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_safe_view_never_expose_api_keys_or_tokens() {
        let s = LocalSettings {
            vlm: Some(StandaloneVlmConfig {
                provider: "openai".into(),
                base_url: "https://api.example.com/v1".into(),
                api_key: "super-secret-vlm-key-placeholder".into(),
                model: "vision-demo".into(),
            }),
            media_transcribe: Some(MediaTranscribeConfig {
                provider: "openai_whisper".into(),
                endpoint_url: "http://127.0.0.1:8000/v1/audio/transcriptions".into(),
                api_key: Some("super-secret-whisper-key-placeholder".into()),
                model: "whisper-1".into(),
                language: Some("zh".into()),
            }),
            obsidian_plugin_source: Some(ObsidianPluginSourceConfig {
                kind: "remote_base_url".into(),
                location: "https://example.com/plugins/omni-assistant".into(),
                auth_token: Some("super-secret-plugin-token-placeholder".into()),
                auto_sync_on_startup: true,
            }),
            ..Default::default()
        };

        let dbg = format!("{s:?}");
        assert!(!dbg.contains("super-secret-vlm-key-placeholder"));
        assert!(!dbg.contains("super-secret-whisper-key-placeholder"));
        assert!(!dbg.contains("super-secret-plugin-token-placeholder"));

        let safe_json = serde_json::to_string(&s.to_safe_view()).unwrap();
        assert!(!safe_json.contains("super-secret-vlm-key-placeholder"));
        assert!(!safe_json.contains("super-secret-whisper-key-placeholder"));
        assert!(!safe_json.contains("super-secret-plugin-token-placeholder"));
        assert!(safe_json.contains("\"hasStandaloneVlm\":true"));
        assert!(safe_json.contains("\"hasMediaTranscribe\":true"));
        assert!(safe_json.contains("\"pluginSourceHasToken\":true"));
    }

    #[test]
    fn legacy_settings_json_populates_default_ask_quick_prompts_while_explicit_empty_is_preserved()
    {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        // 1. Legacy v0.2.2 settings.json without askQuickPrompts loads the 6 built-in defaults
        fs::write(
            &path,
            r#"{
  "theme": "light",
  "autoCheckUpdate": true,
  "autoInstallUpdate": false,
  "enableWebviewLowMemory": false,
  "webviewLowMemoryDelaySecs": 60,
  "extraTerminalBlacklist": []
}"#,
        )
        .unwrap();
        let loaded = load_or_create_settings(&path);
        assert_eq!(loaded.ask_quick_prompts.len(), 6);
        assert_eq!(loaded.ask_quick_prompts[0].label, "通俗解释");
        assert_eq!(loaded.ask_chip_click_mode, "send");
        assert_eq!(loaded.ask_default_target, "last_used");

        // 2. User deletes every chip -> explicit empty [] must persist across restart!
        let mut edited = loaded.clone();
        edited.ask_quick_prompts.clear();
        edited.ask_chip_click_mode = "fill".into();
        edited.ask_last_target_action_id = Some("dual-ai-compare".into());
        save_settings(&path, &edited).unwrap();

        let reloaded = load_or_create_settings(&path);
        assert!(reloaded.ask_quick_prompts.is_empty());
        assert_eq!(reloaded.ask_chip_click_mode, "fill");
        assert_eq!(
            reloaded.ask_last_target_action_id.as_deref(),
            Some("dual-ai-compare")
        );
    }

    #[test]
    fn load_or_create_settings_handles_utf8_bom_and_never_wipes_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        // PowerShell 5.1 `Set-Content -Encoding utf8` prepends a UTF-8 BOM (\u{feff}).
        let with_bom = "\u{feff}{\"theme\":\"dark\",\"urlOpenContainer\":\"popup\",\"quickPopupEngine\":\"webview\",\"ocrPopupWidth\":510}";
        fs::write(&path, with_bom).unwrap();
        let loaded = load_or_create_settings(&path);
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.url_open_container, "popup");
        assert_eq!(loaded.quick_popup_engine, "webview");
        assert_eq!(loaded.ocr_popup_width, 510);

        // Corrupt JSON must NOT be silently overwritten with defaults.
        let corrupt = "{ broken json";
        fs::write(&path, corrupt).unwrap();
        let fallback = load_or_create_settings(&path);
        assert_eq!(fallback.url_open_container, "tab");
        assert_eq!(fs::read_to_string(&path).unwrap(), corrupt);
    }

    #[test]
    fn normalize_ask_quick_prompts_trims_deduplicates_and_derives_missing_fields() {
        let normalized = normalize_ask_quick_prompts(vec![
            AskQuickPrompt {
                id: "  ".into(),
                label: "  ".into(),
                prompt: "  ".into(),
            },
            AskQuickPrompt {
                id: "dup".into(),
                label: " 架构评审 ".into(),
                prompt: " 请从架构师角度指出 3 个最大风险： ".into(),
            },
            AskQuickPrompt {
                id: "dup".into(),
                label: "".into(),
                prompt: "请用表格对比这两种技术方案的优缺点".into(),
            },
            AskQuickPrompt {
                id: "label-only".into(),
                label: "翻译成地道英文".into(),
                prompt: "".into(),
            },
        ]);

        assert_eq!(normalized.len(), 3);
        assert_eq!(normalized[0].id, "dup");
        assert_eq!(normalized[0].label, "架构评审");
        assert_eq!(normalized[0].prompt, "请从架构师角度指出 3 个最大风险：");
        assert_eq!(normalized[1].id, "dup-2");
        assert_eq!(normalized[1].label, "请用表格对比这两种技术方");
        assert_eq!(normalized[2].id, "label-only");
        assert_eq!(normalized[2].prompt, "翻译成地道英文");
    }

    #[test]
    fn legacy_settings_json_defaults_to_tab_container_and_side_ocr_popup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{
  "theme": "dark",
  "urlBrowser": "chrome"
}"#,
        )
        .unwrap();

        let loaded = load_or_create_settings(&path);
        let safe = loaded.to_safe_view();
        assert_eq!(safe.url_open_container, "tab");
        assert_eq!(safe.quick_popup_engine, "browser_app");
        assert_eq!(safe.quick_popup_width, DEFAULT_QUICK_POPUP_WIDTH);
        assert_eq!(safe.quick_popup_height, DEFAULT_QUICK_POPUP_HEIGHT);
        assert_eq!(safe.ocr_popup_mode, "side_popup");
        assert!(!safe.ocr_auto_copy);
        assert_eq!(safe.ocr_popup_width, DEFAULT_OCR_POPUP_WIDTH);
        assert_eq!(safe.ocr_popup_height, DEFAULT_OCR_POPUP_HEIGHT);

        let mut updated = loaded;
        updated.url_open_container = "popup".into();
        updated.quick_popup_engine = "webview".into();
        updated.quick_popup_width = 9999; // clamped
        updated.quick_popup_height = 100; // clamped
        updated.ocr_auto_copy = true;
        updated.ocr_popup_width = 500;
        updated.ocr_popup_height = 380;
        save_settings(&path, &updated).unwrap();

        let reloaded = load_or_create_settings(&path).to_safe_view();
        assert_eq!(reloaded.url_open_container, "popup");
        assert_eq!(reloaded.quick_popup_engine, "webview");
        assert_eq!(reloaded.quick_popup_width, 1400);
        assert_eq!(reloaded.quick_popup_height, 320);
        assert!(reloaded.ocr_auto_copy);
        assert_eq!(reloaded.ocr_popup_width, 500);
        assert_eq!(reloaded.ocr_popup_height, 380);
        // v0.2.6 TopMost visual defaults
        assert!(reloaded.topmost_hud_enabled);
        assert!(reloaded.topmost_border_enabled);
        assert!(reloaded.topmost_badge_enabled);
        assert_eq!(reloaded.topmost_border_color, "#2F81F7");
    }

    #[test]
    fn topmost_settings_persist_and_normalize_color() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = LocalSettings {
            topmost_hud_enabled: false,
            topmost_border_enabled: true,
            topmost_badge_enabled: false,
            topmost_border_color: "#f59e0b".into(),
            ..Default::default()
        };
        save_settings(&path, &s).unwrap();
        let loaded = load_or_create_settings(&path).to_safe_view();
        assert!(!loaded.topmost_hud_enabled);
        assert!(loaded.topmost_border_enabled);
        assert!(!loaded.topmost_badge_enabled);
        assert_eq!(loaded.topmost_border_color, "#F59E0B");
    }
}
