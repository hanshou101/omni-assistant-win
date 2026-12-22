use std::collections::HashSet;
use std::ffi::c_void;

use windows::core::Interface;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    TreeScope_Subtree, UIA_EditControlTypeId, UIA_TextPatternId, UIA_WindowControlTypeId,
};

use crate::core::protocol::{CursorPos, ScreenRect};
use crate::core::selection::{sanitize_uia_fallback_text, UiaSelectionProbe};
use crate::core::snip::{SnapCandidateKind, SnapCandidateRect};

const MAX_UIA_ANCESTOR_HOPS: usize = 16;

struct ComMtaGuard {
    should_uninit: bool,
}

impl ComMtaGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

unsafe fn create_bounded_uia() -> Option<IUIAutomation> {
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
    // Guard against the 20-second default Windows UIA hang on stalled / elevated windows.
    if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
        let _ = uia2.SetConnectionTimeout(300);
        let _ = uia2.SetTransactionTimeout(500);
    }
    Some(uia)
}

/// Find the focused UIA element (or its nearest enclosing non-window ancestor up to
/// `MAX_UIA_ANCESTOR_HOPS` hops) that exposes `IUIAutomationTextPattern`.
unsafe fn find_focused_text_pattern(
    uia: &IUIAutomation,
) -> Option<(IUIAutomationElement, IUIAutomationTextPattern)> {
    let focused = uia.GetFocusedElement().ok()?;
    if let Ok(pattern) = focused.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
    {
        return Some((focused, pattern));
    }

    let walker = uia.RawViewWalker().ok()?;
    let mut cur = focused;
    for _ in 0..MAX_UIA_ANCESTOR_HOPS {
        let Ok(parent) = walker.GetParentElement(&cur) else {
            break;
        };
        if let Ok(ct) = parent.CurrentControlType() {
            if ct == UIA_WindowControlTypeId {
                break;
            }
        }
        if let Ok(pattern) =
            parent.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        {
            return Some((parent, pattern));
        }
        cur = parent;
    }

    None
}

/// Probe Windows UI Automation `TextPattern` to determine whether the focused control has:
/// - `NonEmpty`: active selected text (used as corroboration + fallback if `Ctrl+C` is unsupported/blocked),
/// - `ConfirmedEmpty`: materialized `DocumentRange` with an empty/collapsed selection (prevents accidental
///   whole-line copy on `Ctrl+C` inside CodeMirror 6 / Monaco editors such as Obsidian Edit mode),
/// - `Unavailable`: no `TextPattern`, cold/unmaterialized AXTree, or timeout.
pub fn probe_selection() -> UiaSelectionProbe {
    let _com = ComMtaGuard::init();
    unsafe {
        let Some(uia) = create_bounded_uia() else {
            return UiaSelectionProbe::Unavailable;
        };
        let Some((elem, pattern)) = find_focused_text_pattern(&uia) else {
            return UiaSelectionProbe::Unavailable;
        };

        let is_edit_control = elem
            .CurrentControlType()
            .map(|ct| ct == UIA_EditControlTypeId)
            .unwrap_or(false);

        let Ok(ranges) = pattern.GetSelection() else {
            return UiaSelectionProbe::Unavailable;
        };
        let Ok(count) = ranges.Length() else {
            return UiaSelectionProbe::Unavailable;
        };

        let mut collected = String::new();
        for i in 0..count {
            if let Ok(range) = ranges.GetElement(i) {
                if let Ok(bstr) = range.GetText(-1) {
                    let piece = bstr.to_string();
                    if !piece.is_empty() {
                        if !collected.is_empty() {
                            collected.push('\n');
                        }
                        collected.push_str(&piece);
                    }
                }
            }
        }

        if let Some(clean) = sanitize_uia_fallback_text(&collected) {
            return UiaSelectionProbe::NonEmpty {
                text: clean,
                is_edit_control,
            };
        }

        // Only report `ConfirmedEmpty` when the provider's `DocumentRange` is actually materialized
        // (non-empty). Cold Chromium/Electron AX trees return an empty `DocumentRange` alongside an
        // empty `GetSelection()` even while text IS selected on screen.
        let doc_has_text = pattern
            .DocumentRange()
            .ok()
            .and_then(|doc| doc.GetText(4).ok())
            .map(|bstr| !bstr.to_string().is_empty())
            .unwrap_or(false);

        if doc_has_text {
            UiaSelectionProbe::ConfirmedEmpty { is_edit_control }
        } else {
            UiaSelectionProbe::Unavailable
        }
    }
}

