pub mod attention_alert;
pub mod core;
pub mod platform;
pub mod popup;
pub mod services;
pub mod topmost;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
    WindowEvent, Wry,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::watch;

use crate::attention_alert::{ATTENTION_ALERT_LABEL, EVENT_PLUGINS_UPDATED};
use crate::core::actions::{filter_and_rank_actions, ActionsConfig};
use crate::core::bridge_models::BridgeStatusSummary;
use crate::core::cli::CliCommand;
use crate::core::color::PixelMagnifierPatch;
use crate::core::file_processor::{
    inspect_multimodal_file, inspect_pdf_file, mime_from_extension, process_image_file,
    ImageProcessOp, ImageProcessResult, MultimodalFileInspect,
};
use crate::core::gesture::{
    GestureConfig, LongRightClickMode, MiddleButtonMode, RadialHookEvent, RadialMoveUpdate,
    SideButtonMode, SideButtonTrigger,
};
use crate::core::ocr::OcrResultPayload;
use crate::core::paths::{actions_yaml_path, resolve_home_dir, settings_json_path};
use crate::core::positioning::{compute_cursor_anchored_panel_position, compute_panel_position};
use crate::core::protocol::{
    ContextPayload, CursorPos, FileEntry, ImageContext, ImageSource, ScreenRect, TriggerSource,
};
use crate::core::qr::{decode_qr_from_rgba, QrScanResult};
use crate::core::radial::{
    apply_radial_runtime_states, resolve_radial_slots, RadialInteractionMode, RadialSlotItem,
    ASK_AI_COMPOSE_ACTION_ID, OPEN_FULL_PANEL_ACTION_ID,
};
use crate::core::registry_spec::ContextMenuStatus;
use crate::core::settings::{
    clamp_ocr_popup_size, clamp_quick_popup_size, default_ask_quick_prompts,
    load_or_create_settings, normalize_ask_chip_click_mode, normalize_ask_quick_prompts,
    normalize_ocr_popup_mode, normalize_quick_popup_engine, normalize_url_open_container,
    save_settings, AskQuickPrompt, LocalSettings, MediaTranscribeConfig,
    ObsidianPluginSourceConfig, SafeLocalSettingsView, StandaloneVlmConfig,
};
use crate::core::snip::SnipMode;
use crate::core::topmost::{
    normalize_topmost_border_color, TopmostHudPayload, TopmostStateSnapshot, TopmostWindowInfo,
};
use crate::core::vlm::{
    builtin_vlm_presets, resolve_vlm_config, status_from_resolved, VlmChatTurn, VlmConfigStatus,
    VlmMediaAttachment, VlmStreamEvent,
};
use crate::platform::{ClipboardMonitorHandle, MouseHookHandle};
use crate::services::bridge_client::BridgeClient;
use crate::services::config_watcher::{
    ensure_default_actions_yaml, load_actions_from_disk, save_actions_to_disk,
    spawn_actions_watcher, ActionsWatcherHandle,
};
use crate::services::executor::{
    execute_action, load_image_from_path, resolve_image_from_context_or_clipboard,
    ActionExecutionResult, ExecuteActionRequest,
};
use crate::services::memory_keeper::WebViewMemoryKeeper;
use crate::services::plugin_market::{
    build_installed_plugin_views, fetch_marketplace_catalog, install_or_update_plugin,
    load_plugin_config_raw, normalize_custom_market_sources, save_plugin_config_merged,
    set_plugin_enabled, uninstall_plugin, write_plugin_config_raw, PluginCatalogFetchResult,
    PluginMarketState, REMOTE_HANDOFF_PLUGIN_ID,
};
use crate::services::plugin_runtime::{
    parse_handoff_config_json, resolve_stored_source_token, send_handoff_ack,
    test_handoff_source_connection, AttentionAlertPayload, HandoffConnectionTestResult,
    ParsedHandoffConfig, PluginRuntimeManager, RemoteHandoffPluginConfig, RemoteHandoffSource,
};
use crate::services::plugin_sync::{
    discover_obsidian_vaults, sync_obsidian_plugin, ObsidianVaultInfo, PluginSyncResult,
};
use crate::services::snip_session::{PinImagePayload, SnipSessionSnapshot, SnipSessionStore};
use crate::services::updater::{
    check_latest_release, download_verify_and_apply_update, spawn_cleanup_old_exe,
    UpdateApplyResult, UpdateCheckResult, CURRENT_VERSION,
};
use crate::services::vlm_client::VlmClient;

pub const SUPER_PANEL_LABEL: &str = "super-panel";
pub const RADIAL_MENU_LABEL: &str = "radial-menu";
pub const SETTINGS_WINDOW_LABEL: &str = "settings";
pub const SNIP_OVERLAY_LABEL: &str = "snip-overlay";
pub const EYEDROPPER_OVERLAY_LABEL: &str = "eyedropper-overlay";
pub const QUICK_POPUP_BAR_LABEL: &str = "quick-popup-bar";
pub const QUICK_POPUP_WEB_LABEL: &str = "quick-popup-web";
pub const QUICK_POPUP_WEB_BAR_LABEL: &str = "quick-popup-web-bar";
pub const QUICK_POPUP_WEB_CONTENT_LABEL: &str = "quick-popup-web-content";
pub const TOOL_RESULT_POPUP_LABEL: &str = "tool-result-popup";
pub const TOPMOST_HUD_LABEL: &str = "topmost-hud";

const PANEL_LOGICAL_WIDTH: i32 = 620;
const PANEL_LOGICAL_HEIGHT: i32 = 540;
const PANEL_CURSOR_OFFSET: (i32, i32) = (12, 12);

const COMPACT_PANEL_LOGICAL_WIDTH: i32 = 392;
const COMPACT_PANEL_ROW_HEIGHT: i32 = 42;
const COMPACT_PANEL_CHROME_HEIGHT: i32 = 40;

pub const EVENT_CONTEXT_UPDATED: &str = "omni://context-updated";
pub const EVENT_PANEL_LAYOUT: &str = "omni://panel-layout";
pub const EVENT_RADIAL_OPEN: &str = "omni://radial-open";
pub const EVENT_RADIAL_MOVE: &str = "omni://radial-move";
pub const EVENT_RADIAL_MODE: &str = "omni://radial-mode";
pub const EVENT_RADIAL_CLOSE: &str = "omni://radial-close";
pub const EVENT_ACTIONS_UPDATED: &str = "omni://actions-updated";
pub const EVENT_SETTINGS_UPDATED: &str = "omni://settings-updated";
pub const EVENT_SETTINGS_NAVIGATE: &str = "omni://settings-navigate";
pub const EVENT_ACTIONS_ERROR: &str = "omni://actions-error";
pub const EVENT_BRIDGE_UPDATED: &str = "omni://bridge-updated";
pub const EVENT_ACTION_TOAST: &str = "omni://action-toast";
pub const EVENT_VLM_STREAM_CHUNK: &str = "omni://vlm-stream-chunk";
pub const EVENT_MULTIMODAL_RESULT: &str = "omni://multimodal-result";
pub const EVENT_PANEL_PINNED: &str = "omni://panel-pinned";
pub const EVENT_UPDATE_AVAILABLE: &str = "omni://update-available";
pub const EVENT_UPDATE_PROGRESS: &str = "omni://update-progress";

/// Grace period (ms) right after showing the panel during which transient Windows focus bounces
/// do not auto-dismiss the panel.
const BLUR_HIDE_GRACE_MS: u64 = 220;

/// Shield window (ms) after releasing physical right-button in AHK coexistence mode so an
/// elevated AHK's unswallowed fallback `Send {RButton}` cannot dismiss our Super Panel.
const COEXIST_RELEASE_SHIELD_MS: u64 = 380;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelLayoutPayload {
    pub compact: bool,
    pub reverse_order: bool,
    pub suppress_wheel_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RadialOpenPayload {
    pub mode: RadialInteractionMode,
    pub slots: Vec<RadialSlotItem>,
    pub context_label: String,
    pub deadzone_px: i32,
    pub hover_trigger_px: i32,
    pub window_size: i32,
    pub theme: String,
    pub is_clamped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_move: Option<RadialMovePayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RadialMovePayload {
    pub dx: i32,
    pub dy: i32,
    pub sector: Option<usize>,
    pub armed: bool,
    pub outer_unlocked: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RadialModePayload {
    pub mode: RadialInteractionMode,
}

#[derive(Debug, Clone)]
pub struct RadialActiveSession {
    pub source: TriggerSource,
    pub anchor: CursorPos,
    pub context: ContextPayload,
    pub foreground_hwnd: Option<isize>,
    pub slots: Vec<RadialSlotItem>,
    pub scale_factor: f64,
    pub mode: RadialInteractionMode,
}

pub struct TrayToggleItems {
    pub topmost_submenu: Submenu<Wry>,
    pub long_right_click: CheckMenuItem<Wry>,
    pub middle_click: CheckMenuItem<Wry>,
    pub radial_enabled: CheckMenuItem<Wry>,
    pub compact_anchor_panel: CheckMenuItem<Wry>,
    pub quick_popup_mode: CheckMenuItem<Wry>,
    pub double_tap_ctrl: CheckMenuItem<Wry>,
    pub auto_hide_blur: CheckMenuItem<Wry>,
    pub handoff_dnd: CheckMenuItem<Wry>,
    pub autostart: CheckMenuItem<Wry>,
    pub context_menu: CheckMenuItem<Wry>,
    pub update_item: MenuItem<Wry>,
}

pub struct AppState {
    pub home_dir: PathBuf,
    pub actions_path: PathBuf,
    pub settings_path: PathBuf,
    pub actions: RwLock<ActionsConfig>,
    pub settings: RwLock<LocalSettings>,
    pub current_context: RwLock<ContextPayload>,
    pub foreground_hwnd: Mutex<Option<isize>>,
    pub radial_session: Mutex<Option<RadialActiveSession>>,
    pub bridge_status: RwLock<BridgeStatusSummary>,
    pub bridge_client: BridgeClient,
    pub vlm_client: VlmClient,
    pub vlm_cancellers: Mutex<HashMap<String, watch::Sender<bool>>>,
    pub snip_store: SnipSessionStore,
    pub memory_keeper: WebViewMemoryKeeper,
    pub mouse_hook: Mutex<Option<MouseHookHandle>>,
    pub clipboard_monitor: ClipboardMonitorHandle,
    pub _watcher: Mutex<Option<ActionsWatcherHandle>>,
    pub app_start: Instant,
    pub last_shown_ms: AtomicU64,
    pub last_coexist_right_up_ms: AtomicU64,
    pub last_coexist_refocus_token: AtomicU64,
    pub panel_pinned: AtomicBool,
    pub auto_hide_on_blur: AtomicBool,
    pub latest_update: RwLock<Option<UpdateCheckResult>>,
    pub tray_toggles: Mutex<Option<TrayToggleItems>>,
    pub settings_window_lock: Mutex<()>,
    pub quick_popup: Mutex<popup::QuickPopupRuntime>,
    pub tool_result: Mutex<popup::ToolResultRuntime>,
    pub quick_popup_window_lock: Mutex<()>,
    pub tool_popup_window_lock: Mutex<()>,
    pub topmost_rt: Mutex<topmost::TopmostRuntime>,
    pub topmost_overlay: Mutex<Option<platform::TopmostOverlayHandle>>,
    pub topmost_hud_window_lock: Mutex<()>,
    pub plugin_runtime: Arc<PluginRuntimeManager>,
    pub plugin_catalog_cache: RwLock<Option<PluginCatalogFetchResult>>,
    pub attention_alert_window_lock: Mutex<()>,
}

impl AppState {
    pub fn elapsed_ms(&self) -> u64 {
        self.app_start.elapsed().as_millis() as u64
    }

    pub fn mark_coexist_right_up(&self) {
        self.last_coexist_right_up_ms
            .store(self.elapsed_ms().max(1), Ordering::Release);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub app_version: String,
    pub context: ContextPayload,
    pub actions_config: ActionsConfig,
    pub bridge_status: BridgeStatusSummary,
    pub context_menu_status: ContextMenuStatus,
    pub settings: SafeLocalSettingsView,
    pub home_dir: String,
    pub actions_path: String,
    pub ahk_detected: bool,
    pub ahk_elevated_above_self: bool,
    pub is_elevated: bool,
    pub raw_input_active: bool,
    pub panel_pinned: bool,
    pub autostart_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_update: Option<UpdateCheckResult>,
    pub topmost_windows: Vec<TopmostWindowInfo>,
    pub foreground_is_topmost: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToastPayload {
    ok: bool,
    message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateSafeSettingsRequest {
    theme: String,
    #[serde(default)]
    vault_path: Option<String>,
    #[serde(default = "default_true_req")]
    auto_check_update: bool,
    #[serde(default)]
    auto_install_update: bool,
    #[serde(default)]
    enable_webview_low_memory: bool,
    webview_low_memory_delay_secs: u64,
    #[serde(default)]
    extra_terminal_blacklist: Vec<String>,
    #[serde(default)]
    url_browser: Option<String>,
    #[serde(default)]
    url_browser_path: Option<String>,
    #[serde(default)]
    ask_quick_prompts: Option<Vec<AskQuickPrompt>>,
    #[serde(default)]
    ask_chip_click_mode: Option<String>,
    #[serde(default)]
    ask_default_target: Option<String>,
    #[serde(default)]
    ask_last_target_action_id: Option<String>,
    #[serde(default)]
    url_open_container: Option<String>,
    #[serde(default)]
    quick_popup_engine: Option<String>,
    #[serde(default)]
    quick_popup_width: Option<u32>,
    #[serde(default)]
    quick_popup_height: Option<u32>,
    #[serde(default)]
    ocr_popup_mode: Option<String>,
    #[serde(default)]
    ocr_auto_copy: Option<bool>,
    #[serde(default)]
    ocr_popup_width: Option<u32>,
    #[serde(default)]
    ocr_popup_height: Option<u32>,
    #[serde(default)]
    topmost_hud_enabled: Option<bool>,
    #[serde(default)]
    topmost_border_enabled: Option<bool>,
    #[serde(default)]
    topmost_badge_enabled: Option<bool>,
    #[serde(default)]
    topmost_border_color: Option<String>,
    #[serde(default)]
    plugin_market_sources: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateAskPreferencesRequest {
    #[serde(default)]
    quick_prompts: Option<Vec<AskQuickPrompt>>,
    #[serde(default)]
    reset_defaults: bool,
    #[serde(default)]
    chip_click_mode: Option<String>,
    #[serde(default)]
    default_target: Option<String>,
    #[serde(default)]
    last_target_action_id: Option<String>,
}

fn default_true_req() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncObsidianPluginRequest {
    vault_path: String,
    kind: String,
    location: String,
    #[serde(default)]
    auth_token: Option<String>,
    #[serde(default)]
    auto_sync_on_startup: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateTriggerSettingsRequest {
    #[serde(default)]
    long_right_click_enabled: Option<bool>,
    #[serde(default)]
    long_right_click_ms: Option<u64>,
    #[serde(default)]
    long_right_click_mode: Option<String>,
    #[serde(default)]
    middle_click_enabled: Option<bool>,
    #[serde(default)]
    middle_button_mode: Option<String>,
    #[serde(default)]
    double_tap_ctrl_enabled: Option<bool>,
    #[serde(default)]
    auto_hide_on_blur: Option<bool>,
    #[serde(default)]
    side_button_trigger: Option<String>,
    #[serde(default)]
    side_button_mode: Option<String>,
    #[serde(default)]
    panel_layout: Option<String>,
    #[serde(default)]
    radial_deadzone_px: Option<i32>,
    #[serde(default)]
    radial_hover_trigger_px: Option<i32>,
    #[serde(default)]
    radial_context_mode: Option<String>,
    #[serde(default)]
    url_open_mode: Option<String>,
    #[serde(default)]
    url_overflow_policy: Option<String>,
    #[serde(default)]
    url_max_encoded_chars: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateRadialSlotsRequest {
    /// Profile key: `"default"` | `"empty"` | `"text"` | `"image"` | `"files"`.
    profile: String,
    /// Exactly 8 action IDs to store for this profile, or `None` to reset to built-in defaults.
    #[serde(default)]
    slots: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActionCatalogPatchItem {
    id: String,
    enabled: bool,
    pin_to_super_panel: bool,
    contexts: Vec<crate::core::protocol::ContextKind>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateActionsCatalogRequest {
    items: Vec<ActionCatalogPatchItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartVlmStreamRequest {
    request_id: String,
    prompt: String,
    #[serde(default)]
    history: Vec<VlmChatTurn>,
    #[serde(default)]
    image_data_url: Option<String>,
    #[serde(default)]
    image_temp_path: Option<String>,
    #[serde(default)]
    media_mime: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FinishSnipRequest {
    region: ScreenRect,
    /// `"pin" | "ocr" | "vlm" | "qr" | "copy" | "archive"`
    action: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FinishSnipResponse {
    ok: bool,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pin_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProcessImageRequest {
    path: String,
    op: ImageProcessOp,
    #[serde(default)]
    quality: Option<u8>,
}

fn gesture_config_from_actions(cfg: &ActionsConfig) -> GestureConfig {
    GestureConfig {
        long_right_click_enabled: cfg.settings.long_right_click_enabled,
        long_right_click_ms: cfg.settings.long_right_click_ms,
        move_tolerance_px: cfg.settings.long_right_click_move_tolerance_px,
        long_right_click_mode: LongRightClickMode::from_config_str(
            &cfg.settings.long_right_click_mode,
        ),
        middle_click_enabled: cfg.settings.middle_click_enabled,
        middle_button_mode: MiddleButtonMode::from_config_str(&cfg.settings.middle_button_mode),
        double_tap_ctrl_enabled: cfg.settings.double_tap_ctrl_enabled,
        side_button_trigger: SideButtonTrigger::from_config_str(&cfg.settings.side_button_trigger),
        side_button_mode: SideButtonMode::from_config_str(&cfg.settings.side_button_mode),
        radial_deadzone_px: cfg.settings.radial_deadzone_px,
        radial_hover_trigger_px: cfg.settings.radial_hover_trigger_px,
    }
}

fn is_radial_enabled_in_settings(cfg: &ActionsConfig) -> bool {
    !cfg.settings
        .middle_button_mode
        .eq_ignore_ascii_case("panel_only")
        || !cfg
            .settings
            .long_right_click_mode
            .eq_ignore_ascii_case("panel")
}

fn sync_tray_checkmarks(state: &AppState, cfg: &ActionsConfig) {
    if let Ok(guard) = state.tray_toggles.lock() {
        if let Some(items) = guard.as_ref() {
            let _ = items
                .long_right_click
                .set_checked(cfg.settings.long_right_click_enabled);
            let _ = items
                .middle_click
                .set_checked(cfg.settings.middle_click_enabled);
            let _ = items
                .radial_enabled
                .set_checked(is_radial_enabled_in_settings(cfg));
            let _ = items.compact_anchor_panel.set_checked(
                !cfg.settings
                    .panel_layout
                    .eq_ignore_ascii_case("classic_full"),
            );
            let _ = items
                .double_tap_ctrl
                .set_checked(cfg.settings.double_tap_ctrl_enabled);
            let _ = items
                .auto_hide_blur
                .set_checked(cfg.settings.auto_hide_on_blur);
        }
    }
}

fn apply_actions_config_update(app: &AppHandle, state: &Arc<AppState>, new_cfg: ActionsConfig) {
    let gesture_cfg = gesture_config_from_actions(&new_cfg);
    state
        .auto_hide_on_blur
        .store(new_cfg.settings.auto_hide_on_blur, Ordering::Relaxed);
    if let Ok(mut guard) = state.actions.write() {
        *guard = new_cfg.clone();
    }
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.update_config(gesture_cfg);
        }
    }
    sync_tray_checkmarks(state, &new_cfg);
    let _ = app.emit(EVENT_ACTIONS_UPDATED, &new_cfg);
}

fn mutate_and_persist_action_settings<F>(
    app: &AppHandle,
    state: &Arc<AppState>,
    mutate: F,
) -> Result<ActionsConfig, String>
where
    F: FnOnce(&mut ActionsConfig),
{
    let mut cfg = state
        .actions
        .read()
        .map_err(|_| "actions lock poisoned".to_string())?
        .clone();
    mutate(&mut cfg);
    crate::core::actions::validate_config(&cfg).map_err(|e| e.to_string())?;
    save_actions_to_disk(&state.actions_path, &cfg)?;
    apply_actions_config_update(app, state, cfg.clone());
    Ok(cfg)
}

fn force_focus_window(window: &tauri::WebviewWindow) {
    let _ = window.set_focus();
    #[cfg(windows)]
    {
        if let Ok(hwnd) = window.hwnd() {
            platform::force_foreground_window(hwnd.0 as isize);
        }
    }
}

fn show_super_panel_with_context(
    app: &AppHandle,
    context: ContextPayload,
    foreground_hwnd: Option<isize>,
) {
    show_super_panel_with_context_mode(app, context, foreground_hwnd, false);
}

fn show_super_panel_with_context_mode(
    app: &AppHandle,
    context: ContextPayload,
    foreground_hwnd: Option<isize>,
    force_full_layout: bool,
) {
    let state = Arc::clone(&app.state::<Arc<AppState>>());
    let cursor = context.cursor;

    if let Ok(mut ctx) = state.current_context.write() {
        *ctx = context.clone();
    }
    if let Ok(mut hwnd_slot) = state.foreground_hwnd.lock() {
        *hwnd_slot = foreground_hwnd;
    }

    let low_mem_enabled = state
        .settings
        .read()
        .map(|s| s.enable_webview_low_memory)
        .unwrap_or(false);

    let is_mouse_trigger = matches!(
        context.trigger,
        TriggerSource::MiddleClick | TriggerSource::LongRightClick | TriggerSource::SideButton
    );
    let (use_compact, compact_item_count) = state
        .actions
        .read()
        .map(|cfg| {
            let want_compact = !force_full_layout
                && is_mouse_trigger
                && !cfg
                    .settings
                    .panel_layout
                    .eq_ignore_ascii_case("classic_full");
            let count = filter_and_rank_actions(&cfg, context.kind, "")
                .len()
                .clamp(1, 6);
            (want_compact, count)
        })
        .unwrap_or((false, 5));

    let monitors = platform::enumerate_monitor_work_areas();
    let (panel_rect, layout_payload) = if use_compact {
        let anchored = compute_cursor_anchored_panel_position(
            cursor,
            COMPACT_PANEL_LOGICAL_WIDTH,
            compact_item_count,
            COMPACT_PANEL_ROW_HEIGHT,
            COMPACT_PANEL_CHROME_HEIGHT,
            &monitors,
        );
        (
            ScreenRect {
                x: anchored.x,
                y: anchored.y,
                width: anchored.width.max(300),
                height: anchored.height.max(120),
            },
            PanelLayoutPayload {
                compact: true,
                reverse_order: anchored.reverse_order,
                suppress_wheel_ms: if context.trigger == TriggerSource::LongRightClick {
                    420
                } else {
                    0
                },
            },
        )
    } else {
        let placement = compute_panel_position(
            cursor,
            PANEL_LOGICAL_WIDTH,
            PANEL_LOGICAL_HEIGHT,
            &monitors,
            PANEL_CURSOR_OFFSET,
        );
        (
            ScreenRect {
                x: placement.x,
                y: placement.y,
                width: placement.width.max(360),
                height: placement.height.max(280),
            },
            PanelLayoutPayload {
                compact: false,
                reverse_order: false,
                suppress_wheel_ms: if context.trigger == TriggerSource::LongRightClick {
                    420
                } else {
                    0
                },
            },
        )
    };

    state
        .last_shown_ms
        .store(state.elapsed_ms(), Ordering::SeqCst);
    state.panel_pinned.store(false, Ordering::SeqCst);
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.set_panel_bounds(true, Some(panel_rect));
        }
    }

    let defer_focus_until_rup = context.trigger == TriggerSource::LongRightClick
        && platform::is_right_button_physically_down();
    let topmost_snap = topmost::current_topmost_snapshot(&state);
    let app_for_main = app.clone();
    let state_for_main = Arc::clone(&state);
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_for_main.get_webview_window(SUPER_PANEL_LABEL) {
            if low_mem_enabled {
                let win_for_mem = window.clone();
                state_for_main.memory_keeper.notify_will_show(move || {
                    platform::set_webview_memory_low(&win_for_mem, false);
                });
            }
            let _ = window.set_size(PhysicalSize::new(
                panel_rect.width as u32,
                panel_rect.height as u32,
            ));
            let _ = window.set_position(PhysicalPosition::new(panel_rect.x, panel_rect.y));
            let _ = window.emit(EVENT_PANEL_PINNED, false);
            let _ = window.emit(EVENT_PANEL_LAYOUT, &layout_payload);
            let _ = window.emit(topmost::EVENT_TOPMOST_UPDATED, &topmost_snap);
            let _ = window.emit(EVENT_CONTEXT_UPDATED, &context);
            // `super-panel` uses `focus: false` (`SW_SHOWNOACTIVATE`) so showing while RButton is
            // still physically held NEVER switches the foreground window (preventing AHK scripts
            // with default `CoordMode, Mouse, Window` from computing a coordinate jump and firing
            // `{wheeldown 15}` into the browser!). Focus is claimed cleanly right after RButton up.
            let _ = window.show();
            if defer_focus_until_rup {
                let app_for_focus = app_for_main.clone();
                tauri::async_runtime::spawn(async move {
                    let mut waited_ms = 0u64;
                    while platform::is_right_button_physically_down() && waited_ms < 5000 {
                        tokio::time::sleep(Duration::from_millis(8)).await;
                        waited_ms += 8;
                    }
                    // Give AHK's polling loop (~4ms) margin to observe `pan = 0` before activating.
                    tokio::time::sleep(Duration::from_millis(24)).await;
                    let app_focus_main = app_for_focus.clone();
                    let _ = app_for_focus.run_on_main_thread(move || {
                        if let Some(w) = app_focus_main.get_webview_window(SUPER_PANEL_LABEL) {
                            if w.is_visible().unwrap_or(false) {
                                force_focus_window(&w);
                            }
                        }
                    });
                });
            } else {
                force_focus_window(&window);
            }
        }
    });
}

fn format_radial_context_label(ctx: &ContextPayload) -> String {
    match ctx.kind {
        crate::core::protocol::ContextKind::Url => "链接 URL".into(),
        crate::core::protocol::ContextKind::Text => {
            let n = ctx
                .text
                .as_deref()
                .map(|s| s.trim().chars().count())
                .unwrap_or(0);
            format!("选中文本 · {n} 字")
        }
        crate::core::protocol::ContextKind::Files => {
            let n = ctx.files.as_ref().map(|f| f.len()).unwrap_or(0);
            format!("选中 {n} 个文件")
        }
        crate::core::protocol::ContextKind::Image => "图像上下文".into(),
        crate::core::protocol::ContextKind::Window => ctx
            .foreground_app
            .as_ref()
            .map(|a| format!("窗口 · {}", a.exe))
            .unwrap_or_else(|| "活动窗口".into()),
        _ => "快捷轮盘".into(),
    }
}

fn hide_radial_menu_window(app: &AppHandle) {
    let app_for_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_for_main.get_webview_window(RADIAL_MENU_LABEL) {
            let _ = win.emit(EVENT_RADIAL_CLOSE, true);
            let _ = win.hide();
        }
    });
}

/// Shared interception for `toggle_topmost` system actions across radial wheel, Super Panel,
/// and CLI so every toggle routes through `topmost::set_window_topmost_and_notify` (updating
/// overlays, floating undo HUD, dynamic tray submenu, and frontend state atomically).
fn try_execute_topmost_action(
    app: &AppHandle,
    state: &Arc<AppState>,
    cfg: &ActionsConfig,
    action_id: &str,
    fg_hwnd: Option<isize>,
) -> Option<ActionExecutionResult> {
    let act = cfg.actions.iter().find(|a| a.id == action_id)?;
    if act.kind != crate::core::actions::ActionKind::WinSystem
        || act.system_action.as_deref() != Some("toggle_topmost")
    {
        return None;
    }
    let result = match fg_hwnd {
        Some(hwnd) => match topmost::set_window_topmost_and_notify(app, state, hwnd, None, true) {
            Ok((_is_top, message)) => ActionExecutionResult::Message {
                ok: true,
                message,
                copied_text: None,
            },
            Err(e) => ActionExecutionResult::Message {
                ok: false,
                message: format!("切换窗口置顶失败: {e}"),
                copied_text: None,
            },
        },
        None => ActionExecutionResult::Message {
            ok: false,
            message: "未捕获到触发前前景窗口句柄".into(),
            copied_text: None,
        },
    };
    Some(result)
}

fn execute_radial_sector_session(
    app: &AppHandle,
    state: &Arc<AppState>,
    session: RadialActiveSession,
    sector: usize,
) {
    let Some(slot) = session.slots.get(sector).cloned() else {
        return;
    };

    if slot.is_open_panel || slot.action_id == OPEN_FULL_PANEL_ACTION_ID {
        show_super_panel_with_context_mode(app, session.context, session.foreground_hwnd, true);
        return;
    }

    if slot.action_id == ASK_AI_COMPOSE_ACTION_ID {
        let quoted_text = session
            .context
            .text
            .clone()
            .or_else(|| session.context.url.clone())
            .unwrap_or_default();
        if let Ok(mut hwnd_slot) = state.foreground_hwnd.lock() {
            *hwnd_slot = session.foreground_hwnd;
        }
        show_super_panel_with_multimodal_result(
            app,
            Some(session.context),
            &ActionExecutionResult::OpenAskCompose {
                initial_target_action_id: "google-ai-search".to_string(),
                quoted_text,
            },
        );
        return;
    }

    if let Ok(mut ctx) = state.current_context.write() {
        *ctx = session.context.clone();
    }
    if let Ok(mut hwnd_slot) = state.foreground_hwnd.lock() {
        *hwnd_slot = session.foreground_hwnd;
    }

    let app_clone = app.clone();
    let state_arc = Arc::clone(state);
    let action_id = slot.action_id.clone();
    let context = session.context;
    let fg_hwnd = session.foreground_hwnd;

    tauri::async_runtime::spawn(async move {
        let cfg = state_arc
            .actions
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| crate::core::actions::default_actions_config());
        let local_settings = state_arc
            .settings
            .read()
            .map(|s| s.clone())
            .unwrap_or_default();

        let res = if let Some(topmost_res) =
            try_execute_topmost_action(&app_clone, &state_arc, &cfg, &action_id, fg_hwnd)
        {
            topmost_res
        } else {
            execute_action(
                &cfg,
                &context,
                &ExecuteActionRequest {
                    action_id,
                    override_text: None,
                    force_truncate_url: false,
                    copy_and_open_base_url: false,
                    skip_ask_compose: false,
                    open_container_override: None,
                },
                &state_arc.bridge_client,
                &local_settings,
                fg_hwnd,
            )
            .await
        };

        match res {
            ActionExecutionResult::OpenedUrls { message, .. } => {
                let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok: true, message });
            }
            ActionExecutionResult::OpenQuickPopup {
                action_id,
                action_name,
                urls,
                message,
            } => {
                popup::spawn_open_quick_search_popup(
                    app_clone.clone(),
                    Arc::clone(&state_arc),
                    action_id,
                    action_name,
                    urls,
                    context.cursor,
                );
                let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok: true, message });
            }
            ActionExecutionResult::Message { ok, message, .. } => {
                let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok, message });
            }
            ActionExecutionResult::LaunchOverlay { overlay, mode, .. } => {
                let app_ov = app_clone.clone();
                let st_ov = Arc::clone(&state_arc);
                if overlay == "snip" {
                    let snip_mode = parse_snip_mode(mode.as_deref());
                    let cursor = platform::get_cursor_pos();
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    let (uia, wins) = platform::collect_snip_snap_candidates(fg_hwnd, cursor);
                    if let Ok(frame) = platform::capture_virtual_desktop() {
                        let bounds = frame.bounds;
                        if st_ov
                            .snip_store
                            .set_active_session(frame, snip_mode, uia, wins)
                            .is_ok()
                        {
                            let _ = launch_fullscreen_overlay(
                                &app_ov,
                                SNIP_OVERLAY_LABEL,
                                "snip-overlay",
                                "智能吸框截图",
                                bounds,
                            );
                        }
                    }
                } else if overlay == "eyedropper" {
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    if let Ok(frame) = platform::capture_virtual_desktop() {
                        let bounds = frame.bounds;
                        if st_ov
                            .snip_store
                            .set_active_session(frame, SnipMode::Toolbar, Vec::new(), Vec::new())
                            .is_ok()
                        {
                            let _ = launch_fullscreen_overlay(
                                &app_ov,
                                EYEDROPPER_OVERLAY_LABEL,
                                "eyedropper",
                                "屏幕取色器",
                                bounds,
                            );
                        }
                    }
                }
            }
            other => {
                show_super_panel_with_multimodal_result(&app_clone, Some(context), &other);
            }
        }
    });
}

