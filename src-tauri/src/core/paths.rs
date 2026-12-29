use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};

pub const ENV_HOME_OVERRIDE: &str = "OMNI_ASSISTANT_HOME";
pub const APP_DIR_NAME: &str = "OmniAssistant";

/// Resolve the runtime state directory (`%LOCALAPPDATA%\OmniAssistant` on Windows,
/// overridable via `OMNI_ASSISTANT_HOME`).
pub fn resolve_home_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var(ENV_HOME_OVERRIDE) {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Some(base) = dirs::data_local_dir() {
        return base.join(APP_DIR_NAME);
    }
    PathBuf::from(".").join(APP_DIR_NAME)
}

pub fn actions_yaml_path(home: &Path) -> PathBuf {
    home.join("actions.yaml")
}

pub fn bridge_json_path(home: &Path) -> PathBuf {
    home.join("bridge.json")
}

pub fn settings_json_path(home: &Path) -> PathBuf {
    home.join("settings.json")
}

pub fn plugins_dir(home: &Path) -> PathBuf {
    home.join("plugins")
}

pub fn plugin_install_dir(home: &Path, plugin_id: &str) -> PathBuf {
    plugins_dir(home).join(plugin_id)
}

pub fn installed_plugins_index_path(home: &Path) -> PathBuf {
    plugins_dir(home).join("installed.json")
}

pub fn plugin_market_cache_path(home: &Path) -> PathBuf {
    plugins_dir(home).join("_cache").join("catalog.json")
}

pub fn plugin_configs_dir(home: &Path) -> PathBuf {
    home.join("plugin-configs")
}

pub fn plugin_config_path(home: &Path, plugin_id: &str) -> PathBuf {
    plugin_configs_dir(home).join(format!("{plugin_id}.json"))
}

#[derive(Debug, Clone)]
pub struct OfflineInboxEntry<'a> {
    pub text: &'a str,
    pub url: Option<&'a str>,
    pub source_app: Option<&'a str>,
    pub source_title: Option<&'a str>,
}

/// Safely append a Markdown item directly into `<vaultPath>/驾驶舱运行区/资讯收件箱/YYYY-MM-DD.md`
/// when Obsidian is not running. Never overwrites existing notes; creates folders as needed.
pub fn append_offline_inbox_markdown(
    vault_path: &Path,
    entry: &OfflineInboxEntry<'_>,
    now: DateTime<Local>,
) -> Result<PathBuf, String> {
    if !vault_path.exists() || !vault_path.is_dir() {
        return Err(format!(
            "configured vaultPath does not exist or is not a directory: {}",
            vault_path.display()
        ));
    }

    let inbox_dir = vault_path.join("驾驶舱运行区").join("资讯收件箱");
    fs::create_dir_all(&inbox_dir).map_err(|e| format!("failed to create inbox directory: {e}"))?;

    let filename = format!("{}.md", now.format("%Y-%m-%d"));
    let target_file = inbox_dir.join(&filename);
    let needs_header = !target_file.exists()
        || fs::metadata(&target_file)
            .map(|m| m.len() == 0)
            .unwrap_or(true);

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target_file)
        .map_err(|e| format!("failed to open inbox markdown file: {e}"))?;

    if needs_header {
        writeln!(file, "# 资讯收件箱 ({})\n", now.format("%Y-%m-%d"))
            .map_err(|e| format!("failed to write markdown header: {e}"))?;
    }

    let time_str = now.format("%H:%M:%S");
    let source_meta = match (entry.source_app, entry.source_title) {
        (Some(app), Some(title)) if !title.trim().is_empty() => format!(" · `{app}` · {title}"),
        (Some(app), _) if !app.trim().is_empty() => format!(" · `{app}`"),
        _ => String::new(),
    };

    writeln!(file, "## {time_str}{source_meta}\n")
        .map_err(|e| format!("failed to write entry heading: {e}"))?;
    if let Some(u) = entry.url.filter(|s| !s.trim().is_empty()) {
        writeln!(file, "- 链接: {u}").map_err(|e| format!("failed to write url: {e}"))?;
    }
    let clean_text = entry.text.trim();
    if !clean_text.is_empty() {
        writeln!(file, "\n{clean_text}\n").map_err(|e| format!("failed to write body: {e}"))?;
    }
    writeln!(file, "---\n").map_err(|e| format!("failed to write divider: {e}"))?;

    Ok(target_file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn offline_inbox_creates_and_appends_without_overwriting() {
        let dir = TempDir::new().unwrap();
        let now = Local::now();

        let p1 = append_offline_inbox_markdown(
            dir.path(),
            &OfflineInboxEntry {
                text: "第一条离线灵感",
                url: Some("https://example.com/1"),
                source_app: Some("chrome.exe"),
                source_title: Some("Example Page"),
            },
            now,
        )
        .unwrap();

        let p2 = append_offline_inbox_markdown(
            dir.path(),
            &OfflineInboxEntry {
                text: "第二条离线摘录",
                url: None,
                source_app: Some("notepad.exe"),
                source_title: None,
            },
            now,
        )
        .unwrap();

        assert_eq!(p1, p2);
        let content = fs::read_to_string(&p1).unwrap();
        assert!(content.contains("第一条离线灵感"));
        assert!(content.contains("https://example.com/1"));
        assert!(content.contains("第二条离线摘录"));
        assert_eq!(content.matches("# 资讯收件箱").count(), 1);
    }
}
