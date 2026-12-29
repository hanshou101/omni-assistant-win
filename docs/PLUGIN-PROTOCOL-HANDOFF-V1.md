# Universal Remote Human-Handoff Alert Protocol (`omni.handoff.v1`)

> **Protocol Version**: `omni.handoff.v1`  
> **Target Clients**: OmniAssistant optional plugin `remote-handoff-alert`, desktop companion apps, browser extensions, and mobile alert clients.  
> **Core Principles**: Vendor-neutral, zero hardcoded private domains, independent revocable Bearer Token auth, zero sensitive credentials in payloads, and cross-device real-time state sync.

---

## 1. Architecture Overview

```text
[Automation Service / AI Workflow]
      │  (1) Enqueue sanitized human-intervention task + deep link
      ▼
[omni.handoff.v1 Server]  ◄── Revocable Bearer Token ──►  [OmniAssistant Plugin: remote-handoff-alert]
      │                                                               │
      ├── GET  /api/integrations/handoff-alerts          (Poll/Snap)  │ (2) Instant SSE alert -> HWND_TOPMOST card
      ├── GET  /api/integrations/handoff-alerts/stream   (SSE + Ping) │ (3) Click "Confirm" -> open action_url
      └── POST /api/integrations/handoff-alerts/:id/ack  (Ack sync)   └──► Dismiss across all connected devices
```

---

## 2. Standard 9-Field Client Configuration JSON

Any compliant server can export the following standard **9-field JSON snippet**. Users can paste it directly into **Settings → 🧩 插件市场 → 远程人工接力强提醒 → 「📋 一键粘贴服务端配置 JSON」**:

```json
{
  "protocol": "omni.handoff.v1",
  "endpointUrl": "https://your-service.example.com/api/integrations/handoff-alerts",
  "streamUrl": "https://your-service.example.com/api/integrations/handoff-alerts/stream",
  "ackUrlTemplate": "https://your-service.example.com/api/integrations/handoff-alerts/{id}/ack",
  "authHeaderName": "Authorization",
  "authToken": "<independent-revocable-token>",
  "pollIntervalSec": 30,
  "minPriority": "P1",
  "ignoreRateLimited": true
}
```

### Field Reference

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `protocol` | `string` | Yes | Must be `"omni.handoff.v1"` |
| `endpointUrl` | `string` (HTTPS URL) | Yes | Snapshot / fallback polling endpoint |
| `streamUrl` | `string` (HTTPS URL) | No | Optional SSE stream endpoint; falls back to `endpointUrl` polling when omitted or disconnected |
| `ackUrlTemplate` | `string` (URL Template) | Yes | Receipt endpoint template; `{id}` is replaced with `encodeURIComponent(item.id)` when `item.ack_url` is absent |
| `authHeaderName` | `string` | Yes | Header name, standard value `"Authorization"` |
| `authToken` | `string` | Yes | Independent revocable token; when `authHeaderName` is `"Authorization"` (case-insensitive) and `authToken` does not start with `"Bearer "`, clients send `Authorization: Bearer <authToken>` |
| `pollIntervalSec` | `number` | No | Fallback polling interval in seconds (default `30`, minimum `10`) |
| `minPriority` | `"P0" \| "P1" \| "P2"` | No | Minimum priority threshold for showing popups (default `"P1"`, i.e., `P0` and `P1`) |
| `ignoreRateLimited` | `boolean` | No | When `true`, skips rate-limited / cooling-down items (`include_rate_limited=0`), default `true` |

---

## 3. Authentication & Security Boundaries

1. **Independent Revocable Token**:
   - Store only locally on the user's machine (`%LOCALAPPDATA%\OmniAssistant\plugin-configs\remote-handoff-alert.json`), never in version control, never printed to logs (`Debug` output is always redacted as `<redacted>`), and never returned in plaintext to UI views.
   - Server-side tokens should be scoped exclusively to the three handoff-alert endpoints and return `401 Unauthorized` immediately upon rotation or revocation.
2. **Sanitized Payloads**:
   - Alert items (`title`, `summary`, `value_badge`, `steps`) must never contain raw passwords, API keys, session cookies, or private credentials.
3. **Zero Background Overhead When Disabled**:
   - When the plugin is uninstalled, disabled, or in Do-Not-Disturb (`dndEnabled: true`) mode, OmniAssistant stops all SSE connections and polling timers immediately (zero network requests).

