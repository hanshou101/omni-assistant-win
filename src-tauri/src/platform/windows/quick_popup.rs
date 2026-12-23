use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowRect,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW, SetWindowPos, GA_ROOT,
    GA_ROOTOWNER, GW_OWNER, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, WM_CLOSE,
};

use crate::core::protocol::ScreenRect;
use crate::core::terminal::normalize_exe_name;
use crate::platform::windows::foreground;

// Lock-free atomic slots inspected by WH_KEYBOARD_LL on VK_ESCAPE (< 1us, zero allocations).
static ESC_WATCH_ENABLED: AtomicBool = AtomicBool::new(false);
static ESC_TRIGGERED: AtomicBool = AtomicBool::new(false);
static ESC_HWND_0: AtomicIsize = AtomicIsize::new(0);
static ESC_HWND_1: AtomicIsize = AtomicIsize::new(0);
static ESC_BAR_HWND: AtomicIsize = AtomicIsize::new(0);
static ESC_WEB_HWND: AtomicIsize = AtomicIsize::new(0);

/// Configure which top-level HWNDs should dismiss on `Esc` when unpinned.
pub fn set_escape_watch_targets(
    enabled: bool,
    h0: isize,
    h1: isize,
    bar_hwnd: isize,
    web_hwnd: isize,
) {
    ESC_HWND_0.store(h0, Ordering::Relaxed);
    ESC_HWND_1.store(h1, Ordering::Relaxed);
    ESC_BAR_HWND.store(bar_hwnd, Ordering::Relaxed);
    ESC_WEB_HWND.store(web_hwnd, Ordering::Relaxed);
    if !enabled {
        ESC_TRIGGERED.store(false, Ordering::Relaxed);
    }
    ESC_WATCH_ENABLED.store(enabled, Ordering::Release);
}

/// Consume pending `Esc` dismissal signal triggered by `WH_KEYBOARD_LL`.
pub fn take_escape_triggered() -> bool {
    ESC_TRIGGERED.swap(false, Ordering::AcqRel)
}

/// Ultra-fast check called inside `WH_KEYBOARD_LL` on physical `VK_ESCAPE` down.
/// Returns `true` if a managed unpinned quick-search popup owns the current foreground window
/// and has been signaled to close.
pub fn check_and_arm_escape_dismiss() -> bool {
    if !ESC_WATCH_ENABLED.load(Ordering::Acquire) {
        return false;
    }
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return false;
    }
    let fg_raw = fg.0 as isize;
    let root_raw = unsafe { GetAncestor(fg, GA_ROOT).0 as isize };
    let root_owner_raw = unsafe { GetAncestor(fg, GA_ROOTOWNER).0 as isize };

    let targets = [
        ESC_HWND_0.load(Ordering::Relaxed),
        ESC_HWND_1.load(Ordering::Relaxed),
        ESC_BAR_HWND.load(Ordering::Relaxed),
        ESC_WEB_HWND.load(Ordering::Relaxed),
    ];
    let matched = targets
        .iter()
        .any(|&t| t != 0 && (fg_raw == t || root_raw == t || root_owner_raw == t));
    if matched {
        ESC_TRIGGERED.store(true, Ordering::Release);
        true
    } else {
        false
    }
}

fn is_chromium_exe_name(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "chrome.exe"
            | "msedge.exe"
            | "brave.exe"
            | "vivaldi.exe"
            | "chromium.exe"
            | "opera.exe"
            | "arc.exe"
            | "centbrowser.exe"
            | "360chrome.exe"
    )
}

