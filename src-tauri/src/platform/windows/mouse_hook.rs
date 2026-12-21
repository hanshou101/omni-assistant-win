use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LCONTROL, VK_RCONTROL};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    KillTimer, PostThreadMessageW, RegisterClassW, SetTimer, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, UnregisterClassW, HWND_MESSAGE, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, RI_MOUSE_HWHEEL, RI_MOUSE_RIGHT_BUTTON_DOWN,
    RI_MOUSE_RIGHT_BUTTON_UP, RI_MOUSE_WHEEL, WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_INPUT, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW,
};

use crate::core::gesture::{
    CtrlKeyEvent, DoubleTapCtrlMachine, GestureConfig, MouseEvent, MouseGestureMachine,
    SideButtonTrigger, TriggerActivation,
};
use crate::core::protocol::{ScreenRect, TriggerSource};
use crate::platform::windows::foreground;

const RAW_INPUT_WND_CLASS: PCWSTR = w!("OmniAssistantRawInputSinkV1");

struct SharedHookConfig {
    long_right_click_enabled: AtomicBool,
    long_right_click_ms: AtomicU64,
    move_tolerance_px: AtomicI32,
    middle_click_enabled: AtomicBool,
    double_tap_ctrl_enabled: AtomicBool,
    side_button_trigger: AtomicU8,
}

impl SharedHookConfig {
    fn encode_side(s: SideButtonTrigger) -> u8 {
        match s {
            SideButtonTrigger::None => 0,
            SideButtonTrigger::XButton1 => 1,
            SideButtonTrigger::XButton2 => 2,
        }
    }

    fn decode_side(v: u8) -> SideButtonTrigger {
        match v {
            1 => SideButtonTrigger::XButton1,
            2 => SideButtonTrigger::XButton2,
            _ => SideButtonTrigger::None,
        }
    }

    fn new(cfg: GestureConfig) -> Self {
        Self {
            long_right_click_enabled: AtomicBool::new(cfg.long_right_click_enabled),
            long_right_click_ms: AtomicU64::new(cfg.long_right_click_ms),
            move_tolerance_px: AtomicI32::new(cfg.move_tolerance_px),
            middle_click_enabled: AtomicBool::new(cfg.middle_click_enabled),
            double_tap_ctrl_enabled: AtomicBool::new(cfg.double_tap_ctrl_enabled),
            side_button_trigger: AtomicU8::new(Self::encode_side(cfg.side_button_trigger)),
        }
    }

    fn load(&self) -> GestureConfig {
        GestureConfig {
            long_right_click_enabled: self.long_right_click_enabled.load(Ordering::Relaxed),
            long_right_click_ms: self.long_right_click_ms.load(Ordering::Relaxed),
            move_tolerance_px: self.move_tolerance_px.load(Ordering::Relaxed),
            middle_click_enabled: self.middle_click_enabled.load(Ordering::Relaxed),
            double_tap_ctrl_enabled: self.double_tap_ctrl_enabled.load(Ordering::Relaxed),
            side_button_trigger: Self::decode_side(
                self.side_button_trigger.load(Ordering::Relaxed),
            ),
        }
    }

    fn store(&self, cfg: GestureConfig) {
        self.long_right_click_enabled
            .store(cfg.long_right_click_enabled, Ordering::Relaxed);
        self.long_right_click_ms
            .store(cfg.long_right_click_ms, Ordering::Relaxed);
        self.move_tolerance_px
            .store(cfg.move_tolerance_px, Ordering::Relaxed);
        self.middle_click_enabled
            .store(cfg.middle_click_enabled, Ordering::Relaxed);
        self.double_tap_ctrl_enabled
            .store(cfg.double_tap_ctrl_enabled, Ordering::Relaxed);
        self.side_button_trigger.store(
            Self::encode_side(cfg.side_button_trigger),
            Ordering::Relaxed,
        );
    }
}

/// Lock-free atomic bounds of OmniAssistant's own visible windows so WH_MOUSE_LL and WM_INPUT
/// decide in nanoseconds whether the cursor is inside our own UI (never blocking or calling
/// Win32 window-query APIs).
struct SharedOwnUiGuard {
    panel_visible: AtomicBool,
    overlay_active: AtomicBool,
    panel_x: AtomicI32,
    panel_y: AtomicI32,
    panel_w: AtomicI32,
    panel_h: AtomicI32,
}

