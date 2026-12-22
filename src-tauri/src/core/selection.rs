use crate::core::terminal::{can_simulate_ctrl_c, normalize_exe_name};

/// Editors whose default `Ctrl+C` copies the entire current line when the selection is empty
/// (`emptySelectionClipboard` in CodeMirror 6 / Monaco / JetBrains / Sublime / Visual Studio).
/// When UIA confirms an active Edit control has a collapsed (empty) selection in one of these apps,
/// we MUST skip simulated `Ctrl+C` so invoking OmniAssistant on a caret never falsely grabs a line.
pub const DEFAULT_LINE_COPY_EDITORS: &[&str] = &[
    "obsidian.exe",
    "code.exe",
    "code - insiders.exe",
    "cursor.exe",
    "windsurf.exe",
    "trae.exe",
    "antigravity.exe",
    "sublime_text.exe",
    "devenv.exe",
    "idea64.exe",
    "webstorm64.exe",
    "pycharm64.exe",
    "goland64.exe",
    "clion64.exe",
    "rider64.exe",
    "datagrip64.exe",
    "phpstorm64.exe",
    "rubymine64.exe",
    "studio64.exe",
];

/// Windows desktop / taskbar shell window classes that never host selectable document text.
/// Skipping simulated `Ctrl+C` here avoids pointless clipboard wait when triggering from the tray
/// or clicking empty desktop space.
pub const NON_SELECTABLE_SHELL_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TaskListThumbnailWnd",
    "Progman",
    "WorkerW",
];

/// Registered Windows clipboard format names (case-insensitive) that are guaranteed HGLOBAL byte
/// buffers safe to snapshot and restore losslessly without invoking Office OLE delayed rendering.
pub const SAFE_REGISTERED_CLIPBOARD_FORMATS: &[&str] = &[
    "html format",
    "rich text format",
    "png",
    "image/png",
    "jfif",
    "gif",
    "preferred dropeffect",
    "chromium internal source url",
    "chromium internal source rfh token",
];

/// Wall-clock deadline (ms) for simulated `Ctrl+C` when UIA already confirmed a non-empty selection
/// (gives multi-thousand-word documents generous serialization headroom while fast copies finish in 15-40ms).
pub const SAFE_COPY_TIMEOUT_CONFIRMED_SELECTION_MS: u64 = 280;

/// Wall-clock deadline (ms) for simulated `Ctrl+C` when UIA could not confirm selection state
/// (fast on real selections ~15-40ms; snappy exit on empty browser space).
pub const SAFE_COPY_TIMEOUT_DEFAULT_MS: u64 = 160;

/// Max wait (ms) for conflicting keyboard modifiers (`Alt`/`Shift`/`Win`/`Ctrl`) to release on mouse triggers.
pub const SAFE_COPY_MODIFIER_WAIT_MOUSE_MS: u64 = 80;

/// Max wait (ms) for conflicting keyboard modifiers to release on keyboard triggers (e.g. `Alt+Q`).
pub const SAFE_COPY_MODIFIER_WAIT_HOTKEY_MS: u64 = 260;

/// Outcome of probing Windows UI Automation `TextPattern` before deciding how to extract selected text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiaSelectionProbe {
    /// UIA observed non-empty selected text. Note: in Chromium / Electron / WebView2 this text may
    /// still be truncated at DOM block/list boundaries, missing paragraph newlines, or missing
    /// virtualized lines, so it MUST NOT short-circuit past `safe_copy_selected_text` on non-terminals.
    NonEmpty { text: String, is_edit_control: bool },
    /// UIA observed an active materialized `TextPattern` (`DocumentRange` is non-empty) whose
    /// `GetSelection()` range is collapsed (0 characters selected).
    ConfirmedEmpty { is_edit_control: bool },
    /// UIA could not determine selection state (no `TextPattern`, cold/lazy AXTree, timeout, or elevated UIPI).
    Unavailable,
}