fn handle_radial_hook_event(app: &AppHandle, state: &Arc<AppState>, event: RadialHookEvent) {
    match event {
        RadialHookEvent::Started {
            source,
            anchor,
            placement,
            mode,
            initial_move,
        } => {
            let extra = state
                .settings
                .read()
                .map(|s| s.extra_terminal_blacklist.clone())
                .unwrap_or_default();
            let captured = platform::capture_context_for_trigger(source, anchor, &extra);
            if captured.suppressed_by_uac || captured.is_own_window {
                if let Ok(hook_guard) = state.mouse_hook.lock() {
                    if let Some(hook) = hook_guard.as_ref() {
                        hook.cancel_radial();
                    }
                }
                return;
            }

            let (mut slots, deadzone_logical, hover_logical) = state
                .actions
                .read()
                .map(|cfg| {
                    (
                        resolve_radial_slots(&cfg, captured.payload.kind),
                        cfg.settings.radial_deadzone_px,
                        cfg.settings.radial_hover_trigger_px,
                    )
                })
                .unwrap_or_else(|_| {
                    let def = crate::core::actions::default_actions_config();
                    (resolve_radial_slots(&def, captured.payload.kind), 26, 128)
                });
            let fg_is_topmost = captured
                .foreground_hwnd
                .map(platform::is_window_topmost)
                .unwrap_or(false);
            apply_radial_runtime_states(&mut slots, fg_is_topmost);
            let theme = state
                .settings
                .read()
                .map(|s| s.theme.clone())
                .unwrap_or_else(|_| "system".into());

            // Use the exact `placement` computed synchronously on the hook thread so backend
            // sector hit-testing and frontend SVG rendering share ONE coordinate source of truth!
            let scale = (placement.scale_factor_pct as f64 / 100.0).max(0.5);
            let context_label = format_radial_context_label(&captured.payload);

            // Synchronize with live hook state AFTER context capture so we never flash a wheel
            // after an early release, and never overwrite fresh pointer movement with a stale
            // frame-0 `initial_move` snapshot!
            let live_move_now = match state
                .mouse_hook
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|h| h.radial_live_state()))
            {
                Some(platform::RadialLiveState::Inactive) => return,
                Some(platform::RadialLiveState::Active { latest_move, .. }) => {
                    latest_move.or(initial_move)
                }
                _ => initial_move,
            };

            let open_payload = RadialOpenPayload {
                mode,
                slots: slots.clone(),
                context_label,
                deadzone_px: deadzone_logical.clamp(12, 80),
                hover_trigger_px: hover_logical.clamp(32, 220),
                window_size: placement.logical_size,
                theme,
                is_clamped: placement.is_clamped,
                initial_move: live_move_now.map(|upd| RadialMovePayload {
                    dx: ((upd.dx as f64) / scale).round() as i32,
                    dy: ((upd.dy as f64) / scale).round() as i32,
                    sector: upd.sector,
                    armed: upd.armed,
                    outer_unlocked: upd.outer_unlocked,
                }),
            };

            if let Ok(mut guard) = state.radial_session.lock() {
                *guard = Some(RadialActiveSession {
                    source,
                    anchor,
                    context: captured.payload,
                    foreground_hwnd: captured.foreground_hwnd,
                    slots,
                    scale_factor: scale,
                    mode,
                });
            }

            let app_for_main = app.clone();
            let state_for_main = Arc::clone(state);
            let _ = app.run_on_main_thread(move || {
                let mut payload = open_payload;
                match state_for_main
                    .mouse_hook
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|h| h.radial_live_state()))
                {
                    Some(platform::RadialLiveState::Inactive) => return,
                    Some(platform::RadialLiveState::Active {
                        latest_move: Some(upd),
                        ..
                    }) => {
                        payload.initial_move = Some(RadialMovePayload {
                            dx: ((upd.dx as f64) / scale).round() as i32,
                            dy: ((upd.dy as f64) / scale).round() as i32,
                            sector: upd.sector,
                            armed: upd.armed,
                            outer_unlocked: upd.outer_unlocked,
                        });
                    }
                    _ => {}
                }
                if let Some(win) = app_for_main.get_webview_window(RADIAL_MENU_LABEL) {
                    let _ = win.set_focusable(false);
                    let _ = win.set_size(PhysicalSize::new(
                        placement.size as u32,
                        placement.size as u32,
                    ));
                    let _ = win.set_position(PhysicalPosition::new(placement.x, placement.y));
                    let _ = win.emit(EVENT_RADIAL_OPEN, &payload);
                    // Shown with `focus: false` (`SW_SHOWNOACTIVATE`) + `WS_EX_NOACTIVATE`:
                    // NEVER steals foreground focus from Chrome while RButton is held, so AHK
                    // scripts using default `CoordMode, Mouse, Window` see zero coordinate jump
                    // and never fire spurious `{wheeldown}` page jumps!
                    let _ = win.show();
                }
            });
        }
        RadialHookEvent::ReleaseArmed { .. } => {
            if let Ok(mut guard) = state.radial_session.lock() {
                if let Some(sess) = guard.as_mut() {
                    sess.mode = RadialInteractionMode::HoverExitActive;
                }
            }
            let app_for_main = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app_for_main.get_webview_window(RADIAL_MENU_LABEL) {
                    let _ = win.emit(
                        EVENT_RADIAL_MODE,
                        &RadialModePayload {
                            mode: RadialInteractionMode::HoverExitActive,
                        },
                    );
                }
            });
        }
        RadialHookEvent::Committed {
            source,
            anchor,
            sector,
        } => {
            hide_radial_menu_window(app);
            let existing = state.radial_session.lock().ok().and_then(|mut g| g.take());
            let session = match existing {
                Some(s) => s,
                None => {
                    // Ultra-fast 0ms blind flick (committed before radial window ever needed to show!)
                    let extra = state
                        .settings
                        .read()
                        .map(|s| s.extra_terminal_blacklist.clone())
                        .unwrap_or_default();
                    let captured = platform::capture_context_for_trigger(source, anchor, &extra);
                    if captured.suppressed_by_uac || captured.is_own_window {
                        return;
                    }
                    let slots = state
                        .actions
                        .read()
                        .map(|cfg| resolve_radial_slots(&cfg, captured.payload.kind))
                        .unwrap_or_else(|_| {
                            let def = crate::core::actions::default_actions_config();
                            resolve_radial_slots(&def, captured.payload.kind)
                        });
                    RadialActiveSession {
                        source,
                        anchor,
                        context: captured.payload,
                        foreground_hwnd: captured.foreground_hwnd,
                        slots,
                        scale_factor: 1.0,
                        mode: RadialInteractionMode::Unified,
                    }
                }
            };
            execute_radial_sector_session(app, state, session, sector);
        }
        RadialHookEvent::Cancelled => {
            if let Ok(mut guard) = state.radial_session.lock() {
                *guard = None;
            }
            hide_radial_menu_window(app);
        }
        RadialHookEvent::Moved(_) => {}
    }
}

fn emit_radial_move_update(app: &AppHandle, state: &Arc<AppState>, upd: RadialMoveUpdate) {
    let scale = state
        .radial_session
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.scale_factor))
        .or_else(|| {
            state
                .mouse_hook
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|h| h.radial_live_state()))
                .and_then(|st| match st {
                    platform::RadialLiveState::Active {
                        scale_factor_pct, ..
                    } => Some(scale_factor_pct as f64 / 100.0),
                    _ => None,
                })
        })
        .unwrap_or(1.0)
        .max(0.5);
    let payload = RadialMovePayload {
        dx: ((upd.dx as f64) / scale).round() as i32,
        dy: ((upd.dy as f64) / scale).round() as i32,
        sector: upd.sector,
        armed: upd.armed,
        outer_unlocked: upd.outer_unlocked,
    };
    let _ = app.emit_to(RADIAL_MENU_LABEL, EVENT_RADIAL_MOVE, &payload);
}

fn show_super_panel_with_multimodal_result(
    app: &AppHandle,
    context: Option<ContextPayload>,
    result: &ActionExecutionResult,
) {
    let state = Arc::clone(&app.state::<Arc<AppState>>());
    let cursor = context
        .as_ref()
        .map(|c| c.cursor)
        .unwrap_or_else(platform::get_cursor_pos);

    if let Some(ref ctx) = context {
        if let Ok(mut guard) = state.current_context.write() {
            *guard = ctx.clone();
        }
    }

    let low_mem_enabled = state
        .settings
        .read()
        .map(|s| s.enable_webview_low_memory)
        .unwrap_or(false);

    let monitors = platform::enumerate_monitor_work_areas();
    let placement = compute_panel_position(
        cursor,
        PANEL_LOGICAL_WIDTH,
        PANEL_LOGICAL_HEIGHT,
        &monitors,
        PANEL_CURSOR_OFFSET,
    );
    let panel_rect = ScreenRect {
        x: placement.x,
        y: placement.y,
        width: placement.width.max(360),
        height: placement.height.max(280),
    };

    state
        .last_shown_ms
        .store(state.elapsed_ms(), Ordering::SeqCst);
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.set_panel_bounds(true, Some(panel_rect));
        }
    }

    let defer_focus_until_rup = platform::is_right_button_physically_down();
    let app_for_main = app.clone();
    let state_for_main = Arc::clone(&state);
    let result_clone = result.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_for_main.get_webview_window(SUPER_PANEL_LABEL) {
            if low_mem_enabled {
                let win_for_mem = window.clone();
                state_for_main.memory_keeper.notify_will_show(move || {
                    platform::set_webview_memory_low(&win_for_mem, false);
                });
            }
            if let Some(ctx) = context {
                let _ = window.emit(EVENT_CONTEXT_UPDATED, &ctx);
            }
            let _ = window.set_size(PhysicalSize::new(
                panel_rect.width as u32,
                panel_rect.height as u32,
            ));
            let _ = window.set_position(PhysicalPosition::new(panel_rect.x, panel_rect.y));
            let _ = window.emit(
                EVENT_PANEL_LAYOUT,
                &PanelLayoutPayload {
                    compact: false,
                    reverse_order: false,
                    suppress_wheel_ms: 0,
                },
            );
            let _ = window.show();
            let _ = window.emit(EVENT_MULTIMODAL_RESULT, &result_clone);
            if defer_focus_until_rup {
                // Triggered while physical RButton is still held (e.g. outer-boundary auto-fire):
                // avoid activating window mid-hold so AHK CoordMode(Window) never jumps!
                let app_for_focus = app_for_main.clone();
                tauri::async_runtime::spawn(async move {
                    let mut waited_ms = 0u64;
                    while platform::is_right_button_physically_down() && waited_ms < 5000 {
                        tokio::time::sleep(Duration::from_millis(8)).await;
                        waited_ms += 8;
                    }
                    tokio::time::sleep(Duration::from_millis(24)).await;
                    let app_focus_main = app_for_focus.clone();
                    let _ = app_for_focus.run_on_main_thread(move || {
                        if let Some(w) = app_focus_main.get_webview_window(SUPER_PANEL_LABEL) {
                            if w.is_visible().unwrap_or(false) {
                                force_focus_window(&w);
                            }
                        }
                    });
                });
            } else {
                force_focus_window(&window);
            }
        }
    });
}

