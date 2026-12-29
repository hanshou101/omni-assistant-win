pub mod clipboard;
pub mod foreground;
pub mod mouse_hook;
pub mod ocr;
pub mod quick_popup;
pub mod registry;
pub mod screen_capture;
pub mod shell_windows;
pub mod system_actions;
pub mod topmost_overlay;
pub mod uia_probe;
pub mod webview_memory;

use std::time::Duration;

use crate::core::protocol::{ContextKind, ContextPayload, CursorPos, TriggerSource};
use crate::core::selection::{
    normalize_captured_text, plan_selection_capture, resolve_selection_result,
    should_retry_cold_uia_probe, SelectionCapturePlan, UiaSelectionProbe,
    SAFE_COPY_MODIFIER_WAIT_HOTKEY_MS, SAFE_COPY_MODIFIER_WAIT_MOUSE_MS,
};
use crate::core::terminal::can_simulate_ctrl_c;
use crate::platform::CapturedContext;

struct SelectedTextCapture {
    text: Option<String>,
    terminal_blocked: bool,
}

/// Unified, cross-entry reliable selected-text capture pipeline shared by mouse triggers
/// (`capture_context_for_trigger`) and global clipboard hotkey (`capture_context_for_clipboard_hotkey`).
///
/// Key guarantees:
/// 1) Never simulates `Ctrl+C` on terminals (SIGINT protection) or elevated UIPI windows.
/// 2) Never trusts lossy Chromium/Electron UIA `GetSelection()` as an unconditional short-circuit
///    (which truncates across DOM `<p>/<ol>/<li>/<code>` boundaries, strips newlines, and omits
///    virtualized CodeMirror/Monaco lines); uses UIA as corroboration + CodeMirror empty-caret
///    guard + read-only-control fallback, while lossless multi-format `safe_copy_selected_text`
///    captures the 100% untruncated native selection and restores prior text/HTML/image/file clipboard.
fn capture_selected_text_reliable(
    exe_name: &str,
    fg_class: &str,
    is_elevated: bool,
    extra_terminal_blacklist: &[String],
    modifier_wait_ms: u64,
) -> SelectedTextCapture {
    let mut uia_probe = if is_elevated {
        UiaSelectionProbe::Unavailable
    } else {
        uia_probe::probe_selection()
    };

    if should_retry_cold_uia_probe(exe_name, is_elevated, &uia_probe) {
        std::thread::sleep(Duration::from_millis(90));
        uia_probe = uia_probe::probe_selection();
    }

    match plan_selection_capture(
        exe_name,
        fg_class,
        is_elevated,
        extra_terminal_blacklist,
        uia_probe,
    ) {
        SelectionCapturePlan::TerminalOrElevatedGuard { uia_fallback } => SelectedTextCapture {
            text: uia_fallback,
            terminal_blocked: !can_simulate_ctrl_c(exe_name, extra_terminal_blacklist),
        },
        SelectionCapturePlan::SkipCtrlC { uia_fallback } => SelectedTextCapture {
            text: uia_fallback,
            terminal_blocked: false,
        },
        SelectionCapturePlan::TrySafeCopyThenUiaFallback {
            timeout_ms,
            uia_fallback,
        } => {
            let copied =
                clipboard::safe_copy_selected_text_with_options(timeout_ms, modifier_wait_ms);
            let text = resolve_selection_result(copied, uia_fallback);
            SelectedTextCapture {
                text,
                terminal_blocked: false,
            }
        }
    }
}