/// Attempt zero-clipboard selected text extraction via `IUIAutomation` `TextPattern.GetSelection()`.
pub fn try_get_selected_text() -> Option<String> {
    match probe_selection() {
        UiaSelectionProbe::NonEmpty { text, .. } => Some(text),
        _ => None,
    }
}

/// Pre-probe bounding rectangle of the UI element under cursor via `IUIAutomation::ElementFromPoint`,
/// feeding `ContextPayload.targetRect` and live smart-snap hit-testing.
pub fn probe_element_rect(cursor: CursorPos) -> Option<ScreenRect> {
    let _com = ComMtaGuard::init();
    unsafe {
        let uia = create_bounded_uia()?;
        let elem = uia
            .ElementFromPoint(POINT {
                x: cursor.x,
                y: cursor.y,
            })
            .ok()?;
        let rect = elem.CurrentBoundingRectangle().ok()?;
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width > 0 && height > 0 {
            Some(ScreenRect {
                x: rect.left,
                y: rect.top,
                width,
                height,
            })
        } else {
            None
        }
    }
}

/// Collect UIA control/image/panel bounding rectangles for instant zero-lag smart-snap
/// right BEFORE showing the full-screen snip overlay (avoids overlay self-occlusion!).
/// Combines `IUIAutomation::ElementFromPoint(cursor)` + bounded foreground window UIA subtree.
pub fn collect_uia_snap_rects(
    foreground_hwnd: Option<isize>,
    cursor: CursorPos,
    max_elements: usize,
) -> Vec<SnapCandidateRect> {
    let _com = ComMtaGuard::init();
    let mut results = Vec::new();
    let mut seen: HashSet<(i32, i32, i32, i32)> = HashSet::new();

    let mut push_rect = |r: ScreenRect, label: Option<String>| {
        if r.width < 8 || r.height < 8 || r.width > 16_384 || r.height > 16_384 {
            return;
        }
        if seen.insert((r.x, r.y, r.width, r.height)) {
            results.push(SnapCandidateRect {
                rect: r,
                kind: SnapCandidateKind::UiaElement,
                label,
            });
        }
    };

    unsafe {
        let Some(uia) = create_bounded_uia() else {
            return results;
        };

        // 1) Element directly under cursor
        if let Ok(elem) = uia.ElementFromPoint(POINT {
            x: cursor.x,
            y: cursor.y,
        }) {
            if let Ok(br) = elem.CurrentBoundingRectangle() {
                push_rect(
                    ScreenRect {
                        x: br.left,
                        y: br.top,
                        width: br.right - br.left,
                        height: br.bottom - br.top,
                    },
                    Some("游标元素".into()),
                );
            }
        }

        // 2) Bounded UIA subtree of the foreground window
        let Some(hwnd_raw) = foreground_hwnd else {
            return results;
        };
        let Ok(root) = uia.ElementFromHandle(HWND(hwnd_raw as *mut c_void)) else {
            return results;
        };
        let Ok(cond) = uia.CreateTrueCondition() else {
            return results;
        };
        let Ok(array) = root.FindAll(TreeScope_Subtree, &cond) else {
            return results;
        };
        let total = array.Length().unwrap_or(0).max(0) as usize;
        let cap = total.min(max_elements.max(1));

        for i in 0..cap {
            if let Ok(elem) = array.GetElement(i as i32) {
                if let Ok(br) = elem.CurrentBoundingRectangle() {
                    push_rect(
                        ScreenRect {
                            x: br.left,
                            y: br.top,
                            width: br.right - br.left,
                            height: br.bottom - br.top,
                        },
                        None,
                    );
                }
            }
        }
    }

    results
}