fn hide_super_panel(app: &AppHandle, restore_focus: bool) {
    let state = Arc::clone(&app.state::<Arc<AppState>>());
    state.panel_pinned.store(false, Ordering::SeqCst);
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.set_panel_bounds(false, None);
        }
    }

    let low_mem_enabled = state
        .settings
        .read()
        .map(|s| s.enable_webview_low_memory)
        .unwrap_or(false);
    let restore_hwnd = if restore_focus {
        state.foreground_hwnd.lock().ok().and_then(|g| *g)
    } else {
        None
    };

    let app_for_main = app.clone();
    let state_for_main = Arc::clone(&state);
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_for_main.get_webview_window(SUPER_PANEL_LABEL) {
            let _ = window.emit(EVENT_PANEL_PINNED, false);
            let _ = window.hide();
            if low_mem_enabled {
                let win_for_low = window.clone();
                state_for_main.memory_keeper.notify_hidden(move || {
                    platform::set_webview_memory_low(&win_for_low, true);
                });
            }
        }
        if let Some(hwnd) = restore_hwnd {
            platform::restore_foreground_window(hwnd);
        }
    });
}

fn set_hook_overlay_active(app: &AppHandle, active: bool) {
    let state = app.state::<Arc<AppState>>();
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.set_overlay_active(active);
        }
    };
}

fn close_window_if_open(app: &AppHandle, label: &str) {
    if matches!(label, SNIP_OVERLAY_LABEL | EYEDROPPER_OVERLAY_LABEL) {
        set_hook_overlay_active(app, false);
    }
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.close();
    }
}

fn parse_snip_mode(raw: Option<&str>) -> SnipMode {
    match raw.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("ocr") => SnipMode::Ocr,
        Some("vlm") => SnipMode::Vlm,
        Some("qr") => SnipMode::Qr,
        Some("pin") => SnipMode::Pin,
        _ => SnipMode::Toolbar,
    }
}

fn launch_fullscreen_overlay(
    app: &AppHandle,
    label: &str,
    view_name: &str,
    title: &str,
    bounds: ScreenRect,
) -> Result<(), String> {
    close_window_if_open(app, label);
    let init_script = format!(
        "window.__OMNI_VIEW__ = {};",
        serde_json::to_string(view_name).unwrap_or_else(|_| "\"super-panel\"".to_string())
    );
    let window =
        WebviewWindowBuilder::new(app, label, WebviewUrl::App(PathBuf::from("index.html")))
            .title(title)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .visible(false)
            .initialization_script(&init_script)
            .build()
            .map_err(|e| format!("创建遮罩窗口失败 ({label}): {e}"))?;

    let _ = window.set_position(PhysicalPosition::new(bounds.x, bounds.y));
    let _ = window.set_size(PhysicalSize::new(
        bounds.width.max(320) as u32,
        bounds.height.max(240) as u32,
    ));
    if matches!(label, SNIP_OVERLAY_LABEL | EYEDROPPER_OVERLAY_LABEL) {
        set_hook_overlay_active(app, true);
    }
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

fn spawn_pin_window(
    app: &AppHandle,
    pin: &PinImagePayload,
    origin: ScreenRect,
) -> Result<(), String> {
    let init_script = format!(
        "window.__OMNI_VIEW__ = \"pin\"; window.__OMNI_PIN_ID__ = {};",
        serde_json::to_string(&pin.id).unwrap_or_else(|_| "\"\"".to_string())
    );
    let window =
        WebviewWindowBuilder::new(app, &pin.id, WebviewUrl::App(PathBuf::from("index.html")))
            .title(format!("贴图 · {}", pin.id))
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(true)
            .shadow(true)
            .visible(false)
            .initialization_script(&init_script)
            .build()
            .map_err(|e| format!("创建贴图窗口失败: {e}"))?;

    let _ = window.set_position(PhysicalPosition::new(origin.x, origin.y));
    let _ = window.set_size(PhysicalSize::new(pin.width.max(48), pin.height.max(48)));
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

fn handle_cli_invocation(app: &AppHandle, cmd: CliCommand) {
    let state = app.state::<Arc<AppState>>();

    if cmd.quit_running {
        app.exit(0);
        return;
    }
    if cmd.install_context_menu {
        if let Ok(exe) = std::env::current_exe() {
            let _ = platform::install_hkcu_context_menu(&exe.to_string_lossy());
        }
        return;
    }
    if cmd.uninstall_context_menu {
        let _ = platform::uninstall_hkcu_context_menu();
        return;
    }

    let cursor = platform::get_cursor_pos();
    let files: Vec<FileEntry> = cmd
        .context_files
        .iter()
        .map(|p| FileEntry::from_path_str(p, Path::new(p).is_dir()))
        .collect();

    let payload = if !files.is_empty() {
        ContextPayload::from_files(TriggerSource::ShellContextMenu, cursor, files)
    } else {
        ContextPayload::empty(TriggerSource::Cli, cursor)
    };

    if let Some(action_id) = cmd.action_id {
        let app_clone = app.clone();
        let state_arc = Arc::clone(&state);
        tauri::async_runtime::spawn(async move {
            let cfg = state_arc
                .actions
                .read()
                .map(|g| g.clone())
                .unwrap_or_else(|_| crate::core::actions::default_actions_config());
            let local_settings = state_arc
                .settings
                .read()
                .map(|s| s.clone())
                .unwrap_or_default();
            let res = if let Some(topmost_res) =
                try_execute_topmost_action(&app_clone, &state_arc, &cfg, &action_id, None)
            {
                topmost_res
            } else {
                execute_action(
                    &cfg,
                    &payload,
                    &ExecuteActionRequest {
                        action_id,
                        override_text: None,
                        force_truncate_url: false,
                        copy_and_open_base_url: false,
                        skip_ask_compose: false,
                        open_container_override: None,
                    },
                    &state_arc.bridge_client,
                    &local_settings,
                    None,
                )
                .await
            };

            match res {
                ActionExecutionResult::Message { ok, message, .. } => {
                    let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok, message });
                }
                ActionExecutionResult::OpenedUrls { message, .. } => {
                    let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok: true, message });
                }
                ActionExecutionResult::OpenQuickPopup {
                    action_id,
                    action_name,
                    urls,
                    message,
                } => {
                    popup::spawn_open_quick_search_popup(
                        app_clone.clone(),
                        Arc::clone(&state_arc),
                        action_id,
                        action_name,
                        urls,
                        payload.cursor,
                    );
                    let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok: true, message });
                }
                other => {
                    show_super_panel_with_multimodal_result(&app_clone, Some(payload), &other);
                }
            }
        });
        return;
    }

    if cmd.trigger_panel {
        let app_clone = app.clone();
        let state_arc = Arc::clone(&state);
        std::thread::Builder::new()
            .name("omni-cli-trigger".to_string())
            .spawn(move || {
                let extra = state_arc
                    .settings
                    .read()
                    .map(|s| s.extra_terminal_blacklist.clone())
                    .unwrap_or_default();
                let captured =
                    platform::capture_context_for_trigger(TriggerSource::Cli, cursor, &extra);
                if captured.suppressed_by_uac {
                    return;
                }
                show_super_panel_with_context(
                    &app_clone,
                    captured.payload,
                    captured.foreground_hwnd,
                );
            })
            .ok();
        return;
    }

    if !cmd.context_files.is_empty() || cmd.open_panel {
        show_super_panel_with_context(app, payload, None);
    }
}

#[tauri::command]
async fn get_bootstrap_state(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<BootstrapState, String> {
    let context = state
        .current_context
        .read()
        .map_err(|_| "context lock poisoned".to_string())?
        .clone();
    let actions_config = state
        .actions
        .read()
        .map_err(|_| "actions lock poisoned".to_string())?
        .clone();
    let bridge_status = state
        .bridge_status
        .read()
        .map_err(|_| "bridge status lock poisoned".to_string())?
        .clone();
    let settings = state
        .settings
        .read()
        .map_err(|_| "settings lock poisoned".to_string())?
        .to_safe_view();

    let raw_input_active = state
        .mouse_hook
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|h| h.is_raw_input_active()))
        .unwrap_or(false);
    let latest_update = state.latest_update.read().ok().and_then(|g| g.clone());
    let topmost_snap = topmost::current_topmost_snapshot(&state);

    Ok(BootstrapState {
        app_version: CURRENT_VERSION.to_string(),
        context,
        actions_config,
        bridge_status,
        context_menu_status: platform::check_hkcu_context_menu_status(),
        settings,
        home_dir: state.home_dir.to_string_lossy().into_owned(),
        actions_path: state.actions_path.to_string_lossy().into_owned(),
        ahk_detected: platform::is_autohotkey_running(),
        ahk_elevated_above_self: platform::is_autohotkey_elevated_above_self(),
        is_elevated: platform::is_current_process_elevated(),
        raw_input_active,
        panel_pinned: state.panel_pinned.load(Ordering::Relaxed),
        autostart_enabled: platform::check_autostart_enabled(),
        latest_update,
        topmost_windows: topmost_snap.windows,
        foreground_is_topmost: topmost_snap.foreground_is_topmost,
    })
}

#[tauri::command]
async fn execute_panel_action(
    app: AppHandle,
    request: ExecuteActionRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<ActionExecutionResult, String> {
    let cfg = state
        .actions
        .read()
        .map_err(|_| "actions lock poisoned".to_string())?
        .clone();
    let context = state
        .current_context
        .read()
        .map_err(|_| "context lock poisoned".to_string())?
        .clone();
    let local_settings = state
        .settings
        .read()
        .map_err(|_| "settings lock poisoned".to_string())?
        .clone();
    let fg_hwnd = state.foreground_hwnd.lock().ok().and_then(|g| *g);

    let res = if let Some(topmost_res) =
        try_execute_topmost_action(&app, &state, &cfg, &request.action_id, fg_hwnd)
    {
        topmost_res
    } else {
        execute_action(
            &cfg,
            &context,
            &request,
            &state.bridge_client,
            &local_settings,
            fg_hwnd,
        )
        .await
    };

    if let ActionExecutionResult::OpenQuickPopup {
        ref action_id,
        ref action_name,
        ref urls,
        ..
    } = res
    {
        // Hide Super Panel WITHOUT restoring previous app focus so the new Quick Search Popup
        // claims foreground cleanly with zero focus race!
        hide_super_panel(&app, false);
        let cursor = if context.cursor.x == 0 && context.cursor.y == 0 {
            platform::get_cursor_pos()
        } else {
            context.cursor
        };
        popup::spawn_open_quick_search_popup(
            app,
            Arc::clone(&state),
            action_id.clone(),
            action_name.clone(),
            urls.clone(),
            cursor,
        );
    }

    Ok(res)
}

#[tauri::command]
fn hide_panel_and_restore_focus(app: AppHandle) {
    hide_super_panel(&app, true);
}

#[tauri::command]
fn set_panel_pinned(app: AppHandle, pinned: bool, state: tauri::State<'_, Arc<AppState>>) -> bool {
    state.panel_pinned.store(pinned, Ordering::SeqCst);
    let _ = app.emit(EVENT_PANEL_PINNED, pinned);
    pinned
}

#[tauri::command]
fn resize_super_panel_mode(
    app: AppHandle,
    expanded: bool,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let cursor = state
        .current_context
        .read()
        .map(|c| c.cursor)
        .unwrap_or_else(|_| platform::get_cursor_pos());
    let monitors = platform::enumerate_monitor_work_areas();
    let placement = if expanded {
        compute_panel_position(
            cursor,
            PANEL_LOGICAL_WIDTH,
            PANEL_LOGICAL_HEIGHT,
            &monitors,
            PANEL_CURSOR_OFFSET,
        )
    } else {
        let count = state
            .actions
            .read()
            .ok()
            .and_then(|cfg| {
                state.current_context.read().ok().map(|ctx| {
                    filter_and_rank_actions(&cfg, ctx.kind, "")
                        .len()
                        .clamp(1, 6)
                })
            })
            .unwrap_or(5);
        let anchored = compute_cursor_anchored_panel_position(
            cursor,
            COMPACT_PANEL_LOGICAL_WIDTH,
            count,
            COMPACT_PANEL_ROW_HEIGHT,
            COMPACT_PANEL_CHROME_HEIGHT,
            &monitors,
        );
        crate::core::positioning::PanelPlacement {
            x: anchored.x,
            y: anchored.y,
            width: anchored.width,
            height: anchored.height,
        }
    };
    let panel_rect = ScreenRect {
        x: placement.x,
        y: placement.y,
        width: placement.width.max(300),
        height: placement.height.max(120),
    };
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.set_panel_bounds(true, Some(panel_rect));
        }
    }
    let app_for_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_for_main.get_webview_window(SUPER_PANEL_LABEL) {
            let _ = window.set_size(PhysicalSize::new(
                panel_rect.width as u32,
                panel_rect.height as u32,
            ));
            let _ = window.set_position(PhysicalPosition::new(panel_rect.x, panel_rect.y));
        }
    });
    Ok(())
}

#[tauri::command]
fn commit_radial_sector(
    app: AppHandle,
    sector: usize,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.cancel_radial();
        }
    }
    hide_radial_menu_window(&app);
    if let Some(session) = state.radial_session.lock().ok().and_then(|mut g| g.take()) {
        execute_radial_sector_session(&app, &state, session, sector);
    }
    Ok(())
}

#[tauri::command]
fn cancel_radial_menu(app: AppHandle, state: tauri::State<'_, Arc<AppState>>) {
    if let Ok(hook_guard) = state.mouse_hook.lock() {
        if let Some(hook) = hook_guard.as_ref() {
            hook.cancel_radial();
        }
    }
    if let Ok(mut guard) = state.radial_session.lock() {
        *guard = None;
    }
    hide_radial_menu_window(&app);
}

#[tauri::command]
fn update_trigger_settings(
    app: AppHandle,
    request: UpdateTriggerSettingsRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<ActionsConfig, String> {
    mutate_and_persist_action_settings(&app, &state, |cfg| {
        if let Some(v) = request.long_right_click_enabled {
            cfg.settings.long_right_click_enabled = v;
        }
        if let Some(ms) = request.long_right_click_ms {
            cfg.settings.long_right_click_ms = ms.clamp(120, 1500);
        }
        if let Some(ref m) = request.long_right_click_mode {
            cfg.settings.long_right_click_mode = m.trim().to_ascii_lowercase();
        }
        if let Some(v) = request.middle_click_enabled {
            cfg.settings.middle_click_enabled = v;
        }
        if let Some(ref m) = request.middle_button_mode {
            cfg.settings.middle_button_mode = m.trim().to_ascii_lowercase();
        }
        if let Some(v) = request.double_tap_ctrl_enabled {
            cfg.settings.double_tap_ctrl_enabled = v;
        }
        if let Some(v) = request.auto_hide_on_blur {
            cfg.settings.auto_hide_on_blur = v;
        }
        if let Some(ref s) = request.side_button_trigger {
            cfg.settings.side_button_trigger = s.trim().to_ascii_lowercase();
        }
        if let Some(ref m) = request.side_button_mode {
            cfg.settings.side_button_mode = m.trim().to_ascii_lowercase();
        }
        if let Some(ref l) = request.panel_layout {
            cfg.settings.panel_layout = l.trim().to_ascii_lowercase();
        }
        if let Some(dz) = request.radial_deadzone_px {
            cfg.settings.radial_deadzone_px = dz.clamp(12, 80);
        }
        if let Some(ht) = request.radial_hover_trigger_px {
            cfg.settings.radial_hover_trigger_px = ht.clamp(32, 220);
        }
        if let Some(ref rc) = request.radial_context_mode {
            cfg.settings.radial_context_mode = rc.trim().to_ascii_lowercase();
        }
        if let Some(ref om) = request.url_open_mode {
            cfg.settings.url_open_mode = om.trim().to_ascii_lowercase();
        }
        if let Some(ref pol) = request.url_overflow_policy {
            cfg.settings.url_overflow_policy = pol.trim().to_ascii_lowercase();
        }
        if let Some(limit) = request.url_max_encoded_chars {
            cfg.settings.url_max_encoded_chars = limit.clamp(64, 32000);
        }
    })
}

#[tauri::command]
fn update_radial_slots(
    app: AppHandle,
    request: UpdateRadialSlotsRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<ActionsConfig, String> {
    let profile = request.profile.trim().to_ascii_lowercase();
    if !matches!(
        profile.as_str(),
        "default" | "empty" | "text" | "image" | "files"
    ) {
        return Err(format!("不支持的轮盘场景键: {profile}"));
    }
    if let Some(ref slots) = request.slots {
        if slots.len() != 8 || slots.iter().any(|s| s.trim().is_empty()) {
            return Err("轮盘场景配置必须包含恰好 8 个有效功能项".to_string());
        }
    }
    let clean_slots = request.slots.map(|list| {
        list.into_iter()
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>()
    });
    mutate_and_persist_action_settings(&app, &state, |cfg| {
        if let Some(list) = clean_slots.clone() {
            cfg.settings.radial_slots.insert(profile.clone(), list);
        } else {
            cfg.settings.radial_slots.remove(&profile);
        }
    })
}

#[tauri::command]
fn update_actions_catalog(
    app: AppHandle,
    request: UpdateActionsCatalogRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<ActionsConfig, String> {
    if request.items.is_empty() {
        return Err("功能列表不能为空".to_string());
    }
    mutate_and_persist_action_settings(&app, &state, |cfg| {
        let mut by_id: std::collections::HashMap<String, crate::core::actions::ActionItem> =
            cfg.actions.drain(..).map(|a| (a.id.clone(), a)).collect();
        let mut ordered = Vec::with_capacity(by_id.len());
        for patch in &request.items {
            if let Some(mut act) = by_id.remove(&patch.id) {
                act.enabled = patch.enabled;
                act.pin_to_super_panel = patch.pin_to_super_panel;
                act.contexts = patch.contexts.clone();
                ordered.push(act);
            }
        }
        // Preserve any extra custom actions not present in the patch list without data loss
        for (_, remaining) in by_id {
            ordered.push(remaining);
        }
        cfg.actions = ordered;
    })
}

pub const VALID_SETTINGS_TABS: &[&str] = &[
    "interaction",
    "radial_actions",
    "tools",
    "search_url",
    "ask_prompts",
    "obsidian",
    "plugins",
    "system",
];

fn sanitize_settings_tab(tab: Option<String>) -> Option<String> {
    tab.and_then(|raw| {
        let norm = raw.trim().to_ascii_lowercase();
        VALID_SETTINGS_TABS.contains(&norm.as_str()).then_some(norm)
    })
}

/// Creates or focuses the standalone Settings window.
///
/// IMPORTANT (Windows WebView2 / wry#583):
/// MUST ONLY be called from a non-main worker thread (e.g. `tauri::async_runtime::spawn_blocking`),
/// NEVER synchronously from a `#[tauri::command]`, tray event handler, or inside
/// `app.run_on_main_thread(...)`. Calling `WebviewWindowBuilder::build()` synchronously on the
/// Win32 UI thread inside WebView2's `WebMessageReceived` callback triggers a COM STA deadlock
/// (blank white window + entire application freeze).
fn open_or_focus_settings_window_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
    initial_tab: Option<String>,
) -> Result<(), String> {
    let _guard = state
        .settings_window_lock
        .lock()
        .map_err(|_| "settings window lock poisoned".to_string())?;

    let safe_tab = sanitize_settings_tab(initial_tab);

    if let Some(existing) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        if let Some(ref tab) = safe_tab {
            let _ = existing.emit(EVENT_SETTINGS_NAVIGATE, tab);
        }
        let win_for_main = existing.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = win_for_main.unminimize();
            let _ = win_for_main.show();
            force_focus_window(&win_for_main);
        });
        return Ok(());
    }

    let url_path = match safe_tab.as_deref() {
        Some(tab) => format!("index.html?view=settings&tab={tab}"),
        None => "index.html?view=settings".to_string(),
    };
    let init_script = match safe_tab.as_deref() {
        Some(tab) => format!(
            "window.__OMNI_VIEW__ = \"settings\"; window.__OMNI_SETTINGS_TAB__ = {};",
            serde_json::to_string(tab).unwrap_or_else(|_| "\"interaction\"".into())
        ),
        None => "window.__OMNI_VIEW__ = \"settings\";".to_string(),
    };

    let win =
        WebviewWindowBuilder::new(app, SETTINGS_WINDOW_LABEL, WebviewUrl::App(url_path.into()))
            .title("万能助手 · 设置")
            .inner_size(880.0, 640.0)
            .min_inner_size(720.0, 500.0)
            .resizable(true)
            .decorations(true)
            .always_on_top(false)
            .skip_taskbar(false)
            .visible(false)
            .center()
            .focused(true)
            .initialization_script(&init_script)
            .build()
            .map_err(|err| format!("创建设置窗口失败: {err}"))?;

    let win_for_show = win.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = win_for_show.show();
        force_focus_window(&win_for_show);
    });
    Ok(())
}

fn spawn_open_or_focus_settings_window(app: &AppHandle, initial_tab: Option<String>) {
    hide_super_panel(app, false);
    let app_clone = app.clone();
    let state = Arc::clone(&app.state::<Arc<AppState>>());
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = open_or_focus_settings_window_blocking(&app_clone, &state, initial_tab) {
            tracing::error!("failed to open standalone settings window: {err}");
            let _ = app_clone.emit(
                EVENT_ACTION_TOAST,
                ToastPayload {
                    ok: false,
                    message: err,
                },
            );
        }
    });
}

