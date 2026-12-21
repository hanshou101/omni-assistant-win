use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
};

use crate::core::protocol::{CursorPos, ScreenRect};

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

/// Attempt zero-clipboard selected text extraction via `IUIAutomation` `TextPattern.GetSelection()`.
pub fn try_get_selected_text() -> Option<String> {
    let _com = ComMtaGuard::init();
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
        let focused = uia.GetFocusedElement().ok()?;
        let pattern: IUIAutomationTextPattern =
            focused.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let ranges = pattern.GetSelection().ok()?;
        let count = ranges.Length().ok()?;
        if count <= 0 {
            return None;
        }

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
        if collected.trim().is_empty() {
            None
        } else {
            Some(collected)
        }
    }
}

/// Pre-probe bounding rectangle of the UI element under cursor via `IUIAutomation::ElementFromPoint`,
/// feeding `ContextPayload.targetRect` for Wave 2 smart snip/pin.
pub fn probe_element_rect(cursor: CursorPos) -> Option<ScreenRect> {
    let _com = ComMtaGuard::init();
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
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