impl SharedOwnUiGuard {
    fn new() -> Self {
        Self {
            panel_visible: AtomicBool::new(false),
            overlay_active: AtomicBool::new(false),
            panel_x: AtomicI32::new(0),
            panel_y: AtomicI32::new(0),
            panel_w: AtomicI32::new(0),
            panel_h: AtomicI32::new(0),
        }
    }

    fn set_panel_bounds(&self, visible: bool, rect: Option<ScreenRect>) {
        if let Some(r) = rect {
            self.panel_x.store(r.x, Ordering::Relaxed);
            self.panel_y.store(r.y, Ordering::Relaxed);
            self.panel_w.store(r.width, Ordering::Relaxed);
            self.panel_h.store(r.height, Ordering::Relaxed);
        }
        self.panel_visible.store(visible, Ordering::Release);
    }

    fn set_overlay_active(&self, active: bool) {
        self.overlay_active.store(active, Ordering::Release);
    }

    fn is_overlay_active(&self) -> bool {
        self.overlay_active.load(Ordering::Acquire)
    }

    fn point_in_own_ui(&self, x: i32, y: i32) -> bool {
        if self.overlay_active.load(Ordering::Acquire) {
            return true;
        }
        if !self.panel_visible.load(Ordering::Acquire) {
            return false;
        }
        let px = self.panel_x.load(Ordering::Relaxed);
        let py = self.panel_y.load(Ordering::Relaxed);
        let pw = self.panel_w.load(Ordering::Relaxed);
        let ph = self.panel_h.load(Ordering::Relaxed);
        if pw <= 0 || ph <= 0 {
            return false;
        }
        let margin = 4;
        x >= px - margin && x <= px + pw + margin && y >= py - margin && y <= py + ph + margin
    }
}

struct HookThreadState {
    machine: MouseGestureMachine,
    ctrl_machine: DoubleTapCtrlMachine,
    shared_cfg: Arc<SharedHookConfig>,
    own_ui: Arc<SharedOwnUiGuard>,
    ahk_detected: Arc<AtomicBool>,
    trigger_tx: mpsc::SyncSender<TriggerActivation>,
    on_coexist_right_up: Arc<dyn Fn() + Send + Sync>,
    start_instant: Instant,
    active_timer_id: usize,
}

impl HookThreadState {
    fn now_ms(&self) -> u64 {
        self.start_instant.elapsed().as_millis() as u64
    }

    fn sync_config(&mut self) {
        let cfg = self.shared_cfg.load();
        self.machine.update_config(cfg);
        self.ctrl_machine.set_enabled(cfg.double_tap_ctrl_enabled);
        if self.ahk_detected.load(Ordering::Relaxed) {
            self.machine.set_external_rbutton_hint(true);
        }
    }

    fn apply_timer_actions(&mut self, arm_ms: Option<u64>, cancel: bool) {
        if cancel && self.active_timer_id != 0 {
            unsafe {
                let _ = KillTimer(None, self.active_timer_id);
            }
            self.active_timer_id = 0;
        }
        if let Some(ms) = arm_ms {
            if self.active_timer_id != 0 {
                unsafe {
                    let _ = KillTimer(None, self.active_timer_id);
                }
            }
            let clamped = ms.clamp(50, 5000) as u32;
            let new_id = unsafe { SetTimer(None, 0, clamped, None) };
            self.active_timer_id = new_id;
        }
    }

    fn dispatch_decision(&mut self, decision: crate::core::gesture::GestureDecision) -> bool {
        TRACKING_MOTION.store(self.machine.is_tracking_motion(), Ordering::Relaxed);
        self.apply_timer_actions(decision.arm_timer_ms, decision.cancel_timer);
        if decision.post_coexist_right_up_shield {
            (self.on_coexist_right_up)();
        }
        if let Some(act) = decision.trigger {
            let _ = self.trigger_tx.try_send(act);
        }
        decision.swallow
    }
}

static TRACKING_MOTION: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HOOK_STATE: RefCell<Option<HookThreadState>> = const { RefCell::new(None) };
}

/// Dedicated OS thread hosting:
/// 1. Hidden message-only Raw Input sink (`RIDEV_INPUTSINK` on `HWND_MESSAGE`) — observes physical
///    right-button down/up & raw hardware deltas even when an upstream `WH_MOUSE_LL` hook (like an
///    AHK right-drag-scroll script) swallows `WM_RBUTTONDOWN`, enabling zero-edit coexistence!
/// 2. `WH_MOUSE_LL` low-level mouse hook — handles standard clicks, cancels on injected wheel
///    events, and swallows AHK's trailing fallback `Send {RButton}` after long-press triggers.
/// 3. Optional non-swallowing `WH_KEYBOARD_LL` observer (opt-in double-tap Ctrl).
pub struct WinMouseHook {
    thread_id: Arc<AtomicU32>,
    shared_cfg: Arc<SharedHookConfig>,
    own_ui: Arc<SharedOwnUiGuard>,
    raw_input_active: Arc<AtomicBool>,
    ahk_watcher_stop: Arc<AtomicBool>,
}

