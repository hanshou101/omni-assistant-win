use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
};
use url::Url;

use crate::core::positioning::compute_centered_window_placement;
use crate::core::protocol::ScreenRect;
use crate::platform;
use crate::services::plugin_market::REMOTE_HANDOFF_PLUGIN_ID;
use crate::services::plugin_runtime::{
    AttentionAlertPayload, HandoffAlertItem, RemoteHandoffPluginConfig,
};
use crate::{force_focus_window, AppState};

pub const ATTENTION_ALERT_LABEL: &str = "attention-alert";
pub const HANDOFF_WEBVIEW_LABEL: &str = "handoff-webview";
pub const EVENT_ATTENTION_ALERT: &str = "omni://attention-alert";
pub const EVENT_PLUGINS_UPDATED: &str = "omni://plugins-updated";

pub const ATTENTION_ALERT_LOGICAL_WIDTH: i32 = 580;
pub const ATTENTION_ALERT_LOGICAL_HEIGHT: i32 = 490;

/// Lazily build the `attention-alert` frameless topmost window on a non-main worker thread
/// (`spawn_blocking`) to prevent Windows WebView2 COM STA re-entrancy deadlocks (`wry#583`).
fn ensure_attention_alert_window_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
) -> Result<tauri::WebviewWindow, String> {
    let _guard = state
        .attention_alert_window_lock
        .lock()
        .map_err(|_| "attention alert window lock poisoned".to_string())?;

    if let Some(existing) = app.get_webview_window(ATTENTION_ALERT_LABEL) {
        return Ok(existing);
    }

    let init_script = "window.__OMNI_VIEW__ = \"attention-alert\";";
    WebviewWindowBuilder::new(
        app,
        ATTENTION_ALERT_LABEL,
        WebviewUrl::App(PathBuf::from("index.html?view=attention-alert")),
    )
    .title("万能助手 · 人工接力强提醒")
    .inner_size(
        ATTENTION_ALERT_LOGICAL_WIDTH as f64,
        ATTENTION_ALERT_LOGICAL_HEIGHT as f64,
    )
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(false)
    .shadow(false)
    .visible(false)
    .focused(true)
    .initialization_script(init_script)
    .build()
    .map_err(|e| format!("创建强提醒置顶弹窗失败: {e}"))
}

/// Center and raise the high-contrast `attention-alert` card above fullscreen apps & Focus Assist,
/// claim foreground focus, and play a crisp alert sound when enabled.
pub fn spawn_show_attention_alert(
    app: &AppHandle,
    state: &Arc<AppState>,
    payload: AttentionAlertPayload,
) {
    state
        .plugin_runtime
        .set_current_alert(Some(payload.clone()));

    let app_clone = app.clone();
    let state_clone = Arc::clone(state);
    tauri::async_runtime::spawn_blocking(move || {
        let win = match ensure_attention_alert_window_blocking(&app_clone, &state_clone) {
            Ok(w) => w,
            Err(err) => {
                tracing::error!("failed to build attention-alert window: {err}");
                return;
            }
        };

        let monitors = platform::enumerate_monitor_work_areas();
        let cursor = platform::get_cursor_pos();
        let placement = compute_centered_window_placement(
            cursor,
            ATTENTION_ALERT_LOGICAL_WIDTH,
            ATTENTION_ALERT_LOGICAL_HEIGHT,
            &monitors,
            24,
        );

        let app_main = app_clone.clone();
        let payload_main = payload.clone();
        let play_sound = payload.enable_sound;
        let _ = app_clone.run_on_main_thread(move || {
            let _ = win.set_always_on_top(true);
            let _ = win.set_size(PhysicalSize::new(
                placement.width.max(360) as u32,
                placement.height.max(300) as u32,
            ));
            let _ = win.set_position(PhysicalPosition::new(placement.x, placement.y));
            let _ = app_main.emit_to(ATTENTION_ALERT_LABEL, EVENT_ATTENTION_ALERT, &payload_main);
            let _ = win.unminimize();
            let _ = win.show();
            #[cfg(windows)]
            {
                if let Ok(hwnd) = win.hwnd() {
                    let raw = hwnd.0 as isize;
                    platform::apply_window_bounds_and_topmost(
                        raw,
                        Some(ScreenRect {
                            x: placement.x,
                            y: placement.y,
                            width: placement.width,
                            height: placement.height,
                        }),
                        true,
                        true,
                    );
                }
            }
            force_focus_window(&win);
            if play_sound {
                platform::play_attention_alert_sound();
            }
        });
    });
}

