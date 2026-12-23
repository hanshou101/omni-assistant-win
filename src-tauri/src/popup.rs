use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, PhysicalSize,
    Rect as TauriRect, WebviewUrl, WebviewWindowBuilder,
};
use url::Url;

use crate::core::ocr::OcrResultPayload;
use crate::core::positioning::{
    compute_dual_quick_popup_positions, compute_quick_search_popup_position,
    compute_side_popup_for_rect,
};
use crate::core::protocol::{CursorPos, ScreenRect};
use crate::core::qr::QrScanResult;
use crate::core::settings::{
    clamp_ocr_popup_size, clamp_quick_popup_size, normalize_quick_popup_engine, save_settings,
    DEFAULT_OCR_POPUP_HEIGHT, DEFAULT_OCR_POPUP_WIDTH,
};
use crate::platform;
use crate::{
    force_focus_window, AppState, EVENT_SETTINGS_UPDATED, QUICK_POPUP_BAR_LABEL,
    QUICK_POPUP_WEB_BAR_LABEL, QUICK_POPUP_WEB_CONTENT_LABEL, QUICK_POPUP_WEB_LABEL,
    TOOL_RESULT_POPUP_LABEL,
};

pub const EVENT_QUICK_POPUP_STATE: &str = "omni://quick-popup-state";
pub const EVENT_TOOL_RESULT_OPEN: &str = "omni://tool-result-open";

