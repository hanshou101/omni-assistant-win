use std::path::Path;

use crate::core::gesture::{GestureConfig, RadialHookEvent, RadialMoveUpdate, TriggerActivation};
use crate::core::ocr::OcrResultPayload;
use crate::core::positioning::MonitorWorkArea;
use crate::core::protocol::{ContextPayload, CursorPos, ScreenRect, TriggerSource};
use crate::core::registry_spec::ContextMenuStatus;
use crate::core::snip::SnapCandidateRect;
use crate::core::topmost::{TopmostVisualConfig, TopmostWindowInfo};

#[cfg(windows)]
pub mod windows;

#[derive(Debug, Clone)]
pub struct VirtualDesktopFrame {
    pub bounds: ScreenRect,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub wgc_supported: bool,
}

#[derive(Debug, Clone)]
pub struct CapturedContext {
    pub payload: ContextPayload,
    /// Raw native HWND of the foreground window captured prior to showing the panel.
    pub foreground_hwnd: Option<isize>,
    /// True when Windows UAC / security consent UI is active — caller must suppress showing panel.
    pub suppressed_by_uac: bool,
    /// True when the foreground window was OmniAssistant itself.
    pub is_own_window: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialLiveState {
    Active {
        scale_factor_pct: u32,
        latest_move: Option<RadialMoveUpdate>,
    },
    Inactive,
    Unsupported,
}

pub struct MouseHookHandle {
    #[cfg(windows)]
    inner: windows::mouse_hook::WinMouseHook,
    #[cfg(not(windows))]
    _marker: (),
}

impl MouseHookHandle {
    pub fn update_config(&self, config: GestureConfig) {
        #[cfg(windows)]
        self.inner.update_config(config);
        #[cfg(not(windows))]
        let _ = config;
    }

    pub fn set_panel_bounds(&self, visible: bool, rect: Option<ScreenRect>) {
        #[cfg(windows)]
        self.inner.set_panel_bounds(visible, rect);
        #[cfg(not(windows))]
        let _ = (visible, rect);
    }

    pub fn set_overlay_active(&self, active: bool) {
        #[cfg(windows)]
        self.inner.set_overlay_active(active);
        #[cfg(not(windows))]
        let _ = active;
    }

    pub fn cancel_radial(&self) {
        #[cfg(windows)]
        self.inner.cancel_radial();
    }

    pub fn radial_live_state(&self) -> RadialLiveState {
        #[cfg(windows)]
        {
            self.inner.radial_live_state()
        }
        #[cfg(not(windows))]
        {
            RadialLiveState::Unsupported
        }
    }

