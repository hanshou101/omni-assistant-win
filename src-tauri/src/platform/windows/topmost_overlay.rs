use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateFontW, CreatePen, CreateRectRgn, CreateRoundRectRgn,
    CreateSolidBrush, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect, InvalidateRect, LineTo,
    MoveToEx, RoundRect, SelectObject, SetBkMode, SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
    FF_SWISS, FW_BOLD, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RGN_DIFF, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindow, GetWindowLongW, IsIconic, IsWindow, IsWindowVisible, KillTimer, LoadCursorW,
    PostThreadMessageW, RegisterClassW, SetCursor, SetLayeredWindowAttributes, SetTimer,
    SetWindowPos, ShowWindow, TranslateMessage, UnregisterClassW, CHILDID_SELF,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, GWL_EXSTYLE,
    GW_HWNDPREV, HTTRANSPARENT, HWND_TOPMOST, IDC_HAND, LWA_ALPHA, MA_NOACTIVATE, MSG,
    OBJID_WINDOW, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_PAINT, WM_QUIT, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::protocol::ScreenRect;
use crate::core::topmost::{
    compute_topmost_indicator_layout, parse_hex_color_rgb, TopmostVisualConfig, TopmostWindowInfo,
};
use crate::platform::windows::{foreground, quick_popup};

const BORDER_WND_CLASS: PCWSTR = w!("OmniTopmostBorderV1");
const BADGE_WND_CLASS: PCWSTR = w!("OmniTopmostBadgeV1");

const WM_TOPMOST_SYNC: u32 = WM_APP + 61;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_SWEEP_ID: usize = 1;
const SWEEP_INTERVAL_MS: u32 = 350;

fn rgb_to_colorref(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(((b as u32) << 16) | ((g as u32) << 8) | (r as u32))
}

struct TargetOverlayWindows {
    border_hwnd: Option<HWND>,
    badge_hwnd: Option<HWND>,
    last_border_rect: Option<ScreenRect>,
    last_border_thickness: i32,
    last_badge_rect: Option<ScreenRect>,
    visible: bool,
    badge_hovered: bool,
    tracking_mouse_leave: bool,
}

impl TargetOverlayWindows {
    fn new() -> Self {
        Self {
            border_hwnd: None,
            badge_hwnd: None,
            last_border_rect: None,
            last_border_thickness: 0,
            last_badge_rect: None,
            visible: false,
            badge_hovered: false,
            tracking_mouse_leave: false,
        }
    }

    unsafe fn destroy_all(&mut self) {
        if let Some(h) = self.border_hwnd.take() {
            let _ = DestroyWindow(h);
        }
        if let Some(h) = self.badge_hwnd.take() {
            let _ = DestroyWindow(h);
        }
        self.visible = false;
        self.last_border_rect = None;
        self.last_badge_rect = None;
    }
}

struct SharedOverlayState {
    config: Mutex<TopmostVisualConfig>,
    managed_hwnds: Mutex<HashSet<isize>>,
}

struct OverlayThreadState {
    hinst: HINSTANCE,
    shared: Arc<SharedOverlayState>,
    config: TopmostVisualConfig,
    overlays: HashMap<isize, TargetOverlayWindows>,
    badge_to_target: HashMap<isize, isize>,
    last_inventory: Vec<TopmostWindowInfo>,
    on_unpin_clicked: Arc<dyn Fn(isize) + Send + Sync>,
    on_inventory_changed: Arc<dyn Fn(Vec<TopmostWindowInfo>) + Send + Sync>,
    last_full_enum: Instant,
}

thread_local! {
    static OVERLAY_STATE: RefCell<Option<OverlayThreadState>> = const { RefCell::new(None) };
}

impl OverlayThreadState {
    fn reload_config(&mut self) -> bool {
        let next = self
            .shared
            .config
            .lock()
            .map(|c| c.clone())
            .unwrap_or_default();
        if next != self.config {
            self.config = next;
            return true;
        }
        false
    }

