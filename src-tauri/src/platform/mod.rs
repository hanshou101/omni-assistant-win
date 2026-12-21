use std::path::Path;

use crate::core::gesture::{GestureConfig, TriggerActivation};
use crate::core::positioning::MonitorWorkArea;
use crate::core::protocol::{ContextPayload, CursorPos, TriggerSource};
use crate::core::registry_spec::ContextMenuStatus;

#[cfg(windows)]
pub mod windows;

#[derive(Debug, Clone)]
pub struct CapturedContext {
    pub payload: ContextPayload,
    /// Raw native HWND of the foreground window captured prior to showing the panel.
    pub foreground_hwnd: Option<isize>,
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

pub fn start_mouse_hook<F>(config: GestureConfig, on_trigger: F) -> Result<MouseHookHandle, String>
where
    F: Fn(TriggerActivation) + Send + 'static,
{
    #[cfg(windows)]
    {
        let inner = windows::mouse_hook::WinMouseHook::start(config, on_trigger)?;
        Ok(MouseHookHandle { inner })
    }
    #[cfg(not(windows))]
    {
        let _ = (config, on_trigger);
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
    #[cfg(windows)]
    {
        windows::system_actions::open_external_url(url)
    }
    #[cfg(not(windows))]
    {
        let _ = url;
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
