use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::async_runtime::JoinHandle;
use tokio::sync::watch;
use url::Url;

use crate::services::plugin_market::{
    is_plugin_installed_and_enabled, load_plugin_config_raw, PluginRuntimeStatus,
    SourceConnectionState, REMOTE_HANDOFF_PLUGIN_ID,
};
use crate::services::updater::CURRENT_VERSION;

pub const HANDOFF_PROTOCOL_VERSION: &str = "omni.handoff.v1";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHandoffSource {
    #[serde(default = "default_source_id")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default)]
    pub endpoint_url: String,
    #[serde(default)]
    pub stream_url: String,
    #[serde(default)]
    pub ack_url_template: String,
    #[serde(default = "default_auth_header_name")]
    pub auth_header_name: String,
    #[serde(default)]
    pub auth_token: String,
    /// `"sse_with_poll_fallback"` (default) | `"poll"`
    #[serde(default = "default_transport")]
    pub transport: String,
    #[serde(default = "default_poll_interval_sec")]
    pub poll_interval_sec: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_rate_limited: Option<bool>,
}

fn default_source_id() -> String {
    "source-1".to_string()
}

fn default_true() -> bool {
    true
}

fn default_protocol() -> String {
    HANDOFF_PROTOCOL_VERSION.to_string()
}

fn default_auth_header_name() -> String {
    "Authorization".to_string()
}

fn default_transport() -> String {
    "sse_with_poll_fallback".to_string()
}

fn default_poll_interval_sec() -> u64 {
    30
}

/// Strictly redact `auth_token` in Debug output so secrets can never leak into logs.
impl fmt::Debug for RemoteHandoffSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteHandoffSource")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("enabled", &self.enabled)
            .field("protocol", &self.protocol)
            .field("endpoint_url", &self.endpoint_url)
            .field("stream_url", &self.stream_url)
            .field("ack_url_template", &self.ack_url_template)
            .field("auth_header_name", &self.auth_header_name)
            .field(
                "auth_token",
                if self.auth_token.is_empty() {
                    &"<empty>"
                } else {
                    &"<redacted>"
                },
            )
            .field("transport", &self.transport)
            .field("poll_interval_sec", &self.poll_interval_sec)
            .field("min_priority", &self.min_priority)
            .field("ignore_rate_limited", &self.ignore_rate_limited)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHandoffPluginConfig {
    #[serde(default)]
    pub sources: Vec<RemoteHandoffSource>,
    #[serde(default = "default_min_priority")]
    pub min_priority: String,
    #[serde(default = "default_true")]
    pub ignore_rate_limited: bool,
    #[serde(default = "default_snooze_minutes")]
    pub snooze_minutes: u32,
    /// `"browser_app"` (default) | `"browser_tab"` | `"builtin_webview"`
    #[serde(default = "default_launch_container")]
    pub launch_container: String,
    #[serde(default = "default_true")]
    pub enable_sound: bool,
    #[serde(default)]
    pub dnd_enabled: bool,
}

fn default_min_priority() -> String {
    "P1".to_string()
}

fn default_snooze_minutes() -> u32 {
    15
}

fn default_launch_container() -> String {
    "browser_app".to_string()
}

impl Default for RemoteHandoffPluginConfig {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            min_priority: default_min_priority(),
            ignore_rate_limited: true,
            snooze_minutes: default_snooze_minutes(),
            launch_container: default_launch_container(),
            enable_sound: true,
            dnd_enabled: false,
        }
    }
}

impl fmt::Debug for RemoteHandoffPluginConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteHandoffPluginConfig")
            .field("sources", &self.sources)
            .field("min_priority", &self.min_priority)
            .field("ignore_rate_limited", &self.ignore_rate_limited)
            .field("snooze_minutes", &self.snooze_minutes)
            .field("launch_container", &self.launch_container)
            .field("enable_sound", &self.enable_sound)
            .field("dnd_enabled", &self.dnd_enabled)
            .finish()
    }
}

impl RemoteHandoffPluginConfig {
    pub fn from_json_value(val: &Value) -> Self {
        let mut cfg: Self = serde_json::from_value(val.clone()).unwrap_or_default();
        cfg.min_priority = normalize_priority(&cfg.min_priority);
        cfg.snooze_minutes = cfg.snooze_minutes.clamp(1, 1440);
        cfg.launch_container = normalize_launch_container(&cfg.launch_container);
        for (idx, src) in cfg.sources.iter_mut().enumerate() {
            if src.id.trim().is_empty() {
                src.id = format!("source-{}", idx + 1);
            }
            if src.auth_header_name.trim().is_empty() {
                src.auth_header_name = "Authorization".to_string();
            }
            src.poll_interval_sec = src.poll_interval_sec.clamp(10, 3600);
            src.transport = normalize_transport(&src.transport);
            if let Some(ref p) = src.min_priority {
                src.min_priority = Some(normalize_priority(p));
            }
        }
        cfg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffAlertItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub value_badge: String,
    #[serde(default = "default_min_priority")]
    pub priority: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default = "default_item_status")]
    pub status: String,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub action_url: String,
    #[serde(default = "default_launch_container")]
    pub launch_mode: String,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub rate_limited: bool,
    #[serde(default)]
    pub snoozed_until: Option<String>,
    #[serde(default)]
    pub ack_url: Option<String>,
}

fn default_item_status() -> String {
    "queued".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct HandoffSnapshotResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub schema_version: String,
    #[serde(default)]
    pub server_time: String,
    #[serde(default)]
    pub source_name: String,
    #[serde(default)]
    pub items: Vec<HandoffAlertItem>,
}

#[derive(Debug, Clone, Deserialize)]
struct HandoffUpsertEvent {
    item: HandoffAlertItem,
}

#[derive(Debug, Clone, Deserialize)]
struct HandoffRemovedEvent {
    id: String,
    #[serde(default)]
    reason: String,
}

#[derive(Debug, Clone, Deserialize)]
struct HandoffAckedEvent {
    id: String,
    #[serde(default)]
    action: String,
    #[serde(default)]
    snoozed_until: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionAlertPayload {
    pub source_id: String,
    pub source_name: String,
    pub item: HandoffAlertItem,
    pub ack_url: String,
    pub snooze_minutes: u32,
    pub launch_container: String,
    pub enable_sound: bool,
    pub dnd_enabled: bool,
    pub is_local_test: bool,
    pub queue_total: usize,
    pub theme: String,
    pub sequence: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffConnectionTestResult {
    pub ok: bool,
    pub source_name: String,
    pub schema_version: String,
    pub pending_count: usize,
    pub total_count: usize,
    pub latency_ms: u64,
    pub message: String,
}

/// Parsed result of the standard 9-field server configuration JSON pasted by the user.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedHandoffConfig {
    pub protocol: String,
    pub name: String,
    pub endpoint_url: String,
    pub stream_url: String,
    pub ack_url_template: String,
    pub auth_header_name: String,
    pub auth_token: String,
    pub poll_interval_sec: u64,
    pub min_priority: String,
    pub ignore_rate_limited: bool,
}

impl fmt::Debug for ParsedHandoffConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedHandoffConfig")
            .field("protocol", &self.protocol)
            .field("name", &self.name)
            .field("endpoint_url", &self.endpoint_url)
            .field("stream_url", &self.stream_url)
            .field("ack_url_template", &self.ack_url_template)
            .field("auth_header_name", &self.auth_header_name)
            .field(
                "auth_token",
                if self.auth_token.is_empty() {
                    &"<empty>"
                } else {
                    &"<redacted>"
                },
            )
            .field("poll_interval_sec", &self.poll_interval_sec)
            .field("min_priority", &self.min_priority)
            .field("ignore_rate_limited", &self.ignore_rate_limited)
            .finish()
    }
}

pub fn normalize_priority(raw: &str) -> String {
    match raw.trim().to_ascii_uppercase().as_str() {
        "P0" => "P0".to_string(),
        "P2" => "P2".to_string(),
        _ => "P1".to_string(),
    }
}

pub fn priority_rank(raw: &str) -> u8 {
    match raw.trim().to_ascii_uppercase().as_str() {
        "P0" => 0,
        "P1" => 1,
        _ => 2,
    }
}