const BROWSER_BAR_LOGICAL_HEIGHT: i32 = 34;
const WEBVIEW_BAR_LOGICAL_HEIGHT: i32 = 38;
const BROWSER_BLUR_GRACE_MS: u64 = 650;
pub const WEBVIEW_BLUR_GRACE_MS: u64 = 450;
pub const TOOL_POPUP_BLUR_GRACE_MS: u64 = 280;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickPopupTabItem {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickPopupStatePayload {
    pub visible: bool,
    pub engine: String,
    pub action_id: String,
    pub action_name: String,
    pub tabs: Vec<QuickPopupTabItem>,
    pub active_index: usize,
    pub pinned: bool,
    pub tiled: bool,
    pub current_url: String,
}

impl Default for QuickPopupStatePayload {
    fn default() -> Self {
        Self {
            visible: false,
            engine: "browser_app".to_string(),
            action_id: String::new(),
            action_name: String::new(),
            tabs: Vec::new(),
            active_index: 0,
            pinned: false,
            tiled: false,
            current_url: String::new(),
        }
    }
}

#[derive(Debug, Default)]
pub struct QuickPopupRuntime {
    pub generation: u64,
    pub payload: QuickPopupStatePayload,
    pub browser_hwnds: Vec<isize>,
    pub last_shown_ms: u64,
    pub scale_pct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolResultPayload {
    Ocr {
        result: OcrResultPayload,
        #[serde(rename = "autoCopied")]
        auto_copied: bool,
        #[serde(rename = "anchorRect")]
        anchor_rect: ScreenRect,
        pinned: bool,
    },
    Qr {
        result: QrScanResult,
        #[serde(rename = "anchorRect")]
        anchor_rect: ScreenRect,
        pinned: bool,
    },
}

impl ToolResultPayload {
    pub fn set_pinned(&mut self, value: bool) {
        match self {
            ToolResultPayload::Ocr { pinned, .. } | ToolResultPayload::Qr { pinned, .. } => {
                *pinned = value;
            }
        }
    }

    pub fn is_pinned(&self) -> bool {
        match self {
            ToolResultPayload::Ocr { pinned, .. } | ToolResultPayload::Qr { pinned, .. } => *pinned,
        }
    }
}

#[derive(Debug, Default)]
pub struct ToolResultRuntime {
    pub payload: Option<ToolResultPayload>,
    pub pinned: bool,
    pub visible: bool,
    pub last_shown_ms: u64,
    pub scale_pct: u32,
}

/// Derive a compact human-readable engine tab label from a search URL.
pub fn derive_tab_title_for_url(raw_url: &str, fallback: &str) -> String {
    if let Ok(parsed) = Url::parse(raw_url) {
        let host = parsed
            .host_str()
            .unwrap_or("")
            .trim_start_matches("www.")
            .to_ascii_lowercase();
        let query = parsed.query().unwrap_or("");
        if host == "google.com" || host.ends_with(".google.com") {
            if query.contains("udm=50") {
                return "Google AI".to_string();
            }
            if query.contains("udm=14") {
                return "Google 纯网页".to_string();
            }
            return "Google".to_string();
        }
        if host.contains("perplexity.ai") {
            return "Perplexity".to_string();
        }
        if host.contains("chatgpt.com") || host.contains("openai.com") {
            return "ChatGPT".to_string();
        }
        if host.contains("claude.ai") {
            return "Claude".to_string();
        }
        if host.contains("grok.com") {
            return "Grok".to_string();
        }
        if !host.is_empty() {
            return host;
        }
    }
    fallback.to_string()
}

pub fn emit_quick_popup_state(app: &AppHandle, payload: &QuickPopupStatePayload) {
    let _ = app.emit_to(QUICK_POPUP_BAR_LABEL, EVENT_QUICK_POPUP_STATE, payload);
    let _ = app.emit_to(QUICK_POPUP_WEB_BAR_LABEL, EVENT_QUICK_POPUP_STATE, payload);
}

pub fn persist_quick_popup_logical_size(
    app: &AppHandle,
    state: &Arc<AppState>,
    logical_w: u32,
    logical_h: u32,
) {
    let (cw, ch) = clamp_quick_popup_size(logical_w, logical_h);
    let safe_view = {
        let Ok(mut guard) = state.settings.write() else {
            return;
        };
        if guard.quick_popup_width == cw && guard.quick_popup_height == ch {
            return;
        }
        guard.quick_popup_width = cw;
        guard.quick_popup_height = ch;
        let _ = save_settings(&state.settings_path, &guard);
        guard.to_safe_view()
    };
    let _ = app.emit(EVENT_SETTINGS_UPDATED, &safe_view);
}

pub fn persist_ocr_popup_logical_size(
    app: &AppHandle,
    state: &Arc<AppState>,
    logical_w: u32,
    logical_h: u32,
) {
    let (cw, ch) = clamp_ocr_popup_size(logical_w, logical_h);
    let safe_view = {
        let Ok(mut guard) = state.settings.write() else {
            return;
        };
        if guard.ocr_popup_width == cw && guard.ocr_popup_height == ch {
            return;
        }
        guard.ocr_popup_width = cw;
        guard.ocr_popup_height = ch;
        let _ = save_settings(&state.settings_path, &guard);
        guard.to_safe_view()
    };
    let _ = app.emit(EVENT_SETTINGS_UPDATED, &safe_view);
}

/// Ensure the frameless docked toolbar window (`quick-popup-bar`) exists.
/// MUST ONLY be called from a `spawn_blocking` worker thread (never synchronously on main thread).
fn ensure_quick_popup_bar_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
) -> Result<tauri::WebviewWindow, String> {
    let _guard = state
        .quick_popup_window_lock
        .lock()
        .map_err(|_| "quick popup lock poisoned".to_string())?;

    if let Some(existing) = app.get_webview_window(QUICK_POPUP_BAR_LABEL) {
        return Ok(existing);
    }

    let init_script = "window.__OMNI_VIEW__ = \"quick-popup-bar\";";
    WebviewWindowBuilder::new(
        app,
        QUICK_POPUP_BAR_LABEL,
        WebviewUrl::App(PathBuf::from("index.html?view=quick-popup-bar")),
    )
    .title("万能助手 · 快速小弹窗控制栏")
    .inner_size(540.0, BROWSER_BAR_LOGICAL_HEIGHT as f64)
    .resizable(false)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .visible(false)
    .focused(false)
    .initialization_script(init_script)
    .build()
    .map_err(|e| format!("创建小弹窗控制栏失败: {e}"))
}

/// Ensure the Tauri v2 multi-webview quick popup window (`quick-popup-web`) and its two child
/// webviews (`quick-popup-web-bar` + `quick-popup-web-content`) exist.
/// MUST ONLY be called from a `spawn_blocking` worker thread (wry#583).
fn ensure_quick_popup_webview_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
    initial_url: &Url,
    logical_w: u32,
    logical_h: u32,
) -> Result<tauri::Window, String> {
    let _guard = state
        .quick_popup_window_lock
        .lock()
        .map_err(|_| "quick popup lock poisoned".to_string())?;

    if let Some(existing) = app.get_window(QUICK_POPUP_WEB_LABEL) {
        return Ok(existing);
    }

    let window = WindowBuilder::new(app, QUICK_POPUP_WEB_LABEL)
        .title("万能助手 · 快速搜索小弹窗")
        .inner_size(logical_w as f64, logical_h as f64)
        .min_inner_size(360.0, 320.0)
        .resizable(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(true)
        .visible(false)
        .focused(false)
        .build()
        .map_err(|e| format!("创建内置 WebView2 小弹窗宿主窗口失败: {e}"))?;

    let bar_h = WEBVIEW_BAR_LOGICAL_HEIGHT as f64;
    let content_h = (logical_h as f64 - bar_h).max(200.0);

    let bar_builder = WebviewBuilder::new(
        QUICK_POPUP_WEB_BAR_LABEL,
        WebviewUrl::App(PathBuf::from("index.html?view=quick-popup-bar")),
    )
    .initialization_script("window.__OMNI_VIEW__ = \"quick-popup-bar\";");

    window
        .add_child(
            bar_builder,
            LogicalPosition::new(0.0, 0.0),
            LogicalSize::new(logical_w as f64, bar_h),
        )
        .map_err(|e| format!("挂载内置小弹窗顶栏失败: {e}"))?;

    let web_data_dir = state.home_dir.join("webview-popup");
    let content_builder = WebviewBuilder::new(
        QUICK_POPUP_WEB_CONTENT_LABEL,
        WebviewUrl::External(initial_url.clone()),
    )
    .data_directory(web_data_dir);

    window
        .add_child(
            content_builder,
            LogicalPosition::new(0.0, bar_h),
            LogicalSize::new(logical_w as f64, content_h),
        )
        .map_err(|e| format!("挂载内置小弹窗网页视图失败: {e}"))?;

    Ok(window)
}

/// Resize the two child webviews inside `quick-popup-web` to match its new physical client size.
/// Uses atomic `set_bounds` (single `SetWindowPos`) instead of separate `set_position` + `set_size`
/// so Windows `SWP_ASYNCWINDOWPOS` cannot overwrite the child's `y` offset back to `0`.
pub fn layout_quick_popup_web_children(app: &AppHandle, width: u32, height: u32, scale_pct: u32) {
    let scale = (scale_pct as f64 / 100.0).max(0.5);
    let eff_w = width.max(200);
    let bar_h = ((WEBVIEW_BAR_LOGICAL_HEIGHT as f64) * scale).round() as u32;
    let content_h = height.saturating_sub(bar_h).max(120);

    if let Some(bar) = app.get_webview(QUICK_POPUP_WEB_BAR_LABEL) {
        let _ = bar.set_bounds(TauriRect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(eff_w, bar_h).into(),
        });
    }
    if let Some(content) = app.get_webview(QUICK_POPUP_WEB_CONTENT_LABEL) {
        let _ = content.set_bounds(TauriRect {
            position: PhysicalPosition::new(0, bar_h as i32).into(),
            size: PhysicalSize::new(eff_w, content_h).into(),
        });
    }
}