impl WinMouseHook {
    pub fn start<F, G>(
        config: GestureConfig,
        on_trigger: F,
        on_coexist_right_up: G,
    ) -> Result<Self, String>
    where
        F: Fn(TriggerActivation) + Send + 'static,
        G: Fn() + Send + Sync + 'static,
    {
        let shared_cfg = Arc::new(SharedHookConfig::new(config));
        let own_ui = Arc::new(SharedOwnUiGuard::new());
        let thread_id = Arc::new(AtomicU32::new(0));
        let raw_input_active = Arc::new(AtomicBool::new(false));
        let ahk_detected = Arc::new(AtomicBool::new(foreground::is_autohotkey_running()));
        let ahk_watcher_stop = Arc::new(AtomicBool::new(false));
        let (trigger_tx, trigger_rx) = mpsc::sync_channel::<TriggerActivation>(16);
        let on_coexist_arc: Arc<dyn Fn() + Send + Sync> = Arc::new(on_coexist_right_up);

        // Lightweight background AHK observer (every 5s) so coexistence activates immediately even
        // when AutoHotkey starts AFTER OmniAssistant — zero Win32 calls inside WH_MOUSE_LL!
        let ahk_flag_bg = Arc::clone(&ahk_detected);
        let ahk_stop_bg = Arc::clone(&ahk_watcher_stop);
        let _ = std::thread::Builder::new()
            .name("omni-ahk-observer".to_string())
            .spawn(move || {
                while !ahk_stop_bg.load(Ordering::Relaxed) {
                    ahk_flag_bg.store(foreground::is_autohotkey_running(), Ordering::Relaxed);
                    for _ in 0..25 {
                        if ahk_stop_bg.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                }
            });

        // Separate worker thread runs heavy UIA/COM/Clipboard probes — NEVER inside WH_MOUSE_LL!
        std::thread::Builder::new()
            .name("omni-trigger-worker".to_string())
            .spawn(move || {
                while let Ok(activation) = trigger_rx.recv() {
                    on_trigger(activation);
                }
            })
            .map_err(|e| format!("failed to spawn trigger worker thread: {e}"))?;

        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();
        let cfg_clone = Arc::clone(&shared_cfg);
        let own_ui_clone = Arc::clone(&own_ui);
        let tid_clone = Arc::clone(&thread_id);
        let raw_active_clone = Arc::clone(&raw_input_active);
        let ahk_clone = Arc::clone(&ahk_detected);

        std::thread::Builder::new()
            .name("omni-mouse-hook".to_string())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_clone.store(tid, Ordering::SeqCst);

                let init_cfg = cfg_clone.load();
                let mut machine = MouseGestureMachine::new(init_cfg);
                if ahk_clone.load(Ordering::Relaxed) {
                    machine.set_external_rbutton_hint(true);
                }

                TRACKING_MOTION.store(false, Ordering::Relaxed);
                HOOK_STATE.with(|slot| {
                    *slot.borrow_mut() = Some(HookThreadState {
                        machine,
                        ctrl_machine: DoubleTapCtrlMachine::new(init_cfg.double_tap_ctrl_enabled),
                        shared_cfg: cfg_clone,
                        own_ui: own_ui_clone,
                        ahk_detected: ahk_clone,
                        trigger_tx,
                        on_coexist_right_up: on_coexist_arc,
                        start_instant: Instant::now(),
                        active_timer_id: 0,
                    });
                });

                // 1. Register hidden message-only Raw Input window for zero-edit AHK coexistence
                let raw_sink = unsafe { create_raw_input_sink_window() };
                if raw_sink.is_some() {
                    raw_active_clone.store(true, Ordering::SeqCst);
                    tracing::info!(
                        "Raw Input mouse sink (RIDEV_INPUTSINK) registered for AHK coexistence"
                    );
                } else {
                    tracing::warn!(
                        "Raw Input mouse sink registration failed; falling back to WH_MOUSE_LL only"
                    );
                }

                // 2. Install WH_MOUSE_LL low-level mouse hook
                let mouse_hook = match unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0)
                } {
                    Ok(h) => h,
                    Err(e) => {
                        if let Some((hwnd, hinst)) = raw_sink {
                            unsafe {
                                let _ = DestroyWindow(hwnd);
                                let _ = UnregisterClassW(RAW_INPUT_WND_CLASS, Some(hinst));
                            }
                        }
                        let _ =
                            init_tx.send(Err(format!("SetWindowsHookExW(WH_MOUSE_LL) 失败: {e}")));
                        return;
                    }
                };

