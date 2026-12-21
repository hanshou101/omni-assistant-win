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
/// 0) Safety guards: never self-probe OmniAssistant's own WebView2 window and never interfere with
///    UAC / security consent dialogs (consent.exe / CredentialUIBroker / elevated UIPI boundaries).
/// 1) Foreground app + terminal SIGINT classification + cursor pixel
/// 2) Desktop / Explorer selected files via COM IShellWindows (SWC_DESKTOP = 8), zero clipboard touch
/// 3) Cross-app selected text via bounded-timeout IUIAutomation TextPattern.GetSelection()
/// 4) If UIA text empty: check terminal blacklist (STRICTLY forbid simulated Ctrl+C on terminals!)
///    - Terminal or elevated window: fallback to existing clipboard safely
///    - Non-terminal: safe GetClipboardSequenceNumber + CF_UNICODETEXT-only backup/restore Ctrl+C
pub fn capture_context_for_trigger(
    trigger: TriggerSource,
    cursor: CursorPos,
    extra_terminal_blacklist: &[String],
) -> CapturedContext {
    let (fg_hwnd, fg_app) = foreground::capture_foreground_app(extra_terminal_blacklist);

    // Guard 1: Never run cross-thread UIA or simulated Ctrl+C against our own WebView2 process
    if let Some(ref app) = fg_app {
        if app.pid == std::process::id() {
            let mut payload = ContextPayload::empty(trigger, cursor);
            payload.foreground_app = fg_app;
            return CapturedContext {
                payload,
                foreground_hwnd: fg_hwnd,
                suppressed_by_uac: false,
                is_own_window: true,
            };
        }
    }

    // Guard 2: Detect UAC consent / security desktop / elevated UIPI foreground windows
    let exe_name = fg_app.as_ref().map(|a| a.exe.clone()).unwrap_or_default();
    let fg_pid = fg_app.as_ref().map(|a| a.pid).unwrap_or(0);
    let is_uac_dialog = matches!(
        exe_name.to_ascii_lowercase().as_str(),
        "consent.exe" | "credentialuibroker.exe" | "lockapp.exe" | "logonui.exe"
    );
    if is_uac_dialog {
        let mut payload = ContextPayload::empty(trigger, cursor);
        payload.foreground_app = fg_app;
        return CapturedContext {
            payload,
            foreground_hwnd: fg_hwnd,
            suppressed_by_uac: true,
            is_own_window: false,
        };
    }

    let is_elevated = fg_hwnd
        .map(|h| foreground::is_uac_or_elevated_foreground(h, &exe_name, fg_pid))
        .unwrap_or(false);

    let fg_class = fg_hwnd
        .map(foreground::get_window_class_name)
        .unwrap_or_default();

    let pixel_hex = foreground::sample_pixel_hex(cursor.x, cursor.y);

    // Layer 1: Desktop icon / Explorer selected files via COM IShellWindows (run BEFORE MTA UIA
    // so STA COM apartment never clashes with MTA on this worker thread).
    if let Some(hwnd_raw) = fg_hwnd {
        if shell_windows::is_desktop_or_explorer_class(&fg_class) {
            let files = shell_windows::get_selected_files_for_window(hwnd_raw, &fg_class);
            if !files.is_empty() {
                let mut payload = ContextPayload::from_files(trigger, cursor, files);
                payload.foreground_app = fg_app;
                payload.pixel_hex = pixel_hex;
                return CapturedContext {
                    payload,
                    foreground_hwnd: fg_hwnd,
                    suppressed_by_uac: false,
                    is_own_window: false,
                };
            }
        }
    }

    // Layer 2: Cross-app selected text via bounded-timeout UI Automation TextPattern.GetSelection()
    // (Skip on elevated windows where UIPI blocks access or may stall).
    if !is_elevated {
        if let Some(selected_text) = uia_probe::try_get_selected_text() {
            if !selected_text.trim().is_empty() {
                let mut payload = ContextPayload::from_text(trigger, cursor, selected_text);
                payload.foreground_app = fg_app;
                payload.pixel_hex = pixel_hex;
                return CapturedContext {
                    payload,
                    foreground_hwnd: fg_hwnd,
                    suppressed_by_uac: false,
                    is_own_window: false,
                };
            }
        }
    }

    // Layer 3: Terminal SIGINT protection gate & UIPI elevated window guard BEFORE any simulated Ctrl+C
    if !can_simulate_ctrl_c(&exe_name, extra_terminal_blacklist) || is_elevated {
        let mut payload = match clipboard::read_clipboard_unicode_text() {
            Some(existing) if !existing.trim().is_empty() => {
                ContextPayload::from_text(trigger, cursor, existing)
            }
            _ => ContextPayload::empty(trigger, cursor),
        };
        payload.foreground_app = fg_app;
        payload.pixel_hex = pixel_hex;
        if !can_simulate_ctrl_c(&exe_name, extra_terminal_blacklist) {
            payload.terminal_guarded = Some(true);
            payload.guard_reason = Some(format!(
                "检测到终端窗口 ({exe_name})，已禁用模拟 Ctrl+C 防止发送 SIGINT；仅安全读取现有剪贴板"
            ));
        }
        return CapturedContext {
            payload,
            foreground_hwnd: fg_hwnd,
            suppressed_by_uac: false,
            is_own_window: false,
        };
    }

    // Layer 4: Safe simulated Ctrl+C (GetClipboardSequenceNumber + CF_UNICODETEXT-only backup/restore)
    if let Some(copied) = clipboard::safe_copy_selected_text() {
        if !copied.trim().is_empty() {
            let mut payload = ContextPayload::from_text(trigger, cursor, copied);
            payload.foreground_app = fg_app;
            payload.pixel_hex = pixel_hex;
            return CapturedContext {
                payload,
                foreground_hwnd: fg_hwnd,
                suppressed_by_uac: false,
                is_own_window: false,
            };
        }
    }

    // Layer 5: No text/files selected -> window/empty context
    let mut payload = ContextPayload::empty(trigger, cursor);
    if fg_app.is_some() {
        payload.kind = ContextKind::Window;
    }
    payload.foreground_app = fg_app;
    payload.pixel_hex = pixel_hex;
    CapturedContext {
        payload,
        foreground_hwnd: fg_hwnd,
        suppressed_by_uac: false,
        is_own_window: false,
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
    let own = fg_app
        .as_ref()
        .map(|a| a.pid == std::process::id())
        .unwrap_or(false);
    let exe_name = fg_app.as_ref().map(|a| a.exe.clone()).unwrap_or_default();
    let is_uac = matches!(
        exe_name.to_ascii_lowercase().as_str(),
        "consent.exe" | "credentialuibroker.exe" | "lockapp.exe" | "logonui.exe"
    );
    if is_uac {
        let mut payload = ContextPayload::empty(TriggerSource::HotkeyClipboard, cursor);
        payload.foreground_app = fg_app;
        return CapturedContext {
            payload,
            foreground_hwnd: fg_hwnd,
            suppressed_by_uac: true,
            is_own_window: false,
        };
    }

    let pixel_hex = foreground::sample_pixel_hex(cursor.x, cursor.y);

    let within_window = monitor
        .millis_since_last_change()
        .map(|ms| ms <= window_sec.saturating_mul(1000))
        .unwrap_or(false);

    // Within the post-copy window, prioritize clipboard auto-paste immediately;
    // outside the window, check UIA focused selection first (unless foreground is own window)
    // and then fall back to multi-format clipboard.
    let mut payload = if !within_window && !own {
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

    CapturedContext {
        payload,
        foreground_hwnd: fg_hwnd,
        suppressed_by_uac: false,
        is_own_window: own,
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