#[tauri::command]
async fn open_settings_window(
    app: AppHandle,
    tab: Option<String>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    hide_super_panel(&app, false);
    let app_clone = app.clone();
    let state_clone = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        open_or_focus_settings_window_blocking(&app_clone, &state_clone, tab)
    })
    .await
    .map_err(|e| format!("打开设置窗口任务中断: {e}"))?
}

#[tauri::command]
fn create_start_menu_shortcut_cmd() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))?;
    platform::create_start_menu_shortcut(&exe.to_string_lossy())
}

#[tauri::command]
fn set_autostart_enabled_cmd(
    enabled: bool,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))?;
    let next = platform::set_autostart_enabled(&exe.to_string_lossy(), enabled)?;
    if let Ok(guard) = state.tray_toggles.lock() {
        if let Some(items) = guard.as_ref() {
            let _ = items.autostart.set_checked(next);
        }
    }
    Ok(next)
}

#[tauri::command]
fn open_external_url(url: String, state: tauri::State<'_, Arc<AppState>>) -> Result<(), String> {
    let (browser, custom) = state
        .settings
        .read()
        .map(|s| (s.url_browser.clone(), s.url_browser_path.clone()))
        .unwrap_or_else(|_| ("system".into(), None));
    platform::open_external_url_with_browser(&url, &browser, custom.as_deref())
}

#[tauri::command]
fn open_actions_yaml(state: tauri::State<'_, Arc<AppState>>) -> Result<(), String> {
    ensure_default_actions_yaml(&state.actions_path)?;
    platform::open_file_in_default_editor(&state.actions_path)
}

#[tauri::command]
async fn probe_bridge_health(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<BridgeStatusSummary, String> {
    let summary = state.bridge_client.probe_health().await;
    if let Ok(mut guard) = state.bridge_status.write() {
        *guard = summary.clone();
    }
    let _ = app.emit(EVENT_BRIDGE_UPDATED, &summary);
    Ok(summary)
}

#[tauri::command]
fn install_context_menu(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<ContextMenuStatus, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))?;
    let status = platform::install_hkcu_context_menu(&exe.to_string_lossy())?;
    if let Ok(guard) = state.tray_toggles.lock() {
        if let Some(items) = guard.as_ref() {
            let _ = items.context_menu.set_checked(status.installed);
        }
    }
    Ok(status)
}

