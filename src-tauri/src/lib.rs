pub mod core;
pub mod platform;
pub mod services;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::watch;

use crate::core::actions::ActionsConfig;
use crate::core::bridge_models::BridgeStatusSummary;
use crate::core::cli::CliCommand;
use crate::core::color::PixelMagnifierPatch;
use crate::core::file_processor::{
    inspect_multimodal_file, inspect_pdf_file, mime_from_extension, process_image_file,
    ImageProcessOp, ImageProcessResult, MultimodalFileInspect,
};
use crate::core::gesture::GestureConfig;
use crate::core::ocr::OcrResultPayload;
use crate::core::paths::{actions_yaml_path, resolve_home_dir, settings_json_path};
use crate::core::positioning::compute_panel_position;
use crate::core::protocol::{
    ContextPayload, CursorPos, FileEntry, ImageContext, ImageSource, ScreenRect, TriggerSource,
};
use crate::core::qr::{decode_qr_from_rgba, QrScanResult};
use crate::core::registry_spec::ContextMenuStatus;
use crate::core::settings::{
    load_or_create_settings, save_settings, LocalSettings, MediaTranscribeConfig,
    SafeLocalSettingsView, StandaloneVlmConfig,
};
use crate::core::snip::SnipMode;
use crate::core::vlm::{
    builtin_vlm_presets, resolve_vlm_config, status_from_resolved, VlmChatTurn, VlmConfigStatus,
    VlmMediaAttachment, VlmStreamEvent,
};
use crate::platform::{ClipboardMonitorHandle, MouseHookHandle};
use crate::services::bridge_client::BridgeClient;
use crate::services::config_watcher::{
    ensure_default_actions_yaml, load_actions_from_disk, spawn_actions_watcher,
    ActionsWatcherHandle,
};
use crate::services::executor::{
    execute_action, load_image_from_path, resolve_image_from_context_or_clipboard,
    ActionExecutionResult, ExecuteActionRequest,
};
use crate::services::memory_keeper::WebViewMemoryKeeper;
use crate::services::snip_session::{PinImagePayload, SnipSessionSnapshot, SnipSessionStore};
use crate::services::vlm_client::VlmClient;

pub const SUPER_PANEL_LABEL: &str = "super-panel";
pub const SNIP_OVERLAY_LABEL: &str = "snip-overlay";
pub const EYEDROPPER_OVERLAY_LABEL: &str = "eyedropper-overlay";

const PANEL_LOGICAL_WIDTH: i32 = 620;
const PANEL_LOGICAL_HEIGHT: i32 = 540;
const PANEL_CURSOR_OFFSET: (i32, i32) = (12, 12);

pub const EVENT_CONTEXT_UPDATED: &str = "omni://context-updated";
pub const EVENT_ACTIONS_UPDATED: &str = "omni://actions-updated";
pub const EVENT_ACTIONS_ERROR: &str = "omni://actions-error";
pub const EVENT_BRIDGE_UPDATED: &str = "omni://bridge-updated";
pub const EVENT_ACTION_TOAST: &str = "omni://action-toast";
pub const EVENT_VLM_STREAM_CHUNK: &str = "omni://vlm-stream-chunk";
pub const EVENT_MULTIMODAL_RESULT: &str = "omni://multimodal-result";

pub struct AppState {
    pub home_dir: PathBuf,
    pub actions_path: PathBuf,
    pub settings_path: PathBuf,
    pub actions: RwLock<ActionsConfig>,
    pub settings: RwLock<LocalSettings>,
    pub current_context: RwLock<ContextPayload>,
    pub foreground_hwnd: Mutex<Option<isize>>,
    pub bridge_status: RwLock<BridgeStatusSummary>,
    pub bridge_client: BridgeClient,
    pub vlm_client: VlmClient,
    pub vlm_cancellers: Mutex<HashMap<String, watch::Sender<bool>>>,
    pub snip_store: SnipSessionStore,
    pub memory_keeper: WebViewMemoryKeeper,
    pub mouse_hook: Mutex<Option<MouseHookHandle>>,
    pub clipboard_monitor: ClipboardMonitorHandle,
    pub _watcher: Mutex<Option<ActionsWatcherHandle>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub context: ContextPayload,
    pub actions_config: ActionsConfig,
    pub bridge_status: BridgeStatusSummary,
    pub context_menu_status: ContextMenuStatus,
    pub settings: SafeLocalSettingsView,
    pub home_dir: String,
    pub actions_path: String,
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
    webview_low_memory_delay_secs: u64,
    #[serde(default)]
    extra_terminal_blacklist: Vec<String>,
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
        long_right_click_ms: cfg.settings.long_right_click_ms,
        move_tolerance_px: cfg.settings.long_right_click_move_tolerance_px,
        middle_click_enabled: cfg.settings.middle_click_enabled,
    }
}

