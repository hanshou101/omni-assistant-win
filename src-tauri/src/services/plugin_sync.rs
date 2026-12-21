use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::core::settings::ObsidianPluginSourceConfig;

pub const OBSIDIAN_PLUGIN_ID: &str = "omni-assistant";
const REQUIRED_PLUGIN_FILES: &[&str] = &["manifest.json", "main.js", "styles.css"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianVaultInfo {
    pub name: String,
    pub path: String,
    pub open: bool,
    pub plugin_installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_version: Option<String>,
    pub plugin_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncResult {
    pub ok: bool,
    pub vault_path: String,
    pub plugin_dir: String,
    pub version: String,
    pub enabled_in_community_plugins: bool,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct ObsidianDesktopConfig {
    #[serde(default)]
    vaults: std::collections::HashMap<String, ObsidianVaultRecord>,
}

#[derive(Debug, Deserialize)]
struct ObsidianVaultRecord {
    path: String,
    #[serde(default)]
    ts: u64,
    #[serde(default)]
    open: bool,
}

#[derive(Debug, Deserialize)]
struct PluginManifest {
    id: String,
    version: String,
}

fn default_obsidian_config_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        dirs::config_dir().map(|d| d.join("obsidian").join("obsidian.json"))
    }
    #[cfg(target_os = "macos")]
    {
        dirs::data_dir().map(|d| d.join("obsidian").join("obsidian.json"))
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        dirs::config_dir().map(|d| d.join("obsidian").join("obsidian.json"))
    }
}

pub fn inspect_vault_dir(vault_path: &Path, open: bool) -> ObsidianVaultInfo {
    let name = vault_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Obsidian Vault")
        .to_string();
    let plugin_dir = vault_path
        .join(".obsidian")
        .join("plugins")
        .join(OBSIDIAN_PLUGIN_ID);
    let manifest_path = plugin_dir.join("manifest.json");
    let main_js_path = plugin_dir.join("main.js");

    let plugin_version = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<PluginManifest>(&raw).ok())
        .filter(|m| m.id == OBSIDIAN_PLUGIN_ID)
        .map(|m| m.version);
    let plugin_installed = plugin_version.is_some() && main_js_path.exists();

    let community_path = vault_path.join(".obsidian").join("community-plugins.json");
    let plugin_enabled = fs::read_to_string(&community_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .map(|list| list.iter().any(|id| id == OBSIDIAN_PLUGIN_ID))
        .unwrap_or(false);

    ObsidianVaultInfo {
        name,
        path: vault_path.to_string_lossy().into_owned(),
        open,
        plugin_installed,
        plugin_version,
        plugin_enabled,
    }
}

/// Automatically discover local Obsidian Vaults from Obsidian's official desktop registry
/// (`%APPDATA%\obsidian\obsidian.json` on Windows) plus any extra known Vault paths (from
/// `settings.json` or live `bridge.json`).
pub fn discover_obsidian_vaults(extra_vault_paths: &[Option<String>]) -> Vec<ObsidianVaultInfo> {
    discover_obsidian_vaults_with_config(
        default_obsidian_config_path().as_deref(),
        extra_vault_paths,
    )
}

pub fn discover_obsidian_vaults_with_config(
    obsidian_json_path: Option<&Path>,
    extra_vault_paths: &[Option<String>],
) -> Vec<ObsidianVaultInfo> {
    let mut entries: Vec<(u64, bool, PathBuf)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Some(cfg_path) = obsidian_json_path {
        if let Ok(raw) = fs::read_to_string(cfg_path) {
            if let Ok(parsed) = serde_json::from_str::<ObsidianDesktopConfig>(&raw) {
                for rec in parsed.vaults.into_values() {
                    let p = PathBuf::from(rec.path.trim());
                    if p.exists() && p.is_dir() {
                        let key = p.to_string_lossy().to_ascii_lowercase();
                        if seen.insert(key) {
                            entries.push((rec.ts, rec.open, p));
                        }
                    }
                }
            }
        }
    }

    for extra in extra_vault_paths.iter().flatten() {
        let trimmed = extra.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if p.exists() && p.is_dir() {
            let key = p.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                entries.push((u64::MAX, true, p));
            }
        }
    }

    // Open vaults first, then most recently touched
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    entries
        .into_iter()
        .map(|(_, open, path)| inspect_vault_dir(&path, open))
        .collect()
}

