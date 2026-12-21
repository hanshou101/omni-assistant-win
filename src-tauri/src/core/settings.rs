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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSettings {
    /// Theme mode: "system" | "light" | "dark".
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Optional local Vault path used for offline `obsidian_inbox` fallback when Obsidian is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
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
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_memory_idle_secs() -> u64 {
    60
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            vault_path: None,
            enable_webview_low_memory: false,
            webview_low_memory_delay_secs: default_memory_idle_secs(),
            extra_terminal_blacklist: Vec::new(),
            vlm: None,
            media_transcribe: None,
        }
    }
}

/// Frontend-safe sanitized copy of LocalSettings (strips raw API keys before sending to WebView UI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeLocalSettingsView {
    pub theme: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
    pub enable_webview_low_memory: bool,
    pub webview_low_memory_delay_secs: u64,
    pub extra_terminal_blacklist: Vec<String>,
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
}

impl LocalSettings {
    pub fn to_safe_view(&self) -> SafeLocalSettingsView {
        SafeLocalSettingsView {
            theme: self.theme.clone(),
            vault_path: self.vault_path.clone(),
            enable_webview_low_memory: self.enable_webview_low_memory,
            webview_low_memory_delay_secs: self.webview_low_memory_delay_secs,
            extra_terminal_blacklist: self.extra_terminal_blacklist.clone(),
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
    fn debug_and_safe_view_never_expose_api_keys() {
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
            ..Default::default()
        };

        let dbg = format!("{s:?}");
        assert!(!dbg.contains("super-secret-vlm-key-placeholder"));
        assert!(!dbg.contains("super-secret-whisper-key-placeholder"));

        let safe_json = serde_json::to_string(&s.to_safe_view()).unwrap();
        assert!(!safe_json.contains("super-secret-vlm-key-placeholder"));
        assert!(!safe_json.contains("super-secret-whisper-key-placeholder"));
        assert!(safe_json.contains("\"hasStandaloneVlm\":true"));
        assert!(safe_json.contains("\"hasMediaTranscribe\":true"));
    }
}