/// Compute exact visible-frame-aligned docked bar `(x, y, width)` directly above one or two
/// Chrome/Edge `--app` windows using `DWMWA_EXTENDED_FRAME_BOUNDS` (0px border overhang).
fn compute_docked_bar_rect(
    alive: &[isize],
    is_tiled: bool,
    bar_phys_h: i32,
) -> Option<(i32, i32, i32)> {
    let primary = *alive.first()?;
    let vis0 = platform::get_window_visible_rect(primary)?;
    let bar_w = if is_tiled && alive.len() >= 2 {
        platform::get_window_visible_rect(alive[1])
            .map(|vis1| ((vis1.x + vis1.width) - vis0.x).max(vis0.width))
            .unwrap_or(vis0.width)
    } else {
        vis0.width
    };
    let bar_y = (vis0.y - bar_phys_h).max(0);
    Some((vis0.x, bar_y, bar_w.max(240)))
}

/// Close or hide any currently open quick-search popup session cleanly.
/// If `detach_if_pinned` is true and the existing popup is pinned, leaves the user's pinned
/// browser app window alive on desktop while detaching tracking so a new search can open cleanly.
pub fn close_quick_popup_session(app: &AppHandle, state: &Arc<AppState>, detach_if_pinned: bool) {
    let (hwnds_to_close, was_webview, next_payload) = {
        let Ok(mut rt) = state.quick_popup.lock() else {
            return;
        };
        let was_pinned = rt.payload.pinned;
        let was_web = rt.payload.engine == "webview";
        let hwnds = if detach_if_pinned && was_pinned {
            Vec::new()
        } else {
            std::mem::take(&mut rt.browser_hwnds)
        };
        if detach_if_pinned && was_pinned {
            rt.browser_hwnds.clear();
        }
        rt.generation = rt.generation.wrapping_add(1);
        rt.payload.visible = false;
        rt.payload.pinned = false;
        (hwnds, was_web, rt.payload.clone())
    };

    platform::set_escape_watch_targets(false, 0, 0, 0, 0);

    for &h in &hwnds_to_close {
        platform::close_window_gracefully(h);
    }

    // Chromium occasionally drops a concurrent 2nd WM_CLOSE when closing two tiled `--app` windows
    // during an OS focus-loss transition; verify and gently retry any still-alive tracked HWND.
    if !hwnds_to_close.is_empty() {
        let retry_hwnds = hwnds_to_close;
        let _ = std::thread::Builder::new()
            .name("omni-qpopup-close".to_string())
            .spawn(move || {
                for delay_ms in [35u64, 100, 220] {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                    let mut remaining = false;
                    for &h in &retry_hwnds {
                        if platform::is_window_alive(h) {
                            remaining = true;
                            platform::close_window_gracefully(h);
                        }
                    }
                    if !remaining {
                        break;
                    }
                }
            });
    }

    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(bar) = app_main.get_webview_window(QUICK_POPUP_BAR_LABEL) {
            let _ = bar.hide();
        }
        if was_webview {
            if let Some(web) = app_main.get_window(QUICK_POPUP_WEB_LABEL) {
                let _ = web.hide();
            }
        }
    });
    emit_quick_popup_state(app, &next_payload);
}