                // 3. Optional non-swallowing keyboard observer (opt-in Double-Tap Ctrl)
                let kbd_hook = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), None, 0).ok()
                };

                let _ = init_tx.send(Ok(()));

                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0).0 } > 0 {
                    if msg.message == WM_TIMER {
                        HOOK_STATE.with(|slot| {
                            if let Some(state) = slot.borrow_mut().as_mut() {
                                if state.active_timer_id != 0
                                    && msg.wParam.0 == state.active_timer_id
                                {
                                    let now_ms = state.now_ms();
                                    let in_own_ui = state.own_ui.is_overlay_active();
                                    let decision = state.machine.handle_with_guard(
                                        MouseEvent::TimerTick { now_ms },
                                        in_own_ui,
                                    );
                                    let _ = state.dispatch_decision(decision);
                                }
                            }
                        });
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                if let Some(kh) = kbd_hook {
                    unsafe {
                        let _ = UnhookWindowsHookEx(kh);
                    }
                }
                unsafe {
                    let _ = UnhookWindowsHookEx(mouse_hook);
                }
                if let Some((hwnd, hinst)) = raw_sink {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                        let _ = UnregisterClassW(RAW_INPUT_WND_CLASS, Some(hinst));
                    }
                }
                raw_active_clone.store(false, Ordering::SeqCst);
                TRACKING_MOTION.store(false, Ordering::Relaxed);
                HOOK_STATE.with(|slot| {
                    *slot.borrow_mut() = None;
                });
            })
            .map_err(|e| format!("failed to spawn mouse hook thread: {e}"))?;

        init_rx
            .recv()
            .map_err(|_| "mouse hook thread exited unexpectedly during init".to_string())??;

        Ok(Self {
            thread_id,
            shared_cfg,
            own_ui,
            raw_input_active,
            ahk_watcher_stop,
        })
    }

    pub fn update_config(&self, config: GestureConfig) {
        self.shared_cfg.store(config);
    }

    pub fn set_panel_bounds(&self, visible: bool, rect: Option<ScreenRect>) {
        self.own_ui.set_panel_bounds(visible, rect);
    }

    pub fn set_overlay_active(&self, active: bool) {
        self.own_ui.set_overlay_active(active);
    }

    pub fn is_raw_input_active(&self) -> bool {
        self.raw_input_active.load(Ordering::Relaxed)
    }
}

impl Drop for WinMouseHook {
    fn drop(&mut self) {
        self.ahk_watcher_stop.store(true, Ordering::SeqCst);
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe fn create_raw_input_sink_window() -> Option<(HWND, HINSTANCE)> {
    let hmod = GetModuleHandleW(PCWSTR::null()).ok()?;
    let hinst = HINSTANCE(hmod.0);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(raw_input_wnd_proc),
        hInstance: hinst,
        lpszClassName: RAW_INPUT_WND_CLASS,
        ..Default::default()
    };
    let _ = RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        RAW_INPUT_WND_CLASS,
        w!(""),
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        Some(hinst),
        None,
    )
    .ok()?;
    if hwnd.0.is_null() {
        return None;
    }

    let rid = [RAWINPUTDEVICE {
        usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
        usUsage: 0x02,     // HID_USAGE_GENERIC_MOUSE
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    }];
    if RegisterRawInputDevices(&rid, std::mem::size_of::<RAWINPUTDEVICE>() as u32).is_err() {
        let _ = DestroyWindow(hwnd);
        return None;
    }
    Some((hwnd, hinst))
}