pub fn normalize_launch_container(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "browser_tab" => "browser_tab".to_string(),
        "builtin_webview" => "builtin_webview".to_string(),
        _ => "browser_app".to_string(),
    }
}

pub fn normalize_transport(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "poll" => "poll".to_string(),
        _ => "sse_with_poll_fallback".to_string(),
    }
}

/// Normalize authentication header per `omni.handoff.v1 §2`:
/// when `authHeaderName` is `"Authorization"` (case-insensitive) and `authToken` does not start
/// with `"Bearer "` (case-insensitive), automatically sends `Authorization: Bearer <token>`.
pub fn build_auth_header(header_name: &str, token: &str) -> Option<(String, String)> {
    let clean_tok = token.trim();
    if clean_tok.is_empty() {
        return None;
    }
    let clean_name = header_name.trim();
    let final_name = if clean_name.is_empty() {
        "Authorization".to_string()
    } else {
        clean_name.to_string()
    };
    let final_val = if final_name.eq_ignore_ascii_case("authorization")
        && !clean_tok.to_ascii_lowercase().starts_with("bearer ")
    {
        format!("Bearer {clean_tok}")
    } else {
        clean_tok.to_string()
    };
    Some((final_name, final_val))
}

pub fn build_priority_query_value(min_priority: &str) -> &'static str {
    match normalize_priority(min_priority).as_str() {
        "P0" => "P0",
        "P1" => "P0,P1",
        _ => "P0,P1,P2",
    }
}