    fn managed_snapshot(&self) -> HashSet<isize> {
        self.shared
            .managed_hwnds
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    fn own_overlay_hwnds(&self) -> HashSet<isize> {
        let mut set = HashSet::with_capacity(self.overlays.len() * 2);
        for ov in self.overlays.values() {
            if let Some(h) = ov.border_hwnd {
                set.insert(h.0 as isize);
            }
            if let Some(h) = ov.badge_hwnd {
                set.insert(h.0 as isize);
            }
        }
        set
    }

    unsafe fn find_z_insert_after(&self, target_raw: isize, own_set: &HashSet<isize>) -> HWND {
        let mut cur = HWND(target_raw as *mut c_void);
        for _ in 0..16 {
            let Ok(prev) = GetWindow(cur, GW_HWNDPREV) else {
                return HWND_TOPMOST;
            };
            if prev.0.is_null() {
                return HWND_TOPMOST;
            }
            let prev_raw = prev.0 as isize;
            if own_set.contains(&prev_raw) {
                cur = prev;
                continue;
            }
            // Only insert relative to `prev` if `prev` is also in the TopMost band;
            // otherwise stay at HWND_TOPMOST so our indicator stays above the TopMost target.
            let prev_ex = GetWindowLongW(prev, GWL_EXSTYLE) as u32;
            if (prev_ex & WS_EX_TOPMOST.0) != 0 {
                return prev;
            }
            return HWND_TOPMOST;
        }
        HWND_TOPMOST
    }

    unsafe fn ensure_border_window(&self) -> Option<HWND> {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            BORDER_WND_CLASS,
            w!("OmniTopmostBorder"),
            WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(self.hinst),
            None,
        )
        .ok()?;
        if hwnd.0.is_null() {
            return None;
        }
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 228, LWA_ALPHA);
        Some(hwnd)
    }

    unsafe fn ensure_badge_window(&self) -> Option<HWND> {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            BADGE_WND_CLASS,
            w!("📌 已置顶"),
            WS_POPUP,
            0,
            0,
            88,
            22,
            None,
            None,
            Some(self.hinst),
            None,
        )
        .ok()?;
        if hwnd.0.is_null() {
            return None;
        }
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 246, LWA_ALPHA);
        Some(hwnd)
    }

    unsafe fn sync_single_target(
        &mut self,
        target_raw: isize,
        force_repaint: bool,
        own_set: &HashSet<isize>,
    ) {
        let target_hwnd = HWND(target_raw as *mut c_void);
        let alive = IsWindow(Some(target_hwnd)).as_bool()
            && IsWindowVisible(target_hwnd).as_bool()
            && foreground::is_window_topmost(target_raw);

        if !alive {
            if let Some(mut ov) = self.overlays.remove(&target_raw) {
                if let Some(bh) = ov.badge_hwnd {
                    self.badge_to_target.remove(&(bh.0 as isize));
                }
                ov.destroy_all();
            }
            return;
        }

        let minimized = IsIconic(target_hwnd).as_bool();
        if minimized || (!self.config.border_enabled && !self.config.badge_enabled) {
            if let Some(ov) = self.overlays.get_mut(&target_raw) {
                if let Some(h) = ov.border_hwnd {
                    let _ = ShowWindow(h, SW_HIDE);
                }
                if let Some(h) = ov.badge_hwnd {
                    let _ = ShowWindow(h, SW_HIDE);
                }
                ov.visible = false;
            }
            return;
        }

        let Some(vis_rect) = quick_popup::get_window_visible_rect(target_raw) else {
            return;
        };
        if vis_rect.width < 40 || vis_rect.height < 30 {
            return;
        }

        let center_x = vis_rect.x + vis_rect.width / 2;
        let center_y = vis_rect.y + vis_rect.height / 2;
        let monitor = foreground::monitor_work_area_at(center_x, center_y);
        let layout = compute_topmost_indicator_layout(vis_rect, monitor);
        let insert_after = self.find_z_insert_after(target_raw, own_set);

        let want_border = self.config.border_enabled;
        let want_badge = self.config.badge_enabled;

        // Pre-create windows outside mutable borrow of `self.overlays`
        let need_border = want_border
            && self
                .overlays
                .get(&target_raw)
                .and_then(|o| o.border_hwnd)
                .is_none();
        let need_badge = want_badge
            && self
                .overlays
                .get(&target_raw)
                .and_then(|o| o.badge_hwnd)
                .is_none();

        let new_border = if need_border {
            self.ensure_border_window()
        } else {
            None
        };
        let new_badge = if need_badge {
            self.ensure_badge_window()
        } else {
            None
        };

        let ov = self
            .overlays
            .entry(target_raw)
            .or_insert_with(TargetOverlayWindows::new);

        if let Some(h) = new_border {
            ov.border_hwnd = Some(h);
        }
        if let Some(h) = new_badge {
            ov.badge_hwnd = Some(h);
            self.badge_to_target.insert(h.0 as isize, target_raw);
        }

        // 1. Update border frame window (hollow HRGN -> zero interior bitmap overhead, 100% click-through)
        if want_border {
            if let Some(bh) = ov.border_hwnd {
                let br = layout.border_rect;
                let size_changed = ov
                    .last_border_rect
                    .map(|p| p.width != br.width || p.height != br.height)
                    .unwrap_or(true)
                    || ov.last_border_thickness != layout.border_thickness;
                let rect_changed = ov.last_border_rect != Some(br);

                if size_changed {
                    let outer = CreateRectRgn(0, 0, br.width, br.height);
                    let t = layout.border_thickness;
                    let inner = CreateRectRgn(t, t, (br.width - t).max(t), (br.height - t).max(t));
                    let combined = CreateRectRgn(0, 0, 0, 0);
                    let _ = CombineRgn(Some(combined), Some(outer), Some(inner), RGN_DIFF);
                    let _ = DeleteObject(HGDIOBJ(outer.0));
                    let _ = DeleteObject(HGDIOBJ(inner.0));
                    // Win32 rule: OS owns `combined` when SetWindowRgn returns non-zero!
                    if SetWindowRgn(bh, Some(combined), true) == 0 {
                        let _ = DeleteObject(HGDIOBJ(combined.0));
                    }
                    ov.last_border_thickness = t;
                }

                let _ = SetWindowPos(
                    bh,
                    Some(insert_after),
                    br.x,
                    br.y,
                    br.width,
                    br.height,
                    SWP_NOACTIVATE,
                );
                if !ov.visible {
                    let _ = ShowWindow(bh, SW_SHOWNOACTIVATE);
                }
                if force_repaint || rect_changed || size_changed {
                    let _ = InvalidateRect(Some(bh), None, false);
                }
                ov.last_border_rect = Some(br);
            }
        } else if let Some(bh) = ov.border_hwnd {
            let _ = ShowWindow(bh, SW_HIDE);
        }

        // 2. Update clickable `📌 已置顶` pill badge window (placed right above border in Z-order)
        if want_badge {
            if let Some(ph) = ov.badge_hwnd {
                let pr = layout.badge_rect;
                let size_changed = ov
                    .last_badge_rect
                    .map(|p| p.width != pr.width || p.height != pr.height)
                    .unwrap_or(true);
                let rect_changed = ov.last_badge_rect != Some(pr);

                if size_changed {
                    let radius = (pr.height).max(10);
                    let rgn = CreateRoundRectRgn(0, 0, pr.width + 1, pr.height + 1, radius, radius);
                    if SetWindowRgn(ph, Some(rgn), true) == 0 {
                        let _ = DeleteObject(HGDIOBJ(rgn.0));
                    }
                }

                let _ = SetWindowPos(
                    ph,
                    Some(insert_after),
                    pr.x,
                    pr.y,
                    pr.width,
                    pr.height,
                    SWP_NOACTIVATE,
                );
                if !ov.visible {
                    let _ = ShowWindow(ph, SW_SHOWNOACTIVATE);
                }
                if force_repaint || rect_changed || size_changed {
                    let _ = InvalidateRect(Some(ph), None, false);
                }
                ov.last_badge_rect = Some(pr);
            }
        } else if let Some(ph) = ov.badge_hwnd {
            let _ = ShowWindow(ph, SW_HIDE);
        }

        ov.visible = true;
    }

    unsafe fn full_sync(&mut self, force_repaint: bool) {
        let cfg_changed = self.reload_config();
        let repaint = force_repaint || cfg_changed;
        let managed = self.managed_snapshot();
        let windows = foreground::enumerate_topmost_user_windows(&managed);

        let active_set: HashSet<isize> = windows.iter().map(|w| w.hwnd).collect();
        let stale: Vec<isize> = self
            .overlays
            .keys()
            .copied()
            .filter(|h| !active_set.contains(h))
            .collect();
        for h in stale {
            if let Some(mut ov) = self.overlays.remove(&h) {
                if let Some(bh) = ov.badge_hwnd {
                    self.badge_to_target.remove(&(bh.0 as isize));
                }
                ov.destroy_all();
            }
        }

        // Prune dead HWNDs from `managed_hwnds` so memory never grows unboundedly
        if let Ok(mut guard) = self.shared.managed_hwnds.lock() {
            guard.retain(|&h| {
                let hw = HWND(h as *mut c_void);
                IsWindow(Some(hw)).as_bool() && foreground::is_window_topmost(h)
            });
        }

        let own_set = self.own_overlay_hwnds();
        for w in &windows {
            self.sync_single_target(w.hwnd, repaint, &own_set);
        }

        self.last_full_enum = Instant::now();
        if windows != self.last_inventory {
            self.last_inventory = windows.clone();
            let cb = Arc::clone(&self.on_inventory_changed);
            let _ = std::thread::Builder::new()
                .name("omni-topmost-inv".to_string())
                .spawn(move || {
                    cb(windows);
                });
        }
    }

    unsafe fn destroy_all_overlays(&mut self) {
        for (_, mut ov) in self.overlays.drain() {
            ov.destroy_all();
        }
        self.badge_to_target.clear();
    }
}

