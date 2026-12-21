use std::ffi::c_void;
use std::mem::size_of;

use windows::core::BOOL;
use windows::Graphics::Capture::GraphicsCaptureSession;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HGDIOBJ,
    ROP_CODE, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::core::protocol::ScreenRect;
use crate::core::snip::{SnapCandidateKind, SnapCandidateRect};

#[derive(Debug, Clone)]
pub struct VirtualDesktopCapture {
    pub bounds: ScreenRect,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub wgc_supported: bool,
}

/// Check if Windows.Graphics.Capture (`GraphicsCaptureSession::IsSupported`) is available on this OS.
pub fn is_windows_graphics_capture_supported() -> bool {
    GraphicsCaptureSession::IsSupported().unwrap_or(false)
}

/// Capture the entire multi-monitor virtual desktop cleanly using Win32 GDI `BitBlt`
/// (`SRCCOPY | CAPTUREBLT`) into a 32bpp top-down DIBSection.
/// Supports negative multi-monitor coordinates and mixed DPI scaling without triggering
/// Win10's mandatory WGC yellow capture border during instant screenshot freeze-frames.
pub fn capture_virtual_desktop() -> Result<VirtualDesktopCapture, String> {
    let wgc_supported = is_windows_graphics_capture_supported();

    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);

        if vw <= 0 || vh <= 0 {
            return Err(format!("无效虚拟桌面尺寸: {vw}x{vh}"));
        }

        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return Err("无法获取屏幕 DC (GetDC)".to_string());
        }

        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.0.is_null() {
            let _ = ReleaseDC(None, screen_dc);
            return Err("无法创建内存 DC (CreateCompatibleDC)".to_string());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw,
                // Negative biHeight creates a top-down DIB so row 0 is the top scanline
                biHeight: -vh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            ..Default::default()
        };

        let mut bits_ptr: *mut c_void = std::ptr::null_mut();
        let hbitmap =
            match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
                Ok(hb) => hb,
                Err(e) => {
                    let _ = DeleteDC(mem_dc);
                    let _ = ReleaseDC(None, screen_dc);
                    return Err(format!("CreateDIBSection 失败: {e}"));
                }
            };

        if bits_ptr.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbitmap.0));
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return Err("CreateDIBSection 返回空像素指针".to_string());
        }

        let old_obj = SelectObject(mem_dc, HGDIOBJ(hbitmap.0));
        let blt_res = BitBlt(
            mem_dc,
            0,
            0,
            vw,
            vh,
            Some(screen_dc),
            vx,
            vy,
            ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0),
        );

        let pixel_count = (vw as usize) * (vh as usize);
        let byte_len = pixel_count * 4;
        let bgra_slice = std::slice::from_raw_parts(bits_ptr as *const u8, byte_len);

        let mut rgba = vec![0u8; byte_len];
        for i in 0..pixel_count {
            let base = i * 4;
            rgba[base] = bgra_slice[base + 2]; // R
            rgba[base + 1] = bgra_slice[base + 1]; // G
            rgba[base + 2] = bgra_slice[base]; // B
            rgba[base + 3] = 255; // Opaque desktop frame
        }

        let _ = SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(HGDIOBJ(hbitmap.0));
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        blt_res.map_err(|e| format!("BitBlt 截屏失败: {e}"))?;

        Ok(VirtualDesktopCapture {
            bounds: ScreenRect {
                x: vx,
                y: vy,
                width: vw,
                height: vh,
            },
            width: vw as u32,
            height: vh as u32,
            rgba,
            wgc_supported,
        })
    }
}

struct EnumWinContext {
    exclude_pid: u32,
    rects: Vec<SnapCandidateRect>,
}

/// Enumerate visible, non-minimized, non-cloaked top-level window bounds in Z-order
/// using `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` (accurate shadow-free borders).
pub fn enumerate_visible_window_rects(exclude_pid: u32) -> Vec<SnapCandidateRect> {
    let mut ctx = EnumWinContext {
        exclude_pid,
        rects: Vec::new(),
    };
    let ptr = &mut ctx as *mut EnumWinContext;
    unsafe {
        let _ = EnumWindows(Some(enum_window_proc), LPARAM(ptr as isize));
    }
    ctx.rects
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumWinContext);
    if ctx.rects.len() >= 120 {
        return BOOL(0);
    }
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == ctx.exclude_pid {
        return BOOL(1);
    }

    // Skip UWP / virtual-desktop cloaked windows
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }

    let mut rect = RECT::default();
    let got_rect = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut RECT as *mut c_void,
        size_of::<RECT>() as u32,
    )
    .is_ok()
        || GetWindowRect(hwnd, &mut rect).is_ok();

    if !got_rect {
        return BOOL(1);
    }

    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    if w >= 24 && h >= 24 {
        let title = read_window_title_short(hwnd);
        ctx.rects.push(SnapCandidateRect {
            rect: ScreenRect {
                x: rect.left,
                y: rect.top,
                width: w,
                height: h,
            },
            kind: SnapCandidateKind::Window,
            label: if title.is_empty() { None } else { Some(title) },
        });
    }

    BOOL(1)
}

unsafe fn read_window_title_short(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let capped = (len as usize).min(120);
    let mut buf = vec![0u16; capped + 1];
    let copied = GetWindowTextW(hwnd, &mut buf);
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..copied as usize])
}
