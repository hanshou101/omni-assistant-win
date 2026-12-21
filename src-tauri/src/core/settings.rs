use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSettings {
    /// Theme mode: "system" | "light" | "dark".
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Optional local Vault path used for offline `obsidian_inbox` fallback when Obsidian is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
    /// Seconds the panel stays hidden before lowering WebView2 memory target level to Low.
    #[serde(default = "default_memory_idle_secs")]
    pub webview_low_memory_delay_secs: u64,
    /// Extra process names to block from simulated Ctrl+C in addition to PROTOCOL.md §2.1 defaults.
    #[serde(default)]
    pub extra_terminal_blacklist: Vec<String>,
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
            webview_low_memory_delay_secs: default_memory_idle_secs(),
            extra_terminal_blacklist: Vec::new(),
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