fn find_installed_browser(rel_candidates: &[&str]) -> Option<PathBuf> {
    for env_key in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(env_key) {
            for rel in rel_candidates {
                let candidate = Path::new(&base).join(rel);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Resolve a Chromium-family browser executable capable of `--app=<url>` frameless popup windows.
/// Honors the user's `url_browser` preference when it is Chromium-based, otherwise auto-probes
/// installed Chrome then Edge so the popup works out-of-the-box with zero extra configuration.
pub fn resolve_chromium_popup_browser(
    preferred_browser: &str,
    custom_path: Option<&str>,
) -> Option<(PathBuf, String)> {
    let norm = preferred_browser.trim().to_ascii_lowercase();

    if norm == "custom" {
        if let Some(raw) = custom_path.map(|s| s.trim().trim_matches('"')) {
            let pb = PathBuf::from(raw);
            if pb.is_file() {
                let exe_name = normalize_exe_name(raw);
                if is_chromium_exe_name(&exe_name) {
                    return Some((pb, exe_name));
                }
            }
        }
    }

    if norm == "edge" {
        if let Some(p) = find_installed_browser(&[r"Microsoft\Edge\Application\msedge.exe"]) {
            return Some((p, "msedge.exe".to_string()));
        }
    }

    if norm == "chrome" || norm.is_empty() || norm == "system" || norm == "firefox" {
        if let Some(p) = find_installed_browser(&[r"Google\Chrome\Application\chrome.exe"]) {
            return Some((p, "chrome.exe".to_string()));
        }
        if let Some(p) = find_installed_browser(&[r"Microsoft\Edge\Application\msedge.exe"]) {
            return Some((p, "msedge.exe".to_string()));
        }
    }

    // Final fallback: try Chrome then Edge
    if let Some(p) = find_installed_browser(&[r"Google\Chrome\Application\chrome.exe"]) {
        return Some((p, "chrome.exe".to_string()));
    }
    find_installed_browser(&[r"Microsoft\Edge\Application\msedge.exe"])
        .map(|p| (p, "msedge.exe".to_string()))
}

unsafe fn query_pid_exe_lower(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = vec![0u16; 1024];
    let mut size = buf.len() as u32;
    let res = QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_WIN32,
        PWSTR(buf.as_mut_ptr()),
        &mut size,
    );
    let _ = CloseHandle(handle);
    res.ok()?;
    let full = String::from_utf16_lossy(&buf[..size as usize]);
    Some(normalize_exe_name(&full))
}

struct EnumCtx {
    target_exe: String,
    hwnds: HashSet<isize>,
}

unsafe extern "system" fn enum_browser_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumCtx);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    // Only top-level unowned windows (never transient dropdowns/menus/tooltips)
    if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
        if !owner.0.is_null() {
            return BOOL(1);
        }
    }
    let mut cls_buf = [0u16; 64];
    let cls_len = GetClassNameW(hwnd, &mut cls_buf);
    if cls_len <= 0 {
        return BOOL(1);
    }
    let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
    if cls != "Chrome_WidgetWin_1" {
        return BOOL(1);
    }
    let mut pid: u32 = 0;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if let Some(exe) = query_pid_exe_lower(pid) {
        if exe == ctx.target_exe {
            ctx.hwnds.insert(hwnd.0 as isize);
        }
    }
    BOOL(1)
}

pub fn list_browser_top_windows(target_exe_lower: &str) -> HashSet<isize> {
    let mut ctx = EnumCtx {
        target_exe: target_exe_lower.to_string(),
        hwnds: HashSet::new(),
    };
    let ptr = &mut ctx as *mut EnumCtx;
    unsafe {
        let _ = EnumWindows(Some(enum_browser_windows_proc), LPARAM(ptr as isize));
    }
    ctx.hwnds
}