#[tauri::command]
fn uninstall_context_menu(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<ContextMenuStatus, String> {
    let status = platform::uninstall_hkcu_context_menu()?;
    if let Ok(guard) = state.tray_toggles.lock() {
        if let Some(items) = guard.as_ref() {
            let _ = items.context_menu.set_checked(status.installed);
        }
    }
    Ok(status)
}

#[tauri::command]
fn get_context_menu_status() -> ContextMenuStatus {
    platform::check_hkcu_context_menu_status()
}

#[tauri::command]
fn update_local_settings(
    app: AppHandle,
    settings: UpdateSafeSettingsRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SafeLocalSettingsView, String> {
    let mut current = state
        .settings
        .write()
        .map_err(|_| "settings lock poisoned".to_string())?;
    current.theme = settings.theme;
    current.vault_path = settings.vault_path;
    current.auto_check_update = settings.auto_check_update;
    current.auto_install_update = settings.auto_install_update;
    current.enable_webview_low_memory = settings.enable_webview_low_memory;
    current.webview_low_memory_delay_secs = settings.webview_low_memory_delay_secs;
    current.extra_terminal_blacklist = settings.extra_terminal_blacklist;
    if let Some(browser) = settings.url_browser {
        let norm = browser.trim().to_ascii_lowercase();
        current.url_browser = match norm.as_str() {
            "chrome" | "edge" | "firefox" | "custom" => norm,
            _ => "system".to_string(),
        };
    }
    if let Some(path) = settings.url_browser_path {
        let trimmed = path.trim().to_string();
        current.url_browser_path = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(prompts) = settings.ask_quick_prompts {
        current.ask_quick_prompts = normalize_ask_quick_prompts(prompts);
    }
    if let Some(mode) = settings.ask_chip_click_mode {
        current.ask_chip_click_mode = normalize_ask_chip_click_mode(&mode);
    }
    if let Some(target) = settings.ask_default_target {
        let trimmed = target.trim().to_string();
        current.ask_default_target = if trimmed.is_empty() {
            "last_used".to_string()
        } else {
            trimmed
        };
    }
    if let Some(last_target) = settings.ask_last_target_action_id {
        let trimmed = last_target.trim().to_string();
        current.ask_last_target_action_id = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(container) = settings.url_open_container {
        current.url_open_container = normalize_url_open_container(&container);
    }
    if let Some(engine) = settings.quick_popup_engine {
        current.quick_popup_engine = normalize_quick_popup_engine(&engine);
    }
    if settings.quick_popup_width.is_some() || settings.quick_popup_height.is_some() {
        let (w, h) = clamp_quick_popup_size(
            settings
                .quick_popup_width
                .unwrap_or(current.quick_popup_width),
            settings
                .quick_popup_height
                .unwrap_or(current.quick_popup_height),
        );
        current.quick_popup_width = w;
        current.quick_popup_height = h;
    }
    if let Some(ocr_mode) = settings.ocr_popup_mode {
        current.ocr_popup_mode = normalize_ocr_popup_mode(&ocr_mode);
    }
    if let Some(auto_copy) = settings.ocr_auto_copy {
        current.ocr_auto_copy = auto_copy;
    }
    if settings.ocr_popup_width.is_some() || settings.ocr_popup_height.is_some() {
        let (w, h) = clamp_ocr_popup_size(
            settings.ocr_popup_width.unwrap_or(current.ocr_popup_width),
            settings
                .ocr_popup_height
                .unwrap_or(current.ocr_popup_height),
        );
        current.ocr_popup_width = w;
        current.ocr_popup_height = h;
    }
    if let Some(v) = settings.topmost_hud_enabled {
        current.topmost_hud_enabled = v;
    }
    if let Some(v) = settings.topmost_border_enabled {
        current.topmost_border_enabled = v;
    }
    if let Some(v) = settings.topmost_badge_enabled {
        current.topmost_badge_enabled = v;
    }
    if let Some(ref c) = settings.topmost_border_color {
        current.topmost_border_color = normalize_topmost_border_color(c);
    }
    if let Some(ref srcs) = settings.plugin_market_sources {
        current.plugin_market_sources = normalize_custom_market_sources(srcs);
    }

    save_settings(&state.settings_path, &current)?;
    topmost::sync_overlay_visual_config(&state, &current);
    state
        .memory_keeper
        .set_idle_delay_secs(current.webview_low_memory_delay_secs);
    if let Ok(guard) = state.tray_toggles.lock() {
        if let Some(items) = guard.as_ref() {
            let _ = items
                .quick_popup_mode
                .set_checked(current.url_open_container.eq_ignore_ascii_case("popup"));
        }
    }
    let safe_view = current.to_safe_view();
    let _ = app.emit(EVENT_SETTINGS_UPDATED, &safe_view);
    Ok(safe_view)
}

#[tauri::command]
fn update_ask_preferences(
    app: AppHandle,
    request: UpdateAskPreferencesRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SafeLocalSettingsView, String> {
    let mut current = state
        .settings
        .write()
        .map_err(|_| "settings lock poisoned".to_string())?;

    if request.reset_defaults {
        current.ask_quick_prompts = default_ask_quick_prompts();
    } else if let Some(prompts) = request.quick_prompts {
        current.ask_quick_prompts = normalize_ask_quick_prompts(prompts);
    }

    if let Some(mode) = request.chip_click_mode {
        current.ask_chip_click_mode = normalize_ask_chip_click_mode(&mode);
    }
    if let Some(target) = request.default_target {
        let trimmed = target.trim().to_string();
        current.ask_default_target = if trimmed.is_empty() {
            "last_used".to_string()
        } else {
            trimmed
        };
    }
    if let Some(last_target) = request.last_target_action_id {
        let trimmed = last_target.trim().to_string();
        current.ask_last_target_action_id = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }

    save_settings(&state.settings_path, &current)?;
    let safe_view = current.to_safe_view();
    let _ = app.emit(EVENT_SETTINGS_UPDATED, &safe_view);
    Ok(safe_view)
}

#[tauri::command]
async fn check_for_update_cmd(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<UpdateCheckResult, String> {
    let info = check_latest_release().await?;
    if let Ok(mut slot) = state.latest_update.write() {
        *slot = Some(info.clone());
    }
    if info.has_update {
        if let Ok(guard) = state.tray_toggles.lock() {
            if let Some(items) = guard.as_ref() {
                let _ = items
                    .update_item
                    .set_text(format!("✨ 更新至 v{}", info.latest_version));
            }
        }
        let _ = app.emit(EVENT_UPDATE_AVAILABLE, &info);
    }
    Ok(info)
}

#[tauri::command]
async fn apply_update_cmd(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<UpdateApplyResult, String> {
    let home_dir = state.home_dir.clone();
    let app_for_prog = app.clone();
    let res = download_verify_and_apply_update(&home_dir, move |prog| {
        let _ = app_for_prog.emit(EVENT_UPDATE_PROGRESS, &prog);
    })
    .await?;

    if res.restarting {
        let app_exit = app.clone();
        let state_exit = Arc::clone(&state);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(350)).await;
            topmost::shutdown_topmost_overlays(&app_exit, &state_exit);
            app_exit.exit(0);
        });
    }
    Ok(res)
}

#[tauri::command]
fn get_topmost_windows(state: tauri::State<'_, Arc<AppState>>) -> TopmostStateSnapshot {
    topmost::current_topmost_snapshot(&state)
}

#[tauri::command]
fn set_window_topmost_cmd(
    app: AppHandle,
    hwnd: isize,
    topmost: bool,
    show_hud: Option<bool>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<TopmostStateSnapshot, String> {
    let _ = topmost::set_window_topmost_and_notify(
        &app,
        &state,
        hwnd,
        Some(topmost),
        show_hud.unwrap_or(true),
    )?;
    Ok(topmost::current_topmost_snapshot(&state))
}

#[tauri::command]
fn unpin_all_topmost_windows_cmd(
    app: AppHandle,
    show_hud: Option<bool>,
    state: tauri::State<'_, Arc<AppState>>,
) -> usize {
    topmost::unpin_all_topmost_and_notify(&app, &state, show_hud.unwrap_or(true))
}

#[tauri::command]
fn get_topmost_hud_state(state: tauri::State<'_, Arc<AppState>>) -> Option<TopmostHudPayload> {
    state
        .topmost_rt
        .lock()
        .ok()
        .and_then(|rt| rt.hud_payload.clone())
}

#[tauri::command]
fn hide_topmost_hud_cmd(app: AppHandle) {
    topmost::hide_topmost_hud(&app);
}

// ---------- v0.2.8 Optional Plugin Marketplace & Remote Handoff Alert Commands ----------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestHandoffSourceRequest {
    source: RemoteHandoffSource,
    #[serde(default)]
    min_priority: Option<String>,
    #[serde(default)]
    ignore_rate_limited: Option<bool>,
}

async fn build_plugin_market_state(
    state: &Arc<AppState>,
    force_refresh: bool,
) -> PluginMarketState {
    let custom_sources = state
        .settings
        .read()
        .map(|s| normalize_custom_market_sources(&s.plugin_market_sources))
        .unwrap_or_default();

    let cached_opt = if !force_refresh {
        state
            .plugin_catalog_cache
            .read()
            .ok()
            .and_then(|g| g.clone())
    } else {
        None
    };

    let fetch_res = match cached_opt {
        Some(existing) => existing,
        None => {
            let fresh = fetch_marketplace_catalog(&state.home_dir, &custom_sources, true).await;
            if let Ok(mut slot) = state.plugin_catalog_cache.write() {
                *slot = Some(fresh.clone());
            }
            fresh
        }
    };

    let installed = build_installed_plugin_views(&state.home_dir, &fetch_res.catalog);
    let handoff_runtime = state.plugin_runtime.status_snapshot();

    PluginMarketState {
        catalog: fetch_res.catalog,
        installed,
        custom_sources,
        catalog_source_note: fetch_res.catalog_source_note,
        warnings: fetch_res.warnings,
        last_refreshed_at: fetch_res.last_refreshed_at,
        handoff_runtime,
    }
}

#[tauri::command]
async fn get_plugin_market_state(
    force_refresh: Option<bool>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PluginMarketState, String> {
    Ok(build_plugin_market_state(&state, force_refresh.unwrap_or(false)).await)
}

#[tauri::command]
async fn install_plugin_cmd(
    app: AppHandle,
    plugin_id: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PluginMarketState, String> {
    let custom_sources = state
        .settings
        .read()
        .map(|s| normalize_custom_market_sources(&s.plugin_market_sources))
        .unwrap_or_default();

    let catalog_res = match state
        .plugin_catalog_cache
        .read()
        .ok()
        .and_then(|g| g.clone())
    {
        Some(existing) if existing.catalog.iter().any(|p| p.id == plugin_id) => existing,
        _ => {
            let fresh = fetch_marketplace_catalog(&state.home_dir, &custom_sources, true).await;
            if let Ok(mut slot) = state.plugin_catalog_cache.write() {
                *slot = Some(fresh.clone());
            }
            fresh
        }
    };

    let entry = catalog_res
        .catalog
        .iter()
        .find(|p| p.id == plugin_id)
        .cloned()
        .ok_or_else(|| format!("插件市场中未找到插件: {plugin_id}"))?;

    install_or_update_plugin(&state.home_dir, &entry).await?;
    attention_alert::reconcile_handoff_plugin_runtime(&app, &state);
    let _ = app.emit(EVENT_PLUGINS_UPDATED, true);
    Ok(build_plugin_market_state(&state, false).await)
}

#[tauri::command]
async fn set_plugin_enabled_cmd(
    app: AppHandle,
    plugin_id: String,
    enabled: bool,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PluginMarketState, String> {
    set_plugin_enabled(&state.home_dir, &plugin_id, enabled)?;
    attention_alert::reconcile_handoff_plugin_runtime(&app, &state);
    let _ = app.emit(EVENT_PLUGINS_UPDATED, true);
    Ok(build_plugin_market_state(&state, false).await)
}

#[tauri::command]
async fn uninstall_plugin_cmd(
    app: AppHandle,
    plugin_id: String,
    keep_config: bool,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PluginMarketState, String> {
    uninstall_plugin(&state.home_dir, &plugin_id, keep_config)?;
    attention_alert::reconcile_handoff_plugin_runtime(&app, &state);
    let _ = app.emit(EVENT_PLUGINS_UPDATED, true);
    Ok(build_plugin_market_state(&state, false).await)
}

#[tauri::command]
async fn save_plugin_config_cmd(
    app: AppHandle,
    plugin_id: String,
    config: serde_json::Value,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PluginMarketState, String> {
    save_plugin_config_merged(&state.home_dir, &plugin_id, config)?;
    attention_alert::reconcile_handoff_plugin_runtime(&app, &state);
    let _ = app.emit(EVENT_PLUGINS_UPDATED, true);
    Ok(build_plugin_market_state(&state, false).await)
}

#[tauri::command]
async fn update_plugin_market_sources_cmd(
    app: AppHandle,
    sources: Vec<String>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PluginMarketState, String> {
    let normalized = normalize_custom_market_sources(&sources);
    let safe_view = {
        let mut guard = state
            .settings
            .write()
            .map_err(|_| "settings lock poisoned".to_string())?;
        guard.plugin_market_sources = normalized;
        save_settings(&state.settings_path, &guard)?;
        guard.to_safe_view()
    };
    let _ = app.emit(EVENT_SETTINGS_UPDATED, &safe_view);
    Ok(build_plugin_market_state(&state, true).await)
}

#[tauri::command]
fn parse_handoff_config_json_cmd(raw_json: String) -> Result<ParsedHandoffConfig, String> {
    parse_handoff_config_json(&raw_json)
}

#[tauri::command]
async fn test_handoff_source_cmd(
    request: TestHandoffSourceRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<HandoffConnectionTestResult, String> {
    let mut source = request.source;
    if source.auth_token.trim().is_empty() {
        if let Some(stored) = resolve_stored_source_token(&state.home_dir, &source.id) {
            source.auth_token = stored;
        }
    }
    let cfg = RemoteHandoffPluginConfig::from_json_value(&load_plugin_config_raw(
        &state.home_dir,
        REMOTE_HANDOFF_PLUGIN_ID,
    ));
    let min_priority = request
        .min_priority
        .as_deref()
        .or(source.min_priority.as_deref())
        .unwrap_or(&cfg.min_priority);
    let ignore_rl = request
        .ignore_rate_limited
        .or(source.ignore_rate_limited)
        .unwrap_or(cfg.ignore_rate_limited);

    test_handoff_source_connection(&source, min_priority, ignore_rl).await
}

#[tauri::command]
async fn trigger_local_test_attention_alert_cmd(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let cfg = RemoteHandoffPluginConfig::from_json_value(&load_plugin_config_raw(
        &state.home_dir,
        REMOTE_HANDOFF_PLUGIN_ID,
    ));
    let payload = attention_alert::build_local_test_alert_payload(&state, &cfg);
    attention_alert::spawn_show_attention_alert(&app, &state, payload);
    Ok(())
}

#[tauri::command]
fn get_attention_alert_state(
    state: tauri::State<'_, Arc<AppState>>,
) -> Option<AttentionAlertPayload> {
    state.plugin_runtime.current_alert()
}

#[tauri::command]
async fn respond_attention_alert_cmd(
    app: AppHandle,
    action: String,
    snooze_minutes: Option<u32>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let norm_action = action.trim().to_ascii_lowercase();
    let theme = state
        .settings
        .read()
        .map(|s| s.theme.clone())
        .unwrap_or_else(|_| "system".into());

    let app_show = app.clone();
    let state_show = Arc::clone(&state);
    let app_hide = app.clone();
    let state_hide = Arc::clone(&state);
    let show_cb: crate::services::plugin_runtime::AlertShowCallback = Arc::new(move |payload| {
        attention_alert::spawn_show_attention_alert(&app_show, &state_show, payload);
    });
    let hide_cb: crate::services::plugin_runtime::AlertHideCallback = Arc::new(move || {
        attention_alert::hide_attention_alert(&app_hide, &state_hide);
    });

    let Some((handled_payload, auth_pair)) = state.plugin_runtime.handle_local_user_response(
        &norm_action,
        snooze_minutes,
        &state.home_dir,
        &theme,
        &show_cb,
        &hide_cb,
    ) else {
        attention_alert::hide_attention_alert(&app, &state);
        return Ok(());
    };

    if norm_action == "opened" {
        // Send non-blocking remote ack first (when not a local test preview), then launch target URL immediately!
        if !handled_payload.is_local_test && !handled_payload.ack_url.trim().is_empty() {
            let ack_url = handled_payload.ack_url.clone();
            let (hname, htok) =
                auth_pair.unwrap_or_else(|| ("Authorization".into(), String::new()));
            let snz = snooze_minutes.unwrap_or(handled_payload.snooze_minutes);
            tauri::async_runtime::spawn(async move {
                if let Err(e) = send_handoff_ack(&ack_url, &hname, &htok, "opened", snz).await {
                    tracing::warn!("remote handoff ack(opened) failed: {e}");
                }
            });
        }
        attention_alert::spawn_launch_handoff_url(
            app.clone(),
            Arc::clone(&state),
            handled_payload.item.action_url.clone(),
            handled_payload.launch_container.clone(),
        );
    } else if matches!(norm_action.as_str(), "snooze" | "dismiss")
        && !handled_payload.is_local_test
        && !handled_payload.ack_url.trim().is_empty()
    {
        let ack_url = handled_payload.ack_url.clone();
        let (hname, htok) = auth_pair.unwrap_or_else(|| ("Authorization".into(), String::new()));
        let snz = snooze_minutes.unwrap_or(handled_payload.snooze_minutes);
        let act_clone = norm_action.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = send_handoff_ack(&ack_url, &hname, &htok, &act_clone, snz).await {
                tracing::warn!("remote handoff ack({act_clone}) failed: {e}");
            }
        });
    }

    let _ = app.emit(EVENT_PLUGINS_UPDATED, true);
    Ok(())
}

#[tauri::command]
async fn set_handoff_dnd_cmd(
    app: AppHandle,
    enabled: bool,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<bool, String> {
    let mut raw = load_plugin_config_raw(&state.home_dir, REMOTE_HANDOFF_PLUGIN_ID);
    if let Some(obj) = raw.as_object_mut() {
        obj.insert("dndEnabled".to_string(), serde_json::Value::Bool(enabled));
    }
    write_plugin_config_raw(&state.home_dir, REMOTE_HANDOFF_PLUGIN_ID, &raw)?;
    attention_alert::reconcile_handoff_plugin_runtime(&app, &state);
    let _ = app.emit(EVENT_PLUGINS_UPDATED, true);
    Ok(enabled)
}

#[tauri::command]
fn discover_obsidian_vaults_cmd(state: tauri::State<'_, Arc<AppState>>) -> Vec<ObsidianVaultInfo> {
    let settings_vault = state
        .settings
        .read()
        .ok()
        .and_then(|s| s.vault_path.clone());
    let bridge_vault = state
        .bridge_status
        .read()
        .ok()
        .and_then(|b| b.vault_path.clone());
    discover_obsidian_vaults(&[bridge_vault, settings_vault])
}

#[tauri::command]
async fn sync_obsidian_plugin_cmd(
    request: SyncObsidianPluginRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PluginSyncResult, String> {
    let existing_token = state.settings.read().ok().and_then(|s| {
        s.obsidian_plugin_source
            .as_ref()
            .and_then(|p| p.auth_token.clone())
    });

    let resolved_token = match request.auth_token {
        Some(t) if !t.trim().is_empty() => Some(t),
        _ => existing_token,
    };

    let source = ObsidianPluginSourceConfig {
        kind: request.kind,
        location: request.location,
        auth_token: resolved_token,
        auto_sync_on_startup: request.auto_sync_on_startup,
    };

    let result = sync_obsidian_plugin(Path::new(&request.vault_path), &source).await?;

    if let Ok(mut guard) = state.settings.write() {
        guard.vault_path = Some(result.vault_path.clone());
        guard.obsidian_plugin_source = Some(source);
        let _ = save_settings(&state.settings_path, &guard);
    }

    Ok(result)
}

#[tauri::command]
fn relaunch_as_admin_cmd(app: AppHandle) -> Result<(), String> {
    if platform::is_current_process_elevated() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    platform::relaunch_as_administrator(&exe.to_string_lossy())?;
    let app_exit = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(250)).await;
        app_exit.exit(0);
    });
    Ok(())
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    platform::write_clipboard_text(&text)
}

#[tauri::command]
fn read_clipboard_text() -> Option<String> {
    platform::read_clipboard_text()
}

// ---------- Wave 2 Multimodal Commands ----------

#[tauri::command]
async fn run_ocr_on_context(
    preferred_lang: Option<String>,
    image_path: Option<String>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<OcrResultPayload, String> {
    let input = if let Some(path_str) = image_path.filter(|s| !s.trim().is_empty()) {
        load_image_from_path(Path::new(&path_str))?
    } else {
        let context = state
            .current_context
            .read()
            .map_err(|_| "context lock poisoned".to_string())?
            .clone();
        resolve_image_from_context_or_clipboard(&context)?
            .ok_or_else(|| "当前没有可识别的图片（剪贴板/选中文件/截图为空）".to_string())?
    };

    let mut payload = platform::run_native_ocr_rgba(
        input.width,
        input.height,
        &input.rgba,
        preferred_lang.as_deref(),
        &input.source_label,
    )?;
    payload.image_data_url = Some(input.data_url);
    payload.image_temp_path = input.temp_path;
    Ok(payload)
}

#[tauri::command]
async fn get_vlm_config_status(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<VlmConfigStatus, String> {
    let bridge_ai = state.bridge_client.fetch_ai_config().await.ok();
    let local_vlm = state
        .settings
        .read()
        .map_err(|_| "settings lock poisoned".to_string())?
        .vlm
        .clone();
    Ok(
        match resolve_vlm_config(bridge_ai.as_ref(), local_vlm.as_ref()) {
            Ok(cfg) => status_from_resolved(&cfg),
            Err(status) => status,
        },
    )
}

#[tauri::command]
async fn save_standalone_vlm_config(
    config: StandaloneVlmConfig,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<VlmConfigStatus, String> {
    if config.base_url.trim().is_empty()
        || config.model.trim().is_empty()
        || config.api_key.trim().is_empty()
    {
        return Err("Base URL、模型名称与 API Key 均为必填项".to_string());
    }
    {
        let mut guard = state
            .settings
            .write()
            .map_err(|_| "settings lock poisoned".to_string())?;
        guard.vlm = Some(config.clone());
        save_settings(&state.settings_path, &guard)?;
    }

    let bridge_ai = state.bridge_client.fetch_ai_config().await.ok();
    Ok(
        match resolve_vlm_config(bridge_ai.as_ref(), Some(&config)) {
            Ok(resolved) => status_from_resolved(&resolved),
            Err(status) => status,
        },
    )
}

fn load_vlm_attachment(req: &StartVlmStreamRequest) -> Result<Option<VlmMediaAttachment>, String> {
    if let Some(ref data_url) = req.image_data_url {
        if let Some((meta, b64)) = data_url.split_once(',') {
            let mime = meta
                .strip_prefix("data:")
                .and_then(|s| s.strip_suffix(";base64"))
                .unwrap_or("image/png")
                .to_string();
            return Ok(Some(VlmMediaAttachment {
                mime,
                base64: b64.to_string(),
            }));
        }
    }

    if let Some(ref path_str) = req.image_temp_path {
        let p = Path::new(path_str);
        if p.exists() {
            let bytes = fs::read(p).map_err(|e| format!("读取附件文件失败: {e}"))?;
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("png");
            let mime = req
                .media_mime
                .clone()
                .unwrap_or_else(|| mime_from_extension(ext).to_string());
            return Ok(Some(VlmMediaAttachment {
                mime,
                base64: BASE64_STANDARD.encode(&bytes),
            }));
        }
    }

    Ok(None)
}

#[tauri::command]
async fn start_vlm_stream(
    app: AppHandle,
    request: StartVlmStreamRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<VlmConfigStatus, String> {
    let bridge_ai = state.bridge_client.fetch_ai_config().await.ok();
    let local_vlm = state
        .settings
        .read()
        .map_err(|_| "settings lock poisoned".to_string())?
        .vlm
        .clone();

    let resolved = resolve_vlm_config(bridge_ai.as_ref(), local_vlm.as_ref())
        .map_err(|unconfigured| unconfigured.message)?;
    let status = status_from_resolved(&resolved);
    let attachment = load_vlm_attachment(&request)?;

    let (cancel_tx, cancel_rx) = watch::channel(false);
    if let Ok(mut map) = state.vlm_cancellers.lock() {
        map.insert(request.request_id.clone(), cancel_tx);
    }

    let app_clone = app.clone();
    let state_arc = Arc::clone(&state);
    let request_id = request.request_id.clone();
    let prompt = request.prompt.clone();
    let history = request.history.clone();

    tauri::async_runtime::spawn(async move {
        let model_name = resolved.model.clone();
        let source = resolved.source;
        let req_id_for_cb = request_id.clone();
        let app_for_cb = app_clone.clone();
        let model_for_cb = model_name.clone();

        let res = state_arc
            .vlm_client
            .stream_completion(
                &resolved,
                &history,
                &prompt,
                attachment.as_ref(),
                cancel_rx,
                move |delta| {
                    let _ = app_for_cb.emit(
                        EVENT_VLM_STREAM_CHUNK,
                        VlmStreamEvent {
                            request_id: req_id_for_cb.clone(),
                            delta,
                            done: false,
                            error: None,
                            model: Some(model_for_cb.clone()),
                            source: Some(source),
                        },
                    );
                },
            )
            .await;

        if let Ok(mut map) = state_arc.vlm_cancellers.lock() {
            map.remove(&request_id);
        }

        let terminal_event = match res {
            Ok(_) => VlmStreamEvent {
                request_id,
                delta: String::new(),
                done: true,
                error: None,
                model: Some(model_name),
                source: Some(source),
            },
            Err(err) => VlmStreamEvent {
                request_id,
                delta: String::new(),
                done: true,
                error: Some(err),
                model: Some(model_name),
                source: Some(source),
            },
        };
        let _ = app_clone.emit(EVENT_VLM_STREAM_CHUNK, terminal_event);
    });

    Ok(status)
}

#[tauri::command]
fn cancel_vlm_stream(request_id: String, state: tauri::State<'_, Arc<AppState>>) {
    if let Ok(mut map) = state.vlm_cancellers.lock() {
        if let Some(tx) = map.remove(&request_id) {
            let _ = tx.send(true);
        }
    }
}

#[tauri::command]
async fn start_snip_session(
    app: AppHandle,
    mode: Option<String>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SnipSessionSnapshot, String> {
    let snip_mode = parse_snip_mode(mode.as_deref());
    let fg_hwnd = state.foreground_hwnd.lock().ok().and_then(|g| *g);
    let cursor = platform::get_cursor_pos();

    // Hide super panel so it never occludes the captured screen
    hide_super_panel(&app, false);
    tokio::time::sleep(Duration::from_millis(90)).await;

    let (uia_rects, window_rects) = platform::collect_snip_snap_candidates(fg_hwnd, cursor);
    let frame = platform::capture_virtual_desktop()?;
    let bounds = frame.bounds;
    let snapshot =
        state
            .snip_store
            .set_active_session(frame, snip_mode, uia_rects, window_rects)?;

    launch_fullscreen_overlay(
        &app,
        SNIP_OVERLAY_LABEL,
        "snip-overlay",
        "智能吸框截图",
        bounds,
    )?;
    Ok(snapshot)
}

#[tauri::command]
fn get_snip_session_snapshot(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SnipSessionSnapshot, String> {
    state.snip_store.get_active_snapshot()
}

#[tauri::command]
fn probe_uia_rect_at(x: i32, y: i32) -> Option<ScreenRect> {
    platform::probe_uia_rect_at(CursorPos { x, y })
}

#[tauri::command]
async fn finish_snip_region(
    app: AppHandle,
    request: FinishSnipRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<FinishSnipResponse, String> {
    let cropped = state.snip_store.crop_from_active_session(request.region)?;
    close_window_if_open(&app, SNIP_OVERLAY_LABEL);
    state.snip_store.clear_active_session();

    let cursor = CursorPos {
        x: request.region.x + request.region.width / 2,
        y: request.region.y + request.region.height / 2,
    };
    let img_ctx = ContextPayload::from_image(
        TriggerSource::Cli,
        cursor,
        ImageContext {
            mime: "image/png".into(),
            base64: None,
            temp_path: Some(cropped.temp_path.to_string_lossy().into_owned()),
            width: cropped.width,
            height: cropped.height,
            source: ImageSource::RegionCapture,
        },
    );

    match request.action.as_str() {
        "pin" => {
            let pin = state.snip_store.register_pin(cropped)?;
            spawn_pin_window(&app, &pin, request.region)?;
            Ok(FinishSnipResponse {
                ok: true,
                message: format!("已置顶贴图 ({}×{})", pin.width, pin.height),
                pin_id: Some(pin.id),
            })
        }
        "copy" => {
            platform::write_clipboard_rgba(cropped.width, cropped.height, &cropped.rgba)?;
            let msg = format!("已复制截图 ({}×{}) 到剪贴板", cropped.width, cropped.height);
            let _ = app.emit(
                EVENT_ACTION_TOAST,
                ToastPayload {
                    ok: true,
                    message: msg.clone(),
                },
            );
            Ok(FinishSnipResponse {
                ok: true,
                message: msg,
                pin_id: None,
            })
        }
        "archive" => {
            let temp_str = cropped.temp_path.to_string_lossy().into_owned();
            match state.bridge_client.archive_file(&temp_str, None).await {
                Ok(resp) if resp.ok => {
                    if let Some(ref link) = resp.wiki_link {
                        let _ = platform::write_clipboard_text(link);
                    }
                    let msg = format!(
                        "已归档截图到 Vault 并复制 {}",
                        resp.wiki_link.as_deref().unwrap_or("双链")
                    );
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: msg.clone(),
                        },
                    );
                    Ok(FinishSnipResponse {
                        ok: true,
                        message: msg,
                        pin_id: None,
                    })
                }
                Ok(resp) => Err(resp.message.unwrap_or_else(|| "归档截图失败".into())),
                Err(e) => Err(e),
            }
        }
        "ocr" => {
            let mut ocr = platform::run_native_ocr_rgba(
                cropped.width,
                cropped.height,
                &cropped.rgba,
                None,
                "屏幕框选截图",
            )?;
            ocr.image_data_url = Some(cropped.data_url);
            ocr.image_temp_path = Some(cropped.temp_path.to_string_lossy().into_owned());
            let (use_side_popup, auto_copy) = state
                .settings
                .read()
                .map(|s| {
                    (
                        !s.ocr_popup_mode.eq_ignore_ascii_case("classic_panel"),
                        s.ocr_auto_copy,
                    )
                })
                .unwrap_or((true, false));

            let auto_copied = if auto_copy && !ocr.text.trim().is_empty() {
                platform::write_clipboard_text(&ocr.text).is_ok()
            } else {
                false
            };

            if let Ok(mut ctx_slot) = state.current_context.write() {
                *ctx_slot = img_ctx.clone();
            }

            if use_side_popup {
                let tool_payload = popup::ToolResultPayload::Ocr {
                    result: ocr,
                    auto_copied,
                    anchor_rect: request.region,
                    pinned: false,
                };
                popup::spawn_show_tool_result_popup(
                    app.clone(),
                    Arc::clone(&state),
                    tool_payload,
                    request.region,
                );
            } else {
                let result = ActionExecutionResult::OcrResult { result: ocr };
                show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            }
            Ok(FinishSnipResponse {
                ok: true,
                message: if auto_copied {
                    "已完成截图离线 OCR 并自动复制".into()
                } else {
                    "已完成截图离线 OCR 识别".into()
                },
                pin_id: None,
            })
        }
        "qr" => {
            let qr =
                decode_qr_from_rgba(cropped.width, cropped.height, &cropped.rgba, "屏幕框选截图")?;
            let use_side_popup = state
                .settings
                .read()
                .map(|s| !s.ocr_popup_mode.eq_ignore_ascii_case("classic_panel"))
                .unwrap_or(true);
            if let Ok(mut ctx_slot) = state.current_context.write() {
                *ctx_slot = img_ctx.clone();
            }
            if use_side_popup {
                let tool_payload = popup::ToolResultPayload::Qr {
                    result: qr,
                    anchor_rect: request.region,
                    pinned: false,
                };
                popup::spawn_show_tool_result_popup(
                    app.clone(),
                    Arc::clone(&state),
                    tool_payload,
                    request.region,
                );
            } else {
                let result = ActionExecutionResult::QrResult { result: qr };
                show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            }
            Ok(FinishSnipResponse {
                ok: true,
                message: "已完成截图二维码扫描".into(),
                pin_id: None,
            })
        }
        "vlm" => {
            let bridge_ai = state.bridge_client.fetch_ai_config().await.ok();
            let local_vlm = state.settings.read().ok().and_then(|s| s.vlm.clone());
            let config_status = match resolve_vlm_config(bridge_ai.as_ref(), local_vlm.as_ref()) {
                Ok(cfg) => status_from_resolved(&cfg),
                Err(st) => st,
            };
            let result = ActionExecutionResult::OpenVlmBubble {
                config_status,
                presets: builtin_vlm_presets(),
                initial_prompt: None,
                image_data_url: Some(cropped.data_url),
                image_temp_path: Some(cropped.temp_path.to_string_lossy().into_owned()),
                media_mime: Some("image/png".into()),
                media_label: Some(format!("截图区域 {}×{}", cropped.width, cropped.height)),
                pdf_info: None,
            };
            show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            Ok(FinishSnipResponse {
                ok: true,
                message: "已将截图送入 AI 看图气泡".into(),
                pin_id: None,
            })
        }
        other => Err(format!("不支持的截图后续动作: {other}")),
    }
}

#[tauri::command]
fn cancel_snip_session(app: AppHandle, state: tauri::State<'_, Arc<AppState>>) {
    close_window_if_open(&app, SNIP_OVERLAY_LABEL);
    state.snip_store.clear_active_session();
}

#[tauri::command]
async fn start_eyedropper_session(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SnipSessionSnapshot, String> {
    hide_super_panel(&app, false);
    tokio::time::sleep(Duration::from_millis(90)).await;

    let frame = platform::capture_virtual_desktop()?;
    let bounds = frame.bounds;
    let snapshot =
        state
            .snip_store
            .set_active_session(frame, SnipMode::Toolbar, Vec::new(), Vec::new())?;

    launch_fullscreen_overlay(
        &app,
        EYEDROPPER_OVERLAY_LABEL,
        "eyedropper",
        "屏幕取色器",
        bounds,
    )?;
    Ok(snapshot)
}

#[tauri::command]
fn sample_eyedropper_patch(
    x: i32,
    y: i32,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PixelMagnifierPatch, String> {
    state.snip_store.sample_active_pixel_patch(x, y, 5)
}

#[tauri::command]
fn pick_eyedropper_color(
    app: AppHandle,
    color_value: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    platform::write_clipboard_text(&color_value)?;
    close_window_if_open(&app, EYEDROPPER_OVERLAY_LABEL);
    state.snip_store.clear_active_session();
    let _ = app.emit(
        EVENT_ACTION_TOAST,
        ToastPayload {
            ok: true,
            message: format!("已取色并复制 {color_value}"),
        },
    );
    Ok(())
}

#[tauri::command]
fn cancel_eyedropper_session(app: AppHandle, state: tauri::State<'_, Arc<AppState>>) {
    close_window_if_open(&app, EYEDROPPER_OVERLAY_LABEL);
    state.snip_store.clear_active_session();
}

#[tauri::command]
fn get_pin_image(
    pin_id: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<PinImagePayload, String> {
    let entry = state.snip_store.get_pin(&pin_id)?;
    Ok(PinImagePayload {
        id: entry.id,
        width: entry.width,
        height: entry.height,
        data_url: entry.data_url,
        temp_path: entry.temp_path.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
fn resize_pin_window(
    app: AppHandle,
    pin_id: String,
    width: u32,
    height: u32,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(&pin_id) {
        win.set_size(PhysicalSize::new(width.max(48), height.max(48)))
            .map_err(|e| format!("缩放贴图窗口失败: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn close_pin_window(app: AppHandle, pin_id: String, state: tauri::State<'_, Arc<AppState>>) {
    close_window_if_open(&app, &pin_id);
    state.snip_store.remove_pin(&pin_id);
}

#[tauri::command]
fn pin_copy_image(
    pin_id: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let entry = state.snip_store.get_pin(&pin_id)?;
    platform::write_clipboard_rgba(entry.width, entry.height, &entry.rgba)?;
    Ok(format!(
        "已复制贴图 ({}×{}) 到剪贴板",
        entry.width, entry.height
    ))
}

#[tauri::command]
fn pin_save_image(
    pin_id: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let saved = state.snip_store.save_pin_to_pictures(&pin_id)?;
    Ok(format!("已保存贴图到 {}", saved.display()))
}

#[tauri::command]
async fn pin_archive_to_vault(
    pin_id: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let entry = state.snip_store.get_pin(&pin_id)?;
    let resp = state
        .bridge_client
        .archive_file(&entry.temp_path.to_string_lossy(), None)
        .await?;
    if !resp.ok {
        return Err(resp.message.unwrap_or_else(|| "归档贴图失败".into()));
    }
    if let Some(ref link) = resp.wiki_link {
        let _ = platform::write_clipboard_text(link);
    }
    Ok(format!(
        "已归档到 {} 并复制 {}",
        resp.vault_path.as_deref().unwrap_or("Vault"),
        resp.wiki_link.as_deref().unwrap_or("双链")
    ))
}

#[tauri::command]
async fn pin_handoff_to_panel(
    app: AppHandle,
    pin_id: String,
    target: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let entry = state.snip_store.get_pin(&pin_id)?;
    let cursor = platform::get_cursor_pos();
    let img_ctx = ContextPayload::from_image(
        TriggerSource::Cli,
        cursor,
        ImageContext {
            mime: "image/png".into(),
            base64: None,
            temp_path: Some(entry.temp_path.to_string_lossy().into_owned()),
            width: entry.width,
            height: entry.height,
            source: ImageSource::RegionCapture,
        },
    );

    let pin_anchor_rect = app
        .get_webview_window(&pin_id)
        .and_then(|w| {
            let pos = w.outer_position().ok()?;
            let size = w.outer_size().ok()?;
            Some(ScreenRect {
                x: pos.x,
                y: pos.y,
                width: size.width as i32,
                height: size.height as i32,
            })
        })
        .unwrap_or(ScreenRect {
            x: cursor.x,
            y: cursor.y,
            width: entry.width as i32,
            height: entry.height as i32,
        });

    let (use_side_popup, auto_copy) = state
        .settings
        .read()
        .map(|s| {
            (
                !s.ocr_popup_mode.eq_ignore_ascii_case("classic_panel"),
                s.ocr_auto_copy,
            )
        })
        .unwrap_or((true, false));

    match target.as_str() {
        "ocr" => {
            let mut ocr = platform::run_native_ocr_rgba(
                entry.width,
                entry.height,
                &entry.rgba,
                None,
                "置顶贴图",
            )?;
            ocr.image_data_url = Some(entry.data_url);
            ocr.image_temp_path = Some(entry.temp_path.to_string_lossy().into_owned());
            let auto_copied = if auto_copy && !ocr.text.trim().is_empty() {
                platform::write_clipboard_text(&ocr.text).is_ok()
            } else {
                false
            };
            if use_side_popup {
                let tool_payload = popup::ToolResultPayload::Ocr {
                    result: ocr,
                    auto_copied,
                    anchor_rect: pin_anchor_rect,
                    pinned: false,
                };
                popup::spawn_show_tool_result_popup(
                    app.clone(),
                    Arc::clone(&state),
                    tool_payload,
                    pin_anchor_rect,
                );
            } else {
                let result = ActionExecutionResult::OcrResult { result: ocr };
                show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            }
            Ok(())
        }
        "qr" => {
            let qr = decode_qr_from_rgba(entry.width, entry.height, &entry.rgba, "置顶贴图")?;
            if use_side_popup {
                let tool_payload = popup::ToolResultPayload::Qr {
                    result: qr,
                    anchor_rect: pin_anchor_rect,
                    pinned: false,
                };
                popup::spawn_show_tool_result_popup(
                    app.clone(),
                    Arc::clone(&state),
                    tool_payload,
                    pin_anchor_rect,
                );
            } else {
                let result = ActionExecutionResult::QrResult { result: qr };
                show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            }
            Ok(())
        }
        "vlm" => {
            let bridge_ai = state.bridge_client.fetch_ai_config().await.ok();
            let local_vlm = state.settings.read().ok().and_then(|s| s.vlm.clone());
            let config_status = match resolve_vlm_config(bridge_ai.as_ref(), local_vlm.as_ref()) {
                Ok(cfg) => status_from_resolved(&cfg),
                Err(st) => st,
            };
            let result = ActionExecutionResult::OpenVlmBubble {
                config_status,
                presets: builtin_vlm_presets(),
                initial_prompt: None,
                image_data_url: Some(entry.data_url),
                image_temp_path: Some(entry.temp_path.to_string_lossy().into_owned()),
                media_mime: Some("image/png".into()),
                media_label: Some(format!("贴图 {}×{}", entry.width, entry.height)),
                pdf_info: None,
            };
            show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            Ok(())
        }
        other => Err(format!("未知的贴图转交目标: {other}")),
    }
}

#[tauri::command]
fn decode_qr_current_context(
    image_path: Option<String>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<QrScanResult, String> {
    let input = if let Some(path_str) = image_path.filter(|s| !s.trim().is_empty()) {
        load_image_from_path(Path::new(&path_str))?
    } else {
        let context = state
            .current_context
            .read()
            .map_err(|_| "context lock poisoned".to_string())?
            .clone();
        resolve_image_from_context_or_clipboard(&context)?
            .ok_or_else(|| "当前没有可扫描的图片".to_string())?
    };
    decode_qr_from_rgba(input.width, input.height, &input.rgba, &input.source_label)
}

#[tauri::command]
fn inspect_multimodal_file_cmd(path: String) -> Result<MultimodalFileInspect, String> {
    inspect_multimodal_file(Path::new(&path))
}

#[tauri::command]
fn process_image_file_cmd(request: ProcessImageRequest) -> Result<ImageProcessResult, String> {
    let res = process_image_file(Path::new(&request.path), request.op, request.quality)?;
    if let Some(ref uri) = res.data_uri {
        let _ = platform::write_clipboard_text(uri);
    }
    Ok(res)
}

#[tauri::command]
async fn archive_path_to_vault(
    path: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let resp = state.bridge_client.archive_file(&path, None).await?;
    if !resp.ok {
        return Err(resp.message.unwrap_or_else(|| "归档文件失败".into()));
    }
    if let Some(ref link) = resp.wiki_link {
        let _ = platform::write_clipboard_text(link);
    }
    Ok(format!(
        "已归档至 {} 并复制 {}",
        resp.vault_path.as_deref().unwrap_or("Vault"),
        resp.wiki_link.as_deref().unwrap_or("双链")
    ))
}

#[tauri::command]
fn save_media_transcribe_config(
    config: MediaTranscribeConfig,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SafeLocalSettingsView, String> {
    if config.endpoint_url.trim().is_empty() {
        return Err("转写接口 URL 不能为空".to_string());
    }
    let mut guard = state
        .settings
        .write()
        .map_err(|_| "settings lock poisoned".to_string())?;
    guard.media_transcribe = Some(config);
    save_settings(&state.settings_path, &guard)?;
    Ok(guard.to_safe_view())
}

#[tauri::command]
async fn run_media_transcribe(
    path: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let cfg = state
        .settings
        .read()
        .map_err(|_| "settings lock poisoned".to_string())?
        .media_transcribe
        .clone()
        .ok_or_else(|| "尚未配置音视频转写端点，请在下方填写本地 Whisper 或云端接口".to_string())?;
    state
        .vlm_client
        .transcribe_media_file(&cfg, Path::new(&path))
        .await
}

#[tauri::command]
async fn open_pdf_in_vlm(
    path: String,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<ActionExecutionResult, String> {
    let pdf_info = inspect_pdf_file(Path::new(&path))?;
    let bridge_ai = state.bridge_client.fetch_ai_config().await.ok();
    let local_vlm = state
        .settings
        .read()
        .map_err(|_| "settings lock poisoned".to_string())?
        .vlm
        .clone();
    let config_status = match resolve_vlm_config(bridge_ai.as_ref(), local_vlm.as_ref()) {
        Ok(cfg) => status_from_resolved(&cfg),
        Err(st) => st,
    };

    Ok(ActionExecutionResult::OpenVlmBubble {
        config_status,
        presets: builtin_vlm_presets(),
        initial_prompt: Some(format!(
            "请阅读并总结 PDF 文档《{}》（约 {} 页），给出核心摘要、关键数据与待办行动点。",
            pdf_info.file_name, pdf_info.page_count_estimate
        )),
        image_data_url: None,
        image_temp_path: Some(path),
        media_mime: Some("application/pdf".into()),
        media_label: Some(format!("PDF · {}", pdf_info.file_name)),
        pdf_info: Some(pdf_info),
    })
}

// ---------- v0.2.5 Quick Search Popup & OCR/QR Side Tool Popup Commands ----------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolResultHandoffRequest {
    action: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    image_data_url: Option<String>,
    #[serde(default)]
    image_temp_path: Option<String>,
    #[serde(default)]
    source_label: Option<String>,
}

#[tauri::command]
fn get_quick_popup_state(state: tauri::State<'_, Arc<AppState>>) -> popup::QuickPopupStatePayload {
    state
        .quick_popup
        .lock()
        .map(|rt| rt.payload.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn quick_popup_set_pinned(
    app: AppHandle,
    pinned: bool,
    state: tauri::State<'_, Arc<AppState>>,
) -> bool {
    popup::set_quick_popup_pinned(&app, &state, pinned)
}

#[tauri::command]
fn quick_popup_promote_to_browser(
    app: AppHandle,
    index: Option<usize>,
    all: Option<bool>,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    popup::promote_quick_popup_to_browser(&app, &state, index, all.unwrap_or(false))
}

#[tauri::command]
fn quick_popup_select_tab(
    app: AppHandle,
    index: usize,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<(), String> {
    popup::select_quick_popup_tab(&app, &state, index)
}

#[tauri::command]
fn quick_popup_navigate(app: AppHandle, op: String) -> Result<(), String> {
    popup::navigate_quick_popup_webview(&app, &op)
}

#[tauri::command]
fn quick_popup_copy_url(
    app: AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let url = popup::resolve_live_quick_popup_url(&app, &state);
    if url.is_empty() {
        return Err("当前没有可复制的链接".to_string());
    }
    platform::write_clipboard_text(&url)?;
    Ok(url)
}

#[tauri::command]
fn quick_popup_close(app: AppHandle, state: tauri::State<'_, Arc<AppState>>) {
    popup::close_quick_popup_session(&app, &state, false);
}

#[tauri::command]
fn get_tool_result_state(
    state: tauri::State<'_, Arc<AppState>>,
) -> Option<popup::ToolResultPayload> {
    state
        .tool_result
        .lock()
        .ok()
        .and_then(|rt| rt.payload.clone())
}

#[tauri::command]
fn set_tool_result_pinned(
    app: AppHandle,
    pinned: bool,
    state: tauri::State<'_, Arc<AppState>>,
) -> bool {
    if let Ok(mut rt) = state.tool_result.lock() {
        rt.pinned = pinned;
        if let Some(ref mut p) = rt.payload {
            p.set_pinned(pinned);
        }
    }
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_webview_window(TOOL_RESULT_POPUP_LABEL) {
            let _ = win.set_always_on_top(true);
        }
    });
    pinned
}

#[tauri::command]
fn close_tool_result_popup(app: AppHandle, state: tauri::State<'_, Arc<AppState>>) {
    popup::hide_tool_result_popup(&app, &state);
}

#[tauri::command]
async fn tool_result_handoff_action(
    app: AppHandle,
    request: ToolResultHandoffRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<String, String> {
    let was_pinned = state
        .tool_result
        .lock()
        .map(|rt| rt.pinned)
        .unwrap_or(false);
    let cursor = platform::get_cursor_pos();

    match request.action.as_str() {
        "resnip_ocr" | "resnip_qr" => {
            popup::hide_tool_result_popup(&app, &state);
            let mode = if request.action == "resnip_qr" {
                SnipMode::Qr
            } else {
                SnipMode::Ocr
            };
            let fg_hwnd = state.foreground_hwnd.lock().ok().and_then(|g| *g);
            tokio::time::sleep(Duration::from_millis(80)).await;
            let (uia, wins) = platform::collect_snip_snap_candidates(fg_hwnd, cursor);
            let frame = platform::capture_virtual_desktop()?;
            let bounds = frame.bounds;
            state
                .snip_store
                .set_active_session(frame, mode, uia, wins)?;
            launch_fullscreen_overlay(
                &app,
                SNIP_OVERLAY_LABEL,
                "snip-overlay",
                "智能吸框截图",
                bounds,
            )?;
            Ok(String::new())
        }
        "google_ai" => {
            if !was_pinned {
                popup::hide_tool_result_popup(&app, &state);
            }
            let cfg = state
                .actions
                .read()
                .map_err(|_| "actions lock poisoned".to_string())?
                .clone();
            let local_settings = state
                .settings
                .read()
                .map_err(|_| "settings lock poisoned".to_string())?
                .clone();
            let ctx = ContextPayload::from_text(TriggerSource::Cli, cursor, request.text.clone());
            let res = execute_action(
                &cfg,
                &ctx,
                &ExecuteActionRequest {
                    action_id: "google-ai-search".into(),
                    override_text: Some(request.text),
                    force_truncate_url: false,
                    copy_and_open_base_url: false,
                    skip_ask_compose: false,
                    open_container_override: None,
                },
                &state.bridge_client,
                &local_settings,
                None,
            )
            .await;

            match res {
                ActionExecutionResult::OpenedUrls { message, .. } => Ok(message),
                ActionExecutionResult::OpenQuickPopup {
                    action_id,
                    action_name,
                    urls,
                    message,
                } => {
                    popup::spawn_open_quick_search_popup(
                        app.clone(),
                        Arc::clone(&state),
                        action_id,
                        action_name,
                        urls,
                        cursor,
                    );
                    Ok(message)
                }
                ActionExecutionResult::Message { ok, message, .. } => {
                    if ok {
                        Ok(message)
                    } else {
                        Err(message)
                    }
                }
                other => {
                    show_super_panel_with_multimodal_result(&app, Some(ctx), &other);
                    Ok(String::new())
                }
            }
        }
        "open_url" => {
            let trimmed = request.text.trim().to_string();
            if trimmed.is_empty() {
                return Err("链接不能为空".to_string());
            }
            let (use_popup, browser, custom) = state
                .settings
                .read()
                .map(|s| {
                    (
                        s.url_open_container.eq_ignore_ascii_case("popup"),
                        s.url_browser.clone(),
                        s.url_browser_path.clone(),
                    )
                })
                .unwrap_or((false, "system".into(), None));
            if !was_pinned {
                popup::hide_tool_result_popup(&app, &state);
            }
            if use_popup {
                popup::spawn_open_quick_search_popup(
                    app.clone(),
                    Arc::clone(&state),
                    "qr-open-url".into(),
                    "二维码链接".into(),
                    vec![trimmed],
                    cursor,
                );
                Ok("已在旁边小弹窗打开二维码链接".into())
            } else {
                platform::open_external_url_with_browser(&trimmed, &browser, custom.as_deref())?;
                Ok("已在浏览器打开链接".into())
            }
        }
        "inbox" => {
            let cfg = state
                .actions
                .read()
                .map_err(|_| "actions lock poisoned".to_string())?
                .clone();
            let local_settings = state
                .settings
                .read()
                .map_err(|_| "settings lock poisoned".to_string())?
                .clone();
            let ctx = ContextPayload::from_text(TriggerSource::Cli, cursor, request.text.clone());
            let res = execute_action(
                &cfg,
                &ctx,
                &ExecuteActionRequest {
                    action_id: "obsidian-inbox".into(),
                    override_text: Some(request.text),
                    force_truncate_url: false,
                    copy_and_open_base_url: false,
                    skip_ask_compose: true,
                    open_container_override: None,
                },
                &state.bridge_client,
                &local_settings,
                None,
            )
            .await;
            match res {
                ActionExecutionResult::Message { ok, message, .. } => {
                    if ok {
                        Ok(message)
                    } else {
                        Err(message)
                    }
                }
                _ => Ok("已发送至收件箱".into()),
            }
        }
        "buerguo" => {
            popup::hide_tool_result_popup(&app, &state);
            let cfg = state
                .actions
                .read()
                .map_err(|_| "actions lock poisoned".to_string())?
                .clone();
            let local_settings = state
                .settings
                .read()
                .map_err(|_| "settings lock poisoned".to_string())?
                .clone();
            let ctx = ContextPayload::from_text(TriggerSource::Cli, cursor, request.text.clone());
            let res = execute_action(
                &cfg,
                &ctx,
                &ExecuteActionRequest {
                    action_id: "obsidian-buerguo".into(),
                    override_text: Some(request.text),
                    force_truncate_url: false,
                    copy_and_open_base_url: false,
                    skip_ask_compose: true,
                    open_container_override: None,
                },
                &state.bridge_client,
                &local_settings,
                None,
            )
            .await;
            show_super_panel_with_multimodal_result(&app, Some(ctx), &res);
            Ok(String::new())
        }
        "vlm" => {
            popup::hide_tool_result_popup(&app, &state);
            let bridge_ai = state.bridge_client.fetch_ai_config().await.ok();
            let local_vlm = state.settings.read().ok().and_then(|s| s.vlm.clone());
            let config_status = match resolve_vlm_config(bridge_ai.as_ref(), local_vlm.as_ref()) {
                Ok(cfg) => status_from_resolved(&cfg),
                Err(st) => st,
            };
            let refine_prompt = if request.text.trim().is_empty() {
                "请识别这张图片中的文字、数学公式（LaTeX）和表格，输出清晰的 Markdown。".to_string()
            } else {
                format!(
                    "以下是本地离线 OCR 初步提取的文本，请对照原图进行精修，准确还原其中的数学公式（LaTeX）、Markdown 表格和排版细节：\n\n{}",
                    request.text
                )
            };
            let label = request
                .source_label
                .as_deref()
                .map(|s| format!("OCR 转交精修 · {s}"))
                .unwrap_or_else(|| "OCR 转交精修".to_string());
            let result = ActionExecutionResult::OpenVlmBubble {
                config_status,
                presets: builtin_vlm_presets(),
                initial_prompt: Some(refine_prompt),
                image_data_url: request.image_data_url,
                image_temp_path: request.image_temp_path,
                media_mime: Some("image/png".into()),
                media_label: Some(label),
                pdf_info: None,
            };
            show_super_panel_with_multimodal_result(&app, None, &result);
            Ok(String::new())
        }
        other => Err(format!("不支持的工具浮窗动作: {other}")),
    }
}

fn build_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let state = app.state::<Arc<AppState>>();
    let init_settings = state
        .actions
        .read()
        .map(|c| c.settings.clone())
        .unwrap_or_default();
    let quick_popup_now = state
        .settings
        .read()
        .map(|s| s.url_open_container.eq_ignore_ascii_case("popup"))
        .unwrap_or(false);
    let autostart_now = platform::check_autostart_enabled();
    let context_menu_now = platform::check_hkcu_context_menu_status().installed;

    // 1) High-frequency core actions (top-level)
    let open_item = MenuItem::with_id(app, "open_panel", "打开超级面板", true, None::<&str>)?;
    let snip_item = MenuItem::with_id(app, "start_snip", "智能截图 / 贴图", true, None::<&str>)?;
    let color_item = MenuItem::with_id(app, "start_eyedropper", "屏幕取色", true, None::<&str>)?;

    // 1.5) Dynamic submenu: Currently Pinned TopMost Windows (refreshed live as windows pin/unpin/close)
    let topmost_empty = MenuItem::with_id(
        app,
        "topmost_empty_hint",
        "当前无已置顶窗口",
        false,
        None::<&str>,
    )?;
    let topmost_sep = PredefinedMenuItem::separator(app)?;
    let topmost_settings = MenuItem::with_id(
        app,
        "open_settings_tools",
        "⚙ 置顶与桌面工具设置...",
        true,
        None::<&str>,
    )?;
    let topmost_submenu = Submenu::with_id_and_items(
        app,
        "submenu_topmost_windows",
        "📌 已置顶窗口 (0)",
        true,
        &[&topmost_empty, &topmost_sep, &topmost_settings],
    )?;

    // 2) Submenu: Quick Toggles (clean short labels, zero noisy developer notes)
    let toggle_radial = CheckMenuItem::with_id(
        app,
        "toggle_radial_mode",
        "8 方向轮盘",
        true,
        !init_settings
            .middle_button_mode
            .eq_ignore_ascii_case("panel_only")
            || !init_settings
                .long_right_click_mode
                .eq_ignore_ascii_case("panel"),
        None::<&str>,
    )?;
    let toggle_compact_anchor = CheckMenuItem::with_id(
        app,
        "toggle_compact_anchor",
        "紧凑面板（指针即首项）",
        true,
        !init_settings
            .panel_layout
            .eq_ignore_ascii_case("classic_full"),
        None::<&str>,
    )?;
    let toggle_quick_popup = CheckMenuItem::with_id(
        app,
        "toggle_quick_popup_mode",
        "搜索使用旁边小弹窗",
        true,
        quick_popup_now,
        None::<&str>,
    )?;
    let toggle_long_right = CheckMenuItem::with_id(
        app,
        "toggle_long_right_click",
        "长按右键唤起",
        true,
        init_settings.long_right_click_enabled,
        None::<&str>,
    )?;
    let toggle_middle = CheckMenuItem::with_id(
        app,
        "toggle_middle_click",
        "鼠标中键唤起",
        true,
        init_settings.middle_click_enabled,
        None::<&str>,
    )?;
    let toggle_double_ctrl = CheckMenuItem::with_id(
        app,
        "toggle_double_tap_ctrl",
        "双击 Ctrl 唤起",
        true,
        init_settings.double_tap_ctrl_enabled,
        None::<&str>,
    )?;
    let toggle_auto_hide = CheckMenuItem::with_id(
        app,
        "toggle_auto_hide_blur",
        "失焦自动关闭",
        true,
        init_settings.auto_hide_on_blur,
        None::<&str>,
    )?;
    let init_handoff_dnd = RemoteHandoffPluginConfig::from_json_value(&load_plugin_config_raw(
        &state.home_dir,
        REMOTE_HANDOFF_PLUGIN_ID,
    ))
    .dnd_enabled;
    let toggle_handoff_dnd = CheckMenuItem::with_id(
        app,
        "toggle_handoff_dnd",
        "远程强提醒免打扰",
        true,
        init_handoff_dnd,
        None::<&str>,
    )?;
    let sub_sep_toggles_1 = PredefinedMenuItem::separator(app)?;
    let sub_sep_toggles_2 = PredefinedMenuItem::separator(app)?;
    let quick_toggles_submenu = Submenu::with_id_and_items(
        app,
        "submenu_quick_toggles",
        "快捷开关",
        true,
        &[
            &toggle_radial,
            &toggle_compact_anchor,
            &toggle_quick_popup,
            &sub_sep_toggles_1,
            &toggle_long_right,
            &toggle_middle,
            &toggle_double_ctrl,
            &sub_sep_toggles_2,
            &toggle_auto_hide,
            &toggle_handoff_dnd,
        ],
    )?;

    // 3) Submenu: System Maintenance (low-frequency utilities neatly tucked away)
    let toggle_autostart = CheckMenuItem::with_id(
        app,
        "toggle_autostart",
        "开机自启动",
        true,
        autostart_now,
        None::<&str>,
    )?;
    let toggle_context_menu = CheckMenuItem::with_id(
        app,
        "toggle_context_menu",
        "Win10 文件右键菜单",
        true,
        context_menu_now,
        None::<&str>,
    )?;
    let create_start_menu = MenuItem::with_id(
        app,
        "create_start_menu",
        "更新开始菜单快捷方式",
        true,
        None::<&str>,
    )?;
    let edit_actions = MenuItem::with_id(
        app,
        "edit_actions",
        "编辑动作配置 (actions.yaml)",
        true,
        None::<&str>,
    )?;
    let probe_bridge = MenuItem::with_id(
        app,
        "probe_bridge",
        "重新探测 Obsidian 桥接",
        true,
        None::<&str>,
    )?;
    let is_elevated = platform::is_current_process_elevated();
    let relaunch_admin = MenuItem::with_id(
        app,
        "relaunch_admin",
        if is_elevated {
            "当前已是管理员权限"
        } else {
            "以管理员权限重启"
        },
        !is_elevated,
        None::<&str>,
    )?;
    let sub_sep_maint_1 = PredefinedMenuItem::separator(app)?;
    let sub_sep_maint_2 = PredefinedMenuItem::separator(app)?;
    let maintenance_submenu = Submenu::with_id_and_items(
        app,
        "submenu_maintenance",
        "系统维护",
        true,
        &[
            &toggle_autostart,
            &toggle_context_menu,
            &create_start_menu,
            &sub_sep_maint_1,
            &edit_actions,
            &probe_bridge,
            &sub_sep_maint_2,
            &relaunch_admin,
        ],
    )?;

    // 4) Settings, Update & Quit (top-level)
    let open_settings_item =
        MenuItem::with_id(app, "open_settings", "⚙ 打开设置...", true, None::<&str>)?;
    let update_item = MenuItem::with_id(
        app,
        "check_and_apply_update",
        format!("检查更新 (v{CURRENT_VERSION})"),
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, "quit", "退出万能助手", true, None::<&str>)?;

    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &snip_item,
            &color_item,
            &sep1,
            &topmost_submenu,
            &quick_toggles_submenu,
            &maintenance_submenu,
            &open_settings_item,
            &sep2,
            &update_item,
            &quit_item,
        ],
    )?;

    if let Ok(mut guard) = state.tray_toggles.lock() {
        *guard = Some(TrayToggleItems {
            topmost_submenu,
            long_right_click: toggle_long_right,
            middle_click: toggle_middle,
            radial_enabled: toggle_radial,
            compact_anchor_panel: toggle_compact_anchor,
            quick_popup_mode: toggle_quick_popup,
            double_tap_ctrl: toggle_double_ctrl,
            auto_hide_blur: toggle_auto_hide,
            handoff_dnd: toggle_handoff_dnd,
            autostart: toggle_autostart,
            context_menu: toggle_context_menu,
            update_item,
        });
    }

    let mut builder = TrayIconBuilder::with_id("omni-tray")
        .tooltip("万能助手 (OmniAssistant) — 常驻运行中")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open_panel" => {
                let state = app.state::<Arc<AppState>>();
                let window_sec = state
                    .actions
                    .read()
                    .map(|c| c.settings.clipboard_auto_paste_window_sec)
                    .unwrap_or(3);
                let extra = state
                    .settings
                    .read()
                    .map(|s| s.extra_terminal_blacklist.clone())
                    .unwrap_or_default();
                let captured = platform::capture_context_for_clipboard_hotkey(
                    &state.clipboard_monitor,
                    window_sec,
                    &extra,
                );
                if !captured.suppressed_by_uac {
                    show_super_panel_with_context(app, captured.payload, captured.foreground_hwnd);
                }
            }
            "open_settings" => {
                spawn_open_or_focus_settings_window(app, None);
            }
            "open_settings_tools" => {
                spawn_open_or_focus_settings_window(app, Some("tools".to_string()));
            }
            "start_snip" => {
                let app_clone = app.clone();
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                tauri::async_runtime::spawn(async move {
                    let fg_hwnd = state.foreground_hwnd.lock().ok().and_then(|g| *g);
                    let cursor = platform::get_cursor_pos();
                    hide_super_panel(&app_clone, false);
                    tokio::time::sleep(Duration::from_millis(90)).await;
                    let (uia, wins) = platform::collect_snip_snap_candidates(fg_hwnd, cursor);
                    if let Ok(frame) = platform::capture_virtual_desktop() {
                        let bounds = frame.bounds;
                        if state
                            .snip_store
                            .set_active_session(frame, SnipMode::Toolbar, uia, wins)
                            .is_ok()
                        {
                            let _ = launch_fullscreen_overlay(
                                &app_clone,
                                SNIP_OVERLAY_LABEL,
                                "snip-overlay",
                                "智能吸框截图",
                                bounds,
                            );
                        }
                    }
                });
            }
            "start_eyedropper" => {
                let app_clone = app.clone();
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                tauri::async_runtime::spawn(async move {
                    hide_super_panel(&app_clone, false);
                    tokio::time::sleep(Duration::from_millis(90)).await;
                    if let Ok(frame) = platform::capture_virtual_desktop() {
                        let bounds = frame.bounds;
                        if state
                            .snip_store
                            .set_active_session(frame, SnipMode::Toolbar, Vec::new(), Vec::new())
                            .is_ok()
                        {
                            let _ = launch_fullscreen_overlay(
                                &app_clone,
                                EYEDROPPER_OVERLAY_LABEL,
                                "eyedropper",
                                "屏幕取色器",
                                bounds,
                            );
                        }
                    }
                });
            }
            "edit_actions" => {
                let state = app.state::<Arc<AppState>>();
                let _ = ensure_default_actions_yaml(&state.actions_path);
                let _ = platform::open_file_in_default_editor(&state.actions_path);
            }
            "toggle_radial_mode" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let res = mutate_and_persist_action_settings(app, &state, |cfg| {
                    let currently_on = is_radial_enabled_in_settings(cfg);
                    if currently_on {
                        cfg.settings.middle_button_mode = "panel_only".into();
                        cfg.settings.long_right_click_mode = "panel".into();
                    } else {
                        cfg.settings.middle_button_mode = "radial_or_panel".into();
                        cfg.settings.long_right_click_mode = "radial_hover_exit".into();
                    }
                });
                if let Ok(cfg) = res {
                    let on = is_radial_enabled_in_settings(&cfg);
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: if on {
                                "已开启 8 方向轮盘（右键长按与中键统一：出圈自发 / 扇区松手发 / 中心松手取消）".into()
                            } else {
                                "已切回经典中键 / 长按右键直接弹出面板方式".into()
                            },
                        },
                    );
                }
            }
            "toggle_compact_anchor" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let res = mutate_and_persist_action_settings(app, &state, |cfg| {
                    if cfg
                        .settings
                        .panel_layout
                        .eq_ignore_ascii_case("classic_full")
                    {
                        cfg.settings.panel_layout = "compact_cursor_anchor".into();
                    } else {
                        cfg.settings.panel_layout = "classic_full".into();
                    }
                });
                if let Ok(cfg) = res {
                    let compact = !cfg
                        .settings
                        .panel_layout
                        .eq_ignore_ascii_case("classic_full");
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: if compact {
                                "已开启「指针即首项」零距离紧凑面板（0px 位移）".into()
                            } else {
                                "已切回 v0.1.4 经典完整大面板样式".into()
                            },
                        },
                    );
                }
            }
            "toggle_quick_popup_mode" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let next_res = state.settings.write().map(|mut cur| {
                    let next_popup = !cur.url_open_container.eq_ignore_ascii_case("popup");
                    cur.url_open_container = if next_popup {
                        "popup".to_string()
                    } else {
                        "tab".to_string()
                    };
                    let _ = save_settings(&state.settings_path, &cur);
                    (next_popup, cur.to_safe_view())
                });
                if let Ok((is_popup, safe_view)) = next_res {
                    if let Ok(guard) = state.tray_toggles.lock() {
                        if let Some(items) = guard.as_ref() {
                            let _ = items.quick_popup_mode.set_checked(is_popup);
                        }
                    }
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &safe_view);
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: if is_popup {
                                "搜索结果已切换为「旁边轻量小弹窗（看完即失）」模式".into()
                            } else {
                                "搜索结果已切回「浏览器标签页（默认）」模式".into()
                            },
                        },
                    );
                }
            }
            "toggle_long_right_click" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let res = mutate_and_persist_action_settings(app, &state, |cfg| {
                    cfg.settings.long_right_click_enabled = !cfg.settings.long_right_click_enabled;
                });
                let toast = match res {
                    Ok(cfg) => ToastPayload {
                        ok: true,
                        message: if cfg.settings.long_right_click_enabled {
                            "已开启长按右键唤起".into()
                        } else {
                            "已关闭长按右键唤起（与 AHK 右键滚轮零冲突，可用中键 / 双击 Ctrl / Alt+Q）"
                                .into()
                        },
                    },
                    Err(e) => ToastPayload {
                        ok: false,
                        message: format!("切换长按右键设置失败: {e}"),
                    },
                };
                let _ = app.emit(EVENT_ACTION_TOAST, toast);
            }
            "toggle_middle_click" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let res = mutate_and_persist_action_settings(app, &state, |cfg| {
                    cfg.settings.middle_click_enabled = !cfg.settings.middle_click_enabled;
                });
                if let Ok(cfg) = res {
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: if cfg.settings.middle_click_enabled {
                                "已开启鼠标中键唤起".into()
                            } else {
                                "已关闭鼠标中键唤起".into()
                            },
                        },
                    );
                }
            }
            "toggle_double_tap_ctrl" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let res = mutate_and_persist_action_settings(app, &state, |cfg| {
                    cfg.settings.double_tap_ctrl_enabled = !cfg.settings.double_tap_ctrl_enabled;
                });
                if let Ok(cfg) = res {
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: if cfg.settings.double_tap_ctrl_enabled {
                                "已开启双击 Ctrl 唤起".into()
                            } else {
                                "已关闭双击 Ctrl 唤起".into()
                            },
                        },
                    );
                }
            }
            "toggle_auto_hide_blur" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let res = mutate_and_persist_action_settings(app, &state, |cfg| {
                    cfg.settings.auto_hide_on_blur = !cfg.settings.auto_hide_on_blur;
                });
                if let Ok(cfg) = res {
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: if cfg.settings.auto_hide_on_blur {
                                "已开启点击窗口外自动关闭".into()
                            } else {
                                "已关闭点击窗口外自动关闭（仅 Esc 或点关闭按钮隐藏）".into()
                            },
                        },
                    );
                }
            }
            "toggle_handoff_dnd" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let mut raw = load_plugin_config_raw(&state.home_dir, REMOTE_HANDOFF_PLUGIN_ID);
                let next_dnd = !RemoteHandoffPluginConfig::from_json_value(&raw).dnd_enabled;
                if let Some(obj) = raw.as_object_mut() {
                    obj.insert("dndEnabled".to_string(), serde_json::Value::Bool(next_dnd));
                }
                if write_plugin_config_raw(&state.home_dir, REMOTE_HANDOFF_PLUGIN_ID, &raw).is_ok() {
                    attention_alert::reconcile_handoff_plugin_runtime(app, &state);
                    let _ = app.emit(EVENT_PLUGINS_UPDATED, true);
                    let _ = app.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: if next_dnd {
                                "已开启远程强提醒免打扰（暂停后台监听与置顶弹窗）".into()
                            } else {
                                "已关闭远程强提醒免打扰，恢复实时监听".into()
                            },
                        },
                    );
                }
            }
            "check_and_apply_update" => {
                let app_clone = app.clone();
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                tauri::async_runtime::spawn(async move {
                    let _ = app_clone.emit(
                        EVENT_ACTION_TOAST,
                        ToastPayload {
                            ok: true,
                            message: "正在检查新版本...".into(),
                        },
                    );
                    let app_prog = app_clone.clone();
                    match download_verify_and_apply_update(&state.home_dir, move |p| {
                        let _ = app_prog.emit(EVENT_UPDATE_PROGRESS, &p);
                    })
                    .await
                    {
                        Ok(res) => {
                            let _ = app_clone.emit(
                                EVENT_ACTION_TOAST,
                                ToastPayload {
                                    ok: true,
                                    message: res.message,
                                },
                            );
                            if res.restarting {
                                tokio::time::sleep(Duration::from_millis(350)).await;
                                topmost::shutdown_topmost_overlays(&app_clone, &state);
                                app_clone.exit(0);
                            }
                        }
                        Err(e) => {
                            let _ = app_clone.emit(
                                EVENT_ACTION_TOAST,
                                ToastPayload {
                                    ok: false,
                                    message: format!("自动更新失败: {e}"),
                                },
                            );
                        }
                    }
                });
            }
            "relaunch_admin" => {
                let app_clone = app.clone();
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                match std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| platform::relaunch_as_administrator(&exe.to_string_lossy()))
                {
                    Ok(()) => {
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(250)).await;
                            topmost::shutdown_topmost_overlays(&app_clone, &state);
                            app_clone.exit(0);
                        });
                    }
                    Err(e) => {
                        let _ = app.emit(
                            EVENT_ACTION_TOAST,
                            ToastPayload {
                                ok: false,
                                message: e,
                            },
                        );
                    }
                }
            }
            "create_start_menu" => {
                let res = std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| platform::create_start_menu_shortcut(&exe.to_string_lossy()));
                let toast = match res {
                    Ok(p) => ToastPayload {
                        ok: true,
                        message: format!("已创建开始菜单快捷方式：{p}"),
                    },
                    Err(e) => ToastPayload {
                        ok: false,
                        message: format!("创建开始菜单快捷方式失败: {e}"),
                    },
                };
                let _ = app.emit(EVENT_ACTION_TOAST, toast);
            }
            "toggle_autostart" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let next_desired = !platform::check_autostart_enabled();
                let res = std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| {
                        platform::set_autostart_enabled(&exe.to_string_lossy(), next_desired)
                    });
                let toast = match res {
                    Ok(enabled) => {
                        if let Ok(guard) = state.tray_toggles.lock() {
                            if let Some(items) = guard.as_ref() {
                                let _ = items.autostart.set_checked(enabled);
                            }
                        }
                        ToastPayload {
                            ok: true,
                            message: if enabled {
                                "已开启开机自启动".into()
                            } else {
                                "已取消开机自启动".into()
                            },
                        }
                    }
                    Err(e) => ToastPayload {
                        ok: false,
                        message: format!("切换开机自启失败: {e}"),
                    },
                };
                let _ = app.emit(EVENT_ACTION_TOAST, toast);
            }
            "toggle_context_menu" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let currently_installed = platform::check_hkcu_context_menu_status().installed;
                let res = if currently_installed {
                    platform::uninstall_hkcu_context_menu()
                } else {
                    std::env::current_exe()
                        .map_err(|e| e.to_string())
                        .and_then(|exe| platform::install_hkcu_context_menu(&exe.to_string_lossy()))
                };
                let toast = match res {
                    Ok(status) => {
                        if let Ok(guard) = state.tray_toggles.lock() {
                            if let Some(items) = guard.as_ref() {
                                let _ = items.context_menu.set_checked(status.installed);
                            }
                        }
                        ToastPayload {
                            ok: true,
                            message: if status.installed {
                                "已安装 Win10 原生 HKCU 级联右键菜单（免管理员）".into()
                            } else {
                                "已干净卸载 Win10 原生 HKCU 右键菜单".into()
                            },
                        }
                    }
                    Err(e) => ToastPayload {
                        ok: false,
                        message: format!("切换右键菜单失败: {e}"),
                    },
                };
                let _ = app.emit(EVENT_ACTION_TOAST, toast);
            }
            "probe_bridge" => {
                let app_clone = app.clone();
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                tauri::async_runtime::spawn(async move {
                    let summary = state.bridge_client.probe_health().await;
                    if let Ok(mut guard) = state.bridge_status.write() {
                        *guard = summary.clone();
                    }
                    let _ = app_clone.emit(EVENT_BRIDGE_UPDATED, &summary);
                });
            }
            "topmost_unpin_all" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                let count = topmost::unpin_all_topmost_and_notify(app, &state, true);
                let _ = app.emit(
                    EVENT_ACTION_TOAST,
                    ToastPayload {
                        ok: true,
                        message: if count > 0 {
                            format!("已一键取消全部 {count} 个窗口置顶")
                        } else {
                            "当前没有已置顶的窗口".into()
                        },
                    },
                );
            }
            "quit" => {
                let state = Arc::clone(&app.state::<Arc<AppState>>());
                state.plugin_runtime.stop_all();
                topmost::shutdown_topmost_overlays(app, &state);
                app.exit(0);
            }
            other => {
                if let Some(raw_hwnd) = other.strip_prefix("topmost_unpin:") {
                    if let Ok(hwnd) = raw_hwnd.parse::<isize>() {
                        let state = Arc::clone(&app.state::<Arc<AppState>>());
                        match topmost::set_window_topmost_and_notify(
                            app,
                            &state,
                            hwnd,
                            Some(false),
                            true,
                        ) {
                            Ok((_, msg)) => {
                                let _ = app.emit(
                                    EVENT_ACTION_TOAST,
                                    ToastPayload {
                                        ok: true,
                                        message: msg,
                                    },
                                );
                            }
                            Err(err) => {
                                let _ = app.emit(
                                    EVENT_ACTION_TOAST,
                                    ToastPayload {
                                        ok: false,
                                        message: err,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window(SUPER_PANEL_LABEL) {
                    if win.is_visible().unwrap_or(false) {
                        hide_super_panel(app, false);
                        return;
                    }
                }
                let state = app.state::<Arc<AppState>>();
                let window_sec = state
                    .actions
                    .read()
                    .map(|c| c.settings.clipboard_auto_paste_window_sec)
                    .unwrap_or(3);
                let extra = state
                    .settings
                    .read()
                    .map(|s| s.extra_terminal_blacklist.clone())
                    .unwrap_or_default();
                let captured = platform::capture_context_for_clipboard_hotkey(
                    &state.clipboard_monitor,
                    window_sec,
                    &extra,
                );
                if !captured.suppressed_by_uac {
                    show_super_panel_with_context(app, captured.payload, captured.foreground_hwnd);
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let home_dir = resolve_home_dir();

    // Handle pre-single-instance flags (`--wait-pid` during self/plugin update, `--quit` across UIPI)
    let pre_cli = CliCommand::parse_args(std::env::args().skip(1));
    if pre_cli.quit_running {
        let _ = fs::create_dir_all(&home_dir);
        let _ = fs::write(
            home_dir.join("quit.signal"),
            format!("quit:{}\n", chrono::Utc::now().timestamp_millis()),
        );
        return;
    }
    if let Some(old_pid) = pre_cli.wait_pid {
        if old_pid != std::process::id() {
            for _ in 0..100 {
                if !platform::is_process_alive(old_pid) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    let actions_path = actions_yaml_path(&home_dir);
    let settings_path = settings_json_path(&home_dir);

    if let Err(err) = ensure_default_actions_yaml(&actions_path) {
        tracing::error!("failed to initialize default actions.yaml: {err}");
    }
    let initial_actions = load_actions_from_disk(&actions_path).unwrap_or_else(|err| {
        tracing::warn!("falling back to built-in actions config: {err}");
        crate::core::actions::default_actions_config()
    });
    let initial_auto_hide = initial_actions.settings.auto_hide_on_blur;
    let initial_settings = load_or_create_settings(&settings_path);
    let initial_low_mem = initial_settings.enable_webview_low_memory;
    let memory_keeper = WebViewMemoryKeeper::new(initial_settings.webview_low_memory_delay_secs);
    let clipboard_monitor = platform::start_clipboard_monitor();

    let state = Arc::new(AppState {
        home_dir: home_dir.clone(),
        actions_path: actions_path.clone(),
        settings_path,
        actions: RwLock::new(initial_actions),
        settings: RwLock::new(initial_settings),
        current_context: RwLock::new(ContextPayload::empty(
            TriggerSource::Cli,
            CursorPos::default(),
        )),
        foreground_hwnd: Mutex::new(None),
        radial_session: Mutex::new(None),
        bridge_status: RwLock::new(BridgeStatusSummary {
            connected: false,
            port: None,
            vault_name: None,
            vault_path: None,
            plugin_version: None,
            has_life_cockpit: false,
            has_bu_er_guo: false,
            has_ai_config: false,
            message: Some("正在探测 Obsidian 本机桥接...".into()),
        }),
        bridge_client: BridgeClient::new(home_dir),
        vlm_client: VlmClient::new(),
        vlm_cancellers: Mutex::new(HashMap::new()),
        snip_store: SnipSessionStore::new(),
        memory_keeper,
        mouse_hook: Mutex::new(None),
        clipboard_monitor,
        _watcher: Mutex::new(None),
        app_start: Instant::now(),
        last_shown_ms: AtomicU64::new(0),
        last_coexist_right_up_ms: AtomicU64::new(0),
        last_coexist_refocus_token: AtomicU64::new(0),
        panel_pinned: AtomicBool::new(false),
        auto_hide_on_blur: AtomicBool::new(initial_auto_hide),
        latest_update: RwLock::new(None),
        tray_toggles: Mutex::new(None),
        settings_window_lock: Mutex::new(()),
        quick_popup: Mutex::new(popup::QuickPopupRuntime::default()),
        tool_result: Mutex::new(popup::ToolResultRuntime::default()),
        quick_popup_window_lock: Mutex::new(()),
        tool_popup_window_lock: Mutex::new(()),
        topmost_rt: Mutex::new(topmost::TopmostRuntime::default()),
        topmost_overlay: Mutex::new(None),
        topmost_hud_window_lock: Mutex::new(()),
        plugin_runtime: Arc::new(PluginRuntimeManager::new()),
        plugin_catalog_cache: RwLock::new(None),
        attention_alert_window_lock: Mutex::new(()),
    });

    let app_state_for_setup = Arc::clone(&state);

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let cmd = CliCommand::parse_args(argv.into_iter().skip(1));
            if cmd.has_invocation() {
                handle_cli_invocation(app, cmd);
            } else {
                let state = app.state::<Arc<AppState>>();
                let window_sec = state
                    .actions
                    .read()
                    .map(|c| c.settings.clipboard_auto_paste_window_sec)
                    .unwrap_or(3);
                let extra = state
                    .settings
                    .read()
                    .map(|s| s.extra_terminal_blacklist.clone())
                    .unwrap_or_default();
                let captured = platform::capture_context_for_clipboard_hotkey(
                    &state.clipboard_monitor,
                    window_sec,
                    &extra,
                );
                if !captured.suppressed_by_uac {
                    show_super_panel_with_context(app, captured.payload, captured.foreground_hwnd);
                }
            }
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        if let Some(win) = app.get_webview_window(SUPER_PANEL_LABEL) {
                            if win.is_visible().unwrap_or(false)
                                && win.is_focused().unwrap_or(false)
                            {
                                hide_super_panel(app, true);
                                return;
                            }
                        }
                        let state = app.state::<Arc<AppState>>();
                        let window_sec = state
                            .actions
                            .read()
                            .map(|c| c.settings.clipboard_auto_paste_window_sec)
                            .unwrap_or(3);
                        let extra = state
                            .settings
                            .read()
                            .map(|s| s.extra_terminal_blacklist.clone())
                            .unwrap_or_default();
                        let captured = platform::capture_context_for_clipboard_hotkey(
                            &state.clipboard_monitor,
                            window_sec,
                            &extra,
                        );
                        if !captured.suppressed_by_uac {
                            show_super_panel_with_context(
                                app,
                                captured.payload,
                                captured.foreground_hwnd,
                            );
                        }
                    }
                })
                .build(),
        )
        .manage(state)
        .on_window_event(|window, event| {
            let label = window.label();
            if label == SUPER_PANEL_LABEL {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        hide_super_panel(window.app_handle(), false);
                    }
                    WindowEvent::Focused(false) => {
                        let state = window.app_handle().state::<Arc<AppState>>();
                        let now_ms = state.elapsed_ms();
                        let coexist_up_ms = state.last_coexist_right_up_ms.load(Ordering::Acquire);
                        if coexist_up_ms > 0
                            && now_ms.saturating_sub(coexist_up_ms) <= COEXIST_RELEASE_SHIELD_MS
                        {
                            // Elevated AHK fallback `Send {RButton}` may transiently steal focus
                            // right after physical right-button release. Keep Super Panel open and
                            // reclaim focus once after 35ms to auto-dismiss any native menu!
                            let prev_tok = state
                                .last_coexist_refocus_token
                                .swap(coexist_up_ms, Ordering::SeqCst);
                            if prev_tok != coexist_up_ms {
                                let app_clone = window.app_handle().clone();
                                std::thread::spawn(move || {
                                    std::thread::sleep(Duration::from_millis(35));
                                    let app_for_main = app_clone.clone();
                                    let _ = app_clone.run_on_main_thread(move || {
                                        if let Some(win) =
                                            app_for_main.get_webview_window(SUPER_PANEL_LABEL)
                                        {
                                            if win.is_visible().unwrap_or(false) {
                                                force_focus_window(&win);
                                            }
                                        }
                                    });
                                });
                            }
                            return;
                        }
                        let auto_hide = state.auto_hide_on_blur.load(Ordering::Relaxed);
                        let pinned = state.panel_pinned.load(Ordering::Relaxed);
                        let elapsed =
                            now_ms.saturating_sub(state.last_shown_ms.load(Ordering::Relaxed));
                        if auto_hide && !pinned && elapsed >= BLUR_HIDE_GRACE_MS {
                            hide_super_panel(window.app_handle(), false);
                        }
                    }
                    _ => {}
                }
            } else if label == RADIAL_MENU_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let state = window.app_handle().state::<Arc<AppState>>();
                    if let Ok(hook_guard) = state.mouse_hook.lock() {
                        if let Some(hook) = hook_guard.as_ref() {
                            hook.cancel_radial();
                        }
                    }
                    hide_radial_menu_window(window.app_handle());
                }
            } else if label == TOPMOST_HUD_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    topmost::hide_topmost_hud(window.app_handle());
                }
            } else if label == ATTENTION_ALERT_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                    attention_alert::hide_attention_alert(window.app_handle(), &state);
                }
            } else if matches!(label, SNIP_OVERLAY_LABEL | EYEDROPPER_OVERLAY_LABEL) {
                if let WindowEvent::Destroyed = event {
                    set_hook_overlay_active(window.app_handle(), false);
                }
            } else if label.starts_with("pin-") {
                if let WindowEvent::Destroyed = event {
                    let state = window.app_handle().state::<Arc<AppState>>();
                    state.snip_store.remove_pin(label);
                }
            } else if label == QUICK_POPUP_BAR_LABEL {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                        popup::close_quick_popup_session(window.app_handle(), &state, false);
                    }
                    WindowEvent::Moved(pos) if window.is_focused().unwrap_or(false) => {
                        let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                        let primary_info = state.quick_popup.lock().ok().and_then(|rt| {
                            if rt.payload.visible && rt.payload.engine == "browser_app" {
                                let h = rt.browser_hwnds.first().copied()?;
                                let bar_h = ((34.0 * (rt.scale_pct.max(100) as f64) / 100.0)
                                    .round()) as i32;
                                Some((h, bar_h))
                            } else {
                                None
                            }
                        });
                        if let Some((primary_h, bar_h)) = primary_info {
                            if let Some(cur) = platform::get_window_rect(primary_h) {
                                let vis =
                                    platform::get_window_visible_rect(primary_h).unwrap_or(cur);
                                let inset_x = vis.x - cur.x;
                                let inset_y = vis.y - cur.y;
                                let target_x = pos.x - inset_x;
                                let target_y = pos.y + bar_h - inset_y;
                                if (cur.x - target_x).abs() > 2 || (cur.y - target_y).abs() > 2 {
                                    platform::apply_window_bounds_and_topmost(
                                        primary_h,
                                        Some(ScreenRect {
                                            x: target_x,
                                            y: target_y,
                                            width: cur.width,
                                            height: cur.height,
                                        }),
                                        true,
                                        false,
                                    );
                                }
                            }
                        }
                    }
                    _ => {}
                }
            } else if label == QUICK_POPUP_WEB_LABEL {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                        popup::close_quick_popup_session(window.app_handle(), &state, false);
                    }
                    WindowEvent::Resized(size) if size.width >= 200 && size.height >= 200 => {
                        let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                        let (scale_pct, visible, elapsed_ok) = state
                            .quick_popup
                            .lock()
                            .map(|rt| {
                                (
                                    rt.scale_pct.max(100),
                                    rt.payload.visible && rt.payload.engine == "webview",
                                    state.elapsed_ms().saturating_sub(rt.last_shown_ms) >= 350,
                                )
                            })
                            .unwrap_or((100, false, false));
                        popup::layout_quick_popup_web_children(
                            window.app_handle(),
                            size.width,
                            size.height,
                            scale_pct,
                        );
                        if visible && elapsed_ok {
                            let scale = (scale_pct as f64 / 100.0).max(0.5);
                            let log_w = ((size.width as f64) / scale).round() as u32;
                            let log_h = ((size.height as f64) / scale).round() as u32;
                            popup::persist_quick_popup_logical_size(
                                window.app_handle(),
                                &state,
                                log_w,
                                log_h,
                            );
                        }
                    }
                    _ => {}
                }
            } else if label == TOOL_RESULT_POPUP_LABEL {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                        popup::hide_tool_result_popup(window.app_handle(), &state);
                    }
                    WindowEvent::Focused(false) => {
                        let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                        let now_ms = state.elapsed_ms();
                        let should_hide = state
                            .tool_result
                            .lock()
                            .map(|rt| {
                                rt.visible
                                    && !rt.pinned
                                    && now_ms.saturating_sub(rt.last_shown_ms)
                                        >= popup::TOOL_POPUP_BLUR_GRACE_MS
                            })
                            .unwrap_or(false);
                        if should_hide {
                            popup::hide_tool_result_popup(window.app_handle(), &state);
                        }
                    }
                    WindowEvent::Resized(size) if size.width >= 240 && size.height >= 160 => {
                        let state = Arc::clone(&window.app_handle().state::<Arc<AppState>>());
                        let (scale_pct, should_save) = state
                            .tool_result
                            .lock()
                            .map(|rt| {
                                (
                                    rt.scale_pct.max(100),
                                    rt.visible
                                        && state.elapsed_ms().saturating_sub(rt.last_shown_ms)
                                            >= 350,
                                )
                            })
                            .unwrap_or((100, false));
                        if should_save {
                            let scale = (scale_pct as f64 / 100.0).max(0.5);
                            let log_w = ((size.width as f64) / scale).round() as u32;
                            let log_h = ((size.height as f64) / scale).round() as u32;
                            popup::persist_ocr_popup_logical_size(
                                window.app_handle(),
                                &state,
                                log_w,
                                log_h,
                            );
                        }
                    }
                    _ => {}
                }
            }
        })
        .setup(move |app| {
            build_tray(app.handle())?;

            let hotkey = app_state_for_setup
                .actions
                .read()
                .map(|c| c.settings.clipboard_hotkey.clone())
                .unwrap_or_else(|_| "Alt+Q".to_string());
            if let Err(err) = app.global_shortcut().register(hotkey.as_str()) {
                tracing::warn!("failed to register global shortcut {hotkey}: {err}");
            }

            let hook_cfg = app_state_for_setup
                .actions
                .read()
                .map(|c| gesture_config_from_actions(&c))
                .unwrap_or_default();
            let app_for_hook = app.handle().clone();
            let state_for_hook = Arc::clone(&app_state_for_setup);
            let app_for_radial = app.handle().clone();
            let state_for_radial = Arc::clone(&app_state_for_setup);
            let app_for_rmove = app.handle().clone();
            let state_for_rmove = Arc::clone(&app_state_for_setup);
            let state_for_coexist = Arc::clone(&app_state_for_setup);
            match platform::start_mouse_hook(
                hook_cfg,
                move |activation| {
                    let extra = state_for_hook
                        .settings
                        .read()
                        .map(|s| s.extra_terminal_blacklist.clone())
                        .unwrap_or_default();
                    let captured = platform::capture_context_for_trigger(
                        activation.source,
                        activation.cursor,
                        &extra,
                    );
                    if captured.suppressed_by_uac {
                        return;
                    }
                    if captured.is_own_window {
                        if activation.source == TriggerSource::DoubleTapCtrl {
                            hide_super_panel(&app_for_hook, true);
                        }
                        return;
                    }
                    show_super_panel_with_context(
                        &app_for_hook,
                        captured.payload,
                        captured.foreground_hwnd,
                    );
                },
                move |radial_ev| {
                    handle_radial_hook_event(&app_for_radial, &state_for_radial, radial_ev);
                },
                move |upd| {
                    emit_radial_move_update(&app_for_rmove, &state_for_rmove, upd);
                },
                move || {
                    state_for_coexist.mark_coexist_right_up();
                },
            ) {
                Ok(handle) => {
                    if let Ok(mut slot) = app_state_for_setup.mouse_hook.lock() {
                        *slot = Some(handle);
                    }
                }
                Err(err) => {
                    tracing::error!("failed to start mouse hook: {err}");
                }
            }

            // Start Win32 TopMost visual indicator overlay & lifecycle watcher thread
            let initial_topmost_visual = app_state_for_setup
                .settings
                .read()
                .map(|s| topmost::visual_config_from_settings(&s))
                .unwrap_or_default();
            let app_for_badge_unpin = app.handle().clone();
            let state_for_badge_unpin = Arc::clone(&app_state_for_setup);
            let app_for_topmost_inv = app.handle().clone();
            let state_for_topmost_inv = Arc::clone(&app_state_for_setup);
            match platform::start_topmost_overlay(
                initial_topmost_visual,
                move |target_hwnd| {
                    let _ = topmost::set_window_topmost_and_notify(
                        &app_for_badge_unpin,
                        &state_for_badge_unpin,
                        target_hwnd,
                        Some(false),
                        true,
                    );
                },
                move |windows| {
                    topmost::sync_tray_and_emit_topmost(
                        &app_for_topmost_inv,
                        &state_for_topmost_inv,
                        windows,
                    );
                },
            ) {
                Ok(handle) => {
                    if let Ok(mut slot) = app_state_for_setup.topmost_overlay.lock() {
                        *slot = Some(handle);
                    }
                }
                Err(err) => {
                    tracing::warn!("failed to start topmost visual overlay thread: {err}");
                }
            }

            let app_for_watch = app.handle().clone();
            let state_for_watch = Arc::clone(&app_state_for_setup);
            let app_for_err = app.handle().clone();
            match spawn_actions_watcher(
                app_state_for_setup.actions_path.clone(),
                move |new_cfg| {
                    apply_actions_config_update(&app_for_watch, &state_for_watch, new_cfg);
                },
                move |err_msg| {
                    tracing::warn!("actions.yaml hot-reload rejected: {err_msg}");
                    let _ = app_for_err.emit(EVENT_ACTIONS_ERROR, err_msg);
                },
            ) {
                Ok(watcher) => {
                    if let Ok(mut slot) = app_state_for_setup._watcher.lock() {
                        *slot = Some(watcher);
                    }
                }
                Err(err) => {
                    tracing::warn!("failed to start actions.yaml watcher: {err}");
                }
            }

            let app_for_bridge = app.handle().clone();
            let state_for_bridge = Arc::clone(&app_state_for_setup);
            tauri::async_runtime::spawn(async move {
                let summary = state_for_bridge.bridge_client.probe_health().await;
                if let Ok(mut guard) = state_for_bridge.bridge_status.write() {
                    *guard = summary.clone();
                }
                let _ = app_for_bridge.emit(EVENT_BRIDGE_UPDATED, &summary);
            });

            if initial_low_mem {
                if let Some(window) = app.get_webview_window(SUPER_PANEL_LABEL) {
                    let win_for_low = window.clone();
                    app_state_for_setup.memory_keeper.notify_hidden(move || {
                        platform::set_webview_memory_low(&win_for_low, true);
                    });
                }
            }

            let cli_cmd = CliCommand::parse_args(std::env::args().skip(1));
            if let Ok(cur_exe) = std::env::current_exe() {
                if let Some(parent) = cur_exe.parent() {
                    // Always keep portable `version.txt` synced with running binary version so
                    // sibling plugins (e.g. Obsidian) can display exact installed version.
                    let _ = fs::write(parent.join("version.txt"), format!("{CURRENT_VERSION}\n"));
                }
                if !platform::start_menu_shortcut_exists() {
                    let _ = platform::create_start_menu_shortcut(&cur_exe.to_string_lossy());
                }
            }
            if let Some(ref old_exe) = cli_cmd.cleanup_old_exe {
                spawn_cleanup_old_exe(PathBuf::from(old_exe));
            } else if let Ok(cur_exe) = std::env::current_exe() {
                if let Some(name) = cur_exe.file_name().and_then(|n| n.to_str()) {
                    if let Some(parent) = cur_exe.parent() {
                        let leftover = parent.join(format!("{name}.old"));
                        if leftover.exists() {
                            spawn_cleanup_old_exe(leftover);
                        }
                    }
                }
            }
            if cli_cmd.has_invocation() {
                handle_cli_invocation(app.handle(), cli_cmd);
            }

            // Cross-IL graceful exit channel (`%LOCALAPPDATA%\OmniAssistant\quit.signal`):
            // lets non-elevated Obsidian cleanly stop even an elevated OmniAssistant before
            // swapping the binary during one-click updates, with zero UAC prompts.
            let quit_signal_path = app_state_for_setup.home_dir.join("quit.signal");
            let _ = fs::remove_file(&quit_signal_path);
            let app_for_quit = app.handle().clone();
            let state_for_quit = Arc::clone(&app_state_for_setup);
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    if quit_signal_path.exists() {
                        let _ = fs::remove_file(&quit_signal_path);
                        tracing::info!("received graceful quit.signal; exiting cleanly");
                        state_for_quit.plugin_runtime.stop_all();
                        topmost::shutdown_topmost_overlays(&app_for_quit, &state_for_quit);
                        app_for_quit.exit(0);
                        return;
                    }
                }
            });

            // Background auto-update check (startup + every 6 hours) & optional auto-install
            let app_for_upd = app.handle().clone();
            let state_for_upd = Arc::clone(&app_state_for_setup);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(12)).await;
                loop {
                    let (auto_check, auto_install) = state_for_upd
                        .settings
                        .read()
                        .map(|s| (s.auto_check_update, s.auto_install_update))
                        .unwrap_or((true, false));

                    if auto_check {
                        if let Ok(info) = check_latest_release().await {
                            if let Ok(mut slot) = state_for_upd.latest_update.write() {
                                *slot = Some(info.clone());
                            }
                            if info.has_update {
                                if let Ok(guard) = state_for_upd.tray_toggles.lock() {
                                    if let Some(items) = guard.as_ref() {
                                        let _ = items.update_item.set_text(format!(
                                            "✨ 更新至 v{}",
                                            info.latest_version
                                        ));
                                    }
                                }
                                let _ = app_for_upd.emit(EVENT_UPDATE_AVAILABLE, &info);
                                if auto_install {
                                    let app_prog = app_for_upd.clone();
                                    if let Ok(res) = download_verify_and_apply_update(
                                        &state_for_upd.home_dir,
                                        move |p| {
                                            let _ = app_prog.emit(EVENT_UPDATE_PROGRESS, &p);
                                        },
                                    )
                                    .await
                                    {
                                        if res.restarting {
                                            tokio::time::sleep(Duration::from_millis(350)).await;
                                            topmost::shutdown_topmost_overlays(
                                                &app_for_upd,
                                                &state_for_upd,
                                            );
                                            app_for_upd.exit(0);
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
                }
            });

            // Optional startup Obsidian plugin auto-sync when user configured a plugin source
            let state_for_psync = Arc::clone(&app_state_for_setup);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(8)).await;
                let cfg = state_for_psync.settings.read().ok().and_then(|s| {
                    let src = s.obsidian_plugin_source.clone()?;
                    if !src.auto_sync_on_startup {
                        return None;
                    }
                    let vault = s.vault_path.clone()?;
                    Some((vault, src))
                });
                if let Some((vault, src)) = cfg {
                    match sync_obsidian_plugin(Path::new(&vault), &src).await {
                        Ok(r) => tracing::info!("auto-synced Obsidian plugin v{}", r.version),
                        Err(e) => tracing::warn!("auto-sync Obsidian plugin skipped: {e}"),
                    }
                }
            });

            // Reconcile optional plugins on startup (strict zero-bloat: if uninstalled, disabled,
            // or DND is enabled, spawns zero tasks and opens zero network connections).
            attention_alert::reconcile_handoff_plugin_runtime(app.handle(), &app_state_for_setup);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            execute_panel_action,
            hide_panel_and_restore_focus,
            set_panel_pinned,
            resize_super_panel_mode,
            commit_radial_sector,
            cancel_radial_menu,
            update_trigger_settings,
            update_radial_slots,
            update_actions_catalog,
            open_settings_window,
            create_start_menu_shortcut_cmd,
            set_autostart_enabled_cmd,
            open_external_url,
            open_actions_yaml,
            probe_bridge_health,
            install_context_menu,
            uninstall_context_menu,
            get_context_menu_status,
            update_local_settings,
            update_ask_preferences,
            check_for_update_cmd,
            apply_update_cmd,
            discover_obsidian_vaults_cmd,
            sync_obsidian_plugin_cmd,
            relaunch_as_admin_cmd,
            copy_to_clipboard,
            read_clipboard_text,
            run_ocr_on_context,
            get_vlm_config_status,
            save_standalone_vlm_config,
            start_vlm_stream,
            cancel_vlm_stream,
            start_snip_session,
            get_snip_session_snapshot,
            probe_uia_rect_at,
            finish_snip_region,
            cancel_snip_session,
            start_eyedropper_session,
            sample_eyedropper_patch,
            pick_eyedropper_color,
            cancel_eyedropper_session,
            get_pin_image,
            resize_pin_window,
            close_pin_window,
            pin_copy_image,
            pin_save_image,
            pin_archive_to_vault,
            pin_handoff_to_panel,
            decode_qr_current_context,
            inspect_multimodal_file_cmd,
            process_image_file_cmd,
            archive_path_to_vault,
            save_media_transcribe_config,
            run_media_transcribe,
            open_pdf_in_vlm,
            get_quick_popup_state,
            quick_popup_set_pinned,
            quick_popup_promote_to_browser,
            quick_popup_select_tab,
            quick_popup_navigate,
            quick_popup_copy_url,
            quick_popup_close,
            get_tool_result_state,
            set_tool_result_pinned,
            close_tool_result_popup,
            tool_result_handoff_action,
            get_topmost_windows,
            set_window_topmost_cmd,
            unpin_all_topmost_windows_cmd,
            get_topmost_hud_state,
            hide_topmost_hud_cmd,
            get_plugin_market_state,
            install_plugin_cmd,
            set_plugin_enabled_cmd,
            uninstall_plugin_cmd,
            save_plugin_config_cmd,
            update_plugin_market_sources_cmd,
            parse_handoff_config_json_cmd,
            test_handoff_source_cmd,
            trigger_local_test_attention_alert_cmd,
            get_attention_alert_state,
            respond_attention_alert_cmd,
            set_handoff_dnd_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OmniAssistant Tauri application");
}

