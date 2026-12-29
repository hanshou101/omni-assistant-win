use std::collections::HashSet;
use std::ffi::c_void;

use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, GetPixel, MonitorFromPoint, ReleaseDC, HDC,
    HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, GetExitCodeProcess, OpenProcess,
    OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_RBUTTON};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow,
    SetWindowPos, GWL_EXSTYLE, GW_OWNER, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_SHOWNORMAL, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use crate::core::positioning::MonitorWorkArea;
use crate::core::protocol::{format_rgb_hex, CursorPos, ForegroundApp, ScreenRect};
use crate::core::terminal::{is_terminal_process_with_extra, normalize_exe_name};
use crate::core::topmost::{should_track_topmost_window, TopmostWindowInfo, WindowCandidateMeta};

const CLR_INVALID: u32 = 0xFFFF_FFFF;

pub fn get_cursor_pos() -> CursorPos {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            CursorPos { x: pt.x, y: pt.y }
        } else {
            CursorPos::default()
        }
    }
}

pub fn capture_foreground_app(
    extra_blacklist: &[String],
) -> (Option<isize>, Option<ForegroundApp>) {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return (None, None);
        }

        let title = get_window_title(hwnd);
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let exe = query_process_exe_name(pid).unwrap_or_default();
        let is_terminal = is_terminal_process_with_extra(&exe, extra_blacklist);

        (
            Some(hwnd.0 as isize),
            Some(ForegroundApp {
                exe,
                title,
                pid,
                is_terminal,
            }),
        )
    }
}

pub fn get_window_class_name(hwnd_raw: isize) -> String {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn get_window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    let copied = GetWindowTextW(hwnd, &mut buf);
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..copied as usize])
}

unsafe fn query_process_exe_name(pid: u32) -> Option<String> {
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

pub fn sample_pixel_hex(x: i32, y: i32) -> Option<String> {
    unsafe {
        let hdc = GetDC(None);
        if hdc.0.is_null() {
            return None;
        }
        let color = GetPixel(hdc, x, y);
        let _ = ReleaseDC(None, hdc);
        if color.0 == CLR_INVALID {
            return None;
        }
        let r = (color.0 & 0xFF) as u8;
        let g = ((color.0 >> 8) & 0xFF) as u8;
        let b = ((color.0 >> 16) & 0xFF) as u8;
        Some(format_rgb_hex(r, g, b))
    }
}

pub fn is_window_topmost(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return false;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        (ex_style as u32 & WS_EX_TOPMOST.0) != 0
    }
}

pub fn set_window_topmost(hwnd_raw: isize, topmost: bool) -> Result<bool, String> {
    if hwnd_raw == 0 {
        return Err("无效的窗口句柄".to_string());
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err("目标窗口已关闭或无效".to_string());
        }
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .map_err(|e| format!("SetWindowPos 失败: {e}"))?;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let actual = (ex_style as u32 & WS_EX_TOPMOST.0) != 0;
        Ok(actual)
    }
}

pub fn toggle_window_topmost(hwnd_raw: isize) -> Result<bool, String> {
    if hwnd_raw == 0 {
        return Err("无效的窗口句柄".to_string());
    }
    let currently_topmost = is_window_topmost(hwnd_raw);
    set_window_topmost(hwnd_raw, !currently_topmost)
}

pub fn describe_window_info(hwnd_raw: isize, managed_by_us: bool) -> Option<TopmostWindowInfo> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let title = get_window_title(hwnd);
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let exe = query_process_exe_name(pid).unwrap_or_default();
        let is_minimized = IsIconic(hwnd).as_bool();
        Some(TopmostWindowInfo {
            hwnd: hwnd_raw,
            title,
            exe,
            pid,
            managed_by_us,
            is_minimized,
        })
    }
}

struct TopmostEnumCtx<'a> {
    own_pid: u32,
    managed: &'a HashSet<isize>,
    out: Vec<TopmostWindowInfo>,
}

