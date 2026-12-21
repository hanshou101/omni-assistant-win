pub mod clipboard;
pub mod foreground;
pub mod mouse_hook;
pub mod ocr;
pub mod registry;
pub mod screen_capture;
pub mod shell_windows;
pub mod system_actions;
pub mod uia_probe;
pub mod webview_memory;

use crate::core::protocol::{ContextKind, ContextPayload, CursorPos, TriggerSource};
use crate::core::terminal::can_simulate_ctrl_c;
use crate::platform::CapturedContext;

/// Layered multimodal context capture pipeline on Windows:
/// 1) Foreground app + terminal SIGINT classification + cursor pixel & UIA ElementFromPoint rect
/// 2) Desktop / Explorer selected files via COM IShellWindows (SWC_DESKTOP = 8), zero clipboard touch
/// 3) Cross-app selected text via IUIAutomation TextPattern.GetSelection()
/// 4) If UIA text empty: check terminal blacklist (STRICTLY forbid simulated Ctrl+C on terminals!)
///    - Terminal: fallback to existing clipboard or mark empty with guardReason
///    - Non-terminal: safe GetClipboardSequenceNumber + CF_UNICODETEXT-only backup/restore Ctrl+C
pub fn capture_context_for_trigger(
    trigger: TriggerSource,
    cursor: CursorPos,
    extra_terminal_blacklist: &[String],
) -> CapturedContext {
    let (fg_hwnd, fg_app) = foreground::capture_foreground_app(extra_terminal_blacklist);
    let fg_class = fg_hwnd
        .map(foreground::get_window_class_name)
        .unwrap_or_default();

    let pixel_hex = foreground::sample_pixel_hex(cursor.x, cursor.y);
    let target_rect = uia_probe::probe_element_rect(cursor);

    // Layer 1: Desktop icon / Explorer selected files via COM IShellWindows (zero clipboard touch)
    if let Some(hwnd_raw) = fg_hwnd {
        if shell_windows::is_desktop_or_explorer_class(&fg_class) {
            let files = shell_windows::get_selected_files_for_window(hwnd_raw, &fg_class);
            if !files.is_empty() {
                let mut payload = ContextPayload::from_files(trigger, cursor, files);
                payload.foreground_app = fg_app;
                payload.pixel_hex = pixel_hex;
                payload.target_rect = target_rect;
                return CapturedContext {
                    payload,
                    foreground_hwnd: fg_hwnd,
                };
            }
        }
    }

    // Layer 2: Cross-app selected text via UI Automation TextPattern.GetSelection()
    if let Some(selected_text) = uia_probe::try_get_selected_text() {
        if !selected_text.trim().is_empty() {
            let mut payload = ContextPayload::from_text(trigger, cursor, selected_text);
            payload.foreground_app = fg_app;
            payload.pixel_hex = pixel_hex;
            payload.target_rect = target_rect;
            return CapturedContext {
                payload,
                foreground_hwnd: fg_hwnd,
            };
        }
    }

    // Layer 3: Terminal SIGINT protection gate BEFORE any simulated Ctrl+C
    let exe_name = fg_app.as_ref().map(|a| a.exe.clone()).unwrap_or_default();
    if !can_simulate_ctrl_c(&exe_name, extra_terminal_blacklist) {
        let mut payload = match clipboard::read_clipboard_unicode_text() {
            Some(existing) if !existing.trim().is_empty() => {
                ContextPayload::from_text(trigger, cursor, existing)
            }
            _ => ContextPayload::empty(trigger, cursor),
        };
        payload.foreground_app = fg_app;
        payload.pixel_hex = pixel_hex;
        payload.target_rect = target_rect;
        payload.terminal_guarded = Some(true);
        payload.guard_reason = Some(format!(
            "检测到终端窗口 ({exe_name})，已禁用模拟 Ctrl+C 防止发送 SIGINT；仅安全读取现有剪贴板"
        ));
        return CapturedContext {
            payload,
            foreground_hwnd: fg_hwnd,
        };
    }

    // Layer 4: Safe simulated Ctrl+C (GetClipboardSequenceNumber + CF_UNICODETEXT-only backup/restore)
    if let Some(copied) = clipboard::safe_copy_selected_text() {
        if !copied.trim().is_empty() {
            let mut payload = ContextPayload::from_text(trigger, cursor, copied);
            payload.foreground_app = fg_app;
            payload.pixel_hex = pixel_hex;
            payload.target_rect = target_rect;
            return CapturedContext {
                payload,
                foreground_hwnd: fg_hwnd,
            };
        }
    }

    // Layer 5: No text/files selected -> window/empty context with pre-probed pixelHex & targetRect
    let mut payload = ContextPayload::empty(trigger, cursor);
    if fg_app.is_some() {
        payload.kind = ContextKind::Window;
    }
    payload.foreground_app = fg_app;
    payload.pixel_hex = pixel_hex;
    payload.target_rect = target_rect;
    CapturedContext {
        payload,
        foreground_hwnd: fg_hwnd,
    }
}

/// Capture context for the global hotkey (`Alt+Q`) with 3-second clipboard auto-paste & multi-format detection.
pub fn capture_context_for_clipboard_hotkey(
    monitor: &clipboard::WinClipboardMonitor,
    window_sec: u64,
    extra_terminal_blacklist: &[String],
) -> CapturedContext {
    let cursor = foreground::get_cursor_pos();
    let (fg_hwnd, fg_app) = foreground::capture_foreground_app(extra_terminal_blacklist);
    let pixel_hex = foreground::sample_pixel_hex(cursor.x, cursor.y);
    let target_rect = uia_probe::probe_element_rect(cursor);

    let within_window = monitor
        .millis_since_last_change()
        .map(|ms| ms <= window_sec.saturating_mul(1000))
        .unwrap_or(false);

    // Within the 3-second post-copy window, prioritize clipboard auto-paste immediately;
    // outside the window, check UIA focused selection first and then fall back to multi-format clipboard.
    let mut payload = if !within_window {
        if let Some(selected_text) = uia_probe::try_get_selected_text() {
            ContextPayload::from_text(TriggerSource::HotkeyClipboard, cursor, selected_text)
        } else {
            payload_from_clipboard_snapshot(cursor)
        }
    } else {
        payload_from_clipboard_snapshot(cursor)
    };

    payload.foreground_app = fg_app;
    payload.pixel_hex = pixel_hex;
    payload.target_rect = target_rect;

    CapturedContext {
        payload,
        foreground_hwnd: fg_hwnd,
    }
}

fn payload_from_clipboard_snapshot(cursor: CursorPos) -> ContextPayload {
    match clipboard::read_clipboard_multiformat() {
        Some(clipboard::ClipboardSnapshot::Files(files)) => {
            ContextPayload::from_files(TriggerSource::HotkeyClipboard, cursor, files)
        }
        Some(clipboard::ClipboardSnapshot::Image(img)) => {
            ContextPayload::from_image(TriggerSource::HotkeyClipboard, cursor, img)
        }
        Some(clipboard::ClipboardSnapshot::Text(text)) => {
            ContextPayload::from_text(TriggerSource::HotkeyClipboard, cursor, text)
        }
        None => ContextPayload::empty(TriggerSource::HotkeyClipboard, cursor),
    }
}