pub struct WinTopmostOverlay {
    thread_id: Arc<AtomicU32>,
    shared: Arc<SharedOverlayState>,
    stopped: Arc<AtomicBool>,
}

impl WinTopmostOverlay {
    pub fn start<U, I>(
        initial_config: TopmostVisualConfig,
        on_unpin_clicked: U,
        on_inventory_changed: I,
    ) -> Result<Self, String>
    where
        U: Fn(isize) + Send + Sync + 'static,
        I: Fn(Vec<TopmostWindowInfo>) + Send + Sync + 'static,
    {
        let shared = Arc::new(SharedOverlayState {
            config: Mutex::new(initial_config.clone()),
            managed_hwnds: Mutex::new(HashSet::new()),
        });
        let thread_id = Arc::new(AtomicU32::new(0));
        let stopped = Arc::new(AtomicBool::new(false));
        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();

        let shared_t = Arc::clone(&shared);
        let tid_t = Arc::clone(&thread_id);
        let stopped_t = Arc::clone(&stopped);
        let on_unpin_arc: Arc<dyn Fn(isize) + Send + Sync> = Arc::new(on_unpin_clicked);
        let on_inv_arc: Arc<dyn Fn(Vec<TopmostWindowInfo>) + Send + Sync> =
            Arc::new(on_inventory_changed);

        std::thread::Builder::new()
            .name("omni-topmost-overlay".to_string())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_t.store(tid, Ordering::SeqCst);

                let hinst = match unsafe { GetModuleHandleW(PCWSTR::null()) } {
                    Ok(m) => HINSTANCE(m.0),
                    Err(e) => {
                        let _ = init_tx.send(Err(format!("GetModuleHandleW 失败: {e}")));
                        return;
                    }
                };

                unsafe {
                    let wc_border = WNDCLASSW {
                        lpfnWndProc: Some(border_wnd_proc),
                        hInstance: hinst,
                        lpszClassName: BORDER_WND_CLASS,
                        ..Default::default()
                    };
                    let _ = RegisterClassW(&wc_border);

                    let wc_badge = WNDCLASSW {
                        lpfnWndProc: Some(badge_wnd_proc),
                        hInstance: hinst,
                        lpszClassName: BADGE_WND_CLASS,
                        ..Default::default()
                    };
                    let _ = RegisterClassW(&wc_badge);
                }

                OVERLAY_STATE.with(|slot| {
                    *slot.borrow_mut() = Some(OverlayThreadState {
                        hinst,
                        shared: shared_t,
                        config: initial_config,
                        overlays: HashMap::new(),
                        badge_to_target: HashMap::new(),
                        last_inventory: Vec::new(),
                        on_unpin_clicked: on_unpin_arc,
                        on_inventory_changed: on_inv_arc,
                        last_full_enum: Instant::now(),
                    });
                });

                let mut hooks: Vec<HWINEVENTHOOK> = Vec::new();
                unsafe {
                    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                    for (min_ev, max_ev) in [
                        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                        (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
                        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
                        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
                    ] {
                        let h = SetWinEventHook(
                            min_ev,
                            max_ev,
                            None,
                            Some(win_event_proc),
                            0,
                            0,
                            flags,
                        );
                        if !h.0.is_null() {
                            hooks.push(h);
                        }
                    }
                }

                let timer_id = unsafe { SetTimer(None, TIMER_SWEEP_ID, SWEEP_INTERVAL_MS, None) };

                // Initial discovery sweep so pre-existing topmost windows appear immediately on launch
                OVERLAY_STATE.with(|slot| {
                    if let Some(state) = slot.borrow_mut().as_mut() {
                        unsafe {
                            state.full_sync(true);
                        }
                    }
                });

                let _ = init_tx.send(Ok(()));

                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0).0 } > 0 {
                    if msg.message == WM_TOPMOST_SYNC {
                        OVERLAY_STATE.with(|slot| {
                            if let Some(state) = slot.borrow_mut().as_mut() {
                                unsafe {
                                    state.full_sync(true);
                                }
                            }
                        });
                    } else if msg.message == WM_TIMER && msg.wParam.0 == timer_id {
                        OVERLAY_STATE.with(|slot| {
                            if let Some(state) = slot.borrow_mut().as_mut() {
                                // Fast sync every 350ms when windows are pinned, or discovery sweep every 1400ms when idle
                                if !state.overlays.is_empty()
                                    || state.last_full_enum.elapsed() >= Duration::from_millis(1400)
                                {
                                    unsafe {
                                        state.full_sync(false);
                                    }
                                }
                            }
                        });
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                if timer_id != 0 {
                    unsafe {
                        let _ = KillTimer(None, timer_id);
                    }
                }
                for h in hooks {
                    unsafe {
                        let _ = UnhookWinEvent(h);
                    }
                }
                OVERLAY_STATE.with(|slot| {
                    if let Some(mut state) = slot.borrow_mut().take() {
                        unsafe {
                            state.destroy_all_overlays();
                        }
                    }
                });
                unsafe {
                    let _ = UnregisterClassW(BORDER_WND_CLASS, Some(hinst));
                    let _ = UnregisterClassW(BADGE_WND_CLASS, Some(hinst));
                }
                stopped_t.store(true, Ordering::SeqCst);
            })
            .map_err(|e| format!("failed to spawn topmost overlay thread: {e}"))?;