pub fn hide_attention_alert(app: &AppHandle, state: &Arc<AppState>) {
    state.plugin_runtime.set_current_alert(None);
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_webview_window(ATTENTION_ALERT_LABEL) {
            let _ = win.hide();
        }
    });
}

pub fn build_local_test_alert_payload(
    state: &AppState,
    cfg: &RemoteHandoffPluginConfig,
) -> AttentionAlertPayload {
    let now = Utc::now();
    let expires = (now + chrono::Duration::minutes(5)).to_rfc3339();
    let theme = state
        .settings
        .read()
        .map(|s| s.theme.clone())
        .unwrap_or_else(|_| "system".into());
    AttentionAlertPayload {
        source_id: "local-test".to_string(),
        source_name: "本地测试演练".to_string(),
        item: HandoffAlertItem {
            id: "local-preview-demo".to_string(),
            title: "示例：需要人工完成一次快捷验证".to_string(),
            summary: "这是一条仅在本机触发的预览弹窗，不会连接任何远端服务或写入远程状态。"
                .to_string(),
            value_badge: "P0 / 本地测试".to_string(),
            priority: "P0".to_string(),
            mode: "replayable".to_string(),
            status: "queued".to_string(),
            steps: vec![
                "点击下方「确定，马上操作」体验一键前置拉起浏览器窗口".to_string(),
                "在实际接力任务中，此处会清晰展示服务端下发的 1-2-3 步指引".to_string(),
                "按 Esc 可暂收弹窗，点击「暂缓」或「跳过」将同步回执到所有终端".to_string(),
            ],
            action_url: "https://example.com/".to_string(),
            launch_mode: cfg.launch_container.clone(),
            expires_at: Some(expires),
            created_at: now.to_rfc3339(),
            updated_at: now.to_rfc3339(),
            rate_limited: false,
            snoozed_until: None,
            ack_url: None,
        },
        ack_url: String::new(),
        snooze_minutes: cfg.snooze_minutes.clamp(1, 1440),
        launch_container: cfg.launch_container.clone(),
        enable_sound: cfg.enable_sound,
        dnd_enabled: cfg.dnd_enabled,
        is_local_test: true,
        queue_total: 1,
        theme,
        sequence: state.plugin_runtime.next_sequence(),
    }
}