fn show_super_panel_with_context(
    app: &AppHandle,
    context: ContextPayload,
    foreground_hwnd: Option<isize>,
) {
    let state = app.state::<Arc<AppState>>();
    let cursor = context.cursor;

    if let Ok(mut ctx) = state.current_context.write() {
        *ctx = context.clone();
    }
    if let Ok(mut hwnd_slot) = state.foreground_hwnd.lock() {
        *hwnd_slot = foreground_hwnd;
    }

    if let Some(window) = app.get_webview_window(SUPER_PANEL_LABEL) {
        let win_for_mem = window.clone();
        state.memory_keeper.notify_will_show(move || {
            platform::set_webview_memory_low(&win_for_mem, false);
        });

        let monitors = platform::enumerate_monitor_work_areas();
        let placement = compute_panel_position(
            cursor,
            PANEL_LOGICAL_WIDTH,
            PANEL_LOGICAL_HEIGHT,
            &monitors,
            PANEL_CURSOR_OFFSET,
        );
        let _ = window.set_size(PhysicalSize::new(
            placement.width.max(360) as u32,
            placement.height.max(280) as u32,
        ));
        let _ = window.set_position(PhysicalPosition::new(placement.x, placement.y));
        let _ = window.emit(EVENT_CONTEXT_UPDATED, &context);
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn show_super_panel_with_multimodal_result(
    app: &AppHandle,
    context: Option<ContextPayload>,
    result: &ActionExecutionResult,
) {
    let state = app.state::<Arc<AppState>>();
    let cursor = context
        .as_ref()
        .map(|c| c.cursor)
        .unwrap_or_else(platform::get_cursor_pos);

    if let Some(ctx) = context {
        if let Ok(mut guard) = state.current_context.write() {
            *guard = ctx.clone();
        }
        if let Some(window) = app.get_webview_window(SUPER_PANEL_LABEL) {
            let _ = window.emit(EVENT_CONTEXT_UPDATED, &ctx);
        }
    }

    if let Some(window) = app.get_webview_window(SUPER_PANEL_LABEL) {
        let win_for_mem = window.clone();
        state.memory_keeper.notify_will_show(move || {
            platform::set_webview_memory_low(&win_for_mem, false);
        });
        let monitors = platform::enumerate_monitor_work_areas();
        let placement = compute_panel_position(
            cursor,
            PANEL_LOGICAL_WIDTH,
            PANEL_LOGICAL_HEIGHT,
            &monitors,
            PANEL_CURSOR_OFFSET,
        );
        let _ = window.set_size(PhysicalSize::new(
            placement.width.max(360) as u32,
            placement.height.max(280) as u32,
        ));
        let _ = window.set_position(PhysicalPosition::new(placement.x, placement.y));
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit(EVENT_MULTIMODAL_RESULT, result);
    }
}

fn hide_super_panel(app: &AppHandle, restore_focus: bool) {
    let state = app.state::<Arc<AppState>>();
    if let Some(window) = app.get_webview_window(SUPER_PANEL_LABEL) {
        let _ = window.hide();
        let win_for_low = window.clone();
        state.memory_keeper.notify_hidden(move || {
            platform::set_webview_memory_low(&win_for_low, true);
        });
    }
    if restore_focus {
        if let Ok(guard) = state.foreground_hwnd.lock() {
            if let Some(hwnd) = *guard {
                platform::restore_foreground_window(hwnd);
            }
        }
    }
}

fn close_window_if_open(app: &AppHandle, label: &str) {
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
            let res = execute_action(
                &cfg,
                &payload,
                &ExecuteActionRequest {
                    action_id,
                    override_text: None,
                    force_truncate_url: false,
                    copy_and_open_base_url: false,
                },
                &state_arc.bridge_client,
                &local_settings,
                None,
            )
            .await;

            match res {
                ActionExecutionResult::Message { ok, message, .. } => {
                    let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok, message });
                }
                ActionExecutionResult::OpenedUrls { message, .. } => {
                    let _ = app_clone.emit(EVENT_ACTION_TOAST, ToastPayload { ok: true, message });
                }
                other => {
                    show_super_panel_with_multimodal_result(&app_clone, Some(payload), &other);
                }
            }
        });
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

    Ok(BootstrapState {
        context,
        actions_config,
        bridge_status,
        context_menu_status: platform::check_hkcu_context_menu_status(),
        settings,
        home_dir: state.home_dir.to_string_lossy().into_owned(),
        actions_path: state.actions_path.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
async fn execute_panel_action(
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

    Ok(execute_action(
        &cfg,
        &context,
        &request,
        &state.bridge_client,
        &local_settings,
        fg_hwnd,
    )
    .await)
}

#[tauri::command]
fn hide_panel_and_restore_focus(app: AppHandle) {
    hide_super_panel(&app, true);
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    platform::open_external_url(&url)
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
fn install_context_menu() -> Result<ContextMenuStatus, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))?;
    platform::install_hkcu_context_menu(&exe.to_string_lossy())
}