unsafe extern "system" fn enum_topmost_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut TopmostEnumCtx<'_>);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOPMOST.0) == 0 {
        return BOOL(1);
    }
    let mut pid: u32 = 0;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.own_pid {
        return BOOL(1);
    }

    let hwnd_raw = hwnd.0 as isize;
    let managed_by_us = ctx.managed.contains(&hwnd_raw);
    let is_minimized = IsIconic(hwnd).as_bool();

    let mut cloaked: u32 = 0;
    let is_cloaked = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0;

    let has_owner = GetWindow(hwnd, GW_OWNER)
        .map(|owner| !owner.0.is_null())
        .unwrap_or(false);
    let class_name = get_window_class_name(hwnd_raw);
    let title = get_window_title(hwnd);
    let exe = query_process_exe_name(pid).unwrap_or_default();

    let mut wr = RECT::default();
    let rect = if GetWindowRect(hwnd, &mut wr).is_ok() {
        ScreenRect {
            x: wr.left,
            y: wr.top,
            width: (wr.right - wr.left).max(0),
            height: (wr.bottom - wr.top).max(0),
        }
    } else {
        ScreenRect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        }
    };

    let meta = WindowCandidateMeta {
        hwnd: hwnd_raw,
        pid,
        own_pid: ctx.own_pid,
        title: title.clone(),
        class_name,
        exe: exe.clone(),
        is_visible: true,
        is_minimized,
        is_cloaked,
        is_topmost: true,
        is_tool_window: (ex_style & WS_EX_TOOLWINDOW.0) != 0,
        is_no_activate: (ex_style & WS_EX_NOACTIVATE.0) != 0,
        has_owner,
        rect,
        managed_by_us,
    };

    if should_track_topmost_window(&meta) {
        ctx.out.push(TopmostWindowInfo {
            hwnd: hwnd_raw,
            title,
            exe,
            pid,
            managed_by_us,
            is_minimized,
        });
    }

    BOOL(1)
}

/// Enumerate all currently pinned (`WS_EX_TOPMOST`) user application windows on the desktop,
/// strictly filtering out Windows shell, taskbar, desktop, IME, tooltips, cloaked UWP apps,
/// and OmniAssistant's own windows. Discovers pre-existing pinned windows across restarts!
pub fn enumerate_topmost_user_windows(managed_hwnds: &HashSet<isize>) -> Vec<TopmostWindowInfo> {
    let mut ctx = TopmostEnumCtx {
        own_pid: std::process::id(),
        managed: managed_hwnds,
        out: Vec::new(),
    };
    let ptr = &mut ctx as *mut TopmostEnumCtx<'_>;
    unsafe {
        let _ = EnumWindows(Some(enum_topmost_windows_proc), LPARAM(ptr as isize));
    }
    ctx.out
}

pub fn restore_foreground_window(hwnd_raw: isize) {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Reliably bring our own Super Panel HWND to foreground even under Windows Foreground Lock
/// so WebView2 always receives keyboard & wheel input and the previous window receives
/// `WM_CAPTURECHANGED` cleanly.
pub fn force_foreground_window(hwnd_raw: isize) {
    let target = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if !IsWindow(Some(target)).as_bool() {
            return;
        }
        let fg = GetForegroundWindow();
        if fg == target {
            return;
        }
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(fg_tid, cur_tid, true).as_bool();
        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);
        if attached {
            let _ = AttachThreadInput(fg_tid, cur_tid, false);
        }
    }
}

/// Returns true when the given foreground window belongs to a Windows UAC / security consent UI
/// or an elevated process inaccessible under UIPI (where sending Ctrl+C or popping an overlay
/// could interfere with elevation dialogs).
pub fn is_uac_or_elevated_foreground(hwnd_raw: isize, exe_name: &str, pid: u32) -> bool {
    let lower = exe_name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "consent.exe" | "credentialuibroker.exe" | "lockapp.exe" | "logonui.exe"
    ) {
        return true;
    }
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
        return false;
    }
    // From a standard medium-integrity process, OpenProcess(PROCESS_QUERY_INFORMATION) fails with
    // ERROR_ACCESS_DENIED on elevated (Administrator) or protected processes.
    unsafe {
        match OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) {
            Ok(handle) => {
                let _ = CloseHandle(handle);
                false
            }
            Err(_) => true,
        }
    }
}