/// Spawn quick-search popup asynchronously from any entry point (radial wheel, panel, AskCompose,
/// OCR side popup, CLI). Honors AHK right-button release safety, preferred engine (`browser_app`
/// default vs `webview`), remembered size, cursor-adjacent clamping, and `UrlMulti` dual compare.
pub fn spawn_open_quick_search_popup(
    app: AppHandle,
    state: Arc<AppState>,
    action_id: String,
    action_name: String,
    urls: Vec<String>,
    cursor: CursorPos,
) {
    if urls.is_empty() {
        return;
    }

    tauri::async_runtime::spawn(async move {
        // Respect AHK right-drag-scroll coexistence if triggered mid-hold from radial outer rim
        if platform::is_right_button_physically_down() {
            let mut waited_ms = 0u64;
            while platform::is_right_button_physically_down() && waited_ms < 4000 {
                tokio::time::sleep(Duration::from_millis(8)).await;
                waited_ms += 8;
            }
            tokio::time::sleep(Duration::from_millis(24)).await;
        }

        let (engine_pref, url_browser, url_browser_path, pop_w, pop_h) = state
            .settings
            .read()
            .map(|s| {
                let (w, h) = clamp_quick_popup_size(s.quick_popup_width, s.quick_popup_height);
                (
                    normalize_quick_popup_engine(&s.quick_popup_engine),
                    s.url_browser.clone(),
                    s.url_browser_path.clone(),
                    w,
                    h,
                )
            })
            .unwrap_or_else(|_| ("browser_app".into(), "system".into(), None, 540, 640));

        // Close any previous unpinned popup (or detach pinned reference window cleanly)
        close_quick_popup_session(&app, &state, true);

        let tabs: Vec<QuickPopupTabItem> = urls
            .iter()
            .map(|u| QuickPopupTabItem {
                title: derive_tab_title_for_url(u, &action_name),
                url: u.clone(),
            })
            .collect();

        let chromium_candidate = if engine_pref == "browser_app" {
            platform::resolve_chromium_popup_browser(&url_browser, url_browser_path.as_deref())
        } else {
            None
        };

        if let Some((exe_path, exe_name)) = chromium_candidate {
            let app_c = app.clone();
            let state_c = Arc::clone(&state);
            let res = tauri::async_runtime::spawn_blocking(move || {
                open_browser_app_popup_blocking(
                    &app_c,
                    &state_c,
                    &exe_path,
                    &exe_name,
                    action_id,
                    action_name,
                    tabs,
                    cursor,
                    pop_w,
                    pop_h,
                )
            })
            .await;

            if let Ok(Err(err)) = res {
                tracing::warn!("browser_app quick popup failed ({err}); falling back to tabs");
                for u in &urls {
                    let _ = platform::open_external_url_with_browser(
                        u,
                        &url_browser,
                        url_browser_path.as_deref(),
                    );
                }
            }
        } else {
            // Built-in Tauri v2 WebView2 multi-webview popup (explicit choice or no Chromium installed)
            let app_c = app.clone();
            let state_c = Arc::clone(&state);
            let res = tauri::async_runtime::spawn_blocking(move || {
                open_webview_popup_blocking(
                    &app_c,
                    &state_c,
                    action_id,
                    action_name,
                    tabs,
                    cursor,
                    pop_w,
                    pop_h,
                )
            })
            .await;

            if let Ok(Err(err)) = res {
                tracing::error!("built-in webview quick popup failed: {err}");
                for u in &urls {
                    let _ = platform::open_external_url_with_browser(
                        u,
                        &url_browser,
                        url_browser_path.as_deref(),
                    );
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn open_browser_app_popup_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
    exe_path: &std::path::Path,
    exe_name: &str,
    action_id: String,
    action_name: String,
    tabs: Vec<QuickPopupTabItem>,
    cursor: CursorPos,
    logical_w: u32,
    logical_h: u32,
) -> Result<(), String> {
    let monitors = platform::enumerate_monitor_work_areas();
    let is_multi = tabs.len() > 1;
    let (primary_placement, second_body, tiled) = if is_multi {
        compute_dual_quick_popup_positions(
            cursor,
            logical_w as i32,
            logical_h as i32,
            &monitors,
            BROWSER_BAR_LOGICAL_HEIGHT,
        )
    } else {
        let single = compute_quick_search_popup_position(
            cursor,
            logical_w as i32,
            logical_h as i32,
            &monitors,
            BROWSER_BAR_LOGICAL_HEIGHT,
        );
        (single, single.body, false)
    };

    let _bar_window = ensure_quick_popup_bar_blocking(app, state)?;
    #[cfg(windows)]
    let bar_hwnd = _bar_window.hwnd().ok().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(windows))]
    let bar_hwnd: isize = 0;

    let mut captured_hwnds: Vec<isize> = Vec::new();
    let mut known: HashSet<isize> = HashSet::new();

    // Launch primary URL
    let first_rect = ScreenRect {
        x: primary_placement.body.x,
        y: primary_placement.body.y,
        width: primary_placement.body.width,
        height: primary_placement.body.height,
    };
    let h0 = platform::spawn_and_capture_browser_app_popup(
        exe_path,
        exe_name,
        &tabs[0].url,
        first_rect,
        true,
        &known,
    )?;
    captured_hwnds.push(h0);
    known.insert(h0);

    // For ActionKind::UrlMulti (e.g. dual-ai-compare), open the 2nd engine too so nothing is silently skipped!
    if tabs.len() >= 2 {
        let second_rect = ScreenRect {
            x: second_body.x,
            y: second_body.y,
            width: second_body.width,
            height: second_body.height,
        };
        if let Ok(h1) = platform::spawn_and_capture_browser_app_popup(
            exe_path,
            exe_name,
            &tabs[1].url,
            second_rect,
            true,
            &known,
        ) {
            captured_hwnds.push(h1);
            known.insert(h1);
        }
        // Bring primary engine back to foreground after dual open
        platform::force_foreground_window(h0);
    }

    let now_ms = state.elapsed_ms();
    let payload = QuickPopupStatePayload {
        visible: true,
        engine: "browser_app".to_string(),
        action_id,
        action_name,
        current_url: tabs[0].url.clone(),
        tabs,
        active_index: 0,
        pinned: false,
        tiled,
    };

    let generation = {
        let mut rt = state
            .quick_popup
            .lock()
            .map_err(|_| "quick popup state lock poisoned".to_string())?;
        rt.generation = rt.generation.wrapping_add(1);
        rt.payload = payload.clone();
        rt.browser_hwnds = captured_hwnds.clone();
        rt.last_shown_ms = now_ms;
        rt.scale_pct = primary_placement.scale_pct;
        rt.generation
    };

    let bar_phys_h = primary_placement.top_bar.height.max(28);
    let (init_bar_x, init_bar_y, init_bar_w) =
        compute_docked_bar_rect(&captured_hwnds, tiled, bar_phys_h).unwrap_or((
            primary_placement.top_bar.x,
            primary_placement.top_bar.y,
            primary_placement.top_bar.width.max(240),
        ));
    let app_main = app.clone();
    let payload_for_emit = payload.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(bar) = app_main.get_webview_window(QUICK_POPUP_BAR_LABEL) {
            let _ = bar.set_size(PhysicalSize::new(
                init_bar_w.max(240) as u32,
                bar_phys_h as u32,
            ));
            let _ = bar.set_position(PhysicalPosition::new(init_bar_x, init_bar_y));
            let _ = bar.emit(EVENT_QUICK_POPUP_STATE, &payload_for_emit);
            let _ = bar.show();
            // Keep focus on the Chrome --app page itself so user can immediately scroll or type!
            platform::force_foreground_window(h0);
        }
    });

    let h1 = captured_hwnds.get(1).copied().unwrap_or(0);
    platform::set_escape_watch_targets(true, h0, h1, bar_hwnd, 0);

    // Start dedicated lightweight Win32 watcher for this popup generation (exits immediately when closed)
    let app_watch = app.clone();
    let state_watch = Arc::clone(state);
    let init_vis_rect = platform::get_window_visible_rect(h0).unwrap_or(first_rect);
    let initial_w = init_vis_rect.width;
    let initial_h = init_vis_rect.height;
    let _ = std::thread::Builder::new()
        .name(format!("omni-qpopup-watch-{generation}"))
        .spawn(move || {
            let opened_at = Instant::now();
            let mut last_rect = init_vis_rect;
            let mut pending_resize_at: Option<Instant> = None;
            let mut last_saved_w = initial_w;
            let mut last_saved_h = initial_h;
            let bar_hwnd_opt = (bar_hwnd != 0).then_some(bar_hwnd);

            loop {
                std::thread::sleep(Duration::from_millis(24));

                let (is_current, pinned, tracked, is_tiled) = match state_watch.quick_popup.lock() {
                    Ok(rt) => (
                        rt.generation == generation && rt.payload.visible,
                        rt.payload.pinned,
                        rt.browser_hwnds.clone(),
                        rt.payload.tiled,
                    ),
                    Err(_) => break,
                };
                if !is_current || tracked.is_empty() {
                    break;
                }

                // 1) Escape key dismissal (when unpinned)
                if platform::take_escape_triggered() && !pinned {
                    close_quick_popup_session(&app_watch, &state_watch, false);
                    break;
                }

                // 2) Check whether user manually closed the browser app window(s)
                let alive: Vec<isize> = tracked
                    .iter()
                    .copied()
                    .filter(|&h| platform::is_window_alive(h))
                    .collect();
                if alive.is_empty() {
                    close_quick_popup_session(&app_watch, &state_watch, false);
                    break;
                }

                // 3) Track window drag/resize using visible DWM frame to keep companion toolbar glued
                // with 0px overhang & persist resized dimensions accurately.
                let primary_h = alive[0];
                if let Some(cur) = platform::get_window_visible_rect(primary_h) {
                    if cur.width > 120 && cur.height > 120 && cur != last_rect {
                        let size_changed = (cur.width - last_saved_w).abs() > 6
                            || (cur.height - last_saved_h).abs() > 6;
                        if size_changed {
                            pending_resize_at = Some(Instant::now());
                        }
                        last_rect = cur;

                        if let Some((bar_x, bar_y, bar_w)) =
                            compute_docked_bar_rect(&alive, is_tiled, bar_phys_h)
                        {
                            let app_rebar = app_watch.clone();
                            let _ = app_watch.run_on_main_thread(move || {
                                if let Some(bar) =
                                    app_rebar.get_webview_window(QUICK_POPUP_BAR_LABEL)
                                {
                                    let _ = bar.set_position(PhysicalPosition::new(bar_x, bar_y));
                                    let _ = bar.set_size(PhysicalSize::new(
                                        bar_w.max(240) as u32,
                                        bar_phys_h as u32,
                                    ));
                                }
                            });
                        }
                    }
                }

                // Debounce saving resized dimensions to settings.json
                if let Some(ts) = pending_resize_at {
                    if ts.elapsed() >= Duration::from_millis(450) {
                        pending_resize_at = None;
                        last_saved_w = last_rect.width;
                        last_saved_h = last_rect.height;
                        let scale_pct = platform::get_dpi_scale_pct_at(
                            last_rect.x + last_rect.width / 2,
                            last_rect.y + last_rect.height / 2,
                        );
                        let scale = (scale_pct as f64 / 100.0).max(0.5);
                        let log_w = ((last_rect.width as f64) / scale).round() as u32;
                        let log_h = ((last_rect.height as f64) / scale).round() as u32;
                        persist_quick_popup_logical_size(&app_watch, &state_watch, log_w, log_h);
                    }
                }

                // 4) Blur auto-dismiss (after anti-flicker grace window, when unpinned)
                if !pinned
                    && opened_at.elapsed() >= Duration::from_millis(BROWSER_BLUR_GRACE_MS)
                    && !platform::is_foreground_in_popup_group(&alive, bar_hwnd_opt)
                {
                    if pending_resize_at.is_some() {
                        let scale_pct = platform::get_dpi_scale_pct_at(
                            last_rect.x + last_rect.width / 2,
                            last_rect.y + last_rect.height / 2,
                        );
                        let scale = (scale_pct as f64 / 100.0).max(0.5);
                        let log_w = ((last_rect.width as f64) / scale).round() as u32;
                        let log_h = ((last_rect.height as f64) / scale).round() as u32;
                        persist_quick_popup_logical_size(&app_watch, &state_watch, log_w, log_h);
                    }
                    close_quick_popup_session(&app_watch, &state_watch, false);
                    break;
                }
            }
        });

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn open_webview_popup_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
    action_id: String,
    action_name: String,
    tabs: Vec<QuickPopupTabItem>,
    cursor: CursorPos,
    logical_w: u32,
    logical_h: u32,
) -> Result<(), String> {
    let parsed_first =
        Url::parse(&tabs[0].url).map_err(|e| format!("无效小弹窗 URL ({}): {e}", tabs[0].url))?;
    let monitors = platform::enumerate_monitor_work_areas();
    let placement = compute_quick_search_popup_position(
        cursor,
        logical_w as i32,
        logical_h as i32,
        &monitors,
        0,
    );

    let existed = app.get_window(QUICK_POPUP_WEB_LABEL).is_some();
    let _window =
        ensure_quick_popup_webview_blocking(app, state, &parsed_first, logical_w, logical_h)?;

    #[cfg(windows)]
    let web_hwnd = _window.hwnd().ok().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(windows))]
    let web_hwnd: isize = 0;

    let now_ms = state.elapsed_ms();
    let payload = QuickPopupStatePayload {
        visible: true,
        engine: "webview".to_string(),
        action_id,
        action_name,
        current_url: tabs[0].url.clone(),
        tabs,
        active_index: 0,
        pinned: false,
        tiled: false,
    };

    let generation = {
        let mut rt = state
            .quick_popup
            .lock()
            .map_err(|_| "quick popup state lock poisoned".to_string())?;
        rt.generation = rt.generation.wrapping_add(1);
        rt.payload = payload.clone();
        rt.browser_hwnds.clear();
        rt.last_shown_ms = now_ms;
        rt.scale_pct = placement.scale_pct;
        rt.generation
    };

    let body = placement.body;
    let scale_pct = placement.scale_pct;
    let app_main = app.clone();
    let payload_emit = payload.clone();
    let nav_url = parsed_first.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_window(QUICK_POPUP_WEB_LABEL) {
            let _ = win.set_always_on_top(true);
            let _ = win.set_size(PhysicalSize::new(
                body.width.max(320) as u32,
                body.height.max(260) as u32,
            ));
            let _ = win.set_position(PhysicalPosition::new(body.x, body.y));
            layout_quick_popup_web_children(
                &app_main,
                body.width.max(320) as u32,
                body.height.max(260) as u32,
                scale_pct,
            );
            if existed {
                if let Some(content) = app_main.get_webview(QUICK_POPUP_WEB_CONTENT_LABEL) {
                    let _ = content.navigate(nav_url);
                }
            }
            let _ = app_main.emit_to(
                QUICK_POPUP_WEB_BAR_LABEL,
                EVENT_QUICK_POPUP_STATE,
                &payload_emit,
            );
            let _ = win.show();
            let _ = win.set_focus();
            #[cfg(windows)]
            if web_hwnd != 0 {
                platform::force_foreground_window(web_hwnd);
            }
            let (eff_w, eff_h) = win
                .inner_size()
                .map(|s| (s.width.max(320), s.height.max(260)))
                .unwrap_or((body.width.max(320) as u32, body.height.max(260) as u32));
            layout_quick_popup_web_children(&app_main, eff_w, eff_h, scale_pct);
        }
    });

    platform::set_escape_watch_targets(true, 0, 0, 0, web_hwnd);

    // Lightweight OS-level watcher for WebView2 mode:
    // - Handles Esc even when keyboard focus is inside the remote content webview;
    // - Handles blur auto-dismiss via Win32 GetForegroundWindow (immune to Tauri v2's cross-process
    //   multi-webview `add_LostFocus` race between toolbar and remote content webviews);
    // - On cold creation, re-emits toolbar state once after React finishes mounting.
    let app_watch = app.clone();
    let state_watch = Arc::clone(state);
    let cold_payload = (!existed).then_some(payload);
    let _ = std::thread::Builder::new()
        .name(format!("omni-wpopup-watch-{generation}"))
        .spawn(move || {
            let opened_at = Instant::now();
            let mut reemitted = cold_payload.is_none();
            let tracked = if web_hwnd != 0 {
                vec![web_hwnd]
            } else {
                Vec::new()
            };

            loop {
                std::thread::sleep(Duration::from_millis(25));
                let (is_current, pinned) = match state_watch.quick_popup.lock() {
                    Ok(rt) => (
                        rt.generation == generation && rt.payload.visible,
                        rt.payload.pinned,
                    ),
                    Err(_) => break,
                };
                if !is_current {
                    break;
                }
                if !reemitted && opened_at.elapsed() >= Duration::from_millis(180) {
                    reemitted = true;
                    if let Some(ref p) = cold_payload {
                        let _ = app_watch.emit_to(
                            QUICK_POPUP_WEB_BAR_LABEL,
                            EVENT_QUICK_POPUP_STATE,
                            p,
                        );
                    }
                }
                if platform::take_escape_triggered() && !pinned {
                    close_quick_popup_session(&app_watch, &state_watch, false);
                    break;
                }
                if !pinned
                    && !tracked.is_empty()
                    && opened_at.elapsed() >= Duration::from_millis(WEBVIEW_BLUR_GRACE_MS)
                    && !platform::is_foreground_in_popup_group(&tracked, None)
                {
                    close_quick_popup_session(&app_watch, &state_watch, false);
                    break;
                }
            }
        });

    Ok(())
}

