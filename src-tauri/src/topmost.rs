use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use tauri::menu::{MenuItem, PredefinedMenuItem};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
};

use crate::core::protocol::ScreenRect;
use crate::core::settings::LocalSettings;
use crate::core::topmost::{
    compute_topmost_hud_placement, format_topmost_app_label, format_topmost_tray_label,
    normalize_topmost_border_color, TopmostHudPayload, TopmostStateSnapshot, TopmostVisualConfig,
    TopmostWindowInfo, TOPMOST_HUD_LOGICAL_HEIGHT, TOPMOST_HUD_LOGICAL_WIDTH,
};
use crate::platform;
use crate::{AppState, TOPMOST_HUD_LABEL};

pub const EVENT_TOPMOST_HUD: &str = "omni://topmost-hud";
pub const EVENT_TOPMOST_UPDATED: &str = "omni://topmost-updated";

#[derive(Debug, Default)]
pub struct TopmostRuntime {
    pub hud_payload: Option<TopmostHudPayload>,
    pub hud_seq: u64,
    pub managed_hwnds: HashSet<isize>,
    pub cached_windows: Vec<TopmostWindowInfo>,
    pub last_tray_signature: Vec<(isize, String, String, bool)>,
}

pub fn visual_config_from_settings(s: &LocalSettings) -> TopmostVisualConfig {
    TopmostVisualConfig {
        border_enabled: s.topmost_border_enabled,
        badge_enabled: s.topmost_badge_enabled,
        border_color: normalize_topmost_border_color(&s.topmost_border_color),
    }
}

pub fn current_topmost_snapshot(state: &AppState) -> TopmostStateSnapshot {
    let managed = state
        .topmost_rt
        .lock()
        .map(|rt| rt.managed_hwnds.clone())
        .unwrap_or_default();
    let windows = platform::enumerate_topmost_user_windows(&managed);
    let fg_hwnd = state.foreground_hwnd.lock().ok().and_then(|g| *g);
    let foreground_is_topmost = fg_hwnd.map(platform::is_window_topmost).unwrap_or(false);
    if let Ok(mut rt) = state.topmost_rt.lock() {
        rt.cached_windows = windows.clone();
    }
    TopmostStateSnapshot {
        windows,
        foreground_is_topmost,
    }
}

/// Apply updated TopMost visual preferences live to the Win32 overlay thread.
pub fn sync_overlay_visual_config(state: &AppState, settings: &LocalSettings) {
    let cfg = visual_config_from_settings(settings);
    if let Ok(guard) = state.topmost_overlay.lock() {
        if let Some(handle) = guard.as_ref() {
            handle.update_config(cfg);
        }
    }
}

/// Refresh the dynamic `📌 已置顶窗口 (N)` tray submenu (only rebuilding items when the window
/// list or titles actually changed) and broadcast `omni://topmost-updated` to all frontend views.
pub fn sync_tray_and_emit_topmost(
    app: &AppHandle,
    state: &Arc<AppState>,
    windows: Vec<TopmostWindowInfo>,
) {
    let sig: Vec<(isize, String, String, bool)> = windows
        .iter()
        .map(|w| (w.hwnd, w.exe.clone(), w.title.clone(), w.is_minimized))
        .collect();
    let fg_hwnd = state.foreground_hwnd.lock().ok().and_then(|g| *g);
    let foreground_is_topmost = fg_hwnd.map(platform::is_window_topmost).unwrap_or(false);

    let need_tray_rebuild = if let Ok(mut rt) = state.topmost_rt.lock() {
        rt.cached_windows = windows.clone();
        if rt.last_tray_signature != sig {
            rt.last_tray_signature = sig;
            true
        } else {
            false
        }
    } else {
        true
    };

    let snapshot = TopmostStateSnapshot {
        windows: windows.clone(),
        foreground_is_topmost,
    };
    let _ = app.emit(EVENT_TOPMOST_UPDATED, &snapshot);

    if !need_tray_rebuild {
        return;
    }

    let app_for_main = app.clone();
    let state_for_main = Arc::clone(state);
    let _ = app.run_on_main_thread(move || {
        let submenu_opt = state_for_main
            .tray_toggles
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|t| t.topmost_submenu.clone()));
        let Some(submenu) = submenu_opt else {
            return;
        };

        let count = windows.len();
        let _ = submenu.set_text(format!("📌 已置顶窗口 ({count})"));

        if let Ok(existing) = submenu.items() {
            for _ in 0..existing.len() {
                let _ = submenu.remove_at(0);
            }
        }

        if windows.is_empty() {
            if let Ok(empty_item) = MenuItem::with_id(
                &app_for_main,
                "topmost_empty_hint",
                "当前无已置顶窗口",
                false,
                None::<&str>,
            ) {
                let _ = submenu.append(&empty_item);
            }
        } else {
            for win in &windows {
                let id = format!("topmost_unpin:{}", win.hwnd);
                let label = format_topmost_tray_label(win);
                if let Ok(item) = MenuItem::with_id(&app_for_main, id, label, true, None::<&str>) {
                    let _ = submenu.append(&item);
                }
            }
            if let Ok(sep) = PredefinedMenuItem::separator(&app_for_main) {
                let _ = submenu.append(&sep);
            }
            if let Ok(clear_all) = MenuItem::with_id(
                &app_for_main,
                "topmost_unpin_all",
                format!("🧹 一键取消全部置顶 ({count})"),
                true,
                None::<&str>,
            ) {
                let _ = submenu.append(&clear_all);
            }
        }
        if let Ok(sep) = PredefinedMenuItem::separator(&app_for_main) {
            let _ = submenu.append(&sep);
        }
        if let Ok(settings_item) = MenuItem::with_id(
            &app_for_main,
            "open_settings_tools",
            "⚙ 置顶与桌面工具设置...",
            true,
            None::<&str>,
        ) {
            let _ = submenu.append(&settings_item);
        }
    });
}