#[cfg(test)]
mod lib_tests {
    use super::*;

    #[test]
    fn capabilities_default_json_authorizes_all_runtime_window_labels() {
        let cap_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities/default.json");
        let raw = fs::read_to_string(&cap_path).expect("capabilities/default.json must exist");
        let json: serde_json::Value =
            serde_json::from_str(&raw).expect("capabilities/default.json must be valid JSON");

        let windows: Vec<&str> = json["windows"]
            .as_array()
            .expect("windows array required")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();

        for required in [
            SUPER_PANEL_LABEL,
            RADIAL_MENU_LABEL,
            SETTINGS_WINDOW_LABEL,
            SNIP_OVERLAY_LABEL,
            EYEDROPPER_OVERLAY_LABEL,
            "pin-*",
            QUICK_POPUP_BAR_LABEL,
            TOOL_RESULT_POPUP_LABEL,
            TOPMOST_HUD_LABEL,
            ATTENTION_ALERT_LABEL,
        ] {
            assert!(
                windows.contains(&required),
                "capabilities/default.json is missing window label: {required}"
            );
        }

        // Security check: untrusted external remote webview windows must NOT be in `windows`
        assert!(
            !windows.contains(&crate::attention_alert::HANDOFF_WEBVIEW_LABEL),
            "handoff-webview hosts remote content and must not receive Tauri IPC capabilities"
        );

        // Fine-grained security check: `quick-popup-web` must NOT be in `windows` so its untrusted
        // remote child webview (`quick-popup-web-content`) never receives Tauri IPC privileges;
        // only our local toolbar child webview (`quick-popup-web-bar`) is granted access via `webviews`.
        assert!(
            !windows.contains(&QUICK_POPUP_WEB_LABEL),
            "quick-popup-web must not be in capabilities windows (use webviews for quick-popup-web-bar only)"
        );
        let webviews: Vec<&str> = json["webviews"]
            .as_array()
            .expect("webviews array required for multi-webview toolbar ACL")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(
            webviews.contains(&QUICK_POPUP_WEB_BAR_LABEL),
            "capabilities/default.json is missing webview label: {QUICK_POPUP_WEB_BAR_LABEL}"
        );

        let perms: Vec<&str> = json["permissions"]
            .as_array()
            .expect("permissions array required")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        for required_perm in [
            "core:default",
            "core:event:default",
            "core:window:allow-show",
            "core:window:allow-hide",
            "core:window:allow-close",
            "core:window:allow-unminimize",
            "core:window:allow-set-focus",
        ] {
            assert!(
                perms.contains(&required_perm),
                "capabilities/default.json is missing permission: {required_perm}"
            );
        }
    }

