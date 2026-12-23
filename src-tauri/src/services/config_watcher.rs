use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};

use crate::core::actions::{parse_and_validate_yaml, ActionsConfig, DEFAULT_ACTIONS_YAML};

pub fn ensure_default_actions_yaml(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create config dir: {e}"))?;
    }
    fs::write(path, DEFAULT_ACTIONS_YAML)
        .map_err(|e| format!("failed to write default actions.yaml: {e}"))
}

pub fn load_actions_from_disk(path: &Path) -> Result<ActionsConfig, String> {
    let raw =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let cleaned = raw.trim_start_matches('\u{feff}');
    parse_and_validate_yaml(cleaned).map_err(|e| format!("invalid {}: {e}", path.display()))
}

pub fn save_actions_to_disk(path: &Path, cfg: &ActionsConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create config dir: {e}"))?;
    }
    let yaml = serde_yaml_ng::to_string(cfg)
        .map_err(|e| format!("failed to serialize actions.yaml: {e}"))?;
    fs::write(path, yaml).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

pub struct ActionsWatcherHandle {
    _watcher: RecommendedWatcher,
}

/// Watch `actions.yaml` (via its parent directory so atomic editor renames are caught)
/// with 200ms debounce. Keeps the previous valid configuration if a user edit contains syntax errors.
pub fn spawn_actions_watcher<F, E>(
    actions_path: PathBuf,
    on_reload: F,
    on_error: E,
) -> Result<ActionsWatcherHandle, String>
where
    F: Fn(ActionsConfig) + Send + 'static,
    E: Fn(String) + Send + 'static,
{
    let watch_dir = actions_path
        .parent()
        .ok_or_else(|| "actions.yaml has no parent directory".to_string())?
        .to_path_buf();
    fs::create_dir_all(&watch_dir).map_err(|e| {
        format!(
            "failed to ensure watch directory {}: {e}",
            watch_dir.display()
        )
    })?;

    let target_name = actions_path
        .file_name()
        .map(|s| s.to_os_string())
        .ok_or_else(|| "actions.yaml has no filename".to_string())?;

    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = RecommendedWatcher::new(
        move |res| {
            let _ = tx.send(res);
        },
        Config::default(),
    )
    .map_err(|e| format!("failed to initialize file watcher: {e}"))?;

    watcher
        .watch(&watch_dir, RecursiveMode::NonRecursive)
        .map_err(|e| format!("failed to watch {}: {e}", watch_dir.display()))?;

    std::thread::Builder::new()
        .name("omni-actions-watcher".to_string())
        .spawn(move || {
            let debounce = Duration::from_millis(200);
            let mut pending_since: Option<Instant> = None;

            loop {
                let wait = pending_since
                    .map(|since| debounce.saturating_sub(since.elapsed()))
                    .unwrap_or(Duration::from_secs(60));

                match rx.recv_timeout(wait) {
                    Ok(Ok(event)) => {
                        let touches_target = event
                            .paths
                            .iter()
                            .any(|p| p.file_name().map(|n| n == target_name).unwrap_or(false));
                        if touches_target {
                            pending_since = Some(Instant::now());
                        }
                    }
                    Ok(Err(err)) => {
                        tracing::warn!("actions.yaml watcher error: {err}");
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Some(since) = pending_since {
                            if since.elapsed() >= debounce {
                                pending_since = None;
                                match load_actions_from_disk(&actions_path) {
                                    Ok(cfg) => on_reload(cfg),
                                    Err(err) => on_error(err),
                                }
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .map_err(|e| format!("failed to spawn watcher thread: {e}"))?;

    Ok(ActionsWatcherHandle { _watcher: watcher })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn ensure_default_writes_once_and_loads_valid_config() {
        let dir = TempDir::new().unwrap();
        let yaml_path = dir.path().join("actions.yaml");
        ensure_default_actions_yaml(&yaml_path).unwrap();
        assert!(yaml_path.exists());

        let cfg = load_actions_from_disk(&yaml_path).unwrap();
        assert_eq!(cfg.version, 1);
        assert!(!cfg.actions.is_empty());

        // Calling again must not overwrite custom content
        let custom = DEFAULT_ACTIONS_YAML.replace("longRightClickMs: 260", "longRightClickMs: 320");
        fs::write(&yaml_path, custom).unwrap();
        ensure_default_actions_yaml(&yaml_path).unwrap();
        let reloaded = load_actions_from_disk(&yaml_path).unwrap();
        assert_eq!(reloaded.settings.long_right_click_ms, 320);

        // UTF-8 BOM from Windows editors / PowerShell must parse cleanly
        let with_bom = format!("\u{feff}{}", DEFAULT_ACTIONS_YAML);
        fs::write(&yaml_path, with_bom).unwrap();
        let bom_loaded = load_actions_from_disk(&yaml_path).unwrap();
        assert_eq!(bom_loaded.version, 1);
    }
}
