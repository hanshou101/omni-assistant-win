use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Local;
use reqwest::Client;

use crate::core::bridge_models::{
    build_loopback_url, AiConfigResponse, ArchiveFileRequest, ArchiveFileResponse, BridgeDiscovery,
    BridgeHealth, BridgeStatusSummary, BuErGuoRequest, BuErGuoResponse, CockpitActionRequest,
    CockpitActionResponse, GenericOkResponse, InboxRequest, InboxResponse, SyncActionsRequest,
};
use crate::core::paths::{append_offline_inbox_markdown, bridge_json_path, OfflineInboxEntry};

#[derive(Clone)]
pub struct BridgeClient {
    home_dir: PathBuf,
    http_health: Client,
    http_action: Client,
}

impl BridgeClient {
    pub fn new(home_dir: PathBuf) -> Self {
        let mut default_headers = reqwest::header::HeaderMap::new();
        let ver = env!("CARGO_PKG_VERSION");
        if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("OmniAssistant/{ver}")) {
            default_headers.insert("x-omni-client", v);
        }
        if let Ok(v) = reqwest::header::HeaderValue::from_str(ver) {
            default_headers.insert("x-omni-engine-version", v);
        }
        let http_health = Client::builder()
            .default_headers(default_headers.clone())
            .connect_timeout(Duration::from_millis(800))
            .timeout(Duration::from_millis(1500))
            .no_proxy()
            .build()
            .expect("failed to build health reqwest client");
        let http_action = Client::builder()
            .default_headers(default_headers)
            .connect_timeout(Duration::from_millis(1200))
            .timeout(Duration::from_secs(6))
            .no_proxy()
            .build()
            .expect("failed to build action reqwest client");
        Self {
            home_dir,
            http_health,
            http_action,
        }
    }

    pub fn read_discovery(&self) -> Result<BridgeDiscovery, String> {
        let path = bridge_json_path(&self.home_dir);
        let raw = fs::read_to_string(&path).map_err(|_| {
            format!(
                "未发现 Obsidian 桥接文件 ({})，当前以独立 L1 模式运行",
                path.display()
            )
        })?;
        serde_json::from_str::<BridgeDiscovery>(&raw)
            .map_err(|e| format!("bridge.json 解析失败: {e}"))
    }

    pub async fn probe_health(&self) -> BridgeStatusSummary {
        let discovery = match self.read_discovery() {
            Ok(d) => d,
            Err(msg) => {
                return BridgeStatusSummary {
                    connected: false,
                    port: None,
                    vault_name: None,
                    vault_path: None,
                    plugin_version: None,
                    has_life_cockpit: false,
                    has_bu_er_guo: false,
                    has_ai_config: false,
                    message: Some(msg),
                };
            }
        };

        let url = match build_loopback_url(discovery.port, "/api/health") {
            Ok(u) => u,
            Err(err) => {
                return BridgeStatusSummary {
                    connected: false,
                    port: Some(discovery.port),
                    vault_name: discovery.vault_name,
                    vault_path: discovery.vault_path,
                    plugin_version: discovery.plugin_version,
                    has_life_cockpit: false,
                    has_bu_er_guo: false,
                    has_ai_config: false,
                    message: Some(err),
                };
            }
        };

        match self.http_health.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => match resp.json::<BridgeHealth>().await {
                Ok(h) if h.ok => BridgeStatusSummary {
                    connected: true,
                    port: Some(discovery.port),
                    vault_name: h.vault_name.or(discovery.vault_name),
                    vault_path: discovery.vault_path,
                    plugin_version: h.version.or(discovery.plugin_version),
                    has_life_cockpit: h.has_life_cockpit,
                    has_bu_er_guo: h.has_bu_er_guo,
                    has_ai_config: h.has_ai_config,
                    message: Some("Obsidian 桥接已就绪".to_string()),
                },
                Ok(_) => BridgeStatusSummary {
                    connected: false,
                    port: Some(discovery.port),
                    vault_name: discovery.vault_name,
                    vault_path: discovery.vault_path,
                    plugin_version: discovery.plugin_version,
                    has_life_cockpit: false,
                    has_bu_er_guo: false,
                    has_ai_config: false,
                    message: Some("Obsidian 桥接健康检查返回 ok=false".to_string()),
                },
                Err(e) => BridgeStatusSummary {
                    connected: false,
                    port: Some(discovery.port),
                    vault_name: discovery.vault_name,
                    vault_path: discovery.vault_path,
                    plugin_version: discovery.plugin_version,
                    has_life_cockpit: false,
                    has_bu_er_guo: false,
                    has_ai_config: false,
                    message: Some(format!("Obsidian 桥接响应解析失败: {e}")),
                },
            },
            Ok(resp) => BridgeStatusSummary {
                connected: false,
                port: Some(discovery.port),
                vault_name: discovery.vault_name,
                vault_path: discovery.vault_path,
                plugin_version: discovery.plugin_version,
                has_life_cockpit: false,
                has_bu_er_guo: false,
                has_ai_config: false,
                message: Some(format!("Obsidian 桥接 HTTP {}", resp.status().as_u16())),
            },
            Err(_) => BridgeStatusSummary {
                connected: false,
                port: Some(discovery.port),
                vault_name: discovery.vault_name,
                vault_path: discovery.vault_path,
                plugin_version: discovery.plugin_version,
                has_life_cockpit: false,
                has_bu_er_guo: false,
                has_ai_config: false,
                message: Some("Obsidian 未运行，当前以独立 L1 模式工作".to_string()),
            },
        }
    }

    pub async fn send_inbox(
        &self,
        req: &InboxRequest,
        configured_vault_path: Option<&Path>,
    ) -> Result<InboxResponse, String> {
        let discovery = self.read_discovery().ok();

        if let Some(ref d) = discovery {
            if let Ok(url) = build_loopback_url(d.port, "/api/inbox") {
                if let Ok(resp) = self
                    .http_action
                    .post(&url)
                    .bearer_auth(&d.token)
                    .json(req)
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(parsed) = resp.json::<InboxResponse>().await {
                            if parsed.ok {
                                return Ok(parsed);
                            }
                        }
                    } else if resp.status().as_u16() == 401 {
                        return Err(
                            "Obsidian 桥接鉴权失败 (401)，请点击托盘「重启桥接探测」".into()
                        );
                    }
                }
            }
        }

        // Offline safe Markdown direct append when Obsidian is closed and a local Vault path is known
        let fallback_vault = configured_vault_path
            .map(PathBuf::from)
            .or_else(|| discovery.and_then(|d| d.vault_path.map(PathBuf::from)));

        if let Some(vault_dir) = fallback_vault {
            let written = append_offline_inbox_markdown(
                &vault_dir,
                &OfflineInboxEntry {
                    text: &req.text,
                    url: req.url.as_deref(),
                    source_app: req.source_app.as_deref(),
                    source_title: req.source_title.as_deref(),
                },
                Local::now(),
            )?;
            return Ok(InboxResponse {
                ok: true,
                path: Some(written.to_string_lossy().into_owned()),
                mode: Some("offline_appended".to_string()),
                code: None,
                message: Some("Obsidian 离线，已直接安全追加写入本地 Vault 收件箱".to_string()),
            });
        }

        Err("Obsidian 未运行且未在 settings.json 中配置本地 vaultPath，无法写入收件箱".to_string())
    }

    pub async fn search_buerguo(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<BuErGuoResponse, String> {
        let discovery = self.read_discovery()?;
        let url = build_loopback_url(discovery.port, "/api/search-buerguo")?;
        let resp = self
            .http_action
            .post(&url)
            .bearer_auth(&discovery.token)
            .json(&BuErGuoRequest {
                query: query.to_string(),
                limit,
            })
            .send()
            .await
            .map_err(|_| "Obsidian 未运行或桥接不可达".to_string())?;

        if resp.status().as_u16() == 401 {
            return Err("Obsidian 桥接鉴权失败 (401)".to_string());
        }
        resp.json::<BuErGuoResponse>()
            .await
            .map_err(|e| format!("解析《不贰过》响应失败: {e}"))
    }

    pub async fn archive_file(
        &self,
        source_path: &str,
        target_dir: Option<&str>,
    ) -> Result<ArchiveFileResponse, String> {
        let discovery = self.read_discovery()?;
        let url = build_loopback_url(discovery.port, "/api/archive-file")?;
        let resp = self
            .http_action
            .post(&url)
            .bearer_auth(&discovery.token)
            .json(&ArchiveFileRequest {
                source_path: source_path.to_string(),
                target_dir: target_dir.map(ToString::to_string),
            })
            .send()
            .await
            .map_err(|_| "Obsidian 未运行或桥接不可达，无法归档文件".to_string())?;

        if resp.status().as_u16() == 401 {
            return Err("Obsidian 桥接鉴权失败 (401)".to_string());
        }
        resp.json::<ArchiveFileResponse>()
            .await
            .map_err(|e| format!("解析归档响应失败: {e}"))
    }

    pub async fn cockpit_action(&self, command_id: &str) -> Result<CockpitActionResponse, String> {
        let discovery = self.read_discovery()?;
        let url = build_loopback_url(discovery.port, "/api/cockpit-action")?;
        let resp = self
            .http_action
            .post(&url)
            .bearer_auth(&discovery.token)
            .json(&CockpitActionRequest {
                command_id: command_id.to_string(),
            })
            .send()
            .await
            .map_err(|_| "Obsidian 未运行或桥接不可达，无法执行驾驶舱命令".to_string())?;

        if resp.status().as_u16() == 401 {
            return Err("Obsidian 桥接鉴权失败 (401)".to_string());
        }
        resp.json::<CockpitActionResponse>()
            .await
            .map_err(|e| format!("解析驾驶舱命令响应失败: {e}"))
    }

    pub async fn fetch_ai_config(&self) -> Result<AiConfigResponse, String> {
        let discovery = self.read_discovery()?;
        let url = build_loopback_url(discovery.port, "/api/ai-config")?;
        let resp = self
            .http_action
            .get(&url)
            .bearer_auth(&discovery.token)
            .send()
            .await
            .map_err(|_| "Obsidian 未运行或桥接不可达".to_string())?;

        if resp.status().as_u16() == 401 {
            return Err("Obsidian 桥接鉴权失败 (401)".to_string());
        }
        resp.json::<AiConfigResponse>()
            .await
            .map_err(|e| format!("解析 AI 配置响应失败: {e}"))
    }

    #[allow(dead_code)]
    pub async fn sync_actions(&self, yaml: &str) -> Result<GenericOkResponse, String> {
        let discovery = self.read_discovery()?;
        let url = build_loopback_url(discovery.port, "/api/sync-actions")?;
        let resp = self
            .http_action
            .post(&url)
            .bearer_auth(&discovery.token)
            .json(&SyncActionsRequest {
                yaml: yaml.to_string(),
            })
            .send()
            .await
            .map_err(|_| "Obsidian 未运行或桥接不可达".to_string())?;

        if resp.status().as_u16() == 401 {
            return Err("Obsidian 桥接鉴权失败 (401)".to_string());
        }
        resp.json::<GenericOkResponse>()
            .await
            .map_err(|e| format!("解析同步动作响应失败: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_bridge(expected_token: String) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for _ in 0..8 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("");
                let has_auth = req_str.lines().any(|l| {
                    l.eq_ignore_ascii_case(&format!("authorization: bearer {expected_token}"))
                });

                let (status, body) = if first_line.starts_with("GET /api/health ") {
                    (
                        "200 OK",
                        r#"{"ok":true,"plugin":"omni-assistant","version":"0.1.0","vaultName":"DemoVault","hasLifeCockpit":true,"hasBuErGuo":true,"hasAiConfig":true}"#,
                    )
                } else if !has_auth {
                    (
                        "401 Unauthorized",
                        r#"{"ok":false,"code":"unauthorized","message":"invalid token"}"#,
                    )
                } else if first_line.starts_with("POST /api/search-buerguo ") {
                    (
                        "200 OK",
                        r#"{"ok":true,"hits":[{"title":"避免终端口误发SIGINT","path":"不贰过/terminal.md","snippet":"严禁模拟Ctrl+C","obsidianUri":"obsidian://open?vault=DemoVault&file=terminal"}]}"#,
                    )
                } else if first_line.starts_with("POST /api/inbox ") {
                    (
                        "200 OK",
                        r#"{"ok":true,"path":"驾驶舱运行区/资讯收件箱/2026-12-21.md","mode":"appended"}"#,
                    )
                } else {
                    ("404 Not Found", r#"{"ok":false,"code":"not_found"}"#)
                };

                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        port
    }

    #[tokio::test]
    async fn bridge_client_connects_over_loopback_with_bearer_auth() {
        let dir = TempDir::new().unwrap();
        let token = "demo-hex-token-0123456789abcdef".to_string();
        let port = spawn_mock_bridge(token.clone()).await;

        let discovery = BridgeDiscovery {
            port,
            token,
            vault_name: Some("DemoVault".into()),
            vault_path: None,
            pid: Some(100),
            updated_at: None,
            plugin_version: Some("0.1.0".into()),
        };
        fs::write(
            bridge_json_path(dir.path()),
            serde_json::to_string(&discovery).unwrap(),
        )
        .unwrap();

        let client = BridgeClient::new(dir.path().to_path_buf());
        let health = client.probe_health().await;
        assert!(health.connected);
        assert_eq!(health.vault_name.as_deref(), Some("DemoVault"));
        assert!(health.has_bu_er_guo);

        let bg = client.search_buerguo("SIGINT", Some(5)).await.unwrap();
        assert!(bg.ok);
        assert_eq!(bg.hits.len(), 1);
        assert_eq!(bg.hits[0].title, "避免终端口误发SIGINT");

        let inbox = client
            .send_inbox(
                &InboxRequest {
                    text: "hello inbox".into(),
                    url: None,
                    source_title: None,
                    source_app: Some("chrome.exe".into()),
                    tags: None,
                },
                None,
            )
            .await
            .unwrap();
        assert!(inbox.ok);
        assert_eq!(inbox.mode.as_deref(), Some("appended"));
    }

    #[tokio::test]
    async fn inbox_falls_back_to_direct_vault_markdown_when_obsidian_is_offline() {
        let home = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let client = BridgeClient::new(home.path().to_path_buf());

        let resp = client
            .send_inbox(
                &InboxRequest {
                    text: "离线直写收件箱测试".into(),
                    url: Some("https://example.com/offline".into()),
                    source_title: Some("Offline Doc".into()),
                    source_app: Some("notepad.exe".into()),
                    tags: None,
                },
                Some(vault.path()),
            )
            .await
            .unwrap();

        assert!(resp.ok);
        assert_eq!(resp.mode.as_deref(), Some("offline_appended"));
        let written = PathBuf::from(resp.path.unwrap());
        assert!(written.exists());
        let body = fs::read_to_string(written).unwrap();
        assert!(body.contains("离线直写收件箱测试"));
    }
}