---

## 4. Standard Endpoints

### 4.1 `GET /api/integrations/handoff-alerts`

**Query Parameters**:

| Parameter | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `priority` | `string` | All | Comma-separated priority filter, e.g. `P0,P1` |
| `include_rate_limited` | `0 \| 1` | `0` | Include rate-limited / cooling-down items |
| `include_snoozed` | `0 \| 1` | `0` | Include items with `snoozed_until > now` |
| `since` | ISO-8601 UTC | — | Return only items with `updated_at >= since` |

**Response (`200 OK`)**:

```json
{
  "ok": true,
  "schema_version": "omni.handoff.v1",
  "server_time": "2026-12-29T08:00:00Z",
  "source_name": "Example Automation Console",
  "items": [
    {
      "id": "demo-captcha-task",
      "title": "Verification Required: Complete Captcha",
      "summary": "Solve the interactive verification challenge and click Continue.",
      "value_badge": "P0 / High Value",
      "priority": "P0",
      "mode": "replayable",
      "status": "queued",
      "steps": [
        "Click Confirm to open the target workspace directly",
        "Complete the interactive verification challenge",
        "Return control to the automated workflow"
      ],
      "action_url": "https://your-service.example.com/?tab=sandbox&handoff=demo-captcha-task&autolaunch=1",
      "launch_mode": "browser_app",
      "expires_at": null,
      "created_at": "2026-12-29T07:55:00Z",
      "updated_at": "2026-12-29T07:55:00Z",
      "rate_limited": false,
      "snoozed_until": null,
      "ack_url": "https://your-service.example.com/api/integrations/handoff-alerts/demo-captcha-task/ack"
    }
  ]
}
```

### 4.2 `GET /api/integrations/handoff-alerts/stream` (SSE)

Accepts the same query parameters as `4.1` and responds with `Content-Type: text/event-stream; charset=utf-8`.

- `event: snapshot` — sent immediately after connecting; payload matches `4.1`.
- `event: alert_upsert` — `{ "schema_version": "omni.handoff.v1", "server_time": "...", "item": { ... } }`.
- `event: alert_removed` — `{ "schema_version": "omni.handoff.v1", "server_time": "...", "id": "...", "reason": "completed|dismissed|snoozed|rate_limited|expired|deleted" }`.
- `event: alert_acked` — `{ "schema_version": "omni.handoff.v1", "server_time": "...", "id": "...", "action": "opened|snooze|dismiss", "snoozed_until": null, "dismissed_at": null }`.
- Heartbeat comment line `: keepalive` every ~25s to prevent proxy idle timeout.

### 4.3 `POST /api/integrations/handoff-alerts/:id/ack`

Request body:

```json
{
  "action": "opened",
  "snooze_minutes": 15
}
```

- `"opened"`: records acknowledgement and broadcasts `alert_acked` so other terminals dismiss the popup while keeping the task ready for action.
- `"snooze"`: defers the alert for `snooze_minutes` (`1..1440`) and broadcasts `alert_acked` + `alert_removed`.
- `"dismiss"`: marks the alert dismissed and broadcasts `alert_acked` + `alert_removed`.

---

## 5. Client Deduplication & Launch Behavior

1. **Deduplication Key**: `(source_id, item.id, item.updated_at)`. Only `status === "queued"` items passing priority, rate-limit, expiration, and snooze filters trigger the `attention-alert` topmost card.
2. **Cross-Device Dismissal**: Receiving `alert_removed` or `alert_acked` immediately hides the active popup for that item.
3. **Launch Container**:
   - `browser_app` (default): opens `action_url` in a standalone foreground Chrome/Edge `--app=` window inheriting existing login sessions and proxy settings.
   - `browser_tab`: opens `action_url` in the system/configured default browser tab.
   - `builtin_webview`: opens `action_url` in a standalone built-in WebView2 window.

---

## 6. Custom Plugin Marketplace Registry Format

OmniAssistant's plugin marketplace reads `registry/plugins.json` (and optional custom registry URLs added in **Settings → 🧩 插件市场**). Each plugin package consists of a declarative `manifest.json` + `schema.json` with SHA-256 verification before installation to `%LOCALAPPDATA%\OmniAssistant\plugins\<plugin-id>\`.
