use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::core::paths::{
    installed_plugins_index_path, plugin_config_path, plugin_configs_dir, plugin_install_dir,
    plugin_market_cache_path, plugins_dir,
};
use crate::services::updater::{is_newer_version, CURRENT_VERSION};

pub const OFFICIAL_PLUGIN_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/hanshou101/omni-assistant-win/main/registry/plugins.json";
pub const REMOTE_HANDOFF_PLUGIN_ID: &str = "remote-handoff-alert";

/// Embedded official marketplace snapshot used strictly as an offline / first-run fallback
/// (still SHA-256 verified against the catalog digest during installation).
pub const EMBEDDED_OFFICIAL_CATALOG_JSON: &str = include_str!("../../../registry/plugins.json");
const EMBEDDED_REMOTE_HANDOFF_MANIFEST_JSON: &str =
    include_str!("../../../registry/plugins/remote-handoff-alert/manifest.json");
const EMBEDDED_REMOTE_HANDOFF_SCHEMA_JSON: &str =
    include_str!("../../../registry/plugins/remote-handoff-alert/schema.json");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalogEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub runtime_kind: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub min_app_version: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub manifest_url: String,
    pub manifest_sha256: String,
    pub schema_url: String,
    pub schema_sha256: String,
    pub package_sha256: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub is_official: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalogDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub plugins: Vec<PluginCatalogEntry>,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub runtime_kind: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub description: String,
    pub enabled: bool,
    pub installed_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub source_url: String,
    pub package_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct InstalledPluginsIndex {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(default)]
    plugins: Vec<InstalledPluginRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalogFetchResult {
    pub catalog: Vec<PluginCatalogEntry>,
    pub catalog_source_note: String,
    pub warnings: Vec<String>,
    pub last_refreshed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginView {
    pub id: String,
    pub name: String,
    pub version: String,
    pub runtime_kind: String,
    pub icon: String,
    pub description: String,
    pub enabled: bool,
    pub installed_at: String,
    pub updated_at: String,
    pub source_url: String,
    pub package_sha256: String,
    pub has_update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    pub manifest: Value,
    pub schema: Value,
    /// Frontend-safe sanitized config (secrets stripped & replaced by boolean flags).
    pub config: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceConnectionState {
    pub source_id: String,
    pub source_name: String,
    pub mode: String,
    pub connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_event_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PluginRuntimeStatus {
    pub running: bool,
    pub dnd_enabled: bool,
    pub active_sources: usize,
    pub connected_sources: usize,
    pub pending_alerts: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_event_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default)]
    pub source_states: Vec<SourceConnectionState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarketState {
    pub catalog: Vec<PluginCatalogEntry>,
    pub installed: Vec<InstalledPluginView>,
    pub custom_sources: Vec<String>,
    pub catalog_source_note: String,
    pub warnings: Vec<String>,
    pub last_refreshed_at: String,
    pub handoff_runtime: PluginRuntimeStatus,
}

pub fn validate_plugin_id(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.len() < 2 || trimmed.len() > 64 {
        return Err(format!("无效插件 ID 长度: {trimmed}"));
    }
    let bytes = trimmed.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return Err(format!("插件 ID 必须以小写字母或数字开头: {trimmed}"));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
    {
        return Err(format!(
            "插件 ID 仅允许小写字母、数字、连字符和下划线: {trimmed}"
        ));
    }
    Ok(())
}

pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn compute_package_sha256(manifest_bytes: &[u8], schema_bytes: &[u8]) -> String {
    let m_sha = compute_sha256_hex(manifest_bytes);
    let s_sha = compute_sha256_hex(schema_bytes);
    compute_sha256_hex(format!("{m_sha}:{s_sha}").as_bytes())
}

pub fn normalize_custom_market_sources(raw: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let valid_scheme = lower.starts_with("https://")
            || lower.starts_with("http://")
            || lower.starts_with("file://");
        if !valid_scheme {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn build_market_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("OmniAssistant/{CURRENT_VERSION}"))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("初始化插件市场 HTTP 客户端失败: {e}"))
}

async fn fetch_resource_bytes(client: &reqwest::Client, raw_url: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw_url.trim();
    if let Some(file_path_raw) = trimmed.strip_prefix("file://") {
        let parsed =
            url::Url::parse(trimmed).map_err(|e| format!("无效本地文件 URL ({trimmed}): {e}"))?;
        let path = parsed
            .to_file_path()
            .unwrap_or_else(|_| PathBuf::from(file_path_raw));
        return fs::read(&path)
            .map_err(|e| format!("读取本地市场文件失败 ({}): {e}", path.display()));
    }

    let resp = client
        .get(trimmed)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("请求 {trimmed} 失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("请求 {trimmed} 返回状态 {}", resp.status()));
    }
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("读取响应内容失败 ({trimmed}): {e}"))
}