/// Launch a Chromium `--app=<url>` frameless popup window, capture its newly created HWND
/// (safely diffed against pre-existing windows of the same browser executable), snap it to `rect`,
/// and focus it. Never touches any pre-existing browser window.
pub fn spawn_and_capture_browser_app_popup(
    browser_exe: &Path,
    exe_name_lower: &str,
    url: &str,
    rect: ScreenRect,
    topmost: bool,
    extra_known_hwnds: &HashSet<isize>,
) -> Result<isize, String> {
    let mut before = list_browser_top_windows(exe_name_lower);
    before.extend(extra_known_hwnds.iter().copied());

    Command::new(browser_exe)
        .arg(format!("--app={url}"))
        .arg(format!("--window-position={},{}", rect.x, rect.y))
        .arg(format!("--window-size={},{}", rect.width, rect.height))
        .spawn()
        .map_err(|e| format!("启动浏览器小弹窗失败 ({}): {e}", browser_exe.display()))?;

    let deadline = Instant::now() + Duration::from_millis(4500);
    let mut captured: Option<isize> = None;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(12));
        let now = list_browser_top_windows(exe_name_lower);
        if let Some(&new_hwnd) = now.iter().find(|h| !before.contains(h)) {
            captured = Some(new_hwnd);
            break;
        }
    }

    let Some(hwnd_raw) = captured else {
        return Err("浏览器已打开页面，但未能在 4.5s 内捕获新小弹窗句柄".to_string());
    };

    // Immediately snap to exact cursor-adjacent bounds (Chromium ignores --window-size when
    // forwarding to an already-running browser singleton).
    apply_window_bounds_and_topmost(hwnd_raw, Some(rect), topmost, true);
    foreground::force_foreground_window(hwnd_raw);

    // Second pass after 55ms in case Chromium's session-restore nudged the initial frame rect.
    std::thread::sleep(Duration::from_millis(55));
    if is_window_alive(hwnd_raw) {
        if let Some(cur) = get_window_rect(hwnd_raw) {
            if (cur.x - rect.x).abs() > 4
                || (cur.y - rect.y).abs() > 4
                || (cur.width - rect.width).abs() > 8
                || (cur.height - rect.height).abs() > 8
            {
                apply_window_bounds_and_topmost(hwnd_raw, Some(rect), topmost, false);
            }
        }
    }

    Ok(hwnd_raw)
}

pub fn is_window_alive(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

pub fn get_window_rect(hwnd_raw: isize) -> Option<ScreenRect> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let mut r = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut r).is_ok() {
            Some(ScreenRect {
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(0),
                height: (r.bottom - r.top).max(0),
            })
        } else {
            None
        }
    }
}

/// Returns the true visible window frame excluding Windows 10/11 DWM invisible 7px resize borders
/// via `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`, falling back to `GetWindowRect`.
pub fn get_window_visible_rect(hwnd_raw: isize) -> Option<ScreenRect> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            && r.right > r.left
            && r.bottom > r.top
        {
            return Some(ScreenRect {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
            });
        }
    }
    get_window_rect(hwnd_raw)
}

pub fn apply_window_bounds_and_topmost(
    hwnd_raw: isize,
    rect: Option<ScreenRect>,
    topmost: bool,
    activate: bool,
) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let insert_after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let mut flags = SWP_SHOWWINDOW;
    if !activate {
        flags |= SWP_NOACTIVATE;
    }
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        if let Some(r) = rect {
            let _ = SetWindowPos(
                hwnd,
                Some(insert_after),
                r.x,
                r.y,
                r.width.max(120),
                r.height.max(120),
                flags,
            );
        } else {
            let _ = SetWindowPos(
                hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                flags | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }
}

pub fn close_window_gracefully(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn is_ime_or_candidate_class(cls: &str) -> bool {
    let lower = cls.to_ascii_lowercase();
    lower == "ime"
        || lower == "msctfime ui"
        || lower == "cicerouiwndframe"
        || lower.contains("ime")
        || lower.contains("candidate")
        || lower.contains("sogou")
        || lower.contains("wechatinput")
}

/// Returns `true` while the current OS foreground window belongs to our managed popup group
/// (one of the tracked browser app HWNDs, their owned dialogs/context menus, our docked companion
/// toolbar, or a transient IME candidate popup). Returns `false` once the user clicks another app.
pub fn is_foreground_in_popup_group(tracked_hwnds: &[isize], bar_hwnd: Option<isize>) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return true;
    }
    let fg_raw = fg.0 as isize;
    if tracked_hwnds.contains(&fg_raw) || bar_hwnd == Some(fg_raw) {
        return true;
    }

    let root_owner = unsafe { GetAncestor(fg, GA_ROOTOWNER).0 as isize };
    if root_owner != 0 && (tracked_hwnds.contains(&root_owner) || bar_hwnd == Some(root_owner)) {
        return true;
    }

    if let Ok(owner) = unsafe { GetWindow(fg, GW_OWNER) } {
        let owner_raw = owner.0 as isize;
        if owner_raw != 0 && (tracked_hwnds.contains(&owner_raw) || bar_hwnd == Some(owner_raw)) {
            return true;
        }
    }

    let cls = foreground::get_window_class_name(fg_raw);
    is_ime_or_candidate_class(&cls)
}