#[tauri::command]
fn uninstall_context_menu() -> Result<ContextMenuStatus, String> {
    platform::uninstall_hkcu_context_menu()
}

#[tauri::command]
fn get_context_menu_status() -> ContextMenuStatus {
    platform::check_hkcu_context_menu_status()
}

#[tauri::command]
fn update_local_settings(
    settings: UpdateSafeSettingsRequest,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SafeLocalSettingsView, String> {
    let mut current = state
        .settings
        .write()
        .map_err(|_| "settings lock poisoned".to_string())?;
    current.theme = settings.theme;
    current.vault_path = settings.vault_path;
    current.webview_low_memory_delay_secs = settings.webview_low_memory_delay_secs;
    current.extra_terminal_blacklist = settings.extra_terminal_blacklist;

    save_settings(&state.settings_path, &current)?;
    state
        .memory_keeper
        .set_idle_delay_secs(current.webview_low_memory_delay_secs);
    Ok(current.to_safe_view())
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    platform::write_clipboard_text(&text)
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
            let result = ActionExecutionResult::OcrResult { result: ocr };
            show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            Ok(FinishSnipResponse {
                ok: true,
                message: "已完成截图离线 OCR 识别".into(),
                pin_id: None,
            })
        }
        "qr" => {
            let qr =
                decode_qr_from_rgba(cropped.width, cropped.height, &cropped.rgba, "屏幕框选截图")?;
            let result = ActionExecutionResult::QrResult { result: qr };
            show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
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
            let result = ActionExecutionResult::OcrResult { result: ocr };
            show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
            Ok(())
        }
        "qr" => {
            let qr = decode_qr_from_rgba(entry.width, entry.height, &entry.rgba, "置顶贴图")?;
            let result = ActionExecutionResult::QrResult { result: qr };
            show_super_panel_with_multimodal_result(&app, Some(img_ctx), &result);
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

fn build_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let open_item = MenuItem::with_id(app, "open_panel", "打开超级面板", true, None::<&str>)?;
    let snip_item =
        MenuItem::with_id(app, "start_snip", "智能吸框截图 / 贴图", true, None::<&str>)?;
    let color_item = MenuItem::with_id(
        app,
        "start_eyedropper",
        "屏幕放大镜取色",
        true,
        None::<&str>,
    )?;
    let edit_actions =
        MenuItem::with_id(app, "edit_actions", "编辑 actions.yaml", true, None::<&str>)?;
    let install_ctx = MenuItem::with_id(
        app,
        "install_context_menu",
        "安装 Win10 右键菜单",
        true,
        None::<&str>,
    )?;
    let uninstall_ctx = MenuItem::with_id(
        app,
        "uninstall_context_menu",
        "卸载 Win10 右键菜单",
        true,
        None::<&str>,
    )?;
    let probe_bridge = MenuItem::with_id(app, "probe_bridge", "重启桥接探测", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出万能助手", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &snip_item,
            &color_item,
            &edit_actions,
            &sep1,
            &install_ctx,
            &uninstall_ctx,
            &probe_bridge,
            &sep2,
            &quit_item,
        ],
    )?;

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
                show_super_panel_with_context(app, captured.payload, captured.foreground_hwnd);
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
            "install_context_menu" => {
                let res = std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| platform::install_hkcu_context_menu(&exe.to_string_lossy()));
                let toast = match res {
                    Ok(_) => ToastPayload {
                        ok: true,
                        message: "已安装 Win10 原生 HKCU 级联右键菜单（免管理员）".into(),
                    },
                    Err(e) => ToastPayload {
                        ok: false,
                        message: format!("安装右键菜单失败: {e}"),
                    },
                };
                let _ = app.emit(EVENT_ACTION_TOAST, toast);
            }
            "uninstall_context_menu" => {
                let toast = match platform::uninstall_hkcu_context_menu() {
                    Ok(_) => ToastPayload {
                        ok: true,
                        message: "已干净卸载 Win10 原生 HKCU 右键菜单".into(),
                    },
                    Err(e) => ToastPayload {
                        ok: false,
                        message: format!("卸载右键菜单失败: {e}"),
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
            "quit" => {
                app.exit(0);
            }
            _ => {}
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
                show_super_panel_with_context(app, captured.payload, captured.foreground_hwnd);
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
    let actions_path = actions_yaml_path(&home_dir);
    let settings_path = settings_json_path(&home_dir);

    if let Err(err) = ensure_default_actions_yaml(&actions_path) {
        tracing::error!("failed to initialize default actions.yaml: {err}");
    }
    let initial_actions = load_actions_from_disk(&actions_path).unwrap_or_else(|err| {
        tracing::warn!("falling back to built-in actions config: {err}");
        crate::core::actions::default_actions_config()
    });
    let initial_settings = load_or_create_settings(&settings_path);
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
                let captured = platform::capture_context_for_clipboard_hotkey(
                    &state.clipboard_monitor,
                    3,
                    &[],
                );
                show_super_panel_with_context(app, captured.payload, captured.foreground_hwnd);
            }
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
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
                        show_super_panel_with_context(
                            app,
                            captured.payload,
                            captured.foreground_hwnd,
                        );
                    }
                })
                .build(),
        )
        .manage(state)
        .on_window_event(|window, event| {
            let label = window.label();
            if label == SUPER_PANEL_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    hide_super_panel(window.app_handle(), false);
                }
            } else if label.starts_with("pin-") {
                if let WindowEvent::Destroyed = event {
                    let state = window.app_handle().state::<Arc<AppState>>();
                    state.snip_store.remove_pin(label);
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
            match platform::start_mouse_hook(hook_cfg, move |activation| {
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
                show_super_panel_with_context(
                    &app_for_hook,
                    captured.payload,
                    captured.foreground_hwnd,
                );
            }) {
                Ok(handle) => {
                    if let Ok(mut slot) = app_state_for_setup.mouse_hook.lock() {
                        *slot = Some(handle);
                    }
                }
                Err(err) => {
                    tracing::error!("failed to start mouse hook: {err}");
                }
            }

            let app_for_watch = app.handle().clone();
            let state_for_watch = Arc::clone(&app_state_for_setup);
            let app_for_err = app.handle().clone();
            match spawn_actions_watcher(
                app_state_for_setup.actions_path.clone(),
                move |new_cfg| {
                    let gesture_cfg = gesture_config_from_actions(&new_cfg);
                    if let Ok(mut guard) = state_for_watch.actions.write() {
                        *guard = new_cfg.clone();
                    }
                    if let Ok(hook_guard) = state_for_watch.mouse_hook.lock() {
                        if let Some(hook) = hook_guard.as_ref() {
                            hook.update_config(gesture_cfg);
                        }
                    }
                    let _ = app_for_watch.emit(EVENT_ACTIONS_UPDATED, &new_cfg);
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

            if let Some(window) = app.get_webview_window(SUPER_PANEL_LABEL) {
                let win_for_low = window.clone();
                app_state_for_setup.memory_keeper.notify_hidden(move || {
                    platform::set_webview_memory_low(&win_for_low, true);
                });
            }

            let cli_cmd = CliCommand::parse_args(std::env::args().skip(1));
            if cli_cmd.has_invocation() {
                handle_cli_invocation(app.handle(), cli_cmd);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            execute_panel_action,
            hide_panel_and_restore_focus,
            open_external_url,
            open_actions_yaml,
            probe_bridge_health,
            install_context_menu,
            uninstall_context_menu,
            get_context_menu_status,
            update_local_settings,
            copy_to_clipboard,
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running OmniAssistant Tauri application");
}