pub fn set_quick_popup_pinned(app: &AppHandle, state: &Arc<AppState>, pinned: bool) -> bool {
    let (payload, hwnds, engine, primary_hwnd) = {
        let Ok(mut rt) = state.quick_popup.lock() else {
            return pinned;
        };
        rt.payload.pinned = pinned;
        let primary = rt.browser_hwnds.first().copied().unwrap_or(0);
        (
            rt.payload.clone(),
            rt.browser_hwnds.clone(),
            rt.payload.engine.clone(),
            primary,
        )
    };

    if engine == "browser_app" {
        for &h in &hwnds {
            platform::apply_window_bounds_and_topmost(h, None, true, false);
        }
        #[cfg(windows)]
        let bar_hwnd = app
            .get_webview_window(QUICK_POPUP_BAR_LABEL)
            .and_then(|w| w.hwnd().ok())
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        #[cfg(not(windows))]
        let bar_hwnd: isize = 0;

        let h0 = hwnds.first().copied().unwrap_or(0);
        let h1 = hwnds.get(1).copied().unwrap_or(0);
        platform::set_escape_watch_targets(!pinned, h0, h1, bar_hwnd, 0);
        if primary_hwnd != 0 {
            platform::force_foreground_window(primary_hwnd);
        }
    } else {
        #[cfg(windows)]
        let web_hwnd = app
            .get_window(QUICK_POPUP_WEB_LABEL)
            .and_then(|w| w.hwnd().ok())
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        #[cfg(not(windows))]
        let web_hwnd: isize = 0;
        platform::set_escape_watch_targets(!pinned, 0, 0, 0, web_hwnd);
    }

    emit_quick_popup_state(app, &payload);
    pinned
}