/// Lazily build the non-activating floating HUD window off the UI thread (`spawn_blocking` -> zero wry#583).
fn ensure_topmost_hud_window_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
) -> Result<tauri::WebviewWindow, String> {
    let _guard = state
        .topmost_hud_window_lock
        .lock()
        .map_err(|_| "topmost hud lock poisoned".to_string())?;

    if let Some(existing) = app.get_webview_window(TOPMOST_HUD_LABEL) {
        return Ok(existing);
    }

    let init_script = "window.__OMNI_VIEW__ = \"topmost-hud\";";
    WebviewWindowBuilder::new(
        app,
        TOPMOST_HUD_LABEL,
        WebviewUrl::App(PathBuf::from("index.html?view=topmost-hud")),
    )
    .title("万能助手 · 窗口置顶提示")
    .inner_size(
        TOPMOST_HUD_LOGICAL_WIDTH as f64,
        TOPMOST_HUD_LOGICAL_HEIGHT as f64,
    )
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .visible(false)
    .focused(false)
    .initialization_script(init_script)
    .build()
    .map_err(|e| format!("创建窗口置顶 HUD 失败: {e}"))
}

pub fn spawn_show_topmost_hud(
    app: &AppHandle,
    state: &Arc<AppState>,
    payload: TopmostHudPayload,
    target_rect: Option<ScreenRect>,
) {
    let hud_enabled = state
        .settings
        .read()
        .map(|s| s.topmost_hud_enabled)
        .unwrap_or(true);
    if !hud_enabled {
        return;
    }

    if let Ok(mut rt) = state.topmost_rt.lock() {
        rt.hud_payload = Some(payload.clone());
    }

    let app_clone = app.clone();
    let state_clone = Arc::clone(state);
    tauri::async_runtime::spawn_blocking(move || {
        let win = match ensure_topmost_hud_window_blocking(&app_clone, &state_clone) {
            Ok(w) => w,
            Err(err) => {
                tracing::warn!("failed to open topmost HUD window: {err}");
                return;
            }
        };

        let monitors = platform::enumerate_monitor_work_areas();
        let cursor = platform::get_cursor_pos();
        let placement = compute_topmost_hud_placement(target_rect, cursor, &monitors);

        let app_main = app_clone.clone();
        let payload_main = payload.clone();
        let _ = app_clone.run_on_main_thread(move || {
            let _ = win.set_focusable(false);
            let _ = win.set_size(PhysicalSize::new(
                placement.width.max(240) as u32,
                placement.height.max(44) as u32,
            ));
            let _ = win.set_position(PhysicalPosition::new(placement.x, placement.y));
            let _ = app_main.emit_to(TOPMOST_HUD_LABEL, EVENT_TOPMOST_HUD, &payload_main);
            let _ = win.show();
        });
    });
}

pub fn hide_topmost_hud(app: &AppHandle) {
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_webview_window(TOPMOST_HUD_LABEL) {
            let _ = win.hide();
        }
    });
}