        init_rx
            .recv()
            .map_err(|_| "topmost overlay thread exited unexpectedly during init".to_string())??;

        Ok(Self {
            thread_id,
            shared,
            stopped,
        })
    }

    pub fn update_config(&self, config: TopmostVisualConfig) {
        if let Ok(mut guard) = self.shared.config.lock() {
            *guard = config;
        }
        self.request_sync();
    }

    pub fn mark_managed(&self, hwnd: isize, managed: bool) {
        if let Ok(mut guard) = self.shared.managed_hwnds.lock() {
            if managed {
                guard.insert(hwnd);
            } else {
                guard.remove(&hwnd);
            }
        }
        self.request_sync();
    }

    pub fn request_sync(&self) {
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 && !self.stopped.load(Ordering::Relaxed) {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_TOPMOST_SYNC, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn shutdown(&self) {
        let tid = self.thread_id.swap(0, Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            for _ in 0..40 {
                if self.stopped.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

impl Drop for WinTopmostOverlay {
    fn drop(&mut self) {
        self.shutdown();
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if hwnd.0.is_null() {
        return;
    }
    if id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
        return;
    }
    let hwnd_raw = hwnd.0 as isize;
    OVERLAY_STATE.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        match event {
            EVENT_OBJECT_LOCATIONCHANGE if state.overlays.contains_key(&hwnd_raw) => {
                let own_set = state.own_overlay_hwnds();
                state.sync_single_target(hwnd_raw, false, &own_set);
            }
            EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE | EVENT_SYSTEM_MINIMIZESTART
                if state.overlays.contains_key(&hwnd_raw) =>
            {
                state.full_sync(false);
            }
            EVENT_SYSTEM_MINIMIZEEND | EVENT_SYSTEM_MOVESIZEEND | EVENT_SYSTEM_FOREGROUND
                if state.overlays.contains_key(&hwnd_raw)
                    || foreground::is_window_topmost(hwnd_raw) =>
            {
                state.full_sync(false);
            }
            _ => {}
        }
    });
}

unsafe extern "system" fn border_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let color_hex = OVERLAY_STATE.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .map(|s| s.config.border_color.clone())
                        .unwrap_or_else(|| "#2F81F7".to_string())
                });
                let (r, g, b) = parse_hex_color_rgb(&color_hex);
                let brush = CreateSolidBrush(rgb_to_colorref(r, g, b));
                let _ = FillRect(hdc, &rc, brush);
                let _ = DeleteObject(HGDIOBJ(brush.0));
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

unsafe extern "system" fn badge_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let self_raw = hwnd.0 as isize;
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                let _ = SetCursor(Some(cur));
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, w_param, l_param)
        }
        WM_MOUSEMOVE => {
            let mut need_repaint = false;
            OVERLAY_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        if let Some(&target_raw) = state.badge_to_target.get(&self_raw) {
                            if let Some(ov) = state.overlays.get_mut(&target_raw) {
                                if !ov.badge_hovered {
                                    ov.badge_hovered = true;
                                    need_repaint = true;
                                }
                                if !ov.tracking_mouse_leave {
                                    let mut tme = TRACKMOUSEEVENT {
                                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                        dwFlags: TME_LEAVE,
                                        hwndTrack: hwnd,
                                        dwHoverTime: 0,
                                    };
                                    if TrackMouseEvent(&mut tme).is_ok() {
                                        ov.tracking_mouse_leave = true;
                                    }
                                }
                            }
                        }
                    }
                }
            });
            if need_repaint {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut need_repaint = false;
            OVERLAY_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        if let Some(&target_raw) = state.badge_to_target.get(&self_raw) {
                            if let Some(ov) = state.overlays.get_mut(&target_raw) {
                                ov.tracking_mouse_leave = false;
                                if ov.badge_hovered {
                                    ov.badge_hovered = false;
                                    need_repaint = true;
                                }
                            }
                        }
                    }
                }
            });
            if need_repaint {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let action = OVERLAY_STATE.with(|slot| {
                let guard = slot.try_borrow().ok()?;
                let state = guard.as_ref()?;
                let &target_raw = state.badge_to_target.get(&self_raw)?;
                Some((target_raw, Arc::clone(&state.on_unpin_clicked)))
            });
            if let Some((target_raw, cb)) = action {
                let _ = std::thread::Builder::new()
                    .name("omni-badge-unpin".to_string())
                    .spawn(move || {
                        cb(target_raw);
                    });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let (hovered, color_hex) = OVERLAY_STATE.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .map(|s| {
                            let hov = s
                                .badge_to_target
                                .get(&self_raw)
                                .and_then(|t| s.overlays.get(t))
                                .map(|o| o.badge_hovered)
                                .unwrap_or(false);
                            (hov, s.config.border_color.clone())
                        })
                        .unwrap_or((false, "#2F81F7".to_string()))
                });

                let (r, g, b) = if hovered {
                    (0xDC, 0x26, 0x26) // Warm coral-red hover cue: click to unpin!
                } else {
                    parse_hex_color_rgb(&color_hex)
                };
                let bg_color = rgb_to_colorref(r, g, b);
                let border_color = rgb_to_colorref(
                    r.saturating_sub(28),
                    g.saturating_sub(28),
                    b.saturating_sub(28),
                );
                let w = (rc.right - rc.left).max(1);
                let h = (rc.bottom - rc.top).max(1);

                let bg_brush = CreateSolidBrush(bg_color);
                let border_pen = CreatePen(PS_SOLID, 1, border_color);
                let old_brush = SelectObject(hdc, HGDIOBJ(bg_brush.0));
                let old_pen = SelectObject(hdc, HGDIOBJ(border_pen.0));
                let _ = RoundRect(hdc, 0, 0, w, h, h, h);

                // Optically center the vector icon + Chinese label inside the rounded pill
                let label_str = if hovered { "取消置顶" } else { "已置顶" };
                let font_h = -((h as f64 * 0.56).round().clamp(11.0, 20.0) as i32);
                let font = CreateFontW(
                    font_h,
                    0,
                    0,
                    0,
                    FW_BOLD.0 as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                    w!("Microsoft YaHei UI"),
                );
                let old_font = SelectObject(hdc, HGDIOBJ(font.0));
                let _ = SetBkMode(hdc, TRANSPARENT);
                let white = rgb_to_colorref(255, 255, 255);
                let _ = SetTextColor(hdc, white);

                // Approximate content width so icon + text sit optically centered in the pill
                let char_px = (h as f64 * 0.52).round() as i32;
                let text_w = (label_str.chars().count() as i32) * char_px;
                let icon_w = (h as f64 * 0.55).round() as i32;
                let gap = (h / 5).max(3);
                let content_w = icon_w + gap + text_w;
                let start_x = ((w - content_w) / 2).max(6);

                // Draw crisp vector pushpin (normal) or close-X (hover) glyph
                let icon_cx = start_x + icon_w / 2;
                let icon_cy = h / 2;
                let white_pen = CreatePen(PS_SOLID, (h / 14).max(1), white);
                let white_brush = CreateSolidBrush(white);
                let _ = SelectObject(hdc, HGDIOBJ(white_pen.0));
                let _ = SelectObject(hdc, HGDIOBJ(white_brush.0));
                if hovered {
                    let d = (h / 5).max(3);
                    let _ = MoveToEx(hdc, icon_cx - d, icon_cy - d, None);
                    let _ = LineTo(hdc, icon_cx + d + 1, icon_cy + d + 1);
                    let _ = MoveToEx(hdc, icon_cx + d, icon_cy - d, None);
                    let _ = LineTo(hdc, icon_cx - d - 1, icon_cy + d + 1);
                } else {
                    // Sleek geometric pushpin: rounded head + needle stem
                    let head_r = (h / 6).max(3);
                    let _ = Ellipse(
                        hdc,
                        icon_cx - head_r,
                        icon_cy - head_r - 2,
                        icon_cx + head_r + 1,
                        icon_cy + head_r - 1,
                    );
                    let _ = MoveToEx(hdc, icon_cx, icon_cy + head_r - 2, None);
                    let _ = LineTo(hdc, icon_cx, icon_cy + head_r + 4);
                }

                let mut text_utf16: Vec<u16> = label_str.encode_utf16().collect();
                let mut text_rc = RECT {
                    left: start_x + icon_w + gap,
                    top: 0,
                    right: w - 4,
                    bottom: h,
                };
                let _ = DrawTextW(
                    hdc,
                    &mut text_utf16,
                    &mut text_rc,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );

                // Restore & free GDI objects cleanly (zero GDI leaks!)
                let _ = SelectObject(hdc, old_font);
                let _ = SelectObject(hdc, old_brush);
                let _ = SelectObject(hdc, old_pen);
                let _ = DeleteObject(HGDIOBJ(font.0));
                let _ = DeleteObject(HGDIOBJ(white_pen.0));
                let _ = DeleteObject(HGDIOBJ(white_brush.0));
                let _ = DeleteObject(HGDIOBJ(border_pen.0));
                let _ = DeleteObject(HGDIOBJ(bg_brush.0));

                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}