pub fn select_quick_popup_tab(
    app: &AppHandle,
    state: &Arc<AppState>,
    index: usize,
) -> Result<(), String> {
    let (payload, target_hwnd, engine, url_str) = {
        let mut rt = state
            .quick_popup
            .lock()
            .map_err(|_| "quick popup lock poisoned".to_string())?;
        if index >= rt.payload.tabs.len() {
            return Err("无效引擎标签索引".to_string());
        }
        rt.payload.active_index = index;
        rt.payload.current_url = rt.payload.tabs[index].url.clone();
        let h = rt.browser_hwnds.get(index).copied();
        (
            rt.payload.clone(),
            h,
            rt.payload.engine.clone(),
            rt.payload.tabs[index].url.clone(),
        )
    };

    if engine == "browser_app" {
        if let Some(h) = target_hwnd {
            if platform::is_window_alive(h) {
                platform::apply_window_bounds_and_topmost(h, None, true, true);
                platform::force_foreground_window(h);
            }
        }
    } else if let Ok(parsed) = Url::parse(&url_str) {
        let app_main = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(content) = app_main.get_webview(QUICK_POPUP_WEB_CONTENT_LABEL) {
                let _ = content.navigate(parsed);
            }
        });
    }

    emit_quick_popup_state(app, &payload);
    Ok(())
}

