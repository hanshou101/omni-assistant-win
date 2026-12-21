pub mod core;
pub mod platform;
pub mod services;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::core::actions::ActionsConfig;
use crate::core::bridge_models::BridgeStatusSummary;
use crate::core::cli::CliCommand;
use crate::core::gesture::GestureConfig;
use crate::core::paths::{actions_yaml_path, resolve_home_dir, settings_json_path};
use crate::core::positioning::compute_panel_position;
use crate::core::protocol::{ContextPayload, CursorPos, FileEntry, TriggerSource};
use crate::core::registry_spec::ContextMenuStatus;
use crate::core::settings::{load_or_create_settings, save_settings, LocalSettings};
use crate::platform::{ClipboardMonitorHandle, MouseHookHandle};
use crate::services::bridge_client::BridgeClient;
use crate::services::config_watcher::{
    ensure_default_actions_yaml, load_actions_from_disk, spawn_actions_watcher,
    ActionsWatcherHandle,
};
use crate::services::executor::{execute_action, ActionExecutionResult, ExecuteActionRequest};
use crate::services::memory_keeper::WebViewMemoryKeeper;

pub const SUPER_PANEL_LABEL: &str = "super-panel";
const PANEL_LOGICAL_WIDTH: i32 = 560;
const PANEL_LOGICAL_HEIGHT: i32 = 480;
const PANEL_CURSOR_OFFSET: (i32, i32) = (12, 12);

pub const EVENT_CONTEXT_UPDATED: &str = "omni://context-updated";
pub const EVENT_ACTIONS_UPDATED: &str = "omni://actions-updated";
pub const EVENT_ACTIONS_ERROR: &str = "omni://actions-error";
pub const EVENT_BRIDGE_UPDATED: &str = "omni://bridge-updated";
pub const EVENT_ACTION_TOAST: &str = "omni://action-toast";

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
    pub settings: LocalSettings,
    pub home_dir: String,
    pub actions_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToastPayload {
    ok: bool,
    message: String,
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
        // Restore WebView2 memory target level to NORMAL right before waking up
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
            placement.width.max(320) as u32,
            placement.height.max(240) as u32,
        ));
        let _ = window.set_position(PhysicalPosition::new(placement.x, placement.y));
        let _ = window.emit(EVENT_CONTEXT_UPDATED, &context);
        let _ = window.show();
        let _ = window.set_focus();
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
            let vault_path = state_arc
                .settings
                .read()
                .ok()
                .and_then(|s| s.vault_path.clone())
                .map(PathBuf::from);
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
                vault_path.as_ref(),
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
                _ => {
                    show_super_panel_with_context(&app_clone, payload, None);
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
        .clone();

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
    let vault_path = state
        .settings
        .read()
        .ok()
        .and_then(|s| s.vault_path.clone())
        .map(PathBuf::from);
    let fg_hwnd = state.foreground_hwnd.lock().ok().and_then(|g| *g);

    Ok(execute_action(
        &cfg,
        &context,
        &request,
        &state.bridge_client,
        vault_path.as_ref(),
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
    settings: LocalSettings,
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<LocalSettings, String> {
    save_settings(&state.settings_path, &settings)?;
    state
        .memory_keeper
        .set_idle_delay_secs(settings.webview_low_memory_delay_secs);
    if let Ok(mut guard) = state.settings.write() {
        *guard = settings.clone();
    }
    Ok(settings)
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    platform::write_clipboard_text(&text)
}

fn build_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let open_item = MenuItem::with_id(app, "open_panel", "打开超级面板", true, None::<&str>)?;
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
        actions: RwLock::new(initial_actions.clone()),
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
            if window.label() == SUPER_PANEL_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    // Close button hides to tray — NEVER exits the resident engine
                    api.prevent_close();
                    hide_super_panel(window.app_handle(), false);
                }
            }
        })
        .setup(move |app| {
            build_tray(app.handle())?;

            // Register global clipboard hotkey (default Alt+Q)
            let hotkey = app_state_for_setup
                .actions
                .read()
                .map(|c| c.settings.clipboard_hotkey.clone())
                .unwrap_or_else(|_| "Alt+Q".to_string());
            if let Err(err) = app.global_shortcut().register(hotkey.as_str()) {
                tracing::warn!("failed to register global shortcut {hotkey}: {err}");
            }

            // Start dedicated WH_MOUSE_LL hook OS thread (Windows)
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

            // Start actions.yaml hot-reload file watcher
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

            // Initial non-blocking Obsidian bridge health probe
            let app_for_bridge = app.handle().clone();
            let state_for_bridge = Arc::clone(&app_state_for_setup);
            tauri::async_runtime::spawn(async move {
                let summary = state_for_bridge.bridge_client.probe_health().await;
                if let Ok(mut guard) = state_for_bridge.bridge_status.write() {
                    *guard = summary.clone();
                }
                let _ = app_for_bridge.emit(EVENT_BRIDGE_UPDATED, &summary);
            });

            // Arm initial low-memory timer because window starts hidden in tray
            if let Some(window) = app.get_webview_window(SUPER_PANEL_LABEL) {
                let win_for_low = window.clone();
                app_state_for_setup.memory_keeper.notify_hidden(move || {
                    platform::set_webview_memory_low(&win_for_low, true);
                });
            }

            // Handle cold-start CLI invocation (e.g. Win10 HKCU context menu click)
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running OmniAssistant Tauri application");
}