/// Window proc for the hidden `HWND_MESSAGE` Raw Input sink.
/// Runs on the same thread as `WH_MOUSE_LL`, sharing `HOOK_STATE` with zero locks.
unsafe extern "system" fn raw_input_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT {
        let mut raw = RAWINPUT::default();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let res = GetRawInputData(
            HRAWINPUT(l_param.0 as *mut c_void),
            RID_INPUT,
            Some(&mut raw as *mut RAWINPUT as *mut c_void),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );
        // Ignore software-synthesized packets (`hDevice == NULL`, e.g. from SendInput) so AHK's
        // fallback `Send {RButton}` is never mistaken for a physical hardware right-button hold!
        if res != u32::MAX
            && res > 0
            && raw.header.dwType == RIM_TYPEMOUSE.0
            && !raw.header.hDevice.0.is_null()
        {
            let mouse = raw.data.mouse;
            let btn_flags = mouse.Anonymous.Anonymous.usButtonFlags as u32;
            let has_rdown = (btn_flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0;
            let has_rup = (btn_flags & RI_MOUSE_RIGHT_BUTTON_UP) != 0;
            let has_wheel = (btn_flags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL)) != 0;
            let tracking = TRACKING_MOTION.load(Ordering::Relaxed);
            let is_relative = (mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0) == 0;
            let has_delta = tracking && is_relative && (mouse.lLastX != 0 || mouse.lLastY != 0);

            if has_rdown || has_rup || has_wheel || has_delta {
                let cursor = foreground::get_cursor_pos();
                HOOK_STATE.with(|slot| {
                    let Ok(mut guard) = slot.try_borrow_mut() else {
                        return;
                    };
                    let Some(state) = guard.as_mut() else {
                        return;
                    };
                    if has_rdown {
                        state.sync_config();
                    }
                    let now_ms = state.now_ms();
                    let in_own_ui = state.own_ui.point_in_own_ui(cursor.x, cursor.y);

                    if has_rdown {
                        let d = state.machine.handle_with_guard(
                            MouseEvent::RawRightDown {
                                cursor_x: cursor.x,
                                cursor_y: cursor.y,
                                now_ms,
                            },
                            in_own_ui,
                        );
                        let _ = state.dispatch_decision(d);
                    }
                    if has_wheel {
                        let d = state.machine.handle_with_guard(
                            MouseEvent::Wheel {
                                now_ms,
                                injected: false,
                            },
                            in_own_ui,
                        );
                        let _ = state.dispatch_decision(d);
                    }
                    if has_delta {
                        let d = state.machine.handle_with_guard(
                            MouseEvent::RawMouseDelta {
                                dx: mouse.lLastX,
                                dy: mouse.lLastY,
                                cursor_x: cursor.x,
                                cursor_y: cursor.y,
                                now_ms,
                            },
                            in_own_ui,
                        );
                        let _ = state.dispatch_decision(d);
                    }
                    if has_rup {
                        let d = state.machine.handle_with_guard(
                            MouseEvent::RawRightUp {
                                cursor_x: cursor.x,
                                cursor_y: cursor.y,
                                now_ms,
                            },
                            in_own_ui,
                        );
                        let _ = state.dispatch_decision(d);
                    }
                });
            }
        }
        return LRESULT(0);
    }

    DefWindowProcW(hwnd, msg, w_param, l_param)
}

