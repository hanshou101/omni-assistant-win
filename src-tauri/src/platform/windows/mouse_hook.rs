use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LCONTROL, VK_RCONTROL};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KillTimer, PostThreadMessageW, SetTimer,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN,
    WM_XBUTTONUP,
};

use crate::core::gesture::{
    CtrlKeyEvent, DoubleTapCtrlMachine, GestureConfig, MouseEvent, MouseGestureMachine,
    SideButtonTrigger, TriggerActivation,
};
use crate::core::protocol::{ScreenRect, TriggerSource};
use crate::platform::windows::foreground;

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

/// Lock-free atomic bounds of OmniAssistant's own visible windows so WH_MOUSE_LL can decide in
/// nanoseconds whether the cursor is inside our own UI (never blocking or calling Win32 window APIs).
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
        // Small 4px safety margin for window shadow / border clicks
        let margin = 4;
        x >= px - margin && x <= px + pw + margin && y >= py - margin && y <= py + ph + margin
    }
}

struct HookThreadState {
    machine: MouseGestureMachine,
    ctrl_machine: DoubleTapCtrlMachine,
    shared_cfg: Arc<SharedHookConfig>,
    own_ui: Arc<SharedOwnUiGuard>,
    trigger_tx: mpsc::SyncSender<TriggerActivation>,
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
}

static TRACKING_MOTION: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HOOK_STATE: RefCell<Option<HookThreadState>> = const { RefCell::new(None) };
}

/// Dedicated OS thread hosting `WH_MOUSE_LL` + non-swallowing `WH_KEYBOARD_LL` (Double-Tap Ctrl)
/// with O(1) microsecond callbacks + separate worker dispatch.
pub struct WinMouseHook {
    thread_id: Arc<AtomicU32>,
    shared_cfg: Arc<SharedHookConfig>,
    own_ui: Arc<SharedOwnUiGuard>,
}

impl WinMouseHook {
    pub fn start<F>(config: GestureConfig, on_trigger: F) -> Result<Self, String>
    where
        F: Fn(TriggerActivation) + Send + 'static,
    {
        let shared_cfg = Arc::new(SharedHookConfig::new(config));
        let own_ui = Arc::new(SharedOwnUiGuard::new());
        let thread_id = Arc::new(AtomicU32::new(0));
        let (trigger_tx, trigger_rx) = mpsc::sync_channel::<TriggerActivation>(16);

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

        std::thread::Builder::new()
            .name("omni-mouse-hook".to_string())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_clone.store(tid, Ordering::SeqCst);

                let init_cfg = cfg_clone.load();
                TRACKING_MOTION.store(false, Ordering::Relaxed);
                HOOK_STATE.with(|slot| {
                    *slot.borrow_mut() = Some(HookThreadState {
                        machine: MouseGestureMachine::new(init_cfg),
                        ctrl_machine: DoubleTapCtrlMachine::new(init_cfg.double_tap_ctrl_enabled),
                        shared_cfg: cfg_clone,
                        own_ui: own_ui_clone,
                        trigger_tx,
                        start_instant: Instant::now(),
                        active_timer_id: 0,
                    });
                });

                let mouse_hook = match unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0)
                } {
                    Ok(h) => h,
                    Err(e) => {
                        let _ =
                            init_tx.send(Err(format!("SetWindowsHookExW(WH_MOUSE_LL) 失败: {e}")));
                        return;
                    }
                };

                // Optional non-swallowing keyboard observer for Double-Tap Ctrl (zero conflict with mouse hooks).
                let kbd_hook = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), None, 0).ok()
                };
                if kbd_hook.is_none() {
                    tracing::warn!(
                        "SetWindowsHookExW(WH_KEYBOARD_LL) failed; double-tap Ctrl disabled"
                    );
                }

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
                                    TRACKING_MOTION.store(
                                        state.machine.is_tracking_motion(),
                                        Ordering::Relaxed,
                                    );
                                    state.apply_timer_actions(
                                        decision.arm_timer_ms,
                                        decision.cancel_timer,
                                    );
                                    if let Some(act) = decision.trigger {
                                        let _ = state.trigger_tx.try_send(act);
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

                if let Some(kh) = kbd_hook {
                    unsafe {
                        let _ = UnhookWindowsHookEx(kh);
                    }
                }
                unsafe {
                    let _ = UnhookWindowsHookEx(mouse_hook);
                }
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
}

impl Drop for WinMouseHook {
    fn drop(&mut self) {
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Low-level mouse hook callback.
/// Microsecond O(1) non-blocking execution: fast-paths idle WM_MOUSEMOVE, respects OwnUiGuard so
/// mouse actions inside our Super Panel never self-trigger or conflict with scrolling, and never
/// blocks inside the hook proc.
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

    // Mouse clicks or wheel scrolls invalidate any in-progress Ctrl tap (prevents Ctrl+Click / Ctrl+Wheel false triggers)
    if matches!(msg_id, WM_LBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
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

        if matches!(msg_id, WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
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
        TRACKING_MOTION.store(state.machine.is_tracking_motion(), Ordering::Relaxed);
        state.apply_timer_actions(decision.arm_timer_ms, decision.cancel_timer);
        if let Some(act) = decision.trigger {
            let _ = state.trigger_tx.try_send(act);
        }
        decision.swallow
    });

    if swallow {
        LRESULT(1)
    } else {
        CallNextHookEx(None, n_code, w_param, l_param)
    }
}

/// Read-only, non-swallowing keyboard hook observer for Double-Tap Ctrl.
/// ALWAYS delegates to `CallNextHookEx` so it can never block or break any app or AHK hotkey.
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