/// Returns true while the physical right mouse button is currently held down.
/// Mirrors AHK's `GetKeyState("RButton", "P")` so we never switch the active foreground window
/// mid-hold (which would cause default `CoordMode, Mouse, Window` drag-scroll scripts to compute
/// a fake coordinate jump and fire `{wheeldown 15}` into the browser underneath).
pub fn is_right_button_physically_down() -> bool {
    unsafe { (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0 }
}

/// Fast, non-intrusive detection of running AutoHotkey v1/v2 scripts (via their standard hidden
/// top-level window class `AutoHotkey`) so we can enable zero-edit coexistence behavior.
pub fn is_autohotkey_running() -> bool {
    unsafe {
        FindWindowW(w!("AutoHotkey"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
    }
}

/// Returns true when another Windows process with `pid` is still alive.
/// Uses `PROCESS_QUERY_LIMITED_INFORMATION` so it succeeds even across UAC integrity levels.
pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code).is_ok();
        let _ = CloseHandle(handle);
        ok && exit_code == 259 // STILL_ACTIVE
    }
}

/// Returns true when the current OmniAssistant process is running with Administrator (High IL)
/// privileges.
pub fn is_current_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Returns true when a running AutoHotkey process appears to be elevated (Administrator) while
/// OmniAssistant is running at standard (Medium) integrity level.
pub fn is_autohotkey_elevated_above_self() -> bool {
    if is_current_process_elevated() {
        return false;
    }
    unsafe {
        let Ok(hwnd) = FindWindowW(w!("AutoHotkey"), PCWSTR::null()) else {
            return false;
        };
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        match OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) {
            Ok(h) => {
                let _ = CloseHandle(h);
                false
            }
            Err(_) => true,
        }
    }
}

/// Relaunch the current executable with Windows UAC elevation (`runas`). Only invoked when the
/// user explicitly clicks the optional tray/settings button for elevated-window parity.
pub fn relaunch_as_administrator(exe_path: &str) -> Result<(), String> {
    let exe_wide: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            PCWSTR(exe_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err("未能请求管理员权限启动（可能已取消 UAC 授权）".to_string());
    }
    Ok(())
}

/// Returns effective DPI scale percentage (e.g. 100, 125, 150, 200) for the monitor containing
/// physical point `(x, y)` so radial wheel deadzone & outer boundary align pixel-for-pixel with
/// the rendered logical SVG wheel on multi-DPI Windows displays.
pub fn get_dpi_scale_pct_at(x: i32, y: i32) -> u32 {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if hmon.0.is_null() {
            return 100;
        }
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0 {
            ((dpi_x * 100 + 48) / 96).clamp(100, 400)
        } else {
            100
        }
    }
}

/// Fast (< 0.05ms, zero-allocation) single-monitor query at physical point `(x, y)`.
/// Safe to invoke inside `WH_MOUSE_LL` / `WM_INPUT` so the gesture state machine and radial window
/// placement share the exact same `MonitorWorkArea` & `visual_center` truth source.
pub fn monitor_work_area_at(x: i32, y: i32) -> MonitorWorkArea {
    let fallback = MonitorWorkArea {
        work_area: ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        },
        scale_factor: 1.0,
    };
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if hmon.0.is_null() {
            return fallback;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut info).as_bool() {
            return fallback;
        }
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let scale_factor = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
            .is_ok()
            && dpi_x > 0
        {
            (dpi_x as f64) / 96.0
        } else {
            1.0
        };
        let r = info.rcWork;
        MonitorWorkArea {
            work_area: ScreenRect {
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(1),
                height: (r.bottom - r.top).max(1),
            },
            scale_factor,
        }
    }
}

pub fn enumerate_monitor_work_areas() -> Vec<MonitorWorkArea> {
    let mut monitors: Vec<MonitorWorkArea> = Vec::new();
    let ptr = &mut monitors as *mut Vec<MonitorWorkArea>;
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_enum_proc), LPARAM(ptr as isize));
    }
    monitors
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let out = &mut *(data.0 as *mut Vec<MonitorWorkArea>);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmonitor, &mut info).as_bool() {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let scale_factor = if GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
            .is_ok()
            && dpi_x > 0
        {
            (dpi_x as f64) / 96.0
        } else {
            1.0
        };
        let r = info.rcWork;
        out.push(MonitorWorkArea {
            work_area: ScreenRect {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
            },
            scale_factor,
        });
    }
    BOOL(1)
}