pub fn resolve_live_quick_popup_url(app: &AppHandle, state: &Arc<AppState>) -> String {
    let (engine, fallback) = state
        .quick_popup
        .lock()
        .map(|rt| (rt.payload.engine.clone(), rt.payload.current_url.clone()))
        .unwrap_or_else(|_| ("browser_app".into(), String::new()));

    if engine == "webview" {
        if let Some(content) = app.get_webview(QUICK_POPUP_WEB_CONTENT_LABEL) {
            if let Ok(live) = content.url() {
                return live.to_string();
            }
        }
    }
    fallback
}

pub fn promote_quick_popup_to_browser(
    app: &AppHandle,
    state: &Arc<AppState>,
    index: Option<usize>,
    all: bool,
) -> Result<(), String> {
    let (browser, custom) = state
        .settings
        .read()
        .map(|s| (s.url_browser.clone(), s.url_browser_path.clone()))
        .unwrap_or_else(|_| ("system".into(), None));

    let urls_to_open: Vec<String> = if all {
        state
            .quick_popup
            .lock()
            .map(|rt| rt.payload.tabs.iter().map(|t| t.url.clone()).collect())
            .unwrap_or_default()
    } else if let Some(idx) = index {
        let tab_url = state
            .quick_popup
            .lock()
            .ok()
            .and_then(|rt| rt.payload.tabs.get(idx).map(|t| t.url.clone()));
        let active_idx = state
            .quick_popup
            .lock()
            .map(|rt| rt.payload.active_index)
            .unwrap_or(0);
        if idx == active_idx {
            let live = resolve_live_quick_popup_url(app, state);
            if !live.is_empty() {
                vec![live]
            } else {
                tab_url.into_iter().collect()
            }
        } else {
            tab_url.into_iter().collect()
        }
    } else {
        let live = resolve_live_quick_popup_url(app, state);
        if live.is_empty() {
            Vec::new()
        } else {
            vec![live]
        }
    };

    close_quick_popup_session(app, state, false);

    for u in urls_to_open {
        platform::open_external_url_with_browser(&u, &browser, custom.as_deref())?;
    }
    Ok(())
}