/// Deterministic capture plan decided from foreground process, window class, elevation, and UIA probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionCapturePlan {
    /// Terminal process or elevated UIPI window: STRICTLY forbid simulated `Ctrl+C` (prevents SIGINT).
    TerminalOrElevatedGuard { uia_fallback: Option<String> },
    /// Non-selectable shell window or confirmed empty caret in a line-copy editor (Obsidian Edit / VS Code):
    /// skip simulated `Ctrl+C` so no stray line is copied and no wait is incurred.
    SkipCtrlC { uia_fallback: Option<String> },
    /// Standard reliable path: run lossless multi-format simulated `Ctrl+C` first so Chrome / Edge /
    /// Electron / Obsidian / Office / native apps return 100% untruncated, newline-preserving text,
    /// falling back to sanitized UIA text ONLY if `Ctrl+C` did not modify the clipboard.
    TrySafeCopyThenUiaFallback {
        timeout_ms: u64,
        uia_fallback: Option<String>,
    },
}

pub fn is_line_copy_on_empty_selection_app(exe_or_path: &str) -> bool {
    let normalized = normalize_exe_name(exe_or_path);
    if normalized.is_empty() {
        return false;
    }
    DEFAULT_LINE_COPY_EDITORS
        .iter()
        .any(|item| *item == normalized)
}

pub fn is_non_selectable_shell_class(class_name: &str) -> bool {
    let trimmed = class_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    NON_SELECTABLE_SHELL_CLASSES
        .iter()
        .any(|cls| cls.eq_ignore_ascii_case(trimmed))
}

pub fn is_safe_registered_clipboard_format_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    SAFE_REGISTERED_CLIPBOARD_FORMATS
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(trimmed))
}

/// When a line-copy editor (Obsidian / VS Code) was freshly launched without an active AXTree,
/// the very first UIA query wakes Chromium's accessibility tree asynchronously and returns `Unavailable`.
/// Performing one brief retry lets UIA report `ConfirmedEmpty` before deciding whether to run `Ctrl+C`.
pub fn should_retry_cold_uia_probe(
    exe_or_path: &str,
    is_elevated: bool,
    probe: &UiaSelectionProbe,
) -> bool {
    !is_elevated
        && is_line_copy_on_empty_selection_app(exe_or_path)
        && matches!(probe, UiaSelectionProbe::Unavailable)
}