    #[test]
    fn sanitize_settings_tab_allows_all_eight_tabs_and_rejects_invalid() {
        assert_eq!(
            VALID_SETTINGS_TABS,
            &[
                "interaction",
                "radial_actions",
                "tools",
                "search_url",
                "ask_prompts",
                "obsidian",
                "plugins",
                "system",
            ]
        );
        for valid in VALID_SETTINGS_TABS {
            assert_eq!(
                sanitize_settings_tab(Some((*valid).to_string())),
                Some((*valid).to_string())
            );
        }
        assert_eq!(
            sanitize_settings_tab(Some("  PLUGINS ".into())),
            Some("plugins".into())
        );
        assert_eq!(
            sanitize_settings_tab(Some("  TOOLS ".into())),
            Some("tools".into())
        );
        assert_eq!(
            sanitize_settings_tab(Some("  RADIAL_ACTIONS ".into())),
            Some("radial_actions".into())
        );
        assert_eq!(
            sanitize_settings_tab(Some("  ASK_PROMPTS ".into())),
            Some("ask_prompts".into())
        );
        assert_eq!(sanitize_settings_tab(Some("unknown".into())), None);
        assert_eq!(sanitize_settings_tab(Some("   ".into())), None);
        assert_eq!(sanitize_settings_tab(None), None);
    }
}