pub fn navigate_quick_popup_webview(app: &AppHandle, op: &str) -> Result<(), String> {
    let js = match op {
        "back" => "window.history.back();",
        "forward" => "window.history.forward();",
        "reload" => "window.location.reload();",
        _ => return Err(format!("不支持的导航动作: {op}")),
    };
    let app_main = app.clone();
    let js_owned = js.to_string();
    let _ = app.run_on_main_thread(move || {
        if let Some(content) = app_main.get_webview(QUICK_POPUP_WEB_CONTENT_LABEL) {
            let _ = content.eval(&js_owned);
        }
    });
    Ok(())
}

// ============================================================================
// Tool Result Side Popup (OCR & QR anchored beside snipped ScreenRect)
// ============================================================================

fn ensure_tool_result_popup_blocking(
    app: &AppHandle,
    state: &Arc<AppState>,
    logical_w: u32,
    logical_h: u32,
) -> Result<tauri::WebviewWindow, String> {
    let _guard = state
        .tool_popup_window_lock
        .lock()
        .map_err(|_| "tool popup window lock poisoned".to_string())?;

    if let Some(existing) = app.get_webview_window(TOOL_RESULT_POPUP_LABEL) {
        return Ok(existing);
    }

    let init_script = "window.__OMNI_VIEW__ = \"tool-result\";";
    WebviewWindowBuilder::new(
        app,
        TOOL_RESULT_POPUP_LABEL,
        WebviewUrl::App(PathBuf::from("index.html?view=tool-result")),
    )
    .title("万能助手 · 工具速显浮窗")
    .inner_size(logical_w as f64, logical_h as f64)
    .min_inner_size(320.0, 220.0)
    .resizable(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(true)
    .visible(false)
    .focused(false)
    .initialization_script(init_script)
    .build()
    .map_err(|e| format!("创建工具结果浮窗失败: {e}"))
}

pub fn spawn_show_tool_result_popup(
    app: AppHandle,
    state: Arc<AppState>,
    payload: ToolResultPayload,
    anchor_rect: ScreenRect,
) {
    tauri::async_runtime::spawn(async move {
        let (log_w, log_h) = state
            .settings
            .read()
            .map(|s| clamp_ocr_popup_size(s.ocr_popup_width, s.ocr_popup_height))
            .unwrap_or((DEFAULT_OCR_POPUP_WIDTH, DEFAULT_OCR_POPUP_HEIGHT));

        let monitors = platform::enumerate_monitor_work_areas();
        let placement =
            compute_side_popup_for_rect(anchor_rect, log_w as i32, log_h as i32, &monitors, 12);
        let scale_pct = platform::get_dpi_scale_pct_at(
            placement.x + placement.width / 2,
            placement.y + placement.height / 2,
        );

        let app_build = app.clone();
        let state_build = Arc::clone(&state);
        let built = tauri::async_runtime::spawn_blocking(move || {
            ensure_tool_result_popup_blocking(&app_build, &state_build, log_w, log_h)
        })
        .await;

        let Ok(Ok(_win)) = built else {
            tracing::error!("failed to build tool-result-popup window");
            return;
        };

        let now_ms = state.elapsed_ms();
        if let Ok(mut rt) = state.tool_result.lock() {
            let mut stored = payload.clone();
            stored.set_pinned(false);
            rt.payload = Some(stored);
            rt.pinned = false;
            rt.visible = true;
            rt.last_shown_ms = now_ms;
            rt.scale_pct = scale_pct;
        }

        let app_main = app.clone();
        let mut emit_payload = payload;
        emit_payload.set_pinned(false);
        let _ = app.run_on_main_thread(move || {
            if let Some(win) = app_main.get_webview_window(TOOL_RESULT_POPUP_LABEL) {
                let _ = win.set_always_on_top(true);
                let _ = win.set_size(PhysicalSize::new(
                    placement.width.max(280) as u32,
                    placement.height.max(180) as u32,
                ));
                let _ = win.set_position(PhysicalPosition::new(placement.x, placement.y));
                let _ = win.emit(EVENT_TOOL_RESULT_OPEN, &emit_payload);
                let _ = win.show();
                force_focus_window(&win);
            }
        });
    });
}

pub fn hide_tool_result_popup(app: &AppHandle, state: &Arc<AppState>) {
    if let Ok(mut rt) = state.tool_result.lock() {
        rt.visible = false;
        rt.pinned = false;
        if let Some(ref mut p) = rt.payload {
            p.set_pinned(false);
        }
    }
    let app_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app_main.get_webview_window(TOOL_RESULT_POPUP_LABEL) {
            let _ = win.hide();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_readable_tab_titles_for_major_ai_and_search_urls() {
        assert_eq!(
            derive_tab_title_for_url("https://www.google.com/search?udm=50&q=rust", "x"),
            "Google AI"
        );
        assert_eq!(
            derive_tab_title_for_url("https://www.google.com/search?udm=14&q=rust", "x"),
            "Google 纯网页"
        );
        assert_eq!(
            derive_tab_title_for_url("https://www.perplexity.ai/search?q=rust", "x"),
            "Perplexity"
        );
        assert_eq!(
            derive_tab_title_for_url("https://chatgpt.com/?q=rust", "x"),
            "ChatGPT"
        );
        assert_eq!(
            derive_tab_title_for_url("https://claude.ai/new?q=rust", "x"),
            "Claude"
        );
        assert_eq!(
            derive_tab_title_for_url("https://grok.com/?q=rust", "x"),
            "Grok"
        );
    }
}