/// Safely ensure `"omni-assistant"` is present in `<vault>/.obsidian/community-plugins.json`
/// without overwriting or re-ordering any of the user's existing enabled plugins.
pub fn enable_plugin_in_community_json(vault_path: &Path) -> Result<bool, String> {
    let obsidian_dir = vault_path.join(".obsidian");
    fs::create_dir_all(&obsidian_dir).map_err(|e| format!("无法创建 .obsidian 目录: {e}"))?;
    let cp_path = obsidian_dir.join("community-plugins.json");

    let mut plugins: Vec<String> = if cp_path.exists() {
        let raw = fs::read_to_string(&cp_path)
            .map_err(|e| format!("读取 community-plugins.json 失败: {e}"))?;
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        Vec::new()
    };

    if !plugins.iter().any(|p| p == OBSIDIAN_PLUGIN_ID) {
        plugins.push(OBSIDIAN_PLUGIN_ID.to_string());
        let json = serde_json::to_string_pretty(&plugins)
            .map_err(|e| format!("序列化 community-plugins.json 失败: {e}"))?;
        fs::write(&cp_path, format!("{json}\n"))
            .map_err(|e| format!("写入 community-plugins.json 失败: {e}"))?;
    }
    Ok(true)
}

fn validate_plugin_bundle(manifest_bytes: &[u8], main_js_bytes: &[u8]) -> Result<String, String> {
    let manifest: PluginManifest = serde_json::from_slice(manifest_bytes)
        .map_err(|e| format!("插件 manifest.json 格式无效: {e}"))?;
    if manifest.id != OBSIDIAN_PLUGIN_ID {
        return Err(format!(
            "manifest.json 的 id 为「{}」，期望「{OBSIDIAN_PLUGIN_ID}」",
            manifest.id
        ));
    }
    if manifest.version.trim().is_empty() {
        return Err("manifest.json 缺少 version 字段".to_string());
    }
    if main_js_bytes.is_empty() {
        return Err("插件 main.js 为空，已取消写入".to_string());
    }
    Ok(manifest.version)
}

/// Resolve a target Vault root even if the user pasted `<Vault>/.obsidian/plugins/omni-assistant`
/// or `<Vault>/.obsidian/plugins` directly.
pub fn normalize_vault_root(input: &Path) -> PathBuf {
    if input.file_name().and_then(|s| s.to_str()) == Some(OBSIDIAN_PLUGIN_ID) {
        if let Some(plugins_dir) = input.parent() {
            if plugins_dir.file_name().and_then(|s| s.to_str()) == Some("plugins") {
                if let Some(obs_dir) = plugins_dir.parent() {
                    if obs_dir.file_name().and_then(|s| s.to_str()) == Some(".obsidian") {
                        if let Some(vault_root) = obs_dir.parent() {
                            return vault_root.to_path_buf();
                        }
                    }
                }
            }
        }
    }
    if input.file_name().and_then(|s| s.to_str()) == Some("plugins") {
        if let Some(obs_dir) = input.parent() {
            if obs_dir.file_name().and_then(|s| s.to_str()) == Some(".obsidian") {
                if let Some(vault_root) = obs_dir.parent() {
                    return vault_root.to_path_buf();
                }
            }
        }
    }
    input.to_path_buf()
}