/// Layered multimodal context capture pipeline on Windows:
/// 0) Safety guards: never self-probe OmniAssistant's own WebView2 window and never interfere with
///    UAC / security consent dialogs (consent.exe / CredentialUIBroker / elevated UIPI boundaries).
/// 1) Foreground app + terminal SIGINT classification + cursor pixel
/// 2) Desktop / Explorer selected files via COM IShellWindows (SWC_DESKTOP = 8), zero clipboard touch
/// 3) Unified reliable selected-text capture:
///    - Terminal / elevated: strictly forbids simulated Ctrl+C (UIA if non-elevated, else safe clipboard read)
///    - Line-copy editors (Obsidian Edit / VS Code) with confirmed empty Edit caret: skip Ctrl+C
///    - All other apps (Chrome / Edge / Obsidian / Notepad / Word): lossless multi-format safe Ctrl+C
///      with sanitized UIA fallback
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

    // Layer 2-4: Unified reliable selection capture (with terminal SIGINT & elevated UIPI hard gates)
    let capture = capture_selected_text_reliable(
        &exe_name,
        &fg_class,
        is_elevated,
        extra_terminal_blacklist,
        SAFE_COPY_MODIFIER_WAIT_MOUSE_MS,
    );

    if let Some(selected_text) = capture.text {
        let mut payload = ContextPayload::from_text(trigger, cursor, selected_text);
        payload.foreground_app = fg_app;
        payload.pixel_hex = pixel_hex;
        if capture.terminal_blocked {
            payload.terminal_guarded = Some(true);
            payload.guard_reason = Some(format!(
                "检测到终端窗口 ({exe_name})，已禁用模拟 Ctrl+C 防止发送 SIGINT；已通过 UIA 安全读取选区"
            ));
        }
        return CapturedContext {
            payload,
            foreground_hwnd: fg_hwnd,
            suppressed_by_uac: false,
            is_own_window: false,
        };
    }

    if capture.terminal_blocked || is_elevated {
        let mut payload = match clipboard::read_clipboard_unicode_text()
            .as_deref()
            .and_then(normalize_captured_text)
        {
            Some(existing) => ContextPayload::from_text(trigger, cursor, existing),
            None => ContextPayload::empty(trigger, cursor),
        };
        payload.foreground_app = fg_app;
        payload.pixel_hex = pixel_hex;
        if capture.terminal_blocked {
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
    let fg_pid = fg_app.as_ref().map(|a| a.pid).unwrap_or(0);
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

    let is_elevated = fg_hwnd
        .map(|h| foreground::is_uac_or_elevated_foreground(h, &exe_name, fg_pid))
        .unwrap_or(false);
    let fg_class = fg_hwnd
        .map(foreground::get_window_class_name)
        .unwrap_or_default();
    let pixel_hex = foreground::sample_pixel_hex(cursor.x, cursor.y);

    let within_window = monitor
        .millis_since_last_change()
        .map(|ms| ms <= window_sec.saturating_mul(1000))
        .unwrap_or(false);

    // Within the post-copy window, prioritize clipboard auto-paste immediately;
    // outside the window, run the same unified reliable selection pipeline (with elevated &
    // terminal SIGINT guards) and fall back to multi-format clipboard if nothing is selected.
    let mut payload = if !within_window && !own {
        let capture = capture_selected_text_reliable(
            &exe_name,
            &fg_class,
            is_elevated,
            extra_terminal_blacklist,
            SAFE_COPY_MODIFIER_WAIT_HOTKEY_MS,
        );
        if let Some(selected_text) = capture.text {
            let mut p =
                ContextPayload::from_text(TriggerSource::HotkeyClipboard, cursor, selected_text);
            if capture.terminal_blocked {
                p.terminal_guarded = Some(true);
                p.guard_reason = Some(format!(
                    "检测到终端窗口 ({exe_name})，已禁用模拟 Ctrl+C 防止发送 SIGINT；已通过 UIA 安全读取选区"
                ));
            }
            p
        } else {
            let mut p = payload_from_clipboard_snapshot(cursor);
            if capture.terminal_blocked {
                p.terminal_guarded = Some(true);
                p.guard_reason = Some(format!(
                    "检测到终端窗口 ({exe_name})，已禁用模拟 Ctrl+C 防止发送 SIGINT；仅安全读取现有剪贴板"
                ));
            }
            p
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
        Some(clipboard::ClipboardSnapshot::Text(text)) => match normalize_captured_text(&text) {
            Some(clean) => ContextPayload::from_text(TriggerSource::HotkeyClipboard, cursor, clean),
            None => ContextPayload::empty(TriggerSource::HotkeyClipboard, cursor),
        },
        None => ContextPayload::empty(TriggerSource::HotkeyClipboard, cursor),
    }
}
