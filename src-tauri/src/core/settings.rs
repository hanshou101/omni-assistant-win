use std::fmt;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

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
        }
    }
}

pub fn load_or_create_settings(path: &Path) -> LocalSettings {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<LocalSettings>(&raw) {
            return parsed;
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
}
