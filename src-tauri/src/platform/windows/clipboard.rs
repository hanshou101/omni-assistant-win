use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, EnumClipboardFormats,
    GetClipboardData, GetClipboardFormatNameW, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_HDROP, CF_LOCALE, CF_TEXT, CF_UNICODETEXT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WNDCLASSW,
};

use crate::core::protocol::{
    decode_dib_to_rgba, encode_rgba_to_dib, encode_rgba_to_png, FileEntry, ImageContext,
    ImageSource,
};
use crate::core::selection::{
    is_safe_registered_clipboard_format_name, SAFE_COPY_MODIFIER_WAIT_MOUSE_MS,
    SAFE_COPY_TIMEOUT_DEFAULT_MS,
};

const MAX_SINGLE_CLIPBOARD_FORMAT_BYTES: usize = 48 * 1024 * 1024;
const MAX_TOTAL_CLIPBOARD_BACKUP_BYTES: usize = 64 * 1024 * 1024;

/// Epoch timestamp (ms) until which `WM_CLIPBOARDUPDATE` events are suppressed from updating
/// `WinClipboardMonitor::last_changed_ms` (so our internal safe `Ctrl+C` + restore never fools
/// `Alt+Q`'s 3-second clipboard auto-paste window).
static INTERNAL_CLIPBOARD_SUPPRESS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

struct InternalClipboardSuppressGuard;

impl InternalClipboardSuppressGuard {
    fn begin() -> Self {
        INTERNAL_CLIPBOARD_SUPPRESS_UNTIL_MS
            .store(now_epoch_ms().saturating_add(3_000), Ordering::Release);
        Self
    }
}

impl Drop for InternalClipboardSuppressGuard {
    fn drop(&mut self) {
        // Keep a brief 150ms tail so asynchronous `WM_CLIPBOARDUPDATE` messages posted right after
        // our restore `CloseClipboard()` are cleanly absorbed.
        INTERNAL_CLIPBOARD_SUPPRESS_UNTIL_MS
            .store(now_epoch_ms().saturating_add(150), Ordering::Release);
    }
}

pub enum ClipboardSnapshot {
    Files(Vec<FileEntry>),
    Image(ImageContext),
    Text(String),
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Zero-polling clipboard change timestamp monitor using a hidden HWND_MESSAGE + AddClipboardFormatListener.
pub struct WinClipboardMonitor {
    last_changed_ms: Arc<AtomicU64>,
    hwnd_raw: Arc<AtomicU64>,
}

impl WinClipboardMonitor {
    pub fn start() -> Self {
        let last_changed_ms = Arc::new(AtomicU64::new(0));
        let hwnd_raw = Arc::new(AtomicU64::new(0));
        let ts_clone = Arc::clone(&last_changed_ms);
        let hwnd_clone = Arc::clone(&hwnd_raw);

        let _ = std::thread::Builder::new()
            .name("omni-clipboard-monitor".to_string())
            .spawn(move || {
                run_clipboard_listener_loop(ts_clone, hwnd_clone);
            });

        Self {
            last_changed_ms,
            hwnd_raw,
        }
    }