/// Unified entry point for toggling or explicitly setting a target window's `HWND_TOPMOST` state.
/// Atomically updates OS Z-order, managed tracking, Win32 border/badge overlays, non-activating
/// undo HUD, dynamic tray submenu, and frontend state broadcast.
pub fn set_window_topmost_and_notify(
    app: &AppHandle,
    state: &Arc<AppState>,
    hwnd_raw: isize,
    desired_topmost: Option<bool>,
    show_hud: bool,
) -> Result<(bool, String), String> {
    let info_before = platform::describe_window_info(hwnd_raw, true);
    let target_rect = platform::get_window_visible_rect(hwnd_raw);
    let new_state = match desired_topmost {
        Some(flag) => platform::set_window_topmost(hwnd_raw, flag)?,
        None => platform::toggle_window_topmost(hwnd_raw)?,
    };

    if let Ok(mut rt) = state.topmost_rt.lock() {
        if new_state {
            rt.managed_hwnds.insert(hwnd_raw);
        } else {
            rt.managed_hwnds.remove(&hwnd_raw);
        }
    }
    if let Ok(guard) = state.topmost_overlay.lock() {
        if let Some(handle) = guard.as_ref() {
            handle.mark_managed(hwnd_raw, new_state);
        }
    }

    let managed = state
        .topmost_rt
        .lock()
        .map(|rt| rt.managed_hwnds.clone())
        .unwrap_or_default();
    let windows = platform::enumerate_topmost_user_windows(&managed);
    sync_tray_and_emit_topmost(app, state, windows);

    let info = platform::describe_window_info(hwnd_raw, new_state).or(info_before);
    let app_name = info
        .as_ref()
        .map(|i| format_topmost_app_label(&i.exe))
        .unwrap_or_else(|| "窗口".to_string());
    let window_title = info
        .as_ref()
        .map(|i| {
            let t = i.title.trim();
            if t.is_empty() {
                app_name.clone()
            } else {
                t.to_string()
            }
        })
        .unwrap_or_else(|| app_name.clone());

    let message = if new_state {
        format!("已置顶：[{app_name}] {window_title}")
    } else {
        format!("已取消置顶：[{app_name}] {window_title}")
    };

    if show_hud {
        let theme = state
            .settings
            .read()
            .map(|s| s.theme.clone())
            .unwrap_or_else(|_| "system".into());
        let seq = state
            .topmost_rt
            .lock()
            .map(|mut rt| {
                rt.hud_seq = rt.hud_seq.wrapping_add(1);
                rt.hud_seq
            })
            .unwrap_or(1);
        let hud = TopmostHudPayload {
            hwnd: hwnd_raw,
            is_topmost: new_state,
            app_name,
            window_title,
            theme,
            sequence: seq,
            summary_message: None,
        };
        spawn_show_topmost_hud(app, state, hud, target_rect);
    }

    Ok((new_state, message))
}

/// Unpin every currently tracked TopMost user window in one shot (never touches Windows taskbar or own UI).
pub fn unpin_all_topmost_and_notify(
    app: &AppHandle,
    state: &Arc<AppState>,
    show_hud: bool,
) -> usize {
    let managed = state
        .topmost_rt
        .lock()
        .map(|rt| rt.managed_hwnds.clone())
        .unwrap_or_default();
    let current = platform::enumerate_topmost_user_windows(&managed);
    let mut unpinned = 0usize;
    for win in &current {
        if platform::set_window_topmost(win.hwnd, false).is_ok() {
            unpinned += 1;
        }
        if let Ok(mut rt) = state.topmost_rt.lock() {
            rt.managed_hwnds.remove(&win.hwnd);
        }
        if let Ok(guard) = state.topmost_overlay.lock() {
            if let Some(handle) = guard.as_ref() {
                handle.mark_managed(win.hwnd, false);
            }
        }
    }

    let managed_after = state
        .topmost_rt
        .lock()
        .map(|rt| rt.managed_hwnds.clone())
        .unwrap_or_default();
    let remaining = platform::enumerate_topmost_user_windows(&managed_after);
    sync_tray_and_emit_topmost(app, state, remaining);

    if show_hud && unpinned > 0 {
        let theme = state
            .settings
            .read()
            .map(|s| s.theme.clone())
            .unwrap_or_else(|_| "system".into());
        let seq = state
            .topmost_rt
            .lock()
            .map(|mut rt| {
                rt.hud_seq = rt.hud_seq.wrapping_add(1);
                rt.hud_seq
            })
            .unwrap_or(1);
        let hud = TopmostHudPayload {
            hwnd: 0,
            is_topmost: false,
            app_name: "全局管理".into(),
            window_title: format!("已一键取消全部 {unpinned} 个窗口置顶"),
            theme,
            sequence: seq,
            summary_message: Some(format!("已一键取消全部 {unpinned} 个窗口置顶")),
        };
        spawn_show_topmost_hud(app, state, hud, None);
    }

    unpinned
}

/// Cleanly tear down all border/badge Win32 overlays & hide HUD before exiting or self-updating.
/// Intentionally leaves the user's real windows' `WS_EX_TOPMOST` bits intact (rediscovered on relaunch).
pub fn shutdown_topmost_overlays(app: &AppHandle, state: &AppState) {
    if let Ok(mut guard) = state.topmost_overlay.lock() {
        if let Some(handle) = guard.take() {
            handle.shutdown();
        }
    }
    if let Some(win) = app.get_webview_window(TOPMOST_HUD_LABEL) {
        let _ = win.hide();
    }
}