/// Normalize CRLF / stray CR line endings to `\n` so char counts and quoted text stay 100% identical
/// across the ContextBanner, AskComposePanel preview, and HTML `<textarea>` quote editor.
pub fn normalize_captured_text(raw: &str) -> Option<String> {
    if raw.trim().is_empty() {
        return None;
    }
    let normalized = if raw.contains('\r') {
        raw.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        raw.to_string()
    };
    if normalized.trim().is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// Sanitize UIA fallback text by stripping embedded-object replacement placeholders (`U+FFFC`) and
/// CodeMirror zero-width space artifacts (`U+200B`) before normalizing line endings.
pub fn sanitize_uia_fallback_text(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let cleaned: String = raw
        .chars()
        .filter(|&c| c != '\u{FFFC}' && c != '\u{200B}')
        .collect();
    normalize_captured_text(&cleaned)
}

/// Pure selection-capture strategy planner shared by ALL Windows trigger entry points
/// (`capture_context_for_trigger` and `capture_context_for_clipboard_hotkey`).
pub fn plan_selection_capture(
    exe_name: &str,
    window_class: &str,
    is_elevated: bool,
    extra_terminal_blacklist: &[String],
    uia_probe: UiaSelectionProbe,
) -> SelectionCapturePlan {
    let uia_fallback = match &uia_probe {
        UiaSelectionProbe::NonEmpty { text, .. } => sanitize_uia_fallback_text(text),
        _ => None,
    };

    // Gate 1: Terminal SIGINT hard block & UIPI elevated window guard — NEVER simulate Ctrl+C.
    if !can_simulate_ctrl_c(exe_name, extra_terminal_blacklist) || is_elevated {
        return SelectionCapturePlan::TerminalOrElevatedGuard {
            uia_fallback: if is_elevated { None } else { uia_fallback },
        };
    }

    // Gate 2: Taskbar / Desktop shell windows never host text selections.
    if is_non_selectable_shell_class(window_class) {
        return SelectionCapturePlan::SkipCtrlC { uia_fallback: None };
    }

    // Gate 3: Confirmed empty caret inside an Edit control of a line-copy-on-empty-selection editor
    // (e.g. Obsidian CodeMirror 6 Edit mode, VS Code Monaco) -> skip Ctrl+C to prevent copying whole line.
    if is_line_copy_on_empty_selection_app(exe_name)
        && matches!(
            uia_probe,
            UiaSelectionProbe::ConfirmedEmpty {
                is_edit_control: true
            }
        )
    {
        return SelectionCapturePlan::SkipCtrlC { uia_fallback: None };
    }

    // Standard reliable capture path: prefer native safe Ctrl+C (captures full cross-paragraph /
    // cross-list / inline-code / virtualized selections with exact newlines) and fall back to
    // sanitized UIA text only when the target app does not respond to Ctrl+C.
    let timeout_ms = if uia_fallback.is_some() {
        SAFE_COPY_TIMEOUT_CONFIRMED_SELECTION_MS
    } else {
        SAFE_COPY_TIMEOUT_DEFAULT_MS
    };

    SelectionCapturePlan::TrySafeCopyThenUiaFallback {
        timeout_ms,
        uia_fallback,
    }
}

/// Resolve the final selected text from `safe_copy_selected_text` (`copied`) and optional `uia_fallback`.
/// Always prefers `copied` when non-empty because native copy preserves full DOM cross-block selections
/// and paragraph/list newlines, whereas Chromium UIA may truncate or flatten newlines (and sometimes
/// inject synthetic list markers like `"1. "` / `"◦ "` that inflate char count while losing newlines).
pub fn resolve_selection_result(
    copied: Option<String>,
    uia_fallback: Option<String>,
) -> Option<String> {
    if let Some(c) = copied.as_deref().and_then(normalize_captured_text) {
        return Some(c);
    }
    uia_fallback.as_deref().and_then(sanitize_uia_fallback_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn chrome_truncated_uia_does_not_short_circuit_and_uses_confirmed_timeout() {
        let truncated_uia = UiaSelectionProbe::NonEmpty {
            text: "我已同步确认并处理好两件事：".to_string(),
            is_edit_control: false,
        };
        let plan = plan_selection_capture(
            "chrome.exe",
            "Chrome_WidgetWin_1",
            false,
            &[],
            truncated_uia,
        );
        assert_eq!(
            plan,
            SelectionCapturePlan::TrySafeCopyThenUiaFallback {
                timeout_ms: SAFE_COPY_TIMEOUT_CONFIRMED_SELECTION_MS,
                uia_fallback: Some("我已同步确认并处理好两件事：".to_string()),
            }
        );

        let full_copied = Some(
            "我已同步确认并处理好两件事：\r\n\r\n后续Chat 建单规则\r\n以后默认 in_progress。"
                .to_string(),
        );
        let resolved = resolve_selection_result(
            full_copied,
            Some("我已同步确认并处理好两件事：".to_string()),
        );
        assert_eq!(
            resolved.as_deref(),
            Some("我已同步确认并处理好两件事：\n\n后续Chat 建单规则\n以后默认 in_progress。")
        );
    }

    #[test]
    fn chrome_confirmed_empty_still_allows_safe_copy_for_iframe_and_cold_sync() {
        // Empirical Win10 Chrome 138 finding: DocumentRange can report non-empty while GetSelection
        // lags on JS/iframe selections, and Chrome does not modify clipboard on truly empty Ctrl+C.
        let plan = plan_selection_capture(
            "chrome.exe",
            "Chrome_WidgetWin_1",
            false,
            &[],
            UiaSelectionProbe::ConfirmedEmpty {
                is_edit_control: false,
            },
        );
        assert_eq!(
            plan,
            SelectionCapturePlan::TrySafeCopyThenUiaFallback {
                timeout_ms: SAFE_COPY_TIMEOUT_DEFAULT_MS,
                uia_fallback: None,
            }
        );
    }

    #[test]
    fn obsidian_edit_mode_confirmed_empty_skips_ctrl_c_to_prevent_line_copy() {
        let plan = plan_selection_capture(
            "Obsidian.exe",
            "Chrome_WidgetWin_1",
            false,
            &[],
            UiaSelectionProbe::ConfirmedEmpty {
                is_edit_control: true,
            },
        );
        assert_eq!(plan, SelectionCapturePlan::SkipCtrlC { uia_fallback: None });
    }

    #[test]
    fn obsidian_edit_mode_non_empty_runs_safe_copy_for_clean_full_selection() {
        let plan = plan_selection_capture(
            "Obsidian.exe",
            "Chrome_WidgetWin_1",
            false,
            &[],
            UiaSelectionProbe::NonEmpty {
                text: "第一段\u{200B}\n第二段".to_string(),
                is_edit_control: true,
            },
        );
        assert_eq!(
            plan,
            SelectionCapturePlan::TrySafeCopyThenUiaFallback {
                timeout_ms: SAFE_COPY_TIMEOUT_CONFIRMED_SELECTION_MS,
                uia_fallback: Some("第一段\n第二段".to_string()),
            }
        );
    }

    #[test]
    fn obsidian_reading_mode_document_confirmed_empty_still_allows_safe_copy() {
        let plan = plan_selection_capture(
            "Obsidian.exe",
            "Chrome_WidgetWin_1",
            false,
            &[],
            UiaSelectionProbe::ConfirmedEmpty {
                is_edit_control: false,
            },
        );
        assert_eq!(
            plan,
            SelectionCapturePlan::TrySafeCopyThenUiaFallback {
                timeout_ms: SAFE_COPY_TIMEOUT_DEFAULT_MS,
                uia_fallback: None,
            }
        );
    }

    #[test]
    fn terminals_and_elevated_windows_never_allow_simulated_ctrl_c() {
        for exe in [
            "wt.exe",
            "WindowsTerminal.exe",
            "powershell.exe",
            "pwsh.exe",
            "cmd.exe",
        ] {
            let plan = plan_selection_capture(
                exe,
                "CASCADIA_HOSTING_WINDOW_CLASS",
                false,
                &[],
                UiaSelectionProbe::NonEmpty {
                    text: "cargo test".to_string(),
                    is_edit_control: false,
                },
            );
            assert_eq!(
                plan,
                SelectionCapturePlan::TerminalOrElevatedGuard {
                    uia_fallback: Some("cargo test".to_string()),
                },
                "terminal {exe} must never plan simulated Ctrl+C"
            );
        }

        // Elevated Chrome must also block Ctrl+C AND never return stale UIA
        let elevated_plan = plan_selection_capture(
            "chrome.exe",
            "Chrome_WidgetWin_1",
            true,
            &[],
            UiaSelectionProbe::Unavailable,
        );
        assert_eq!(
            elevated_plan,
            SelectionCapturePlan::TerminalOrElevatedGuard { uia_fallback: None }
        );
    }

    #[test]
    fn shell_taskbar_and_desktop_windows_skip_ctrl_c() {
        for cls in NON_SELECTABLE_SHELL_CLASSES {
            let plan = plan_selection_capture(
                "explorer.exe",
                cls,
                false,
                &[],
                UiaSelectionProbe::Unavailable,
            );
            assert_eq!(
                plan,
                SelectionCapturePlan::SkipCtrlC { uia_fallback: None },
                "shell class {cls} should skip Ctrl+C"
            );
        }
    }

    #[test]
    fn resolve_prefers_copied_even_when_uia_had_extra_synthetic_markers() {
        // Real Win10 Chrome 138 case: UIA injected `"1. "` and `"◦ "` (150 chars, 0 newlines)
        // while Ctrl+C captured exact 149 chars with `\r\n\r\n` paragraph breaks.
        let uia_flat = Some("我已同步确认并处理好两件事: 1. 后续Chat ◦ 以后".to_string());
        let copied = Some("我已同步确认并处理好两件事:\r\n\r\n后续Chat\r\n以后".to_string());
        assert_eq!(
            resolve_selection_result(copied, uia_flat).as_deref(),
            Some("我已同步确认并处理好两件事:\n\n后续Chat\n以后")
        );
    }

    #[test]
    fn resolve_falls_back_to_sanitized_uia_when_ctrl_c_returns_none() {
        let uia = Some("只读控件文本\u{FFFC}\r\n第二行\u{200B}".to_string());
        assert_eq!(
            resolve_selection_result(None, uia).as_deref(),
            Some("只读控件文本\n第二行")
        );
    }

    #[test]
    fn clipboard_format_allowlist_permits_rich_media_and_blocks_office_ole() {
        for safe in [
            "HTML Format",
            "html format",
            "Rich Text Format",
            "PNG",
            "image/png",
            "JFIF",
            "GIF",
            "Preferred DropEffect",
        ] {
            assert!(
                is_safe_registered_clipboard_format_name(safe),
                "{safe} should be allowed for lossless backup/restore"
            );
        }

        for unsafe_ole in [
            "DataObject",
            "Ole Private Data",
            "Embed Source",
            "Object Descriptor",
            "Link Source",
            "Native",
            "Biff12",
            "XML Spreadsheet",
            "",
        ] {
            assert!(
                !is_safe_registered_clipboard_format_name(unsafe_ole),
                "{unsafe_ole} must NOT be touched by backup/restore"
            );
        }
    }

    #[test]
    fn cold_uia_retry_applies_only_to_non_elevated_line_copy_editors() {
        assert!(should_retry_cold_uia_probe(
            "Obsidian.exe",
            false,
            &UiaSelectionProbe::Unavailable
        ));
        assert!(should_retry_cold_uia_probe(
            r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\Code.exe",
            false,
            &UiaSelectionProbe::Unavailable
        ));
        assert!(!should_retry_cold_uia_probe(
            "Obsidian.exe",
            true,
            &UiaSelectionProbe::Unavailable
        ));
        assert!(!should_retry_cold_uia_probe(
            "chrome.exe",
            false,
            &UiaSelectionProbe::Unavailable
        ));
        assert!(!should_retry_cold_uia_probe(
            "Obsidian.exe",
            false,
            &UiaSelectionProbe::ConfirmedEmpty {
                is_edit_control: true
            }
        ));
    }

    proptest! {
        #[test]
        fn normalize_captured_text_eliminates_all_cr_characters(s in "[\\PC\\r\\n]{1,120}") {
            if let Some(norm) = normalize_captured_text(&s) {
                prop_assert!(!norm.contains('\r'));
                prop_assert!(!norm.trim().is_empty());
            } else {
                prop_assert!(s.trim().is_empty());
            }
        }

        #[test]
        fn sanitize_uia_fallback_strips_embedded_placeholders_and_zwsp(
            a in "[a-zA-Z0-9\\u{4e00}-\\u{9fa5}]{1,20}",
            b in "[a-zA-Z0-9\\u{4e00}-\\u{9fa5}]{1,20}",
        ) {
            const OBJ_REPL: char = '\u{FFFC}';
            const ZWSP: char = '\u{200B}';
            let dirty = format!("{a}{OBJ_REPL}\r\n{ZWSP}{b}");
            let clean = sanitize_uia_fallback_text(&dirty).unwrap();
            let has_obj_repl = clean.contains(OBJ_REPL);
            let has_zwsp = clean.contains(ZWSP);
            let has_cr = clean.contains('\r');
            prop_assert!(!has_obj_repl);
            prop_assert!(!has_zwsp);
            prop_assert!(!has_cr);
            prop_assert_eq!(clean, format!("{a}\n{b}"));
        }
    }
}