    pub fn millis_since_last_change(&self) -> Option<u64> {
        let last = self.last_changed_ms.load(Ordering::Relaxed);
        if last == 0 {
            return None;
        }
        Some(now_epoch_ms().saturating_sub(last))
    }
}

impl Drop for WinClipboardMonitor {
    fn drop(&mut self) {
        let raw = self.hwnd_raw.load(Ordering::Relaxed);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

thread_local! {
    static CLIP_TS: std::cell::RefCell<Option<Arc<AtomicU64>>> = const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn clipboard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            let now = now_epoch_ms();
            if now > INTERNAL_CLIPBOARD_SUPPRESS_UNTIL_MS.load(Ordering::Acquire) {
                CLIP_TS.with(|cell| {
                    if let Some(ts) = cell.borrow().as_ref() {
                        ts.store(now, Ordering::Relaxed);
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = RemoveClipboardFormatListener(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn run_clipboard_listener_loop(last_changed_ms: Arc<AtomicU64>, hwnd_store: Arc<AtomicU64>) {
    CLIP_TS.with(|cell| {
        *cell.borrow_mut() = Some(last_changed_ms);
    });

    unsafe {
        let hinstance = GetModuleHandleW(None).ok();
        let class_name = w!("OmniAssistantClipboardMonitor");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(clipboard_wnd_proc),
            hInstance: hinstance.map(Into::into).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            hinstance.map(Into::into),
            None,
        ) else {
            return;
        };

        hwnd_store.store(hwnd.0 as usize as u64, Ordering::Relaxed);
        let _ = AddClipboardFormatListener(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self, String> {
        for _ in 0..8 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(6));
        }
        Err("无法打开 Windows 剪贴板（可能正被其他应用占用）".to_string())
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Lossless backup of safe HGLOBAL-backed clipboard formats (plain text, HTML/RTF, PNG/DIB/DIBV5
/// images, HDROP files). Never calls `GetClipboardData` on non-HGLOBAL GDI handles or Office OLE
/// private formats, preventing crashes or Excel/Word delayed-render stalls.
enum ClipboardBackup {
    Empty,
    Formats(Vec<(u32, Vec<u8>)>),
    Untouched,
}

impl ClipboardBackup {
    fn capture() -> Self {
        let Ok(_guard) = ClipboardGuard::open() else {
            return Self::Untouched;
        };
        unsafe { Self::capture_locked() }
    }

    unsafe fn capture_locked() -> Self {
        let mut saw_any = false;
        let mut saw_unicode_text = false;
        let mut saw_ansi_text = false;
        let mut saw_dib_or_dibv5 = false;
        let mut saw_bitmap = false;
        let mut saved: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut total_bytes: usize = 0;

        let mut fmt = 0u32;
        loop {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            saw_any = true;

            if fmt == CF_BITMAP.0 as u32 {
                saw_bitmap = true;
                continue;
            }
            if fmt == CF_TEXT.0 as u32 {
                saw_ansi_text = true;
                continue;
            }

            let should_backup = if fmt == CF_UNICODETEXT.0 as u32 {
                saw_unicode_text = true;
                true
            } else if fmt == CF_DIBV5.0 as u32 || fmt == CF_DIB.0 as u32 {
                saw_dib_or_dibv5 = true;
                true
            } else if fmt == CF_HDROP.0 as u32 || fmt == CF_LOCALE.0 as u32 {
                true
            } else if fmt >= 0xC000 {
                registered_format_name(fmt)
                    .map(|name| is_safe_registered_clipboard_format_name(&name))
                    .unwrap_or(false)
            } else {
                false
            };

            if should_backup {
                let remaining = MAX_TOTAL_CLIPBOARD_BACKUP_BYTES.saturating_sub(total_bytes);
                let limit = remaining.min(MAX_SINGLE_CLIPBOARD_FORMAT_BYTES);
                if limit > 0 {
                    if let Some(bytes) = copy_hglobal_bytes_locked(fmt, limit) {
                        total_bytes += bytes.len();
                        saved.push((fmt, bytes));
                    }
                }
            }
        }

        // Fallback 1: If clipboard had ANSI text only (no Unicode text), preserve CF_TEXT.
        if saw_ansi_text && !saw_unicode_text {
            let remaining = MAX_TOTAL_CLIPBOARD_BACKUP_BYTES.saturating_sub(total_bytes);
            let limit = remaining.min(MAX_SINGLE_CLIPBOARD_FORMAT_BYTES);
            if limit > 0 {
                if let Some(bytes) = copy_hglobal_bytes_locked(CF_TEXT.0 as u32, limit) {
                    total_bytes += bytes.len();
                    saved.push((CF_TEXT.0 as u32, bytes));
                }
            }
        }

        // Fallback 2: If clipboard had CF_BITMAP only (without CF_DIB / CF_DIBV5), Windows
        // synthesizes an HGLOBAL CF_DIB on demand so we can still preserve the image losslessly.
        if saw_bitmap && !saw_dib_or_dibv5 && IsClipboardFormatAvailable(CF_DIB.0 as u32).is_ok() {
            let remaining = MAX_TOTAL_CLIPBOARD_BACKUP_BYTES.saturating_sub(total_bytes);
            let limit = remaining.min(MAX_SINGLE_CLIPBOARD_FORMAT_BYTES);
            if limit > 0 {
                if let Some(bytes) = copy_hglobal_bytes_locked(CF_DIB.0 as u32, limit) {
                    saved.push((CF_DIB.0 as u32, bytes));
                }
            }
        }

        if !saw_any {
            Self::Empty
        } else if saved.is_empty() {
            Self::Untouched
        } else {
            Self::Formats(saved)
        }
    }

    fn restore(self) {
        match self {
            Self::Untouched => {}
            Self::Empty => {
                if let Ok(_guard) = ClipboardGuard::open() {
                    unsafe {
                        let _ = EmptyClipboard();
                    }
                }
            }
            Self::Formats(entries) => {
                if entries.is_empty() {
                    return;
                }
                let Ok(_guard) = ClipboardGuard::open() else {
                    return;
                };
                unsafe {
                    if EmptyClipboard().is_err() {
                        return;
                    }
                    for (fmt, bytes) in entries {
                        if !bytes.is_empty() {
                            let _ = write_hglobal_format_locked(fmt, &bytes);
                        }
                    }
                    // Signal Windows Clipboard History (Win+V) and Cloud Sync not to record a
                    // duplicate entry for our restore operation.
                    write_win_clipboard_history_exclude_flags_locked();
                }
            }
        }
    }
}

unsafe fn registered_format_name(format: u32) -> Option<String> {
    let mut buf = [0u16; 256];
    let len = GetClipboardFormatNameW(format, &mut buf);
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

unsafe fn copy_hglobal_bytes_locked(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    let handle = GetClipboardData(format).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let size = GlobalSize(hglobal);
    if size == 0 || size > max_bytes {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
    let _ = GlobalUnlock(hglobal);
    Some(bytes)
}

unsafe fn write_hglobal_format_locked(format: u32, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Ok(());
    }
    let hglobal =
        GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| format!("GlobalAlloc 失败: {e}"))?;
    let dst = GlobalLock(hglobal) as *mut u8;
    if dst.is_null() {
        let _ = GlobalFree(Some(hglobal));
        return Err("GlobalLock 失败".to_string());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    let _ = GlobalUnlock(hglobal);

    if let Err(e) = SetClipboardData(format, Some(HANDLE(hglobal.0))) {
        let _ = GlobalFree(Some(hglobal));
        return Err(format!("SetClipboardData({format}) 失败: {e}"));
    }
    Ok(())
}

unsafe fn write_win_clipboard_history_exclude_flags_locked() {
    let zero_dword = 0u32.to_le_bytes();
    for name in [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ] {
        let fmt = RegisterClipboardFormatW(name);
        if fmt != 0 {
            let _ = write_hglobal_format_locked(fmt, &zero_dword);
        }
    }
}

pub fn read_clipboard_unicode_text() -> Option<String> {
    let _guard = ClipboardGuard::open().ok()?;
    read_unicode_text_locked()
}

fn read_unicode_text_locked() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_err() {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let hglobal = HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let byte_size = GlobalSize(hglobal);
        let max_u16 = byte_size / 2;
        let mut len = 0usize;
        while len < max_u16 && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(hglobal);
        Some(text)
    }
}

pub fn write_clipboard_unicode_text(text: &str) -> Result<(), String> {
    let _guard = ClipboardGuard::open()?;
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * 2;

    unsafe {
        EmptyClipboard().map_err(|e| format!("EmptyClipboard 失败: {e}"))?;
        let hglobal =
            GlobalAlloc(GMEM_MOVEABLE, byte_len).map_err(|e| format!("GlobalAlloc 失败: {e}"))?;
        let dst = GlobalLock(hglobal) as *mut u16;
        if dst.is_null() {
            let _ = GlobalFree(Some(hglobal));
            return Err("GlobalLock 失败".to_string());
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), dst, utf16.len());
        let _ = GlobalUnlock(hglobal);

        if let Err(e) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hglobal.0))) {
            let _ = GlobalFree(Some(hglobal));
            return Err(format!("SetClipboardData 失败: {e}"));
        }
    }
    Ok(())
}

pub fn clean_clipboard_to_plain_text() -> Result<String, String> {
    let text =
        read_clipboard_unicode_text().ok_or_else(|| "剪贴板中当前没有可用的纯文本".to_string())?;
    write_clipboard_unicode_text(&text)?;
    Ok(text)
}

/// Safe simulated `Ctrl+C` selection capture (ONLY called after `can_simulate_ctrl_c` passes!):
/// - Suppresses `WinClipboardMonitor` so internal copy/restore never pollutes `Alt+Q` auto-paste.
/// - Waits for conflicting modifiers (`Alt`/`Shift`/`Win`/`Ctrl`) to release before injecting.
/// - Snapshots `GetClipboardSequenceNumber()` and losslessly backs up all safe HGLOBAL clipboard
///   formats (text, HTML/RTF, PNG/DIB/DIBV5 images, HDROP files, or empty state).
/// - Polls with an `Instant` wall-clock deadline and restores prior clipboard content with Win+V
///   history exclusion flags.
pub fn safe_copy_selected_text() -> Option<String> {
    safe_copy_selected_text_with_options(
        SAFE_COPY_TIMEOUT_DEFAULT_MS,
        SAFE_COPY_MODIFIER_WAIT_MOUSE_MS,
    )
}

pub fn safe_copy_selected_text_with_options(
    timeout_ms: u64,
    modifier_wait_ms: u64,
) -> Option<String> {
    if !wait_for_conflicting_modifiers_released(modifier_wait_ms) {
        return None;
    }

    let _suppress = InternalClipboardSuppressGuard::begin();
    let backup = ClipboardBackup::capture();
    let seq_before = unsafe { GetClipboardSequenceNumber() };

    send_ctrl_c();

    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(60, 1000));
    let mut changed = false;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(8));
        let seq_now = unsafe { GetClipboardSequenceNumber() };
        if seq_now != seq_before {
            changed = true;
            break;
        }
    }

    if !changed {
        return None;
    }

    // Retry briefly in case the source app incremented the sequence number on EmptyClipboard()
    // right before populating CF_UNICODETEXT.
    let mut copied = None;
    for attempt in 0..5 {
        copied = read_clipboard_unicode_text();
        if copied.is_some() {
            break;
        }
        if attempt < 4 {
            std::thread::sleep(Duration::from_millis(6));
        }
    }

    backup.restore();
    copied
}

fn wait_for_conflicting_modifiers_released(max_wait_ms: u64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(max_wait_ms);
    loop {
        let held = unsafe {
            GetAsyncKeyState(VK_MENU.0 as i32) < 0
                || GetAsyncKeyState(VK_SHIFT.0 as i32) < 0
                || GetAsyncKeyState(VK_LWIN.0 as i32) < 0
                || GetAsyncKeyState(VK_RWIN.0 as i32) < 0
                || GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
        };
        if !held {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn send_ctrl_c() {
    let vk_c = VIRTUAL_KEY(0x43); // 'C'
    let scan_ctrl = unsafe { MapVirtualKeyW(VK_CONTROL.0 as u32, MAPVK_VK_TO_VSC) as u16 };
    let scan_c = unsafe { MapVirtualKeyW(vk_c.0 as u32, MAPVK_VK_TO_VSC) as u16 };

    let make_key = |vk: VIRTUAL_KEY, scan: u16, key_up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: if key_up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };

    let inputs = [
        make_key(VK_CONTROL, scan_ctrl, false),
        make_key(vk_c, scan_c, false),
        make_key(vk_c, scan_c, true),
        make_key(VK_CONTROL, scan_ctrl, true),
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Multi-format clipboard snapshot for global hotkey (`Alt+Q`):
/// detects file list (`CF_HDROP`), bitmap image (`CF_DIBV5`/`CF_DIB` -> PNG temp file), or Unicode text/URL.
pub fn read_clipboard_multiformat() -> Option<ClipboardSnapshot> {
    let _guard = ClipboardGuard::open().ok()?;

    // 1) File drop list (CF_HDROP)
    if unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_ok() {
        if let Some(files) = read_hdrop_files_locked() {
            if !files.is_empty() {
                return Some(ClipboardSnapshot::Files(files));
            }
        }
    }

    // 2) Image bitmap (CF_DIBV5 / CF_DIB)
    for fmt in [CF_DIBV5.0 as u32, CF_DIB.0 as u32] {
        if unsafe { IsClipboardFormatAvailable(fmt) }.is_ok() {
            if let Some(img) = read_dib_image_locked(fmt) {
                return Some(ClipboardSnapshot::Image(img));
            }
        }
    }

    // 3) Unicode text (ContextPayload::from_text classifies URL vs Text)
    if let Some(text) = read_unicode_text_locked() {
        if !text.trim().is_empty() {
            return Some(ClipboardSnapshot::Text(text));
        }
    }

    None
}

fn read_hdrop_files_locked() -> Option<Vec<FileEntry>> {
    unsafe {
        let handle = GetClipboardData(CF_HDROP.0 as u32).ok()?;
        let hdrop = HDROP(handle.0);
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        if count == 0 {
            return None;
        }
        let mut files = Vec::with_capacity(count as usize);
        for i in 0..count {
            let needed = DragQueryFileW(hdrop, i, None);
            if needed == 0 {
                continue;
            }
            let mut buf = vec![0u16; (needed as usize) + 1];
            let written = DragQueryFileW(hdrop, i, Some(&mut buf));
            if written > 0 {
                let path = String::from_utf16_lossy(&buf[..written as usize]);
                let is_dir = Path::new(&path).is_dir();
                files.push(FileEntry::from_path_str(&path, is_dir));
            }
        }
        Some(files)
    }
}

fn read_dib_image_locked(format: u32) -> Option<ImageContext> {
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let hglobal = HGLOBAL(handle.0);
        let size = GlobalSize(hglobal);
        if size < 40 {
            return None;
        }
        let ptr = GlobalLock(hglobal) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let dib_bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(hglobal);

        let (width, height, rgba) = decode_dib_to_rgba(&dib_bytes).ok()?;
        let png_bytes = encode_rgba_to_png(width, height, &rgba).ok()?;
        let seq = GetClipboardSequenceNumber();
        let temp_path = std::env::temp_dir().join(format!("omni-assistant-clip-{seq}.png"));
        std::fs::write(&temp_path, &png_bytes).ok()?;

        Some(ImageContext {
            mime: "image/png".to_string(),
            base64: None,
            temp_path: Some(temp_path.to_string_lossy().into_owned()),
            width,
            height,
            source: ImageSource::Clipboard,
        })
    }
}

/// Read raw RGBA8 pixels directly from the live OS clipboard (`CF_DIBV5` / `CF_DIB`).
pub fn read_clipboard_image_rgba() -> Option<(u32, u32, Vec<u8>)> {
    let _guard = ClipboardGuard::open().ok()?;
    for fmt in [CF_DIBV5.0 as u32, CF_DIB.0 as u32] {
        if unsafe { IsClipboardFormatAvailable(fmt) }.is_ok() {
            unsafe {
                let Ok(handle) = GetClipboardData(fmt) else {
                    continue;
                };
                let hglobal = HGLOBAL(handle.0);
                let size = GlobalSize(hglobal);
                if size < 40 {
                    continue;
                }
                let ptr = GlobalLock(hglobal) as *const u8;
                if ptr.is_null() {
                    continue;
                }
                let dib_bytes = std::slice::from_raw_parts(ptr, size).to_vec();
                let _ = GlobalUnlock(hglobal);
                if let Ok(decoded) = decode_dib_to_rgba(&dib_bytes) {
                    return Some(decoded);
                }
            }
        }
    }
    None
}

/// Write an RGBA8 image into the Windows OS clipboard as a standard 32bpp `CF_DIB` bitmap.
pub fn write_clipboard_dib_image(width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let dib = encode_rgba_to_dib(width, height, rgba)?;
    let _guard = ClipboardGuard::open()?;

    unsafe {
        EmptyClipboard().map_err(|e| format!("EmptyClipboard 失败: {e}"))?;
        let hglobal =
            GlobalAlloc(GMEM_MOVEABLE, dib.len()).map_err(|e| format!("GlobalAlloc 失败: {e}"))?;
        let dst = GlobalLock(hglobal) as *mut u8;
        if dst.is_null() {
            let _ = GlobalFree(Some(hglobal));
            return Err("GlobalLock 失败".to_string());
        }
        std::ptr::copy_nonoverlapping(dib.as_ptr(), dst, dib.len());
        let _ = GlobalUnlock(hglobal);

        if let Err(e) = SetClipboardData(CF_DIB.0 as u32, Some(HANDLE(hglobal.0))) {
            let _ = GlobalFree(Some(hglobal));
            return Err(format!("SetClipboardData(CF_DIB) 失败: {e}"));
        }
    }
    Ok(())
}