/// Launch the target `action_url` in the configured container (`browser_app`, `browser_tab`, or
/// `builtin_webview`). In `browser_app` mode, opens a clean standalone Chrome/Edge `--app=<url>`
/// window centered on screen and brought to foreground, reusing existing cookies & proxy without
/// blur-auto-dismiss so the user can comfortably complete interactive verification.
pub fn spawn_launch_handoff_url(
    app: AppHandle,
    state: Arc<AppState>,
    raw_url: String,
    launch_container: String,
) {
    let trimmed = raw_url.trim().to_string();
    if trimmed.is_empty() {
        return;
    }
    let Ok(parsed) = Url::parse(&trimmed) else {
        tracing::warn!("invalid handoff action_url skipped: {trimmed}");
        return;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        tracing::warn!(
            "rejected non-http(s) handoff action_url: {}",
            parsed.scheme()
        );
        return;
    }

    let (url_browser, url_browser_path) = state
        .settings
        .read()
        .map(|s| (s.url_browser.clone(), s.url_browser_path.clone()))
        .unwrap_or_else(|_| ("system".into(), None));

    let mode = launch_container.trim().to_ascii_lowercase();
    tauri::async_runtime::spawn_blocking(move || match mode.as_str() {
        "browser_tab" => {
            if let Err(e) = platform::open_external_url_with_browser(
                &trimmed,
                &url_browser,
                url_browser_path.as_deref(),
            ) {
                tracing::error!("failed to open handoff URL in browser_tab: {e}");
            }
        }
        "builtin_webview" => {
            let monitors = platform::enumerate_monitor_work_areas();
            let cursor = platform::get_cursor_pos();
            let placement = compute_centered_window_placement(cursor, 1200, 820, &monitors, 32);
            if let Some(existing) = app.get_webview_window(HANDOFF_WEBVIEW_LABEL) {
                let _ = existing.navigate(parsed.clone());
                let win_main = existing.clone();
                let _ = app.run_on_main_thread(move || {
                    let _ = win_main.unminimize();
                    let _ = win_main.show();
                    force_focus_window(&win_main);
                });
                return;
            }
            let web_data_dir = state.home_dir.join("webview-popup");
            match WebviewWindowBuilder::new(
                &app,
                HANDOFF_WEBVIEW_LABEL,
                WebviewUrl::External(parsed.clone()),
            )
            .title("万能助手 · 远程人工接力窗口")
            .data_directory(web_data_dir)
            .inner_size(1200.0, 820.0)
            .resizable(true)
            .decorations(true)
            .always_on_top(false)
            .center()
            .visible(false)
            .focused(true)
            .build()
            {
                Ok(win) => {
                    let _ = app.run_on_main_thread(move || {
                        let _ = win.set_size(PhysicalSize::new(
                            placement.width.max(640) as u32,
                            placement.height.max(480) as u32,
                        ));
                        let _ = win.set_position(PhysicalPosition::new(placement.x, placement.y));
                        let _ = win.show();
                        force_focus_window(&win);
                    });
                }
                Err(e) => {
                    tracing::warn!("builtin_webview failed ({e}), falling back to browser_tab");
                    let _ = platform::open_external_url_with_browser(
                        &trimmed,
                        &url_browser,
                        url_browser_path.as_deref(),
                    );
                }
            }
        }
        _ => {
            // Default: `browser_app` — Chrome/Edge `--app=<url>` foreground window
            if let Some((exe_path, exe_name)) =
                platform::resolve_chromium_popup_browser(&url_browser, url_browser_path.as_deref())
            {
                let monitors = platform::enumerate_monitor_work_areas();
                let cursor = platform::get_cursor_pos();
                let placement = compute_centered_window_placement(cursor, 1280, 860, &monitors, 36);
                let rect = ScreenRect {
                    x: placement.x,
                    y: placement.y,
                    width: placement.width,
                    height: placement.height,
                };
                match platform::spawn_and_capture_browser_app_popup(
                    &exe_path,
                    &exe_name,
                    &trimmed,
                    rect,
                    false,
                    &HashSet::new(),
                ) {
                    Ok(hwnd) => {
                        platform::force_foreground_window(hwnd);
                    }
                    Err(e) => {
                        tracing::warn!(
                            "browser_app handoff capture warning ({e}); page may already be open"
                        );
                    }
                }
            } else {
                let _ = platform::open_external_url_with_browser(
                    &trimmed,
                    &url_browser,
                    url_browser_path.as_deref(),
                );
            }
        }
    });
}

/// Reconcile the `remote-handoff-alert` background runtime with current disk state and sync the
/// tray DND checkbox & frontend `omni://plugins-updated` listeners.
pub fn reconcile_handoff_plugin_runtime(app: &AppHandle, state: &Arc<AppState>) {
    let theme = state
        .settings
        .read()
        .map(|s| s.theme.clone())
        .unwrap_or_else(|_| "system".into());

    let app_show = app.clone();
    let state_show = Arc::clone(state);
    let app_hide = app.clone();
    let state_hide = Arc::clone(state);
    let app_st = app.clone();

    state.plugin_runtime.reconcile(
        &state.home_dir,
        theme,
        Arc::new(move |payload| {
            spawn_show_attention_alert(&app_show, &state_show, payload);
        }),
        Arc::new(move || {
            hide_attention_alert(&app_hide, &state_hide);
        }),
        Arc::new(move || {
            let _ = app_st.emit(EVENT_PLUGINS_UPDATED, true);
        }),
    );

    sync_handoff_tray_dnd_checkmark(state);
}

pub fn sync_handoff_tray_dnd_checkmark(state: &AppState) {
    let cfg = RemoteHandoffPluginConfig::from_json_value(
        &crate::services::plugin_market::load_plugin_config_raw(
            &state.home_dir,
            REMOTE_HANDOFF_PLUGIN_ID,
        ),
    );
    if let Ok(guard) = state.tray_toggles.lock() {
        if let Some(items) = guard.as_ref() {
            let _ = items.handoff_dnd.set_checked(cfg.dnd_enabled);
        }
    }
}