pub fn build_handoff_query_url(
    base_url: &str,
    min_priority: &str,
    ignore_rate_limited: bool,
) -> Result<String, String> {
    let mut parsed = Url::parse(base_url.trim()).map_err(|e| format!("无效端点 URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => return Err(format!("端点协议必须为 http/https，收到: {other}")),
    }
    let priority_csv = build_priority_query_value(min_priority);
    let inc_rl = if ignore_rate_limited { "0" } else { "1" };
    parsed
        .query_pairs_mut()
        .append_pair("priority", priority_csv)
        .append_pair("include_rate_limited", inc_rl)
        .append_pair("include_snoozed", "0");
    Ok(parsed.to_string())
}

pub fn resolve_ack_url(source: &RemoteHandoffSource, item: &HandoffAlertItem) -> Option<String> {
    if let Some(ref explicit) = item.ack_url {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() && Url::parse(trimmed).is_ok() {
            return Some(trimmed.to_string());
        }
    }
    let tpl = source.ack_url_template.trim();
    if tpl.is_empty() {
        return None;
    }
    let encoded_id = crate::core::url_template::encode_uri_component(&item.id);
    let candidate = tpl.replace("{id}", &encoded_id);
    Url::parse(&candidate).ok().map(|u| u.to_string())
}

pub fn item_passes_filters(
    item: &HandoffAlertItem,
    min_priority: &str,
    ignore_rate_limited: bool,
    now: DateTime<Utc>,
) -> bool {
    if !item.status.eq_ignore_ascii_case("queued") {
        return false;
    }
    if priority_rank(&item.priority) > priority_rank(min_priority) {
        return false;
    }
    if ignore_rate_limited && item.rate_limited {
        return false;
    }
    if let Some(ref exp_str) = item.expires_at {
        if let Ok(exp) = DateTime::parse_from_rfc3339(exp_str.trim()) {
            if exp.with_timezone(&Utc) <= now {
                return false;
            }
        }
    }
    if let Some(ref snz_str) = item.snoozed_until {
        if let Ok(snz) = DateTime::parse_from_rfc3339(snz_str.trim()) {
            if snz.with_timezone(&Utc) > now {
                return false;
            }
        }
    }
    true
}

/// Parse the standard 9-field `omni.handoff.v1` client configuration JSON copied from a server.
pub fn parse_handoff_config_json(raw: &str) -> Result<ParsedHandoffConfig, String> {
    let cleaned = raw.trim().trim_start_matches('\u{feff}');
    if cleaned.is_empty() {
        return Err("粘贴内容为空，请粘贴服务端导出的配置 JSON".to_string());
    }
    let val: Value =
        serde_json::from_str(cleaned).map_err(|e| format!("配置 JSON 格式错误: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "配置必须是 JSON 对象".to_string())?;

    let protocol = obj
        .get("protocol")
        .and_then(|v| v.as_str())
        .unwrap_or(HANDOFF_PROTOCOL_VERSION)
        .trim()
        .to_string();
    if !protocol.is_empty() && protocol != HANDOFF_PROTOCOL_VERSION {
        return Err(format!(
            "不支持的协议版本 \"{protocol}\"，仅支持 \"{HANDOFF_PROTOCOL_VERSION}\""
        ));
    }

    let endpoint_url = obj
        .get("endpointUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if endpoint_url.is_empty() {
        return Err("配置缺少必填字段 endpointUrl".to_string());
    }
    let parsed_endpoint =
        Url::parse(&endpoint_url).map_err(|e| format!("endpointUrl 不是有效 URL: {e}"))?;
    if !matches!(parsed_endpoint.scheme(), "http" | "https") {
        return Err("endpointUrl 必须使用 http 或 https 协议".to_string());
    }

    let stream_url = obj
        .get("streamUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !stream_url.is_empty() {
        let parsed_stream =
            Url::parse(&stream_url).map_err(|e| format!("streamUrl 不是有效 URL: {e}"))?;
        if !matches!(parsed_stream.scheme(), "http" | "https") {
            return Err("streamUrl 必须使用 http 或 https 协议".to_string());
        }
    }

    let ack_url_template = obj
        .get("ackUrlTemplate")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let auth_header_name = obj
        .get("authHeaderName")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("Authorization")
        .to_string();

    let auth_token = obj
        .get("authToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let poll_interval_sec = obj
        .get("pollIntervalSec")
        .and_then(|v| v.as_u64())
        .unwrap_or(30)
        .clamp(10, 3600);

    let min_priority = obj
        .get("minPriority")
        .and_then(|v| v.as_str())
        .map(normalize_priority)
        .unwrap_or_else(default_min_priority);

    let ignore_rate_limited = obj
        .get("ignoreRateLimited")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let derived_name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            parsed_endpoint
                .host_str()
                .unwrap_or("远程接力源")
                .to_string()
        });

    Ok(ParsedHandoffConfig {
        protocol: HANDOFF_PROTOCOL_VERSION.to_string(),
        name: derived_name,
        endpoint_url,
        stream_url,
        ack_url_template,
        auth_header_name,
        auth_token,
        poll_interval_sec,
        min_priority,
        ignore_rate_limited,
    })
}

// ---------- Incremental SSE Frame Parser ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseFrame {
    pub event: String,
    pub data: String,
    pub id: Option<String>,
}

#[derive(Debug, Default)]
pub struct SseFrameParser {
    line_buf: String,
    cur_event: String,
    cur_data_lines: Vec<String>,
    cur_id: Option<String>,
}

impl SseFrameParser {
    pub fn push_chunk(&mut self, chunk: &str) -> Vec<SseFrame> {
        self.line_buf.push_str(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.line_buf.find('\n') {
            let mut line = self.line_buf[..pos].to_string();
            self.line_buf.drain(..=pos);
            if line.ends_with('\r') {
                line.pop();
            }
            if let Some(frame) = self.process_line(&line) {
                out.push(frame);
            }
        }
        out
    }

    fn process_line(&mut self, line: &str) -> Option<SseFrame> {
        if line.is_empty() {
            if self.cur_data_lines.is_empty() && self.cur_event.is_empty() {
                return None;
            }
            let event = if self.cur_event.is_empty() {
                "message".to_string()
            } else {
                std::mem::take(&mut self.cur_event)
            };
            let data = std::mem::take(&mut self.cur_data_lines).join("\n");
            let id = self.cur_id.take();
            return Some(SseFrame { event, data, id });
        }

        // Comment / keepalive line (e.g. `: keepalive`)
        if line.starts_with(':') {
            return None;
        }

        let (field, val_raw) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };

        match field {
            "event" => self.cur_event = val_raw.to_string(),
            "data" => self.cur_data_lines.push(val_raw.to_string()),
            "id" => self.cur_id = Some(val_raw.to_string()),
            _ => {}
        }
        None
    }
}

// ---------- Cross-Device Deduplication, Local Snooze & Queue Engine ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveAlertEntry {
    pub source_id: String,
    pub source_name: String,
    pub item: HandoffAlertItem,
    pub ack_url: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct AlertTrackerDelta {
    /// When `Some`, display (or refresh) this alert in `attention-alert`.
    pub show: Option<ActiveAlertEntry>,
    /// When `true`, hide `attention-alert` because no active remote alerts remain.
    pub hide: bool,
    pub queue_total: usize,
}

#[derive(Debug, Default)]
pub struct AlertDedupeTracker {
    /// `(source_id, item_id) -> updated_at` already alerted to the user.
    seen_versions: HashMap<(String, String), String>,
    /// `(source_id, item_id) -> local snooze deadline`.
    local_snoozed_until: HashMap<(String, String), DateTime<Utc>>,
    /// `(source_id, item_id) -> updated_at` explicitly dismissed locally.
    local_dismissed: HashMap<(String, String), String>,
    /// Ordered queue of currently pending unacknowledged alerts (index 0 = displayed).
    queue: Vec<ActiveAlertEntry>,
}

impl AlertDedupeTracker {
    pub fn reset(&mut self) {
        self.seen_versions.clear();
        self.local_snoozed_until.clear();
        self.local_dismissed.clear();
        self.queue.clear();
    }

    pub fn active_count(&self) -> usize {
        self.queue.len()
    }

    pub fn current(&self) -> Option<&ActiveAlertEntry> {
        self.queue.first()
    }

    fn is_locally_suppressed(
        &mut self,
        key: &(String, String),
        updated_at: &str,
        now: DateTime<Utc>,
    ) -> bool {
        if let Some(deadline) = self.local_snoozed_until.get(key).copied() {
            if deadline > now {
                return true;
            }
            self.local_snoozed_until.remove(key);
            // Snooze expired: allow re-alerting even if updated_at didn't change
            self.seen_versions.remove(key);
        }
        if let Some(dismissed_ver) = self.local_dismissed.get(key) {
            if dismissed_ver == updated_at {
                return true;
            }
            self.local_dismissed.remove(key);
        }
        false
    }

    fn sort_queue(&mut self) {
        self.queue.sort_by(|a, b| {
            priority_rank(&a.item.priority)
                .cmp(&priority_rank(&b.item.priority))
                .then_with(|| a.item.created_at.cmp(&b.item.created_at))
                .then_with(|| a.item.id.cmp(&b.item.id))
        });
    }

    /// Reconcile a full snapshot from `source`. Removes disappeared items and enqueues new ones.
    pub fn on_snapshot(
        &mut self,
        source: &RemoteHandoffSource,
        resolved_source_name: &str,
        items: &[HandoffAlertItem],
        min_priority: &str,
        ignore_rate_limited: bool,
        now: DateTime<Utc>,
    ) -> AlertTrackerDelta {
        let prev_top_key = self.queue.first().map(|e| {
            (
                e.source_id.clone(),
                e.item.id.clone(),
                e.item.updated_at.clone(),
            )
        });

        let mut valid_ids = HashSet::new();
        let mut newly_enqueued = false;

        for item in items {
            if !item_passes_filters(item, min_priority, ignore_rate_limited, now) {
                continue;
            }
            valid_ids.insert(item.id.clone());
            let key = (source.id.clone(), item.id.clone());
            if self.is_locally_suppressed(&key, &item.updated_at, now) {
                continue;
            }
            let already_seen = self
                .seen_versions
                .get(&key)
                .map(|v| v == &item.updated_at)
                .unwrap_or(false);
            if already_seen {
                continue;
            }

            let ack_url = resolve_ack_url(source, item).unwrap_or_default();
            let entry = ActiveAlertEntry {
                source_id: source.id.clone(),
                source_name: resolved_source_name.to_string(),
                item: item.clone(),
                ack_url,
            };
            self.seen_versions.insert(key, item.updated_at.clone());
            if let Some(pos) = self
                .queue
                .iter()
                .position(|e| e.source_id == source.id && e.item.id == item.id)
            {
                self.queue[pos] = entry;
            } else {
                self.queue.push(entry);
            }
            newly_enqueued = true;
        }

        // Auto-remove any previously active items from this source that disappeared from snapshot
        let before_len = self.queue.len();
        self.queue
            .retain(|e| e.source_id != source.id || valid_ids.contains(&e.item.id));
        let removed_any = self.queue.len() < before_len;

        self.sort_queue();

        let next_top_key = self.queue.first().map(|e| {
            (
                e.source_id.clone(),
                e.item.id.clone(),
                e.item.updated_at.clone(),
            )
        });

        if self.queue.is_empty() {
            return AlertTrackerDelta {
                show: None,
                hide: prev_top_key.is_some() && removed_any,
                queue_total: 0,
            };
        }

        let should_show = newly_enqueued || next_top_key != prev_top_key;
        AlertTrackerDelta {
            show: if should_show {
                self.queue.first().cloned()
            } else {
                None
            },
            hide: false,
            queue_total: self.queue.len(),
        }
    }

    pub fn on_upsert(
        &mut self,
        source: &RemoteHandoffSource,
        resolved_source_name: &str,
        item: HandoffAlertItem,
        min_priority: &str,
        ignore_rate_limited: bool,
        now: DateTime<Utc>,
    ) -> AlertTrackerDelta {
        if !item_passes_filters(&item, min_priority, ignore_rate_limited, now) {
            return self.on_removed(&source.id, &item.id);
        }
        let key = (source.id.clone(), item.id.clone());
        if self.is_locally_suppressed(&key, &item.updated_at, now) {
            return AlertTrackerDelta {
                show: None,
                hide: false,
                queue_total: self.queue.len(),
            };
        }
        let already_seen = self
            .seen_versions
            .get(&key)
            .map(|v| v == &item.updated_at)
            .unwrap_or(false);
        if already_seen {
            return AlertTrackerDelta {
                show: None,
                hide: false,
                queue_total: self.queue.len(),
            };
        }

        let ack_url = resolve_ack_url(source, &item).unwrap_or_default();
        let entry = ActiveAlertEntry {
            source_id: source.id.clone(),
            source_name: resolved_source_name.to_string(),
            item: item.clone(),
            ack_url,
        };
        self.seen_versions.insert(key, item.updated_at.clone());
        if let Some(pos) = self
            .queue
            .iter()
            .position(|e| e.source_id == source.id && e.item.id == item.id)
        {
            self.queue[pos] = entry;
        } else {
            self.queue.push(entry);
        }
        self.sort_queue();

        AlertTrackerDelta {
            show: self.queue.first().cloned(),
            hide: false,
            queue_total: self.queue.len(),
        }
    }

    pub fn on_removed(&mut self, source_id: &str, item_id: &str) -> AlertTrackerDelta {
        let prev_top_was_target = self
            .queue
            .first()
            .map(|e| e.source_id == source_id && e.item.id == item_id)
            .unwrap_or(false);

        let before = self.queue.len();
        self.queue
            .retain(|e| !(e.source_id == source_id && e.item.id == item_id));
        if self.queue.len() == before {
            return AlertTrackerDelta {
                show: None,
                hide: false,
                queue_total: self.queue.len(),
            };
        }

        if self.queue.is_empty() {
            AlertTrackerDelta {
                show: None,
                hide: prev_top_was_target,
                queue_total: 0,
            }
        } else if prev_top_was_target {
            AlertTrackerDelta {
                show: self.queue.first().cloned(),
                hide: false,
                queue_total: self.queue.len(),
            }
        } else {
            AlertTrackerDelta {
                show: None,
                hide: false,
                queue_total: self.queue.len(),
            }
        }
    }

    pub fn on_remote_acked(
        &mut self,
        source_id: &str,
        item_id: &str,
        action: &str,
        snoozed_until: Option<&str>,
    ) -> AlertTrackerDelta {
        let key = (source_id.to_string(), item_id.to_string());
        if action.eq_ignore_ascii_case("snooze") {
            if let Some(snz) = snoozed_until.and_then(|s| DateTime::parse_from_rfc3339(s).ok()) {
                self.local_snoozed_until
                    .insert(key, snz.with_timezone(&Utc));
            }
        }
        self.on_removed(source_id, item_id)
    }

    pub fn on_local_action(
        &mut self,
        source_id: &str,
        item_id: &str,
        item_updated_at: &str,
        action: &str,
        snooze_minutes: u32,
        now: DateTime<Utc>,
    ) -> AlertTrackerDelta {
        let key = (source_id.to_string(), item_id.to_string());
        match action {
            "snooze" => {
                let mins = i64::from(snooze_minutes.clamp(1, 1440));
                self.local_snoozed_until
                    .insert(key, now + chrono::Duration::minutes(mins));
            }
            "dismiss" => {
                self.local_dismissed
                    .insert(key, item_updated_at.to_string());
            }
            "opened" => {
                self.seen_versions.insert(key, item_updated_at.to_string());
            }
            _ => {}
        }
        self.on_removed(source_id, item_id)
    }
}

// ---------- HTTP Client Helpers (Snapshot, Test Connection, Ack) ----------

fn build_handoff_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) OmniAssistant/{CURRENT_VERSION}"
        ))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("初始化网络客户端失败: {e}"))
}