    pub fn is_raw_input_active(&self) -> bool {
        #[cfg(windows)]
        {
            self.inner.is_raw_input_active()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

pub struct ClipboardMonitorHandle {
    #[cfg(windows)]
    inner: windows::clipboard::WinClipboardMonitor,
    #[cfg(not(windows))]
    _marker: (),
}

impl ClipboardMonitorHandle {
    /// Milliseconds elapsed since the last OS clipboard change event, if known.
    pub fn millis_since_last_change(&self) -> Option<u64> {
        #[cfg(windows)]
        {
            self.inner.millis_since_last_change()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

pub fn start_mouse_hook<F, R, M, G>(
    config: GestureConfig,
    on_trigger: F,
    on_radial: R,
    on_radial_move: M,
    on_coexist_right_up: G,
) -> Result<MouseHookHandle, String>
where
    F: Fn(TriggerActivation) + Send + 'static,
    R: Fn(RadialHookEvent) + Send + 'static,
    M: Fn(RadialMoveUpdate) + Send + 'static,
    G: Fn() + Send + Sync + 'static,
{
    #[cfg(windows)]
    {
        let inner = windows::mouse_hook::WinMouseHook::start(
            config,
            on_trigger,
            on_radial,
            on_radial_move,
            on_coexist_right_up,
        )?;
        Ok(MouseHookHandle { inner })
    }
    #[cfg(not(windows))]
    {
        let _ = (
            config,
            on_trigger,
            on_radial,
            on_radial_move,
            on_coexist_right_up,
        );
        Ok(MouseHookHandle { _marker: () })
    }
}

pub fn start_clipboard_monitor() -> ClipboardMonitorHandle {
    #[cfg(windows)]
    {
        ClipboardMonitorHandle {
            inner: windows::clipboard::WinClipboardMonitor::start(),
        }
    }
    #[cfg(not(windows))]
    {
        ClipboardMonitorHandle { _marker: () }
    }
}

/// Capture full multimodal ContextPayload for a mouse trigger (`long_right_click` / `middle_click`).
pub fn capture_context_for_trigger(
    trigger: TriggerSource,
    cursor: CursorPos,
    extra_terminal_blacklist: &[String],
) -> CapturedContext {
    #[cfg(windows)]
    {
        windows::capture_context_for_trigger(trigger, cursor, extra_terminal_blacklist)
    }
    #[cfg(not(windows))]
    {
        let _ = extra_terminal_blacklist;
        CapturedContext {
            payload: ContextPayload::empty(trigger, cursor),
            foreground_hwnd: None,
            suppressed_by_uac: false,
            is_own_window: false,
        }
    }
}

/// Capture context for the global clipboard hotkey (e.g., Alt+Q with 3-second auto-paste window).
pub fn capture_context_for_clipboard_hotkey(
    monitor: &ClipboardMonitorHandle,
    window_sec: u64,
    extra_terminal_blacklist: &[String],
) -> CapturedContext {
    #[cfg(windows)]
    {
        windows::capture_context_for_clipboard_hotkey(
            &monitor.inner,
            window_sec,
            extra_terminal_blacklist,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (monitor, window_sec, extra_terminal_blacklist);
        CapturedContext {
            payload: ContextPayload::empty(TriggerSource::HotkeyClipboard, CursorPos::default()),
            foreground_hwnd: None,
            suppressed_by_uac: false,
            is_own_window: false,
        }
    }
}

pub fn get_cursor_pos() -> CursorPos {
    #[cfg(windows)]
    {
        windows::foreground::get_cursor_pos()
    }
    #[cfg(not(windows))]
    {
        CursorPos { x: 400, y: 300 }
    }
}

pub fn enumerate_monitor_work_areas() -> Vec<MonitorWorkArea> {
    #[cfg(windows)]
    {
        windows::foreground::enumerate_monitor_work_areas()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn restore_foreground_window(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        windows::foreground::restore_foreground_window(hwnd_raw);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
    }
}

pub fn force_foreground_window(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        windows::foreground::force_foreground_window(hwnd_raw);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
    }
}

pub fn is_right_button_physically_down() -> bool {
    #[cfg(windows)]
    {
        windows::foreground::is_right_button_physically_down()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn is_autohotkey_running() -> bool {
    #[cfg(windows)]
    {
        windows::foreground::is_autohotkey_running()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn is_process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        windows::foreground::is_process_alive(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

pub fn is_current_process_elevated() -> bool {
    #[cfg(windows)]
    {
        windows::foreground::is_current_process_elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn is_autohotkey_elevated_above_self() -> bool {
    #[cfg(windows)]
    {
        windows::foreground::is_autohotkey_elevated_above_self()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn relaunch_as_administrator(exe_path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::foreground::relaunch_as_administrator(exe_path)
    }
    #[cfg(not(windows))]
    {
        let _ = exe_path;
        Err("管理员权限重启仅在 Windows 平台可用".to_string())
    }
}

pub fn create_start_menu_shortcut(exe_path: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        windows::registry::create_start_menu_shortcut(exe_path)
    }
    #[cfg(not(windows))]
    {
        let _ = exe_path;
        Err("开始菜单快捷方式仅在 Windows 平台可用".to_string())
    }
}

pub fn start_menu_shortcut_exists() -> bool {
    #[cfg(windows)]
    {
        windows::registry::start_menu_shortcut_exists()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn check_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        windows::registry::check_autostart_enabled()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_autostart_enabled(exe_path: &str, enabled: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        windows::registry::set_autostart_enabled(exe_path, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = (exe_path, enabled);
        Err("开机自启动设置仅在 Windows 平台可用".to_string())
    }
}

pub fn is_window_topmost(hwnd_raw: isize) -> bool {
    #[cfg(windows)]
    {
        windows::foreground::is_window_topmost(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        false
    }
}

pub fn set_window_topmost(hwnd_raw: isize, topmost: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        windows::foreground::set_window_topmost(hwnd_raw, topmost)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, topmost);
        Err("窗口置顶仅在 Windows 平台可用".to_string())
    }
}

pub fn toggle_window_topmost(hwnd_raw: isize) -> Result<bool, String> {
    #[cfg(windows)]
    {
        windows::foreground::toggle_window_topmost(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        Err("窗口置顶仅在 Windows 平台可用".to_string())
    }
}

pub fn describe_window_info(hwnd_raw: isize, managed_by_us: bool) -> Option<TopmostWindowInfo> {
    #[cfg(windows)]
    {
        windows::foreground::describe_window_info(hwnd_raw, managed_by_us)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, managed_by_us);
        None
    }
}

pub fn enumerate_topmost_user_windows(
    managed_hwnds: &std::collections::HashSet<isize>,
) -> Vec<TopmostWindowInfo> {
    #[cfg(windows)]
    {
        windows::foreground::enumerate_topmost_user_windows(managed_hwnds)
    }
    #[cfg(not(windows))]
    {
        let _ = managed_hwnds;
        Vec::new()
    }
}

pub struct TopmostOverlayHandle {
    #[cfg(windows)]
    inner: windows::topmost_overlay::WinTopmostOverlay,
    #[cfg(not(windows))]
    _marker: (),
}

impl TopmostOverlayHandle {
    pub fn update_config(&self, config: TopmostVisualConfig) {
        #[cfg(windows)]
        self.inner.update_config(config);
        #[cfg(not(windows))]
        let _ = config;
    }

    pub fn mark_managed(&self, hwnd: isize, managed: bool) {
        #[cfg(windows)]
        self.inner.mark_managed(hwnd, managed);
        #[cfg(not(windows))]
        let _ = (hwnd, managed);
    }

    pub fn request_sync(&self) {
        #[cfg(windows)]
        self.inner.request_sync();
    }

    pub fn shutdown(&self) {
        #[cfg(windows)]
        self.inner.shutdown();
    }
}

pub fn start_topmost_overlay<U, I>(
    initial_config: TopmostVisualConfig,
    on_unpin_clicked: U,
    on_inventory_changed: I,
) -> Result<TopmostOverlayHandle, String>
where
    U: Fn(isize) + Send + Sync + 'static,
    I: Fn(Vec<TopmostWindowInfo>) + Send + Sync + 'static,
{
    #[cfg(windows)]
    {
        let inner = windows::topmost_overlay::WinTopmostOverlay::start(
            initial_config,
            on_unpin_clicked,
            on_inventory_changed,
        )?;
        Ok(TopmostOverlayHandle { inner })
    }
    #[cfg(not(windows))]
    {
        let _ = (initial_config, on_unpin_clicked, on_inventory_changed);
        Ok(TopmostOverlayHandle { _marker: () })
    }
}

pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::clipboard::write_clipboard_unicode_text(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Ok(())
    }
}

pub fn read_clipboard_text() -> Option<String> {
    #[cfg(windows)]
    {
        windows::clipboard::read_clipboard_unicode_text()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn clean_clipboard_to_plain_text() -> Result<String, String> {
    #[cfg(windows)]
    {
        windows::clipboard::clean_clipboard_to_plain_text()
    }
    #[cfg(not(windows))]
    {
        Err("剪贴板纯文本洗净仅在 Windows 平台可用".to_string())
    }
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    open_external_url_with_browser(url, "system", None)
}

pub fn open_external_url_with_browser(
    url: &str,
    browser: &str,
    custom_path: Option<&str>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::system_actions::open_external_url_with_browser(url, browser, custom_path)
    }
    #[cfg(not(windows))]
    {
        let _ = (url, browser, custom_path);
        Ok(())
    }
}

pub fn open_file_in_default_editor(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::system_actions::open_path_in_shell(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

pub fn open_terminal_in_dir(dir: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::system_actions::open_terminal_in_dir(dir)
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        Err("打开 Windows 终端仅在 Windows 平台可用".to_string())
    }
}

pub fn play_attention_alert_sound() {
    #[cfg(windows)]
    {
        windows::system_actions::play_attention_alert_sound();
    }
}

pub fn install_hkcu_context_menu(exe_path: &str) -> Result<ContextMenuStatus, String> {
    #[cfg(windows)]
    {
        windows::registry::install_hkcu_context_menu(exe_path)
    }
    #[cfg(not(windows))]
    {
        let _ = exe_path;
        Err("Windows 右键菜单注册表写入仅在 Windows 平台可用".to_string())
    }
}

pub fn uninstall_hkcu_context_menu() -> Result<ContextMenuStatus, String> {
    #[cfg(windows)]
    {
        windows::registry::uninstall_hkcu_context_menu()
    }
    #[cfg(not(windows))]
    {
        Err("Windows 右键菜单注册表卸载仅在 Windows 平台可用".to_string())
    }
}

pub fn check_hkcu_context_menu_status() -> ContextMenuStatus {
    #[cfg(windows)]
    {
        windows::registry::check_hkcu_context_menu_status()
    }
    #[cfg(not(windows))]
    {
        ContextMenuStatus {
            installed: false,
            installed_roots: Vec::new(),
            missing_roots: crate::core::registry_spec::HKCU_CONTEXT_MENU_ROOTS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

pub fn set_webview_memory_low(window: &tauri::WebviewWindow, low: bool) {
    #[cfg(windows)]
    {
        windows::webview_memory::set_webview_memory_low(window, low);
    }
    #[cfg(not(windows))]
    {
        let _ = (window, low);
    }
}

/// Run Win10/11 built-in offline OCR (`Windows.Media.Ocr`) on an RGBA8 image buffer.
pub fn run_native_ocr_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    preferred_lang: Option<&str>,
    source_label: &str,
) -> Result<OcrResultPayload, String> {
    #[cfg(windows)]
    {
        windows::ocr::run_winrt_ocr_rgba(width, height, rgba, preferred_lang, source_label)
    }
    #[cfg(not(windows))]
    {
        let _ = (width, height, rgba, preferred_lang, source_label);
        Err("Windows.Media.Ocr 原生离线识字仅在 Windows 10/11 平台可用".to_string())
    }
}

/// Capture the multi-monitor virtual desktop frame via Win32 GDI `BitBlt` (`SRCCOPY | CAPTUREBLT`).
pub fn capture_virtual_desktop() -> Result<VirtualDesktopFrame, String> {
    #[cfg(windows)]
    {
        let cap = windows::screen_capture::capture_virtual_desktop()?;
        Ok(VirtualDesktopFrame {
            bounds: cap.bounds,
            width: cap.width,
            height: cap.height,
            rgba: cap.rgba,
            wgc_supported: cap.wgc_supported,
        })
    }
    #[cfg(not(windows))]
    {
        Err("多屏虚拟桌面截屏仅在 Windows 平台可用".to_string())
    }
}

/// Collect UIA element rects (`IUIAutomation::ElementFromPoint` + foreground subtree)
/// and visible top-level Z-order window rects prior to showing the full-screen snip overlay.
pub fn collect_snip_snap_candidates(
    foreground_hwnd: Option<isize>,
    cursor: CursorPos,
) -> (Vec<SnapCandidateRect>, Vec<SnapCandidateRect>) {
    #[cfg(windows)]
    {
        let own_pid = std::process::id();
        let uia_rects = windows::uia_probe::collect_uia_snap_rects(foreground_hwnd, cursor, 220);
        let win_rects = windows::screen_capture::enumerate_visible_window_rects(own_pid);
        (uia_rects, win_rects)
    }
    #[cfg(not(windows))]
    {
        let _ = (foreground_hwnd, cursor);
        (Vec::new(), Vec::new())
    }
}

/// Direct `IUIAutomation::ElementFromPoint` probe at virtual screen coordinates `(x, y)`.
pub fn probe_uia_rect_at(cursor: CursorPos) -> Option<ScreenRect> {
    #[cfg(windows)]
    {
        windows::uia_probe::probe_element_rect(cursor)
    }
    #[cfg(not(windows))]
    {
        let _ = cursor;
        None
    }
}

/// Read live RGBA8 bitmap from OS clipboard (`CF_DIBV5` / `CF_DIB`).
pub fn read_clipboard_image_rgba() -> Option<(u32, u32, Vec<u8>)> {
    #[cfg(windows)]
    {
        windows::clipboard::read_clipboard_image_rgba()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Write an RGBA8 image into the OS clipboard as a standard 32bpp `CF_DIB` bitmap.
pub fn write_clipboard_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::clipboard::write_clipboard_dib_image(width, height, rgba)
    }
    #[cfg(not(windows))]
    {
        let _ = (width, height, rgba);
        Ok(())
    }
}

pub fn resolve_chromium_popup_browser(
    preferred_browser: &str,
    custom_path: Option<&str>,
) -> Option<(std::path::PathBuf, String)> {
    #[cfg(windows)]
    {
        windows::quick_popup::resolve_chromium_popup_browser(preferred_browser, custom_path)
    }
    #[cfg(not(windows))]
    {
        let _ = (preferred_browser, custom_path);
        None
    }
}

pub fn spawn_and_capture_browser_app_popup(
    browser_exe: &Path,
    exe_name_lower: &str,
    url: &str,
    rect: ScreenRect,
    topmost: bool,
    extra_known_hwnds: &std::collections::HashSet<isize>,
) -> Result<isize, String> {
    #[cfg(windows)]
    {
        windows::quick_popup::spawn_and_capture_browser_app_popup(
            browser_exe,
            exe_name_lower,
            url,
            rect,
            topmost,
            extra_known_hwnds,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (
            browser_exe,
            exe_name_lower,
            url,
            rect,
            topmost,
            extra_known_hwnds,
        );
        Err("浏览器应用小弹窗仅在 Windows 平台可用".to_string())
    }
}

pub fn is_window_alive(hwnd_raw: isize) -> bool {
    #[cfg(windows)]
    {
        windows::quick_popup::is_window_alive(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        false
    }
}

pub fn get_window_rect(hwnd_raw: isize) -> Option<ScreenRect> {
    #[cfg(windows)]
    {
        windows::quick_popup::get_window_rect(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        None
    }
}

pub fn get_window_visible_rect(hwnd_raw: isize) -> Option<ScreenRect> {
    #[cfg(windows)]
    {
        windows::quick_popup::get_window_visible_rect(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        None
    }
}

pub fn apply_window_bounds_and_topmost(
    hwnd_raw: isize,
    rect: Option<ScreenRect>,
    topmost: bool,
    activate: bool,
) {
    #[cfg(windows)]
    {
        windows::quick_popup::apply_window_bounds_and_topmost(hwnd_raw, rect, topmost, activate);
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, rect, topmost, activate);
    }
}

pub fn close_window_gracefully(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        windows::quick_popup::close_window_gracefully(hwnd_raw);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
    }
}

pub fn is_foreground_in_popup_group(tracked_hwnds: &[isize], bar_hwnd: Option<isize>) -> bool {
    #[cfg(windows)]
    {
        windows::quick_popup::is_foreground_in_popup_group(tracked_hwnds, bar_hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = (tracked_hwnds, bar_hwnd);
        true
    }
}

pub fn set_escape_watch_targets(
    enabled: bool,
    h0: isize,
    h1: isize,
    bar_hwnd: isize,
    web_hwnd: isize,
) {
    #[cfg(windows)]
    {
        windows::quick_popup::set_escape_watch_targets(enabled, h0, h1, bar_hwnd, web_hwnd);
    }
    #[cfg(not(windows))]
    {
        let _ = (enabled, h0, h1, bar_hwnd, web_hwnd);
    }
}

pub fn take_escape_triggered() -> bool {
    #[cfg(windows)]
    {
        windows::quick_popup::take_escape_triggered()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn get_dpi_scale_pct_at(x: i32, y: i32) -> u32 {
    #[cfg(windows)]
    {
        windows::foreground::get_dpi_scale_pct_at(x, y)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        100
    }
}