/// Low-level mouse hook callback.
/// Microsecond O(1) non-blocking execution: fast-paths idle WM_MOUSEMOVE, respects OwnUiGuard so
/// mouse actions inside our Super Panel never self-trigger or conflict with scrolling, cancels
/// long-press on AHK-injected wheel scrolls, and cleanly swallows trailing fallback injected
/// right-clicks after a coexistence-mode long-press trigger.
unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code < 0 {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let msg_id = w_param.0 as u32;

    // Ultra-fast path for idle WM_MOUSEMOVE (99.9% of mouse events on high-polling mice)
    if msg_id == WM_MOUSEMOVE && !TRACKING_MOTION.load(Ordering::Relaxed) {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    // Wheel events (including AHK-injected drag-scroll wheels) cancel any active right-hold
    // immediately AND invalidate any in-progress Ctrl tap. Never swallowed!
    if matches!(msg_id, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
        let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
        let injected = (info.flags & LLMHF_INJECTED) != 0;
        let tracking = TRACKING_MOTION.load(Ordering::Relaxed);
        HOOK_STATE.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                if let Some(state) = guard.as_mut() {
                    let now_ms = state.now_ms();
                    if tracking {
                        let d = state
                            .machine
                            .handle_with_guard(MouseEvent::Wheel { now_ms, injected }, false);
                        let _ = state.dispatch_decision(d);
                    }
                    if state.ctrl_machine.is_enabled() {
                        let _ = state
                            .ctrl_machine
                            .handle(CtrlKeyEvent::OtherInput { now_ms });
                    }
                }
            }
        });
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    if msg_id == WM_LBUTTONDOWN {
        HOOK_STATE.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                if let Some(state) = guard.as_mut() {
                    if state.ctrl_machine.is_enabled() {
                        let now_ms = state.now_ms();
                        let _ = state
                            .ctrl_machine
                            .handle(CtrlKeyEvent::OtherInput { now_ms });
                    }
                }
            }
        });
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    if !matches!(
        msg_id,
        WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_MOUSEMOVE
            | WM_MBUTTONDOWN
            | WM_MBUTTONUP
            | WM_XBUTTONDOWN
            | WM_XBUTTONUP
    ) {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
    let x = info.pt.x;
    let y = info.pt.y;
    let injected = (info.flags & LLMHF_INJECTED) != 0;
    let xbutton = ((info.mouseData >> 16) & 0xFFFF) as u16;

    let swallow = HOOK_STATE.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(state) = guard.as_mut() else {
            return false;
        };

        if matches!(msg_id, WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) && !injected {
            state.sync_config();
            if state.ctrl_machine.is_enabled() {
                let now_ms = state.now_ms();
                let _ = state
                    .ctrl_machine
                    .handle(CtrlKeyEvent::OtherInput { now_ms });
            }
        }

        let now_ms = state.now_ms();
        let in_own_ui = state.own_ui.point_in_own_ui(x, y);
        let event = match msg_id {
            WM_RBUTTONDOWN => MouseEvent::RightDown {
                x,
                y,
                now_ms,
                injected,
            },
            WM_RBUTTONUP => MouseEvent::RightUp {
                x,
                y,
                now_ms,
                injected,
            },
            WM_MOUSEMOVE => MouseEvent::MouseMove { x, y, now_ms },
            WM_MBUTTONDOWN => MouseEvent::MiddleDown {
                x,
                y,
                now_ms,
                injected,
            },
            WM_MBUTTONUP => MouseEvent::MiddleUp {
                x,
                y,
                now_ms,
                injected,
            },
            WM_XBUTTONDOWN => MouseEvent::XButtonDown {
                button: xbutton,
                x,
                y,
                now_ms,
                injected,
            },
            WM_XBUTTONUP => MouseEvent::XButtonUp {
                button: xbutton,
                x,
                y,
                now_ms,
                injected,
            },
            _ => return false,
        };

        let decision = state.machine.handle_with_guard(event, in_own_ui);
        state.dispatch_decision(decision)
    });

    if swallow {
        LRESULT(1)
    } else {
        CallNextHookEx(None, n_code, w_param, l_param)
    }
}

/// Read-only, non-swallowing keyboard hook observer for opt-in Double-Tap Ctrl.
/// ALWAYS delegates to `CallNextHookEx` so it can never block or break any app, IME, or AHK hotkey.
unsafe extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code >= 0 {
        let msg_id = w_param.0 as u32;
        if matches!(msg_id, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP) {
            let info = &*(l_param.0 as *const KBDLLHOOKSTRUCT);
            let vk = info.vkCode;
            let is_ctrl = vk == VK_LCONTROL.0 as u32
                || vk == VK_RCONTROL.0 as u32
                || vk == VK_CONTROL.0 as u32;
            let is_down = matches!(msg_id, WM_KEYDOWN | WM_SYSKEYDOWN);
            let injected = info.flags.contains(LLKHF_INJECTED);

            HOOK_STATE.with(|slot| {
                let Ok(mut guard) = slot.try_borrow_mut() else {
                    return;
                };
                let Some(state) = guard.as_mut() else {
                    return;
                };
                if is_ctrl && is_down {
                    state.sync_config();
                }
                if !state.ctrl_machine.is_enabled() {
                    return;
                }
                let now_ms = state.now_ms();
                let ev = if is_ctrl {
                    if is_down {
                        CtrlKeyEvent::CtrlDown { now_ms, injected }
                    } else {
                        CtrlKeyEvent::CtrlUp { now_ms, injected }
                    }
                } else if is_down {
                    CtrlKeyEvent::OtherInput { now_ms }
                } else {
                    return;
                };

                if state.ctrl_machine.handle(ev) && !state.own_ui.is_overlay_active() {
                    let cursor = foreground::get_cursor_pos();
                    let _ = state.trigger_tx.try_send(TriggerActivation {
                        source: TriggerSource::DoubleTapCtrl,
                        cursor,
                    });
                }
            });
        }
    }

    CallNextHookEx(None, n_code, w_param, l_param)
}