fn build_sse_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) OmniAssistant/{CURRENT_VERSION}"
        ))
        .connect_timeout(Duration::from_secs(10))
        .tcp_keepalive(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("初始化 SSE 客户端失败: {e}"))
}

pub async fn fetch_handoff_snapshot(
    source: &RemoteHandoffSource,
    min_priority: &str,
    ignore_rate_limited: bool,
) -> Result<HandoffSnapshotResponse, String> {
    let url = build_handoff_query_url(&source.endpoint_url, min_priority, ignore_rate_limited)?;
    let client = build_handoff_http_client(15)?;
    let mut req = client.get(&url).header("Accept", "application/json");
    if let Some((hname, hval)) = build_auth_header(&source.auth_header_name, &source.auth_token) {
        req = req.header(hname, hval);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("连接服务端失败: {e}"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("鉴权失败（401 Unauthorized）：请检查令牌是否正确或已被轮换/撤销".to_string());
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err("触发服务端速率限制（429 Too Many Requests），稍后自动重试".to_string());
    }
    if !status.is_success() {
        return Err(format!("服务端返回异常状态 {status}"));
    }
    resp.json::<HandoffSnapshotResponse>()
        .await
        .map_err(|e| format!("解析 omni.handoff.v1 响应失败: {e}"))
}

pub async fn test_handoff_source_connection(
    source: &RemoteHandoffSource,
    min_priority: &str,
    ignore_rate_limited: bool,
) -> Result<HandoffConnectionTestResult, String> {
    let started = Instant::now();
    let snap = fetch_handoff_snapshot(source, min_priority, ignore_rate_limited).await?;
    let latency_ms = started.elapsed().as_millis() as u64;
    let now = Utc::now();
    let pending_count = snap
        .items
        .iter()
        .filter(|it| item_passes_filters(it, min_priority, ignore_rate_limited, now))
        .count();
    let source_name = if !snap.source_name.trim().is_empty() {
        snap.source_name.clone()
    } else if !source.name.trim().is_empty() {
        source.name.clone()
    } else {
        "远程接力源".to_string()
    };
    let schema = if snap.schema_version.is_empty() {
        HANDOFF_PROTOCOL_VERSION.to_string()
    } else {
        snap.schema_version.clone()
    };

    Ok(HandoffConnectionTestResult {
        ok: true,
        source_name: source_name.clone(),
        schema_version: schema,
        pending_count,
        total_count: snap.items.len(),
        latency_ms,
        message: format!(
            "连接成功（{source_name} · {latency_ms}ms）：当前待处理强提醒 {pending_count} 条"
        ),
    })
}

pub async fn send_handoff_ack(
    ack_url: &str,
    auth_header_name: &str,
    auth_token: &str,
    action: &str,
    snooze_minutes: u32,
) -> Result<(), String> {
    let trimmed = ack_url.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("无效 ack_url: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("ack_url 仅允许 http/https".to_string());
    }
    let client = build_handoff_http_client(10)?;
    let mut req = client.post(parsed).json(&serde_json::json!({
        "action": action,
        "snooze_minutes": snooze_minutes.clamp(1, 1440),
    }));
    if let Some((hname, hval)) = build_auth_header(auth_header_name, auth_token) {
        req = req.header(hname, hval);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("发送 ack 回执失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("ack 回执返回状态 {}", resp.status()));
    }
    Ok(())
}

// ---------- Runtime Supervisor Manager ----------

pub type AlertShowCallback = Arc<dyn Fn(AttentionAlertPayload) + Send + Sync>;
pub type AlertHideCallback = Arc<dyn Fn() + Send + Sync>;
pub type StatusChangedCallback = Arc<dyn Fn() + Send + Sync>;

pub struct PluginRuntimeManager {
    cancel_tx: Mutex<Option<watch::Sender<bool>>>,
    handles: Mutex<Vec<JoinHandle<()>>>,
    tracker: Arc<Mutex<AlertDedupeTracker>>,
    status: Arc<RwLock<PluginRuntimeStatus>>,
    source_states: Arc<RwLock<HashMap<String, SourceConnectionState>>>,
    current_alert: Arc<Mutex<Option<AttentionAlertPayload>>>,
    alert_seq: std::sync::atomic::AtomicU64,
    active_config: Arc<RwLock<RemoteHandoffPluginConfig>>,
}

impl Default for PluginRuntimeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginRuntimeManager {
    pub fn new() -> Self {
        Self {
            cancel_tx: Mutex::new(None),
            handles: Mutex::new(Vec::new()),
            tracker: Arc::new(Mutex::new(AlertDedupeTracker::default())),
            status: Arc::new(RwLock::new(PluginRuntimeStatus::default())),
            source_states: Arc::new(RwLock::new(HashMap::new())),
            current_alert: Arc::new(Mutex::new(None)),
            alert_seq: std::sync::atomic::AtomicU64::new(0),
            active_config: Arc::new(RwLock::new(RemoteHandoffPluginConfig::default())),
        }
    }

    pub fn next_sequence(&self) -> u64 {
        self.alert_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1
    }

    pub fn status_snapshot(&self) -> PluginRuntimeStatus {
        let mut st = self.status.read().map(|g| g.clone()).unwrap_or_default();
        if let Ok(map) = self.source_states.read() {
            let mut list: Vec<SourceConnectionState> = map.values().cloned().collect();
            list.sort_by(|a, b| a.source_id.cmp(&b.source_id));
            st.connected_sources = list.iter().filter(|s| s.connected).count();
            st.source_states = list;
        }
        if let Ok(tr) = self.tracker.lock() {
            st.pending_alerts = tr.active_count();
        }
        st
    }

    pub fn current_alert(&self) -> Option<AttentionAlertPayload> {
        self.current_alert.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_current_alert(&self, payload: Option<AttentionAlertPayload>) {
        if let Ok(mut guard) = self.current_alert.lock() {
            *guard = payload;
        }
    }

    pub fn get_active_config(&self) -> RemoteHandoffPluginConfig {
        self.active_config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Stop all running background tasks cleanly (ZERO sockets, ZERO timers).
    pub fn stop_all(&self) {
        if let Ok(mut tx_slot) = self.cancel_tx.lock() {
            if let Some(tx) = tx_slot.take() {
                let _ = tx.send(true);
            }
        }
        if let Ok(mut handles) = self.handles.lock() {
            for h in handles.drain(..) {
                h.abort();
            }
        }
        if let Ok(mut map) = self.source_states.write() {
            map.clear();
        }
        if let Ok(mut st) = self.status.write() {
            st.running = false;
            st.active_sources = 0;
            st.connected_sources = 0;
        }
    }

    /// Reconcile background listeners with on-disk plugin install/enable/config state.
    /// Guarantees ZERO network connections when uninstalled, disabled, or in DND mode.
    pub fn reconcile(
        self: &Arc<Self>,
        home_dir: &Path,
        theme: String,
        on_show: AlertShowCallback,
        on_hide: AlertHideCallback,
        on_status_changed: StatusChangedCallback,
    ) {
        self.stop_all();

        let installed_and_enabled =
            is_plugin_installed_and_enabled(home_dir, REMOTE_HANDOFF_PLUGIN_ID);
        let raw_cfg = load_plugin_config_raw(home_dir, REMOTE_HANDOFF_PLUGIN_ID);
        let cfg = RemoteHandoffPluginConfig::from_json_value(&raw_cfg);
        if let Ok(mut guard) = self.active_config.write() {
            *guard = cfg.clone();
        }

        let active_sources: Vec<RemoteHandoffSource> = cfg
            .sources
            .iter()
            .filter(|s| s.enabled && !s.endpoint_url.trim().is_empty())
            .cloned()
            .collect();

        if !installed_and_enabled || cfg.dnd_enabled || active_sources.is_empty() {
            if let Ok(mut st) = self.status.write() {
                st.running = false;
                st.dnd_enabled = cfg.dnd_enabled;
                st.active_sources = active_sources.len();
                st.connected_sources = 0;
                st.last_error = None;
            }
            // Hide any remote alert currently displayed when plugin disabled or DND enabled
            let should_hide = self
                .current_alert
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|p| !p.is_local_test))
                .unwrap_or(false);
            if should_hide {
                self.set_current_alert(None);
                on_hide();
            }
            on_status_changed();
            return;
        }

        let (tx, rx) = watch::channel(false);
        if let Ok(mut slot) = self.cancel_tx.lock() {
            *slot = Some(tx);
        }
        if let Ok(mut st) = self.status.write() {
            st.running = true;
            st.dnd_enabled = false;
            st.active_sources = active_sources.len();
            st.last_error = None;
        }

        let mut spawned = Vec::with_capacity(active_sources.len());
        for source in active_sources {
            let mgr = Arc::clone(self);
            let cfg_clone = cfg.clone();
            let rx_clone = rx.clone();
            let theme_clone = theme.clone();
            let show_cb = Arc::clone(&on_show);
            let hide_cb = Arc::clone(&on_hide);
            let status_cb = Arc::clone(&on_status_changed);
            let handle = tauri::async_runtime::spawn(async move {
                run_source_supervisor(
                    mgr,
                    source,
                    cfg_clone,
                    theme_clone,
                    rx_clone,
                    show_cb,
                    hide_cb,
                    status_cb,
                )
                .await;
            });
            spawned.push(handle);
        }

        if let Ok(mut hguard) = self.handles.lock() {
            *hguard = spawned;
        }
        on_status_changed();
    }

    pub fn handle_local_user_response(
        &self,
        action: &str,
        snooze_override: Option<u32>,
        home_dir: &Path,
        theme: &str,
        on_show: &AlertShowCallback,
        on_hide: &AlertHideCallback,
    ) -> Option<(AttentionAlertPayload, Option<(String, String)>)> {
        let current = self.current_alert.lock().ok().and_then(|mut g| g.take())?;
        if action == "hide_only" || current.is_local_test {
            on_hide();
            return Some((current, None));
        }

        let cfg = RemoteHandoffPluginConfig::from_json_value(&load_plugin_config_raw(
            home_dir,
            REMOTE_HANDOFF_PLUGIN_ID,
        ));
        let snooze_mins = snooze_override.unwrap_or(cfg.snooze_minutes).clamp(1, 1440);
        let auth_pair = cfg
            .sources
            .iter()
            .find(|s| s.id == current.source_id)
            .map(|s| (s.auth_header_name.clone(), s.auth_token.clone()));

        let delta = self
            .tracker
            .lock()
            .map(|mut tr| {
                tr.on_local_action(
                    &current.source_id,
                    &current.item.id,
                    &current.item.updated_at,
                    action,
                    snooze_mins,
                    Utc::now(),
                )
            })
            .unwrap_or_default();

        if let Some(next_entry) = delta.show {
            let next_payload = self.build_alert_payload(
                &next_entry,
                &cfg,
                delta.queue_total,
                theme.to_string(),
                false,
            );
            self.set_current_alert(Some(next_payload.clone()));
            on_show(next_payload);
        } else {
            on_hide();
        }

        Some((current, auth_pair))
    }

    fn build_alert_payload(
        &self,
        entry: &ActiveAlertEntry,
        cfg: &RemoteHandoffPluginConfig,
        queue_total: usize,
        theme: String,
        is_local_test: bool,
    ) -> AttentionAlertPayload {
        AttentionAlertPayload {
            source_id: entry.source_id.clone(),
            source_name: entry.source_name.clone(),
            item: entry.item.clone(),
            ack_url: entry.ack_url.clone(),
            snooze_minutes: cfg.snooze_minutes.clamp(1, 1440),
            launch_container: cfg.launch_container.clone(),
            enable_sound: cfg.enable_sound,
            dnd_enabled: cfg.dnd_enabled,
            is_local_test,
            queue_total: queue_total.max(1),
            theme,
            sequence: self.next_sequence(),
        }
    }

    fn apply_delta(
        &self,
        delta: AlertTrackerDelta,
        cfg: &RemoteHandoffPluginConfig,
        theme: &str,
        on_show: &AlertShowCallback,
        on_hide: &AlertHideCallback,
    ) {
        if let Some(entry) = delta.show {
            let payload =
                self.build_alert_payload(&entry, cfg, delta.queue_total, theme.to_string(), false);
            self.set_current_alert(Some(payload.clone()));
            on_show(payload);
        } else if delta.hide {
            let is_test = self
                .current_alert
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|p| p.is_local_test))
                .unwrap_or(false);
            if !is_test {
                self.set_current_alert(None);
                on_hide();
            }
        }
    }

    fn update_source_state(
        &self,
        source_id: &str,
        source_name: &str,
        mode: &str,
        connected: bool,
        last_error: Option<String>,
        event_arrived: bool,
    ) {
        let now = Utc::now().to_rfc3339();
        if let Ok(mut map) = self.source_states.write() {
            let prev_event_at = map.get(source_id).and_then(|s| s.last_event_at.clone());
            map.insert(
                source_id.to_string(),
                SourceConnectionState {
                    source_id: source_id.to_string(),
                    source_name: source_name.to_string(),
                    mode: mode.to_string(),
                    connected,
                    last_event_at: if event_arrived {
                        Some(now.clone())
                    } else {
                        prev_event_at
                    },
                    last_error: last_error.clone(),
                },
            );
        }
        if let Ok(mut st) = self.status.write() {
            if event_arrived {
                st.last_event_at = Some(now);
            }
            if last_error.is_some() {
                st.last_error = last_error;
            } else if connected {
                st.last_error = None;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_source_supervisor(
    mgr: Arc<PluginRuntimeManager>,
    source: RemoteHandoffSource,
    cfg: RemoteHandoffPluginConfig,
    theme: String,
    mut cancel_rx: watch::Receiver<bool>,
    on_show: AlertShowCallback,
    on_hide: AlertHideCallback,
    on_status_changed: StatusChangedCallback,
) {
    let eff_min_priority = source
        .min_priority
        .as_deref()
        .unwrap_or(&cfg.min_priority)
        .to_string();
    let eff_ignore_rl = source
        .ignore_rate_limited
        .unwrap_or(cfg.ignore_rate_limited);
    let use_sse =
        !source.transport.eq_ignore_ascii_case("poll") && !source.stream_url.trim().is_empty();
    let poll_secs = source.poll_interval_sec.clamp(10, 3600);
    let mut backoff_idx: usize = 0;
    const BACKOFF_SECS: [u64; 4] = [2, 5, 15, 30];

    let mut display_name = if source.name.trim().is_empty() {
        source.id.clone()
    } else {
        source.name.clone()
    };

    loop {
        if *cancel_rx.borrow() {
            return;
        }

        if use_sse {
            match run_single_sse_session(
                &mgr,
                &source,
                &mut display_name,
                &cfg,
                &eff_min_priority,
                eff_ignore_rl,
                &theme,
                &mut cancel_rx,
                &on_show,
                &on_hide,
                &on_status_changed,
            )
            .await
            {
                Ok(connected_once) => {
                    if *cancel_rx.borrow() {
                        return;
                    }
                    if connected_once {
                        backoff_idx = 0;
                    }
                }
                Err(err) => {
                    mgr.update_source_state(
                        &source.id,
                        &display_name,
                        "sse_fallback_poll",
                        false,
                        Some(err),
                        false,
                    );
                    on_status_changed();
                }
            }

            if *cancel_rx.borrow() {
                return;
            }

            // Fallback snapshot poll immediately after SSE disconnect
            run_single_poll(
                &mgr,
                &source,
                &mut display_name,
                &cfg,
                &eff_min_priority,
                eff_ignore_rl,
                &theme,
                "poll_fallback",
                &on_show,
                &on_hide,
                &on_status_changed,
            )
            .await;

            let wait_secs = BACKOFF_SECS[backoff_idx.min(BACKOFF_SECS.len() - 1)];
            backoff_idx = (backoff_idx + 1).min(BACKOFF_SECS.len() - 1);
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(wait_secs)) => {}
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        return;
                    }
                }
            }
        } else {
            run_single_poll(
                &mgr,
                &source,
                &mut display_name,
                &cfg,
                &eff_min_priority,
                eff_ignore_rl,
                &theme,
                "poll",
                &on_show,
                &on_hide,
                &on_status_changed,
            )
            .await;

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(poll_secs)) => {}
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        return;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_single_poll(
    mgr: &Arc<PluginRuntimeManager>,
    source: &RemoteHandoffSource,
    display_name: &mut String,
    cfg: &RemoteHandoffPluginConfig,
    min_priority: &str,
    ignore_rate_limited: bool,
    theme: &str,
    mode_label: &str,
    on_show: &AlertShowCallback,
    on_hide: &AlertHideCallback,
    on_status_changed: &StatusChangedCallback,
) {
    match fetch_handoff_snapshot(source, min_priority, ignore_rate_limited).await {
        Ok(snap) => {
            if !snap.source_name.trim().is_empty() {
                *display_name = snap.source_name.clone();
            }
            let delta = mgr
                .tracker
                .lock()
                .map(|mut tr| {
                    tr.on_snapshot(
                        source,
                        display_name,
                        &snap.items,
                        min_priority,
                        ignore_rate_limited,
                        Utc::now(),
                    )
                })
                .unwrap_or_default();
            mgr.update_source_state(&source.id, display_name, mode_label, true, None, true);
            mgr.apply_delta(delta, cfg, theme, on_show, on_hide);
            on_status_changed();
        }
        Err(err) => {
            mgr.update_source_state(
                &source.id,
                display_name,
                mode_label,
                false,
                Some(err),
                false,
            );
            on_status_changed();
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_single_sse_session(
    mgr: &Arc<PluginRuntimeManager>,
    source: &RemoteHandoffSource,
    display_name: &mut String,
    cfg: &RemoteHandoffPluginConfig,
    min_priority: &str,
    ignore_rate_limited: bool,
    theme: &str,
    cancel_rx: &mut watch::Receiver<bool>,
    on_show: &AlertShowCallback,
    on_hide: &AlertHideCallback,
    on_status_changed: &StatusChangedCallback,
) -> Result<bool, String> {
    let sse_url = build_handoff_query_url(&source.stream_url, min_priority, ignore_rate_limited)?;
    let client = build_sse_http_client()?;
    let mut req = client
        .get(&sse_url)
        .header("Accept", "text/event-stream")
        .header("Cache-Control", "no-cache");
    if let Some((hname, hval)) = build_auth_header(&source.auth_header_name, &source.auth_token) {
        req = req.header(hname, hval);
    }

    let resp = tokio::select! {
        res = req.send() => res.map_err(|e| format!("SSE 连接失败: {e}"))?,
        _ = cancel_rx.changed() => {
            if *cancel_rx.borrow() {
                return Ok(false);
            }
            return Err("SSE 连接取消".to_string());
        }
    };

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("SSE 鉴权失败（401 Unauthorized）".to_string());
    }
    if !status.is_success() {
        return Err(format!("SSE 流返回异常状态 {status}"));
    }

    mgr.update_source_state(&source.id, display_name, "sse", true, None, false);
    on_status_changed();

    let mut parser = SseFrameParser::default();
    let mut stream = resp.bytes_stream();
    let reconcile_secs = (source.poll_interval_sec.clamp(10, 3600) * 3).max(90);
    let mut reconcile_interval = tokio::time::interval(Duration::from_secs(reconcile_secs));
    reconcile_interval.tick().await; // skip initial immediate tick

    loop {
        tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Ok(true);
                }
            }
            _ = reconcile_interval.tick() => {
                // Low-frequency safety reconciliation while SSE stays healthy
                if let Ok(snap) = fetch_handoff_snapshot(source, min_priority, ignore_rate_limited).await {
                    if !snap.source_name.trim().is_empty() {
                        *display_name = snap.source_name.clone();
                    }
                    let delta = mgr
                        .tracker
                        .lock()
                        .map(|mut tr| {
                            tr.on_snapshot(
                                source,
                                display_name,
                                &snap.items,
                                min_priority,
                                ignore_rate_limited,
                                Utc::now(),
                            )
                        })
                        .unwrap_or_default();
                    mgr.apply_delta(delta, cfg, theme, on_show, on_hide);
                    on_status_changed();
                }
            }
            maybe_chunk = stream.next() => {
                match maybe_chunk {
                    Some(Ok(bytes)) => {
                        let text = String::from_utf8_lossy(&bytes);
                        let frames = parser.push_chunk(&text);
                        for frame in frames {
                            handle_sse_frame(
                                mgr,
                                source,
                                display_name,
                                &frame,
                                cfg,
                                min_priority,
                                ignore_rate_limited,
                                theme,
                                on_show,
                                on_hide,
                                on_status_changed,
                            );
                        }
                    }
                    Some(Err(e)) => {
                        return Err(format!("SSE 流读取中断: {e}"));
                    }
                    None => {
                        return Ok(true);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_sse_frame(
    mgr: &Arc<PluginRuntimeManager>,
    source: &RemoteHandoffSource,
    display_name: &mut String,
    frame: &SseFrame,
    cfg: &RemoteHandoffPluginConfig,
    min_priority: &str,
    ignore_rate_limited: bool,
    theme: &str,
    on_show: &AlertShowCallback,
    on_hide: &AlertHideCallback,
    on_status_changed: &StatusChangedCallback,
) {
    let delta = match frame.event.as_str() {
        "snapshot" => match serde_json::from_str::<HandoffSnapshotResponse>(&frame.data) {
            Ok(snap) => {
                if !snap.source_name.trim().is_empty() {
                    *display_name = snap.source_name.clone();
                }
                mgr.tracker
                    .lock()
                    .map(|mut tr| {
                        tr.on_snapshot(
                            source,
                            display_name,
                            &snap.items,
                            min_priority,
                            ignore_rate_limited,
                            Utc::now(),
                        )
                    })
                    .unwrap_or_default()
            }
            Err(_) => return,
        },
        "alert_upsert" => match serde_json::from_str::<HandoffUpsertEvent>(&frame.data) {
            Ok(ev) => mgr
                .tracker
                .lock()
                .map(|mut tr| {
                    tr.on_upsert(
                        source,
                        display_name,
                        ev.item,
                        min_priority,
                        ignore_rate_limited,
                        Utc::now(),
                    )
                })
                .unwrap_or_default(),
            Err(_) => return,
        },
        "alert_removed" => match serde_json::from_str::<HandoffRemovedEvent>(&frame.data) {
            Ok(ev) => {
                let _ = &ev.reason;
                mgr.tracker
                    .lock()
                    .map(|mut tr| tr.on_removed(&source.id, &ev.id))
                    .unwrap_or_default()
            }
            Err(_) => return,
        },
        "alert_acked" => match serde_json::from_str::<HandoffAckedEvent>(&frame.data) {
            Ok(ev) => mgr
                .tracker
                .lock()
                .map(|mut tr| {
                    tr.on_remote_acked(&source.id, &ev.id, &ev.action, ev.snoozed_until.as_deref())
                })
                .unwrap_or_default(),
            Err(_) => return,
        },
        _ => return,
    };

    mgr.update_source_state(&source.id, display_name, "sse", true, None, true);
    mgr.apply_delta(delta, cfg, theme, on_show, on_hide);
    on_status_changed();
}

/// Helper for unit testing / external callers to read raw token for an existing source ID without
/// ever round-tripping the secret through the frontend.
pub fn resolve_stored_source_token(home_dir: &Path, source_id: &str) -> Option<String> {
    let raw = load_plugin_config_raw(home_dir, REMOTE_HANDOFF_PLUGIN_ID);
    let cfg = RemoteHandoffPluginConfig::from_json_value(&raw);
    cfg.sources
        .into_iter()
        .find(|s| s.id == source_id && !s.auth_token.trim().is_empty())
        .map(|s| s.auth_token)
}

/// Helper for loading home-dir path inside tests.
pub fn plugin_runtime_home_config_path(home_dir: &Path) -> PathBuf {
    crate::core::paths::plugin_config_path(home_dir, REMOTE_HANDOFF_PLUGIN_ID)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn sample_source(endpoint: &str, stream: &str) -> RemoteHandoffSource {
        RemoteHandoffSource {
            id: "src-demo".into(),
            name: "Example Server".into(),
            enabled: true,
            protocol: HANDOFF_PROTOCOL_VERSION.into(),
            endpoint_url: endpoint.into(),
            stream_url: stream.into(),
            ack_url_template: format!("{endpoint}/{{id}}/ack"),
            auth_header_name: "Authorization".into(),
            auth_token: "omh_v1_demo_token_abc123".into(),
            transport: "sse_with_poll_fallback".into(),
            poll_interval_sec: 15,
            min_priority: None,
            ignore_rate_limited: None,
        }
    }

    fn sample_item(id: &str, priority: &str, updated_at: &str) -> HandoffAlertItem {
        HandoffAlertItem {
            id: id.into(),
            title: format!("Task {id}"),
            summary: "Complete interactive verification".into(),
            value_badge: format!("{priority} / High Value"),
            priority: priority.into(),
            mode: "replayable".into(),
            status: "queued".into(),
            steps: vec!["Step 1".into(), "Step 2".into()],
            action_url: format!(
                "https://your-service.example.com/?tab=sandbox&handoff={id}&autolaunch=1"
            ),
            launch_mode: "browser_app".into(),
            expires_at: None,
            created_at: "2026-12-29T08:00:00Z".into(),
            updated_at: updated_at.into(),
            rate_limited: false,
            snoozed_until: None,
            ack_url: Some(format!(
                "https://your-service.example.com/api/integrations/handoff-alerts/{id}/ack"
            )),
        }
    }

    #[test]
    fn debug_formatting_redacts_all_auth_tokens() {
        let src = sample_source(
            "https://your-service.example.com/api/integrations/handoff-alerts",
            "https://your-service.example.com/api/integrations/handoff-alerts/stream",
        );
        let cfg = RemoteHandoffPluginConfig {
            sources: vec![src.clone()],
            ..Default::default()
        };
        let dbg_src = format!("{src:?}");
        let dbg_cfg = format!("{cfg:?}");
        assert!(!dbg_src.contains("omh_v1_demo_token_abc123"));
        assert!(!dbg_cfg.contains("omh_v1_demo_token_abc123"));
        assert!(dbg_src.contains("<redacted>"));
    }

    #[test]
    fn parses_9_field_handoff_config_json_and_normalizes_auth_header() {
        let raw = r#"{
          "protocol": "omni.handoff.v1",
          "endpointUrl": "https://your-service.example.com/api/integrations/handoff-alerts",
          "streamUrl": "https://your-service.example.com/api/integrations/handoff-alerts/stream",
          "ackUrlTemplate": "https://your-service.example.com/api/integrations/handoff-alerts/{id}/ack",
          "authHeaderName": "Authorization",
          "authToken": "omh_v1_example_token",
          "pollIntervalSec": 25,
          "minPriority": "P0",
          "ignoreRateLimited": false
        }"#;
        let parsed = parse_handoff_config_json(raw).unwrap();
        assert_eq!(parsed.protocol, "omni.handoff.v1");
        assert_eq!(parsed.name, "your-service.example.com");
        assert_eq!(parsed.poll_interval_sec, 25);
        assert_eq!(parsed.min_priority, "P0");
        assert!(!parsed.ignore_rate_limited);

        // Debug redacts parsed token too
        assert!(!format!("{parsed:?}").contains("omh_v1_example_token"));

        // Authorization auto-prepends Bearer if missing, preserves if present
        assert_eq!(
            build_auth_header("Authorization", "omh_v1_example_token"),
            Some(("Authorization".into(), "Bearer omh_v1_example_token".into()))
        );
        assert_eq!(
            build_auth_header("Authorization", "Bearer already-prefixed"),
            Some(("Authorization".into(), "Bearer already-prefixed".into()))
        );
        assert_eq!(
            build_auth_header("X-Handoff-Token", "raw-key"),
            Some(("X-Handoff-Token".into(), "raw-key".into()))
        );
    }

    #[test]
    fn sse_parser_reassembles_chunked_frames_and_skips_keepalive() {
        let stream = ": keepalive\r\n\r\nid: 1\nevent: snapshot\ndata: {\"ok\":true,\"items\":[]}\n\n\
                      id: 2\nevent: alert_removed\ndata: {\"id\":\"t1\",\"reason\":\"snoozed\"}\n\n";
        let mut parser = SseFrameParser::default();
        let mut frames = Vec::new();
        for chunk in stream.as_bytes().chunks(7) {
            frames.extend(parser.push_chunk(&String::from_utf8_lossy(chunk)));
        }
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].event, "snapshot");
        assert_eq!(frames[0].id.as_deref(), Some("1"));
        assert_eq!(frames[1].event, "alert_removed");
        assert!(frames[1].data.contains("snoozed"));
    }

    #[test]
    fn dedupe_tracker_deduplicates_filters_snoozes_and_auto_dismisses() {
        let mut tr = AlertDedupeTracker::default();
        let src = sample_source(
            "https://your-service.example.com/api/integrations/handoff-alerts",
            "",
        );
        let now = DateTime::parse_from_rfc3339("2026-12-29T08:10:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let mut p2 = sample_item("low-1", "P2", "2026-12-29T08:01:00Z");
        p2.priority = "P2".into();
        let mut rl = sample_item("rl-1", "P0", "2026-12-29T08:01:00Z");
        rl.rate_limited = true;
        let p0 = sample_item("hot-1", "P0", "2026-12-29T08:01:00Z");

        // Snapshot filters out P2 (min=P1) and rate_limited=true; shows hot-1
        let d1 = tr.on_snapshot(&src, "Demo", &[p2, rl, p0.clone()], "P1", true, now);
        assert_eq!(d1.show.as_ref().map(|e| e.item.id.as_str()), Some("hot-1"));
        assert!(!d1.hide);

        // Same (id, updated_at) does NOT re-pop
        let d2 = tr.on_snapshot(&src, "Demo", std::slice::from_ref(&p0), "P1", true, now);
        assert!(d2.show.is_none());

        // Remote alert_acked auto-dismisses currently open popup
        let d3 = tr.on_remote_acked(&src.id, "hot-1", "opened", None);
        assert!(d3.hide);
        assert_eq!(d3.queue_total, 0);

        // Updated updated_at re-alerts cleanly
        let p0_v2 = sample_item("hot-1", "P0", "2026-12-29T08:15:00Z");
        let d4 = tr.on_upsert(&src, "Demo", p0_v2.clone(), "P1", true, now);
        assert_eq!(d4.show.as_ref().map(|e| e.item.id.as_str()), Some("hot-1"));

        // Local snooze suppresses during cooldown, re-alerts after cooldown expires
        let d5 = tr.on_local_action(&src.id, "hot-1", &p0_v2.updated_at, "snooze", 15, now);
        assert!(d5.hide);
        let d6 = tr.on_upsert(
            &src,
            "Demo",
            p0_v2.clone(),
            "P1",
            true,
            now + chrono::Duration::minutes(5),
        );
        assert!(d6.show.is_none());
        let d7 = tr.on_upsert(
            &src,
            "Demo",
            p0_v2,
            "P1",
            true,
            now + chrono::Duration::minutes(16),
        );
        assert_eq!(d7.show.as_ref().map(|e| e.item.id.as_str()), Some("hot-1"));
    }

    #[tokio::test]
    async fn disabled_or_uninstalled_plugin_makes_zero_network_connections() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let srv = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                hits_srv.fetch_add(1, Ordering::SeqCst);
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                    .await;
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        // Write valid source pointing at local listener, WITHOUT installing plugin
        let cfg = serde_json::json!({
            "sources": [{
                "id": "src-1",
                "name": "Local Mock",
                "enabled": true,
                "endpointUrl": format!("http://{addr}/api/integrations/handoff-alerts"),
                "streamUrl": format!("http://{addr}/api/integrations/handoff-alerts/stream"),
                "authHeaderName": "Authorization",
                "authToken": "tok-zero",
                "transport": "sse_with_poll_fallback",
                "pollIntervalSec": 10
            }],
            "dndEnabled": false
        });
        crate::services::plugin_market::write_plugin_config_raw(
            home,
            REMOTE_HANDOFF_PLUGIN_ID,
            &cfg,
        )
        .unwrap();

        let mgr = Arc::new(PluginRuntimeManager::new());
        let noop_show: AlertShowCallback = Arc::new(|_| {});
        let noop_hide: AlertHideCallback = Arc::new(|| {});
        let noop_st: StatusChangedCallback = Arc::new(|| {});

        mgr.reconcile(
            home,
            "system".into(),
            Arc::clone(&noop_show),
            Arc::clone(&noop_hide),
            Arc::clone(&noop_st),
        );
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "uninstalled plugin must make ZERO network connections"
        );
        assert!(!mgr.status_snapshot().running);

        // Now install plugin, disable it, reconcile -> STILL ZERO connections
        let catalog = crate::services::plugin_market::parse_embedded_official_catalog();
        let mut entry = catalog[0].clone();
        entry.is_official = true;
        entry.manifest_url = "http://127.0.0.1:1/unreachable-manifest.json".into();
        entry.schema_url = "http://127.0.0.1:1/unreachable-schema.json".into();
        crate::services::plugin_market::install_or_update_plugin(home, &entry)
            .await
            .unwrap();
        crate::services::plugin_market::set_plugin_enabled(home, REMOTE_HANDOFF_PLUGIN_ID, false)
            .unwrap();

        mgr.reconcile(
            home,
            "system".into(),
            Arc::clone(&noop_show),
            Arc::clone(&noop_hide),
            Arc::clone(&noop_st),
        );
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "disabled plugin must make ZERO network connections"
        );

        // Enable plugin WITH dndEnabled=true -> STILL ZERO connections
        crate::services::plugin_market::set_plugin_enabled(home, REMOTE_HANDOFF_PLUGIN_ID, true)
            .unwrap();
        let mut dnd_cfg = cfg.clone();
        dnd_cfg["dndEnabled"] = Value::Bool(true);
        crate::services::plugin_market::write_plugin_config_raw(
            home,
            REMOTE_HANDOFF_PLUGIN_ID,
            &dnd_cfg,
        )
        .unwrap();

        mgr.reconcile(home, "system".into(), noop_show, noop_hide, noop_st);
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "DND mode must pause all background connections"
        );

        mgr.stop_all();
        srv.abort();
    }

    #[tokio::test]
    async fn live_sse_stream_delivers_alert_and_auto_dismisses_over_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let srv = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 2048];
            let n = sock.read(&mut req_buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&req_buf[..n]);
            assert!(
                req_text.contains("authorization: Bearer omh_v1_loopback_tok")
                    || req_text.contains("Authorization: Bearer omh_v1_loopback_tok")
            );

            let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\n\r\n";
            sock.write_all(header.as_bytes()).await.unwrap();

            let ev1 = format!(
                "id: 1\nevent: snapshot\ndata: {}\n\n",
                serde_json::json!({
                    "ok": true,
                    "schema_version": "omni.handoff.v1",
                    "server_time": "2026-12-29T08:00:00Z",
                    "source_name": "Loopback Console",
                    "items": []
                })
            );
            sock.write_all(ev1.as_bytes()).await.unwrap();
            sock.flush().await.unwrap();

            tokio::time::sleep(Duration::from_millis(30)).await;
            let ev2 = format!(
                "id: 2\nevent: alert_upsert\ndata: {}\n\n",
                serde_json::json!({
                    "schema_version": "omni.handoff.v1",
                    "server_time": "2026-12-29T08:01:00Z",
                    "item": {
                        "id": "demo-sse-1",
                        "title": "SSE Live Verification",
                        "summary": "Verify captcha now",
                        "value_badge": "P0 / Urgent",
                        "priority": "P0",
                        "mode": "replayable",
                        "status": "queued",
                        "steps": ["Click Confirm", "Solve Captcha"],
                        "action_url": "https://your-service.example.com/?tab=sandbox&handoff=demo-sse-1&autolaunch=1",
                        "launch_mode": "browser_app",
                        "expires_at": null,
                        "created_at": "2026-12-29T08:01:00Z",
                        "updated_at": "2026-12-29T08:01:00Z",
                        "rate_limited": false,
                        "snoozed_until": null,
                        "ack_url": format!("http://{addr}/api/integrations/handoff-alerts/demo-sse-1/ack")
                    }
                })
            );
            sock.write_all(ev2.as_bytes()).await.unwrap();
            sock.flush().await.unwrap();

            tokio::time::sleep(Duration::from_millis(60)).await;
            let ev3 = "id: 3\nevent: alert_acked\ndata: {\"id\":\"demo-sse-1\",\"action\":\"opened\"}\n\n";
            sock.write_all(ev3.as_bytes()).await.unwrap();
            sock.flush().await.unwrap();

            tokio::time::sleep(Duration::from_millis(300)).await;
        });

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let catalog = crate::services::plugin_market::parse_embedded_official_catalog();
        let mut entry = catalog[0].clone();
        entry.is_official = true;
        entry.manifest_url = "http://127.0.0.1:1/unreachable-m.json".into();
        entry.schema_url = "http://127.0.0.1:1/unreachable-s.json".into();
        crate::services::plugin_market::install_or_update_plugin(home, &entry)
            .await
            .unwrap();

        let cfg = serde_json::json!({
            "sources": [{
                "id": "src-sse",
                "name": "Loopback",
                "enabled": true,
                "endpointUrl": format!("http://{addr}/api/integrations/handoff-alerts"),
                "streamUrl": format!("http://{addr}/api/integrations/handoff-alerts/stream"),
                "ackUrlTemplate": format!("http://{addr}/api/integrations/handoff-alerts/{{id}}/ack"),
                "authHeaderName": "Authorization",
                "authToken": "omh_v1_loopback_tok",
                "transport": "sse_with_poll_fallback",
                "pollIntervalSec": 30
            }],
            "minPriority": "P1",
            "ignoreRateLimited": true,
            "snoozeMinutes": 15,
            "launchContainer": "browser_app",
            "enableSound": false,
            "dndEnabled": false
        });
        crate::services::plugin_market::write_plugin_config_raw(
            home,
            REMOTE_HANDOFF_PLUGIN_ID,
            &cfg,
        )
        .unwrap();

        let shown = Arc::new(Mutex::new(Vec::<String>::new()));
        let hidden_count = Arc::new(AtomicUsize::new(0));
        let shown_cb = Arc::clone(&shown);
        let hidden_cb = Arc::clone(&hidden_count);

        let mgr = Arc::new(PluginRuntimeManager::new());
        mgr.reconcile(
            home,
            "dark".into(),
            Arc::new(move |payload| {
                shown_cb.lock().unwrap().push(payload.item.id);
            }),
            Arc::new(move || {
                hidden_cb.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::new(|| {}),
        );

        tokio::time::sleep(Duration::from_millis(240)).await;
        assert_eq!(shown.lock().unwrap().as_slice(), &["demo-sse-1"]);
        assert!(hidden_count.load(Ordering::SeqCst) >= 1);

        mgr.stop_all();
        srv.abort();
    }
}