/// Install or update the `omni-assistant` Obsidian plugin into `vault_path` from either:
/// - `kind == "local_dir"`: a local directory containing `manifest.json`, `main.js`, `styles.css`
/// - `kind == "remote_base_url"`: an HTTP(S) base URL serving those 3 files (optional Bearer token)
pub async fn sync_obsidian_plugin(
    vault_input: &Path,
    source: &ObsidianPluginSourceConfig,
) -> Result<PluginSyncResult, String> {
    let vault_root = normalize_vault_root(vault_input);
    if !vault_root.exists() || !vault_root.is_dir() {
        return Err(format!(
            "目标 Obsidian 仓库目录不存在: {}",
            vault_root.display()
        ));
    }

    let loc = source.location.trim();
    if loc.is_empty() {
        return Err("请先填写插件来源目录或远程 URL".to_string());
    }

    let (manifest_bytes, main_js_bytes, styles_bytes) = match source.kind.trim() {
        "local_dir" => {
            let src_dir = PathBuf::from(loc);
            if !src_dir.exists() || !src_dir.is_dir() {
                return Err(format!("本地插件源目录不存在: {}", src_dir.display()));
            }
            let manifest = fs::read(src_dir.join("manifest.json"))
                .map_err(|e| format!("源目录缺少 manifest.json: {e}"))?;
            let main_js = fs::read(src_dir.join("main.js"))
                .map_err(|e| format!("源目录缺少 main.js: {e}"))?;
            let styles = fs::read(src_dir.join("styles.css")).unwrap_or_default();
            (manifest, main_js, styles)
        }
        "remote_base_url" => {
            let base = loc.trim_end_matches('/');
            if !base.starts_with("https://") && !base.starts_with("http://") {
                return Err("远程插件源必须以 https:// 或 http:// 开头".to_string());
            }
            let client = reqwest::Client::builder()
                .user_agent("OmniAssistant-PluginSync")
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(45))
                .build()
                .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))?;

            let mut fetched: Vec<Vec<u8>> = Vec::with_capacity(REQUIRED_PLUGIN_FILES.len());
            for file in REQUIRED_PLUGIN_FILES {
                let url = format!("{base}/{file}");
                let mut req = client.get(&url);
                if let Some(tok) = source
                    .auth_token
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    req = req.bearer_auth(tok);
                }
                let resp = req
                    .send()
                    .await
                    .map_err(|e| format!("拉取远程 {file} 失败: {e}"))?;
                if !resp.status().is_success() {
                    return Err(format!(
                        "拉取远程 {file} 失败（HTTP {}，私有仓请检查 Token）",
                        resp.status()
                    ));
                }
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| format!("读取远程 {file} 内容失败: {e}"))?
                    .to_vec();
                fetched.push(bytes);
            }
            (fetched.remove(0), fetched.remove(0), fetched.remove(0))
        }
        other => {
            return Err(format!("不支持的插件源类型: {other}"));
        }
    };

    let version = validate_plugin_bundle(&manifest_bytes, &main_js_bytes)?;

    let plugin_dir = vault_root
        .join(".obsidian")
        .join("plugins")
        .join(OBSIDIAN_PLUGIN_ID);
    fs::create_dir_all(&plugin_dir).map_err(|e| format!("创建插件目录失败: {e}"))?;

    fs::write(plugin_dir.join("manifest.json"), &manifest_bytes)
        .map_err(|e| format!("写入 manifest.json 失败: {e}"))?;
    fs::write(plugin_dir.join("main.js"), &main_js_bytes)
        .map_err(|e| format!("写入 main.js 失败: {e}"))?;
    if !styles_bytes.is_empty() {
        fs::write(plugin_dir.join("styles.css"), &styles_bytes)
            .map_err(|e| format!("写入 styles.css 失败: {e}"))?;
    }

    let enabled = enable_plugin_in_community_json(&vault_root)?;

    Ok(PluginSyncResult {
        ok: true,
        vault_path: vault_root.to_string_lossy().into_owned(),
        plugin_dir: plugin_dir.to_string_lossy().into_owned(),
        version: version.clone(),
        enabled_in_community_plugins: enabled,
        message: format!(
            "已将万能助手 Obsidian 插件 v{version} 同步至目标 Vault 并自动启用（如 Obsidian 已打开，重载一次插件即刻生效）"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_vaults_from_obsidian_json_and_reads_plugin_state() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_a = tmp.path().join("VaultA");
        let vault_b = tmp.path().join("VaultB");
        fs::create_dir_all(vault_a.join(".obsidian/plugins/omni-assistant")).unwrap();
        fs::create_dir_all(vault_b.join(".obsidian")).unwrap();

        fs::write(
            vault_a.join(".obsidian/plugins/omni-assistant/manifest.json"),
            r#"{"id":"omni-assistant","version":"0.1.2"}"#,
        )
        .unwrap();
        fs::write(
            vault_a.join(".obsidian/plugins/omni-assistant/main.js"),
            "console.log('ok');",
        )
        .unwrap();
        fs::write(
            vault_a.join(".obsidian/community-plugins.json"),
            r#"["life-cockpit","omni-assistant"]"#,
        )
        .unwrap();

        let obs_json = tmp.path().join("obsidian.json");
        let cfg = serde_json::json!({
            "vaults": {
                "a": { "path": vault_a.to_string_lossy(), "ts": 100, "open": true },
                "b": { "path": vault_b.to_string_lossy(), "ts": 200, "open": false }
            }
        });
        fs::write(&obs_json, cfg.to_string()).unwrap();

        let vaults = discover_obsidian_vaults_with_config(Some(&obs_json), &[]);
        assert_eq!(vaults.len(), 2);
        // Open vault comes first
        assert_eq!(vaults[0].name, "VaultA");
        assert!(vaults[0].plugin_installed);
        assert!(vaults[0].plugin_enabled);
        assert_eq!(vaults[0].plugin_version.as_deref(), Some("0.1.2"));

        assert_eq!(vaults[1].name, "VaultB");
        assert!(!vaults[1].plugin_installed);
        assert!(!vaults[1].plugin_enabled);
    }

    #[tokio::test]
    async fn syncs_from_local_dir_and_preserves_existing_community_plugins() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("dist_omni");
        let vault = tmp.path().join("MyVault");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(vault.join(".obsidian")).unwrap();

        fs::write(
            vault.join(".obsidian/community-plugins.json"),
            r#"["life-cockpit","bu-er-guo"]"#,
        )
        .unwrap();
        fs::write(
            src.join("manifest.json"),
            r#"{"id":"omni-assistant","name":"万能助手","version":"0.1.2"}"#,
        )
        .unwrap();
        fs::write(src.join("main.js"), r#""use strict"; module.exports = {};"#).unwrap();
        fs::write(src.join("styles.css"), ".oa-root { display: block; }").unwrap();

        let source = ObsidianPluginSourceConfig {
            kind: "local_dir".into(),
            location: src.to_string_lossy().into_owned(),
            auth_token: None,
            auto_sync_on_startup: false,
        };

        let res = sync_obsidian_plugin(&vault, &source).await.unwrap();
        assert!(res.ok);
        assert_eq!(res.version, "0.1.2");
        assert!(res.enabled_in_community_plugins);

        let cp: Vec<String> = serde_json::from_str(
            &fs::read_to_string(vault.join(".obsidian/community-plugins.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(cp, vec!["life-cockpit", "bu-er-guo", "omni-assistant"]);
        assert!(vault
            .join(".obsidian/plugins/omni-assistant/main.js")
            .exists());
    }

    #[test]
    fn normalizes_plugin_subpath_to_vault_root() {
        let p = PathBuf::from("/tmp/MyVault/.obsidian/plugins/omni-assistant");
        assert_eq!(normalize_vault_root(&p), PathBuf::from("/tmp/MyVault"));
        let p2 = PathBuf::from("/tmp/MyVault/.obsidian/plugins");
        assert_eq!(normalize_vault_root(&p2), PathBuf::from("/tmp/MyVault"));
    }
}
