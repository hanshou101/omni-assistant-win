use std::fmt;

use serde::{Deserialize, Serialize};

/// Discovery file written by the Obsidian brother plugin at `%LOCALAPPDATA%\OmniAssistant\bridge.json`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeDiscovery {
    pub port: u16,
    pub token: String,
    #[serde(default)]
    pub vault_name: Option<String>,
    #[serde(default)]
    pub vault_path: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub plugin_version: Option<String>,
}

/// Redact `token` in Debug logs per PROTOCOL.md §1 security invariant.
impl fmt::Debug for BridgeDiscovery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BridgeDiscovery")
            .field("port", &self.port)
            .field("token", &"<redacted>")
            .field("vault_name", &self.vault_name)
            .field("vault_path", &self.vault_path)
            .field("pid", &self.pid)
            .field("plugin_version", &self.plugin_version)
            .finish()
    }
}

/// Build strictly loopback-only URL (`http://127.0.0.1:<port><path>`).
/// Rejects port 0 and non-leading-slash paths so Bearer tokens can NEVER leave loopback.
pub fn build_loopback_url(port: u16, endpoint_path: &str) -> Result<String, String> {
    if port == 0 {
        return Err("bridge port must be non-zero".to_string());
    }
    if !endpoint_path.starts_with('/')
        || endpoint_path.contains("://")
        || endpoint_path.contains('@')
    {
        return Err(format!("invalid loopback endpoint path: {endpoint_path}"));
    }
    Ok(format!("http://127.0.0.1:{port}{endpoint_path}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeHealth {
    pub ok: bool,
    #[serde(default)]
    pub plugin: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub vault_name: Option<String>,
    #[serde(default)]
    pub has_life_cockpit: bool,
    #[serde(default)]
    pub has_bu_er_guo: bool,
    #[serde(default)]
    pub has_ai_config: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatusSummary {
    pub connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_version: Option<String>,
    pub has_life_cockpit: bool,
    pub has_bu_er_guo: bool,
    pub has_ai_config: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxRequest {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_app: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxResponse {
    pub ok: bool,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuErGuoRequest {
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuErGuoHit {
    pub title: String,
    pub path: String,
    pub snippet: String,
    pub obsidian_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuErGuoResponse {
    pub ok: bool,
    #[serde(default)]
    pub hits: Vec<BuErGuoHit>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveFileRequest {
    pub source_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveFileResponse {
    pub ok: bool,
    #[serde(default)]
    pub vault_path: Option<String>,
    #[serde(default)]
    pub wiki_link: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CockpitActionRequest {
    pub command_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CockpitActionResponse {
    pub ok: bool,
    #[serde(default)]
    pub executed: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigResponse {
    pub ok: bool,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub vlm_model: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

impl fmt::Debug for AiConfigResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiConfigResponse")
            .field("ok", &self.ok)
            .field("available", &self.available)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("vlm_model", &self.vlm_model)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncActionsRequest {
    pub yaml: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenericOkResponse {
    pub ok: bool,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_impl_redacts_bridge_token_and_api_key() {
        let d = BridgeDiscovery {
            port: 27129,
            token: "super-secret-hex-token-123456".into(),
            vault_name: Some("DemoVault".into()),
            vault_path: None,
            pid: Some(42),
            updated_at: None,
            plugin_version: Some("0.1.0".into()),
        };
        let dbg = format!("{d:?}");
        assert!(!dbg.contains("super-secret-hex-token"));
        assert!(dbg.contains("<redacted>"));

        let ai = AiConfigResponse {
            ok: true,
            available: true,
            base_url: Some("https://api.example.com/v1".into()),
            model: Some("demo-model".into()),
            vlm_model: Some("demo-vlm".into()),
            api_key: Some("example-api-key-redaction-test".into()),
        };
        let ai_dbg = format!("{ai:?}");
        assert!(!ai_dbg.contains("example-api-key-redaction-test"));
        assert!(ai_dbg.contains("<redacted>"));
    }

    #[test]
    fn loopback_url_rejects_port_zero_and_scheme_injection() {
        assert_eq!(
            build_loopback_url(27129, "/api/health").unwrap(),
            "http://127.0.0.1:27129/api/health"
        );
        assert!(build_loopback_url(0, "/api/health").is_err());
        assert!(build_loopback_url(27129, "http://evil.example/api").is_err());
        assert!(build_loopback_url(27129, "@evil.example/api").is_err());
    }
}