pub fn parse_embedded_official_catalog() -> Vec<PluginCatalogEntry> {
    let mut doc: PluginCatalogDocument = serde_json::from_str(EMBEDDED_OFFICIAL_CATALOG_JSON)
        .unwrap_or(PluginCatalogDocument {
            schema_version: 1,
            updated_at: String::new(),
            plugins: Vec::new(),
        });
    for p in &mut doc.plugins {
        p.source_url = OFFICIAL_PLUGIN_REGISTRY_URL.to_string();
        p.is_official = true;
    }
    doc.plugins
}

fn read_cached_catalog(home_dir: &Path) -> Option<PluginCatalogDocument> {
    let path = plugin_market_cache_path(home_dir);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<PluginCatalogDocument>(raw.trim_start_matches('\u{feff}')).ok()
}

fn write_cached_catalog(home_dir: &Path, plugins: &[PluginCatalogEntry]) {
    let path = plugin_market_cache_path(home_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let doc = PluginCatalogDocument {
        schema_version: 1,
        updated_at: Utc::now().to_rfc3339(),
        plugins: plugins.to_vec(),
    };
    if let Ok(json_str) = serde_json::to_string_pretty(&doc) {
        let _ = fs::write(path, json_str);
    }
}

/// Fetch marketplace catalog from the official registry URL + any user-configured extra sources.
/// Falls back cleanly to local cache, then embedded official catalog when offline.
pub async fn fetch_marketplace_catalog(
    home_dir: &Path,
    custom_sources: &[String],
    allow_network: bool,
) -> PluginCatalogFetchResult {
    let now = Utc::now().to_rfc3339();
    let mut warnings = Vec::new();
    let mut merged: Vec<PluginCatalogEntry> = Vec::new();
    let mut seen_ids: HashMap<String, usize> = HashMap::new();
    let mut official_online_ok = false;

    let merge_entries = |entries: Vec<PluginCatalogEntry>,
                         target: &mut Vec<PluginCatalogEntry>,
                         seen: &mut HashMap<String, usize>| {
        for entry in entries {
            if validate_plugin_id(&entry.id).is_err() {
                continue;
            }
            if let Some(&idx) = seen.get(&entry.id) {
                if is_newer_version(&target[idx].version, &entry.version) {
                    target[idx] = entry;
                }
            } else {
                let idx = target.len();
                seen.insert(entry.id.clone(), idx);
                target.push(entry);
            }
        }
    };

    if allow_network {
        if let Ok(client) = build_market_http_client() {
            match fetch_resource_bytes(&client, OFFICIAL_PLUGIN_REGISTRY_URL).await {
                Ok(bytes) => match serde_json::from_slice::<PluginCatalogDocument>(&bytes) {
                    Ok(mut doc) if !doc.plugins.is_empty() => {
                        for p in &mut doc.plugins {
                            p.source_url = OFFICIAL_PLUGIN_REGISTRY_URL.to_string();
                            p.is_official = true;
                        }
                        merge_entries(doc.plugins, &mut merged, &mut seen_ids);
                        official_online_ok = true;
                    }
                    Ok(_) => {
                        warnings.push("官方在线市场清单为空，已回退本地快照".to_string());
                    }
                    Err(e) => {
                        warnings.push(format!("解析官方在线市场清单失败（已回退本地快照）: {e}"));
                    }
                },
                Err(e) => {
                    warnings.push(format!(
                        "官方在线市场暂不可达（已使用本地缓存/内置快照）: {e}"
                    ));
                }
            }

            for src in normalize_custom_market_sources(custom_sources) {
                match fetch_resource_bytes(&client, &src).await {
                    Ok(bytes) => match serde_json::from_slice::<PluginCatalogDocument>(&bytes) {
                        Ok(mut doc) => {
                            for p in &mut doc.plugins {
                                p.source_url = src.clone();
                                p.is_official = false;
                            }
                            merge_entries(doc.plugins, &mut merged, &mut seen_ids);
                        }
                        Err(e) => warnings.push(format!("解析自定义市场源 {src} 失败: {e}")),
                    },
                    Err(e) => warnings.push(format!("拉取自定义市场源 {src} 失败: {e}")),
                }
            }
        }
    }

    let catalog_source_note = if official_online_ok {
        write_cached_catalog(home_dir, &merged);
        if custom_sources.is_empty() {
            "官方在线市场（实时）".to_string()
        } else {
            format!("官方在线市场 + {} 个自定义源", custom_sources.len())
        }
    } else if let Some(cached) = read_cached_catalog(home_dir) {
        if !cached.plugins.is_empty() {
            merge_entries(cached.plugins, &mut merged, &mut seen_ids);
        }
        merge_entries(
            parse_embedded_official_catalog(),
            &mut merged,
            &mut seen_ids,
        );
        "本地离线缓存＋内置官方快照".to_string()
    } else {
        merge_entries(
            parse_embedded_official_catalog(),
            &mut merged,
            &mut seen_ids,
        );
        "内置官方快照（离线可用）".to_string()
    };

    PluginCatalogFetchResult {
        catalog: merged,
        catalog_source_note,
        warnings,
        last_refreshed_at: now,
    }
}

pub fn load_installed_plugins(home_dir: &Path) -> Vec<InstalledPluginRecord> {
    let path = installed_plugins_index_path(home_dir);
    if !path.exists() {
        return Vec::new();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(idx) = serde_json::from_str::<InstalledPluginsIndex>(raw.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    idx.plugins
        .into_iter()
        .filter(|rec| {
            validate_plugin_id(&rec.id).is_ok() && plugin_install_dir(home_dir, &rec.id).is_dir()
        })
        .collect()
}

fn save_installed_plugins(home_dir: &Path, list: &[InstalledPluginRecord]) -> Result<(), String> {
    let dir = plugins_dir(home_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建插件目录失败: {e}"))?;
    let idx = InstalledPluginsIndex {
        schema_version: 1,
        plugins: list.to_vec(),
    };
    let json_str =
        serde_json::to_string_pretty(&idx).map_err(|e| format!("序列化已安装插件清单失败: {e}"))?;
    fs::write(installed_plugins_index_path(home_dir), json_str)
        .map_err(|e| format!("写入已安装插件清单失败: {e}"))
}

fn embedded_official_plugin_files(plugin_id: &str) -> Option<(&'static [u8], &'static [u8])> {
    if plugin_id == REMOTE_HANDOFF_PLUGIN_ID {
        Some((
            EMBEDDED_REMOTE_HANDOFF_MANIFEST_JSON.as_bytes(),
            EMBEDDED_REMOTE_HANDOFF_SCHEMA_JSON.as_bytes(),
        ))
    } else {
        None
    }
}

/// Download (or use embedded verified fallback for official offline mode), strictly verify SHA-256
/// for `manifest.json`, `schema.json`, and composite `packageSha256`, and install atomically into
/// `%LOCALAPPDATA%\OmniAssistant\plugins\<plugin-id>\`.
pub async fn install_or_update_plugin(
    home_dir: &Path,
    entry: &PluginCatalogEntry,
) -> Result<InstalledPluginRecord, String> {
    validate_plugin_id(&entry.id)?;

    let client = build_market_http_client()?;
    let (manifest_bytes, schema_bytes) = match (
        fetch_resource_bytes(&client, &entry.manifest_url).await,
        fetch_resource_bytes(&client, &entry.schema_url).await,
    ) {
        (Ok(m), Ok(s)) => (m, s),
        (m_res, s_res) => {
            if entry.is_official {
                if let Some((em, es)) = embedded_official_plugin_files(&entry.id) {
                    (em.to_vec(), es.to_vec())
                } else {
                    let err = m_res
                        .err()
                        .or_else(|| s_res.err())
                        .unwrap_or_else(|| "下载插件包失败".into());
                    return Err(err);
                }
            } else {
                let err = m_res
                    .err()
                    .or_else(|| s_res.err())
                    .unwrap_or_else(|| "下载插件包失败".into());
                return Err(err);
            }
        }
    };

    // Strict SHA-256 verification before writing a single byte to disk
    let actual_manifest_sha = compute_sha256_hex(&manifest_bytes);
    let expected_manifest_sha = entry.manifest_sha256.trim().to_ascii_lowercase();
    if actual_manifest_sha != expected_manifest_sha {
        return Err(format!(
            "插件 {} 的 manifest.json SHA256 校验失败（期望 {}，实测 {}），已拒绝安装",
            entry.id,
            &expected_manifest_sha[..expected_manifest_sha.len().min(12)],
            &actual_manifest_sha[..actual_manifest_sha.len().min(12)]
        ));
    }

    let actual_schema_sha = compute_sha256_hex(&schema_bytes);
    let expected_schema_sha = entry.schema_sha256.trim().to_ascii_lowercase();
    if actual_schema_sha != expected_schema_sha {
        return Err(format!(
            "插件 {} 的 schema.json SHA256 校验失败（期望 {}，实测 {}），已拒绝安装",
            entry.id,
            &expected_schema_sha[..expected_schema_sha.len().min(12)],
            &actual_schema_sha[..actual_schema_sha.len().min(12)]
        ));
    }

    let actual_pkg_sha = compute_package_sha256(&manifest_bytes, &schema_bytes);
    let expected_pkg_sha = entry.package_sha256.trim().to_ascii_lowercase();
    if actual_pkg_sha != expected_pkg_sha {
        return Err(format!(
            "插件 {} 的组合包 SHA256 校验失败（期望 {}，实测 {}），已拒绝安装",
            entry.id,
            &expected_pkg_sha[..expected_pkg_sha.len().min(12)],
            &actual_pkg_sha[..actual_pkg_sha.len().min(12)]
        ));
    }

    // Ensure valid JSON documents
    let manifest_val: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("manifest.json 格式无效: {e}"))?;
    let schema_val: Value =
        serde_json::from_slice(&schema_bytes).map_err(|e| format!("schema.json 格式无效: {e}"))?;

    let target_dir = plugin_install_dir(home_dir, &entry.id);
    fs::create_dir_all(&target_dir).map_err(|e| format!("创建插件安装目录失败: {e}"))?;
    fs::write(target_dir.join("manifest.json"), &manifest_bytes)
        .map_err(|e| format!("写入 manifest.json 失败: {e}"))?;
    fs::write(target_dir.join("schema.json"), &schema_bytes)
        .map_err(|e| format!("写入 schema.json 失败: {e}"))?;

    let now = Utc::now().to_rfc3339();
    let mut installed = load_installed_plugins(home_dir);
    let existing = installed.iter().find(|r| r.id == entry.id).cloned();

    let record = InstalledPluginRecord {
        id: entry.id.clone(),
        name: manifest_val
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&entry.name)
            .to_string(),
        version: manifest_val
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or(&entry.version)
            .to_string(),
        runtime_kind: manifest_val
            .get("runtimeKind")
            .and_then(|v| v.as_str())
            .unwrap_or(&entry.runtime_kind)
            .to_string(),
        icon: manifest_val
            .get("icon")
            .and_then(|v| v.as_str())
            .unwrap_or(&entry.icon)
            .to_string(),
        description: manifest_val
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or(&entry.description)
            .to_string(),
        enabled: existing.as_ref().map(|r| r.enabled).unwrap_or(true),
        installed_at: existing
            .as_ref()
            .map(|r| r.installed_at.clone())
            .unwrap_or_else(|| now.clone()),
        updated_at: now,
        source_url: entry.source_url.clone(),
        package_sha256: actual_pkg_sha,
    };

    let install_meta_str =
        serde_json::to_string_pretty(&record).map_err(|e| format!("序列化安装元数据失败: {e}"))?;
    fs::write(target_dir.join("install.json"), install_meta_str)
        .map_err(|e| format!("写入 install.json 失败: {e}"))?;

    if let Some(pos) = installed.iter().position(|r| r.id == entry.id) {
        installed[pos] = record.clone();
    } else {
        installed.push(record.clone());
    }
    save_installed_plugins(home_dir, &installed)?;

    // Initialize default config from schema.json if no config exists yet (never overwrite existing config!)
    let cfg_path = plugin_config_path(home_dir, &entry.id);
    if !cfg_path.exists() {
        let default_cfg = default_config_from_schema(&schema_val);
        let _ = write_plugin_config_raw(home_dir, &entry.id, &default_cfg);
    }

    Ok(record)
}

pub fn set_plugin_enabled(
    home_dir: &Path,
    plugin_id: &str,
    enabled: bool,
) -> Result<InstalledPluginRecord, String> {
    validate_plugin_id(plugin_id)?;
    let mut installed = load_installed_plugins(home_dir);
    let pos = installed
        .iter()
        .position(|r| r.id == plugin_id)
        .ok_or_else(|| format!("插件 {plugin_id} 尚未安装"))?;
    installed[pos].enabled = enabled;
    installed[pos].updated_at = Utc::now().to_rfc3339();
    let updated = installed[pos].clone();
    save_installed_plugins(home_dir, &installed)?;
    let meta_path = plugin_install_dir(home_dir, plugin_id).join("install.json");
    if let Ok(s) = serde_json::to_string_pretty(&updated) {
        let _ = fs::write(meta_path, s);
    }
    Ok(updated)
}

pub fn uninstall_plugin(home_dir: &Path, plugin_id: &str, keep_config: bool) -> Result<(), String> {
    validate_plugin_id(plugin_id)?;
    let mut installed = load_installed_plugins(home_dir);
    installed.retain(|r| r.id != plugin_id);
    save_installed_plugins(home_dir, &installed)?;

    let install_dir = plugin_install_dir(home_dir, plugin_id);
    if install_dir.exists() {
        fs::remove_dir_all(&install_dir)
            .map_err(|e| format!("清理插件目录失败 ({}): {e}", install_dir.display()))?;
    }
    if !keep_config {
        let cfg_path = plugin_config_path(home_dir, plugin_id);
        if cfg_path.exists() {
            fs::remove_file(&cfg_path)
                .map_err(|e| format!("删除插件配置文件失败 ({}): {e}", cfg_path.display()))?;
        }
    }
    Ok(())
}

pub fn default_config_from_schema(schema: &Value) -> Value {
    let mut map = serde_json::Map::new();
    if let Some(fields) = schema.get("fields").and_then(|v| v.as_array()) {
        for field in fields {
            let Some(key) = field.get("key").and_then(|v| v.as_str()) else {
                continue;
            };
            let def = field.get("default").cloned().unwrap_or(Value::Null);
            map.insert(key.to_string(), def);
        }
    }
    Value::Object(map)
}

pub fn load_plugin_manifest(home_dir: &Path, plugin_id: &str) -> Value {
    let path = plugin_install_dir(home_dir, plugin_id).join("manifest.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_else(|| json!({}))
}

pub fn load_plugin_schema(home_dir: &Path, plugin_id: &str) -> Value {
    let path = plugin_install_dir(home_dir, plugin_id).join("schema.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_else(|| json!({ "schemaVersion": 1, "fields": [] }))
}

pub fn load_plugin_config_raw(home_dir: &Path, plugin_id: &str) -> Value {
    let schema = load_plugin_schema(home_dir, plugin_id);
    let mut base = default_config_from_schema(&schema);
    let path = plugin_config_path(home_dir, plugin_id);
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(Value::Object(parsed)) =
            serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
        {
            if let Some(base_map) = base.as_object_mut() {
                for (k, v) in parsed {
                    base_map.insert(k, v);
                }
            }
        }
    }
    base
}

pub fn write_plugin_config_raw(
    home_dir: &Path,
    plugin_id: &str,
    config: &Value,
) -> Result<(), String> {
    validate_plugin_id(plugin_id)?;
    let dir = plugin_configs_dir(home_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建插件配置目录失败: {e}"))?;
    let json_str =
        serde_json::to_string_pretty(config).map_err(|e| format!("序列化插件配置失败: {e}"))?;
    fs::write(plugin_config_path(home_dir, plugin_id), json_str)
        .map_err(|e| format!("写入插件配置失败: {e}"))
}

fn secret_field_keys_from_schema(schema: &Value) -> HashSet<String> {
    let mut keys = HashSet::new();
    if let Some(fields) = schema.get("fields").and_then(|v| v.as_array()) {
        for f in fields {
            if f.get("type").and_then(|t| t.as_str()) == Some("password") {
                if let Some(k) = f.get("key").and_then(|v| v.as_str()) {
                    keys.insert(k.to_string());
                }
            }
        }
    }
    keys
}

/// Merge incoming UI config with existing stored secrets so leaving a masked password/token input
/// blank preserves the previously stored secret, while passing `clearAuthToken: true` clears it.
pub fn save_plugin_config_merged(
    home_dir: &Path,
    plugin_id: &str,
    incoming: Value,
) -> Result<Value, String> {
    validate_plugin_id(plugin_id)?;
    let schema = load_plugin_schema(home_dir, plugin_id);
    let existing = load_plugin_config_raw(home_dir, plugin_id);
    let secret_keys = secret_field_keys_from_schema(&schema);

    let mut merged = match incoming {
        Value::Object(m) => m,
        _ => return Err("插件配置必须为 JSON 对象".to_string()),
    };

    // 1. Preserve top-level schema `password` fields when omitted/empty
    for key in &secret_keys {
        let incoming_empty = merged
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().is_empty())
            .unwrap_or(true);
        let clear_flag = merged
            .get(&format!("clear_{key}"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        merged.remove(&format!("clear_{key}"));
        merged.remove(&format!("has_{key}"));
        if incoming_empty && !clear_flag {
            if let Some(prev) = existing.get(key) {
                merged.insert(key.clone(), prev.clone());
            }
        }
    }

    // 2. Preserve per-source `authToken` inside `sources[]` for `remote-handoff-alert`
    if let Some(Value::Array(incoming_sources)) = merged.get_mut("sources") {
        let mut prev_tokens: HashMap<String, String> = HashMap::new();
        if let Some(Value::Array(prev_sources)) = existing.get("sources") {
            for ps in prev_sources {
                if let (Some(id), Some(tok)) = (
                    ps.get("id").and_then(|v| v.as_str()),
                    ps.get("authToken").and_then(|v| v.as_str()),
                ) {
                    if !tok.trim().is_empty() {
                        prev_tokens.insert(id.to_string(), tok.to_string());
                    }
                }
            }
        }

        for src in incoming_sources.iter_mut() {
            let Some(obj) = src.as_object_mut() else {
                continue;
            };
            let clear_tok = obj
                .remove("clearAuthToken")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            obj.remove("hasAuthToken");
            let incoming_tok = obj
                .get("authToken")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let id = obj
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if incoming_tok.is_empty() && !clear_tok {
                if let Some(prev) = prev_tokens.get(&id) {
                    obj.insert("authToken".to_string(), Value::String(prev.clone()));
                } else {
                    obj.insert("authToken".to_string(), Value::String(String::new()));
                }
            } else {
                obj.insert("authToken".to_string(), Value::String(incoming_tok));
            }
        }
    }

    let final_val = Value::Object(merged);
    write_plugin_config_raw(home_dir, plugin_id, &final_val)?;
    Ok(final_val)
}

/// Produce a frontend-safe view of a plugin config: strips ALL secret token values and replaces
/// them with boolean presence flags (`hasAuthToken` / `has_<key>`) so raw tokens never cross IPC
/// back into WebView memory or DOM attributes.
pub fn sanitize_plugin_config_for_ui(schema: &Value, raw: &Value) -> Value {
    let secret_keys = secret_field_keys_from_schema(schema);
    let mut out = raw.clone();

    if let Some(obj) = out.as_object_mut() {
        for key in &secret_keys {
            let has_secret = obj
                .get(key)
                .and_then(|v| v.as_str())
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            obj.insert(key.clone(), Value::String(String::new()));
            obj.insert(format!("has_{key}"), Value::Bool(has_secret));
        }

        if let Some(Value::Array(sources)) = obj.get_mut("sources") {
            for src in sources.iter_mut() {
                if let Some(sobj) = src.as_object_mut() {
                    let has_tok = sobj
                        .get("authToken")
                        .and_then(|v| v.as_str())
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false);
                    sobj.insert("authToken".to_string(), Value::String(String::new()));
                    sobj.insert("hasAuthToken".to_string(), Value::Bool(has_tok));
                }
            }
        }
    }

    out
}

pub fn build_installed_plugin_views(
    home_dir: &Path,
    catalog: &[PluginCatalogEntry],
) -> Vec<InstalledPluginView> {
    let catalog_map: HashMap<&str, &PluginCatalogEntry> =
        catalog.iter().map(|c| (c.id.as_str(), c)).collect();
    load_installed_plugins(home_dir)
        .into_iter()
        .map(|rec| {
            let latest = catalog_map.get(rec.id.as_str()).map(|c| c.version.clone());
            let has_update = latest
                .as_deref()
                .map(|lv| is_newer_version(&rec.version, lv))
                .unwrap_or(false);
            let manifest = load_plugin_manifest(home_dir, &rec.id);
            let schema = load_plugin_schema(home_dir, &rec.id);
            let raw_cfg = load_plugin_config_raw(home_dir, &rec.id);
            let safe_cfg = sanitize_plugin_config_for_ui(&schema, &raw_cfg);
            InstalledPluginView {
                id: rec.id,
                name: rec.name,
                version: rec.version,
                runtime_kind: rec.runtime_kind,
                icon: rec.icon,
                description: rec.description,
                enabled: rec.enabled,
                installed_at: rec.installed_at,
                updated_at: rec.updated_at,
                source_url: rec.source_url,
                package_sha256: rec.package_sha256,
                has_update,
                latest_version: latest,
                manifest,
                schema,
                config: safe_cfg,
            }
        })
        .collect()
}

pub fn is_plugin_installed_and_enabled(home_dir: &Path, plugin_id: &str) -> bool {
    load_installed_plugins(home_dir)
        .into_iter()
        .any(|r| r.id == plugin_id && r.enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_registry_hashes_match_actual_official_plugin_files() {
        let catalog = parse_embedded_official_catalog();
        assert!(!catalog.is_empty());
        let handoff = catalog
            .iter()
            .find(|p| p.id == REMOTE_HANDOFF_PLUGIN_ID)
            .expect("remote-handoff-alert must be present in registry/plugins.json");

        let manifest_bytes = EMBEDDED_REMOTE_HANDOFF_MANIFEST_JSON.as_bytes();
        let schema_bytes = EMBEDDED_REMOTE_HANDOFF_SCHEMA_JSON.as_bytes();
        assert_eq!(
            handoff.manifest_sha256,
            compute_sha256_hex(manifest_bytes),
            "registry/plugins.json manifestSha256 is out of sync with manifest.json"
        );
        assert_eq!(
            handoff.schema_sha256,
            compute_sha256_hex(schema_bytes),
            "registry/plugins.json schemaSha256 is out of sync with schema.json"
        );
        assert_eq!(
            handoff.package_sha256,
            compute_package_sha256(manifest_bytes, schema_bytes),
            "registry/plugins.json packageSha256 is out of sync"
        );
    }

    #[tokio::test]
    async fn install_verify_sha256_toggle_and_uninstall_preserve_or_delete_config() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();

        // Prepare a local file:// registry package to test real file download & SHA256 verification
        let repo_dir = home.join("mock-registry");
        fs::create_dir_all(&repo_dir).unwrap();
        let m_path = repo_dir.join("manifest.json");
        let s_path = repo_dir.join("schema.json");
        fs::write(&m_path, EMBEDDED_REMOTE_HANDOFF_MANIFEST_JSON).unwrap();
        fs::write(&s_path, EMBEDDED_REMOTE_HANDOFF_SCHEMA_JSON).unwrap();

        let m_sha = compute_sha256_hex(EMBEDDED_REMOTE_HANDOFF_MANIFEST_JSON.as_bytes());
        let s_sha = compute_sha256_hex(EMBEDDED_REMOTE_HANDOFF_SCHEMA_JSON.as_bytes());
        let p_sha = compute_package_sha256(
            EMBEDDED_REMOTE_HANDOFF_MANIFEST_JSON.as_bytes(),
            EMBEDDED_REMOTE_HANDOFF_SCHEMA_JSON.as_bytes(),
        );

        let entry = PluginCatalogEntry {
            id: REMOTE_HANDOFF_PLUGIN_ID.into(),
            name: "远程人工接力强提醒".into(),
            version: "1.0.0".into(),
            protocol: "omni.handoff.v1".into(),
            runtime_kind: "remote_handoff_v1".into(),
            author: "Official".into(),
            category: "automation".into(),
            icon: "🚨".into(),
            description: "desc".into(),
            homepage: "https://example.com".into(),
            min_app_version: "0.2.8".into(),
            permissions: vec!["network_outbound".into()],
            tags: vec!["SSE".into()],
            manifest_url: url::Url::from_file_path(&m_path).unwrap().to_string(),
            manifest_sha256: m_sha.clone(),
            schema_url: url::Url::from_file_path(&s_path).unwrap().to_string(),
            schema_sha256: s_sha.clone(),
            package_sha256: p_sha.clone(),
            source_url: "file:///mock".into(),
            is_official: false,
        };

        // 1. Tampered SHA256 MUST fail and leave nothing installed
        let mut tampered = entry.clone();
        tampered.manifest_sha256 = "0".repeat(64);
        let err = install_or_update_plugin(home, &tampered)
            .await
            .expect_err("tampered SHA256 must be rejected");
        assert!(err.contains("SHA256"));
        assert!(load_installed_plugins(home).is_empty());

        // 2. Valid SHA256 installs cleanly
        let rec = install_or_update_plugin(home, &entry).await.unwrap();
        assert_eq!(rec.id, REMOTE_HANDOFF_PLUGIN_ID);
        assert!(rec.enabled);
        assert!(plugin_install_dir(home, REMOTE_HANDOFF_PLUGIN_ID)
            .join("manifest.json")
            .exists());
        assert!(plugin_config_path(home, REMOTE_HANDOFF_PLUGIN_ID).exists());

        // 3. Save config with secret token -> UI view redacts raw token while preserving it on blank re-save
        let saved = save_plugin_config_merged(
            home,
            REMOTE_HANDOFF_PLUGIN_ID,
            json!({
                "sources": [{
                    "id": "src-1",
                    "name": "Example Source",
                    "enabled": true,
                    "endpointUrl": "https://your-service.example.com/api/integrations/handoff-alerts",
                    "authHeaderName": "Authorization",
                    "authToken": "omh_v1_secret_demo_token_999"
                }],
                "minPriority": "P0",
                "snoozeMinutes": 20
            }),
        )
        .unwrap();
        assert_eq!(
            saved["sources"][0]["authToken"],
            "omh_v1_secret_demo_token_999"
        );

        let views = build_installed_plugin_views(home, std::slice::from_ref(&entry));
        let safe_str = serde_json::to_string(&views[0].config).unwrap();
        assert!(!safe_str.contains("omh_v1_secret_demo_token_999"));
        assert_eq!(views[0].config["sources"][0]["hasAuthToken"], true);

        // Re-save with empty authToken preserves stored secret
        let resaved = save_plugin_config_merged(
            home,
            REMOTE_HANDOFF_PLUGIN_ID,
            json!({
                "sources": [{
                    "id": "src-1",
                    "name": "Renamed Source",
                    "enabled": true,
                    "endpointUrl": "https://your-service.example.com/api/integrations/handoff-alerts",
                    "authHeaderName": "Authorization",
                    "authToken": ""
                }],
                "minPriority": "P1"
            }),
        )
        .unwrap();
        assert_eq!(
            resaved["sources"][0]["authToken"],
            "omh_v1_secret_demo_token_999"
        );

        // 4. Disable -> enabled=false
        let toggled = set_plugin_enabled(home, REMOTE_HANDOFF_PLUGIN_ID, false).unwrap();
        assert!(!toggled.enabled);
        assert!(!is_plugin_installed_and_enabled(
            home,
            REMOTE_HANDOFF_PLUGIN_ID
        ));

        // 5. Uninstall keeping config -> package dir deleted, config preserved
        uninstall_plugin(home, REMOTE_HANDOFF_PLUGIN_ID, true).unwrap();
        assert!(!plugin_install_dir(home, REMOTE_HANDOFF_PLUGIN_ID).exists());
        assert!(plugin_config_path(home, REMOTE_HANDOFF_PLUGIN_ID).exists());
        assert!(load_installed_plugins(home).is_empty());

        // 6. Reinstall & uninstall deleting config -> both removed
        install_or_update_plugin(home, &entry).await.unwrap();
        uninstall_plugin(home, REMOTE_HANDOFF_PLUGIN_ID, false).unwrap();
        assert!(!plugin_install_dir(home, REMOTE_HANDOFF_PLUGIN_ID).exists());
        assert!(!plugin_config_path(home, REMOTE_HANDOFF_PLUGIN_ID).exists());
    }
}
