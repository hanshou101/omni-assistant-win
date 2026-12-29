use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_RCONTROL,
};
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
    WINDOW_STYLE, WM_APP, WM_INPUT, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW,
};

use crate::core::gesture::{
    CtrlKeyEvent, DoubleTapCtrlMachine, GestureConfig, LongRightClickMode, MiddleButtonMode,
    MouseEvent, MouseGestureMachine, RadialHookEvent, RadialMoveUpdate, SideButtonMode,
    SideButtonTrigger, TriggerActivation,
};
use crate::core::protocol::{ScreenRect, TriggerSource};
use crate::platform::windows::foreground;
use crate::platform::RadialLiveState;

type LiveRadialSnapshot = Option<(u32, Option<RadialMoveUpdate>)>;

const RAW_INPUT_WND_CLASS: PCWSTR = w!("OmniAssistantRawInputSinkV1");
const WM_OMNI_CANCEL_RADIAL: u32 = WM_APP + 42;

struct SharedHookConfig {
    long_right_click_enabled: AtomicBool,
    long_right_click_ms: AtomicU64,
    move_tolerance_px: AtomicI32,
    long_right_click_mode: AtomicU8,
    middle_click_enabled: AtomicBool,
    middle_button_mode: AtomicU8,
    double_tap_ctrl_enabled: AtomicBool,
    side_button_trigger: AtomicU8,
    side_button_mode: AtomicU8,
    radial_deadzone_px: AtomicI32,
    radial_hover_trigger_px: AtomicI32,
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

    fn encode_lrc_mode(m: LongRightClickMode) -> u8 {
        match m {
            LongRightClickMode::RadialHoverExit => 0,
            LongRightClickMode::Panel => 1,
        }
    }

    fn decode_lrc_mode(v: u8) -> LongRightClickMode {
        match v {
            1 => LongRightClickMode::Panel,
            _ => LongRightClickMode::RadialHoverExit,
        }
    }

    fn encode_mid_mode(m: MiddleButtonMode) -> u8 {
        match m {
            MiddleButtonMode::RadialOrPanel => 0,
            MiddleButtonMode::PanelOnly => 1,
            MiddleButtonMode::RadialOnly => 2,
        }
    }

    fn decode_mid_mode(v: u8) -> MiddleButtonMode {
        match v {
            1 => MiddleButtonMode::PanelOnly,
            2 => MiddleButtonMode::RadialOnly,
            _ => MiddleButtonMode::RadialOrPanel,
        }
    }

    fn encode_side_mode(m: SideButtonMode) -> u8 {
        match m {
            SideButtonMode::Radial => 0,
            SideButtonMode::Panel => 1,
        }
    }

    fn decode_side_mode(v: u8) -> SideButtonMode {
        match v {
            1 => SideButtonMode::Panel,
            _ => SideButtonMode::Radial,
        }
    }

    fn new(cfg: GestureConfig) -> Self {
        Self {
            long_right_click_enabled: AtomicBool::new(cfg.long_right_click_enabled),
            long_right_click_ms: AtomicU64::new(cfg.long_right_click_ms),
            move_tolerance_px: AtomicI32::new(cfg.move_tolerance_px),
            long_right_click_mode: AtomicU8::new(Self::encode_lrc_mode(cfg.long_right_click_mode)),
            middle_click_enabled: AtomicBool::new(cfg.middle_click_enabled),
            middle_button_mode: AtomicU8::new(Self::encode_mid_mode(cfg.middle_button_mode)),
            double_tap_ctrl_enabled: AtomicBool::new(cfg.double_tap_ctrl_enabled),
            side_button_trigger: AtomicU8::new(Self::encode_side(cfg.side_button_trigger)),
            side_button_mode: AtomicU8::new(Self::encode_side_mode(cfg.side_button_mode)),
            radial_deadzone_px: AtomicI32::new(cfg.radial_deadzone_px),
            radial_hover_trigger_px: AtomicI32::new(cfg.radial_hover_trigger_px),
        }
    }

    fn load(&self) -> GestureConfig {
        GestureConfig {
            long_right_click_enabled: self.long_right_click_enabled.load(Ordering::Relaxed),
            long_right_click_ms: self.long_right_click_ms.load(Ordering::Relaxed),
            move_tolerance_px: self.move_tolerance_px.load(Ordering::Relaxed),
            long_right_click_mode: Self::decode_lrc_mode(
                self.long_right_click_mode.load(Ordering::Relaxed),
            ),
            middle_click_enabled: self.middle_click_enabled.load(Ordering::Relaxed),
            middle_button_mode: Self::decode_mid_mode(
                self.middle_button_mode.load(Ordering::Relaxed),
            ),
            double_tap_ctrl_enabled: self.double_tap_ctrl_enabled.load(Ordering::Relaxed),
            side_button_trigger: Self::decode_side(
                self.side_button_trigger.load(Ordering::Relaxed),
            ),
            side_button_mode: Self::decode_side_mode(self.side_button_mode.load(Ordering::Relaxed)),
            radial_deadzone_px: self.radial_deadzone_px.load(Ordering::Relaxed),
            radial_hover_trigger_px: self.radial_hover_trigger_px.load(Ordering::Relaxed),
        }
    }

    fn store(&self, cfg: GestureConfig) {
        self.long_right_click_enabled
            .store(cfg.long_right_click_enabled, Ordering::Relaxed);
        self.long_right_click_ms
            .store(cfg.long_right_click_ms, Ordering::Relaxed);
        self.move_tolerance_px
            .store(cfg.move_tolerance_px, Ordering::Relaxed);
        self.long_right_click_mode.store(
            Self::encode_lrc_mode(cfg.long_right_click_mode),
            Ordering::Relaxed,
        );
        self.middle_click_enabled
            .store(cfg.middle_click_enabled, Ordering::Relaxed);
        self.middle_button_mode.store(
            Self::encode_mid_mode(cfg.middle_button_mode),
            Ordering::Relaxed,
        );
        self.double_tap_ctrl_enabled
            .store(cfg.double_tap_ctrl_enabled, Ordering::Relaxed);
        self.side_button_trigger.store(
            Self::encode_side(cfg.side_button_trigger),
            Ordering::Relaxed,
        );
        self.side_button_mode.store(
            Self::encode_side_mode(cfg.side_button_mode),
            Ordering::Relaxed,
        );
        self.radial_deadzone_px
            .store(cfg.radial_deadzone_px, Ordering::Relaxed);
        self.radial_hover_trigger_px
            .store(cfg.radial_hover_trigger_px, Ordering::Relaxed);
    }
}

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
    live_radial: Arc<Mutex<LiveRadialSnapshot>>,
    trigger_tx: mpsc::SyncSender<TriggerActivation>,
    radial_lifecycle_tx: mpsc::SyncSender<RadialHookEvent>,
    radial_move_tx: mpsc::SyncSender<RadialMoveUpdate>,
    on_coexist_right_up: Arc<dyn Fn() + Send + Sync>,
    start_instant: Instant,
    active_timer_id: usize,
    last_move_emit_ms: u64,
    last_move_state: (Option<usize>, bool, bool),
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
            let clamped = ms.clamp(40, 5000) as u32;
            let new_id = unsafe { SetTimer(None, 0, clamped, None) };
            self.active_timer_id = new_id;
        }
    }

    fn dispatch_decision(&mut self, decision: crate::core::gesture::GestureDecision) -> bool {
        TRACKING_MOTION.store(self.machine.is_tracking_motion(), Ordering::Relaxed);
        RADIAL_ACTIVE.store(self.machine.is_radial_active(), Ordering::Relaxed);
        INSPECT_WHEEL.store(self.machine.should_inspect_wheel(), Ordering::Relaxed);

        self.apply_timer_actions(decision.arm_timer_ms, decision.cancel_timer);
        if decision.post_coexist_right_up_shield {
            (self.on_coexist_right_up)();
        }
        if let Some(radial_ev) = decision.radial {
            match radial_ev {
                RadialHookEvent::Moved(upd) => {
                    if let Ok(mut guard) = self.live_radial.lock() {
                        if let Some((_, ref mut latest)) = *guard {
                            *latest = Some(upd);
                        }
                    }
                    // Always emit immediately when sector / armed / outer_unlocked transitions;
                    // coalesce intra-state coordinate jitters to ~120fps max so UI stays buttery smooth.
                    let now = self.now_ms();
                    let next_state = (upd.sector, upd.armed, upd.outer_unlocked);
                    if next_state != self.last_move_state
                        || now.saturating_sub(self.last_move_emit_ms) >= 8
                    {
                        self.last_move_emit_ms = now;
                        self.last_move_state = next_state;
                        let _ = self.radial_move_tx.try_send(upd);
                    }
                }
                lifecycle_ev => {
                    match &lifecycle_ev {
                        RadialHookEvent::Started {
                            placement,
                            initial_move,
                            ..
                        } => {
                            if let Ok(mut guard) = self.live_radial.lock() {
                                *guard = Some((placement.scale_factor_pct, *initial_move));
                            }
                            self.last_move_state = initial_move
                                .map(|m| (m.sector, m.armed, m.outer_unlocked))
                                .unwrap_or((None, true, true));
                        }
                        RadialHookEvent::Committed { .. } | RadialHookEvent::Cancelled => {
                            if let Ok(mut guard) = self.live_radial.lock() {
                                *guard = None;
                            }
                        }
                        RadialHookEvent::ReleaseArmed { .. } | RadialHookEvent::Moved(_) => {}
                    }
                    let _ = self.radial_lifecycle_tx.try_send(lifecycle_ev);
                }
            }
        }
        if let Some(act) = decision.trigger {
            let _ = self.trigger_tx.try_send(act);
        }
        decision.swallow
    }
}

static TRACKING_MOTION: AtomicBool = AtomicBool::new(false);
static RADIAL_ACTIVE: AtomicBool = AtomicBool::new(false);
static INSPECT_WHEEL: AtomicBool = AtomicBool::new(false);
/// Opt-in automated E2E harness flag (`OMNI_TEST_ALLOW_INJECTED_MOUSE=1`): allows synthetic
/// `SendInput` button events to exercise the real `WH_MOUSE_LL` radial state machine while keeping
/// `WM_MOUSEWHEEL` injected detection intact. Always `false` in normal user runs.
static ALLOW_INJECTED_BUTTONS_FOR_TEST: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HOOK_STATE: RefCell<Option<HookThreadState>> = const { RefCell::new(None) };
}

pub struct WinMouseHook {
    thread_id: Arc<AtomicU32>,
    shared_cfg: Arc<SharedHookConfig>,
    own_ui: Arc<SharedOwnUiGuard>,
    live_radial: Arc<Mutex<LiveRadialSnapshot>>,
    raw_input_active: Arc<AtomicBool>,
    ahk_watcher_stop: Arc<AtomicBool>,
}

impl WinMouseHook {
    pub fn start<F, R, M, G>(
        config: GestureConfig,
        on_trigger: F,
        on_radial: R,
        on_radial_move: M,
        on_coexist_right_up: G,
    ) -> Result<Self, String>
    where
        F: Fn(TriggerActivation) + Send + 'static,
        R: Fn(RadialHookEvent) + Send + 'static,
        M: Fn(RadialMoveUpdate) + Send + 'static,
        G: Fn() + Send + Sync + 'static,
    {
        let shared_cfg = Arc::new(SharedHookConfig::new(config));
        let own_ui = Arc::new(SharedOwnUiGuard::new());
        let live_radial = Arc::new(Mutex::new(None));
        let thread_id = Arc::new(AtomicU32::new(0));
        let raw_input_active = Arc::new(AtomicBool::new(false));
        let ahk_detected = Arc::new(AtomicBool::new(foreground::is_autohotkey_running()));
        let ahk_watcher_stop = Arc::new(AtomicBool::new(false));
        let (trigger_tx, trigger_rx) = mpsc::sync_channel::<TriggerActivation>(16);
        let (radial_lifecycle_tx, radial_lifecycle_rx) = mpsc::sync_channel::<RadialHookEvent>(32);
        let (radial_move_tx, radial_move_rx) = mpsc::sync_channel::<RadialMoveUpdate>(4);
        let on_coexist_arc: Arc<dyn Fn() + Send + Sync> = Arc::new(on_coexist_right_up);

        // Background AHK observer (every 5s)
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

        // Worker thread 1: Super Panel context capture & show
        std::thread::Builder::new()
            .name("omni-trigger-worker".to_string())
            .spawn(move || {
                while let Ok(activation) = trigger_rx.recv() {
                    on_trigger(activation);
                }
            })
            .map_err(|e| format!("failed to spawn trigger worker thread: {e}"))?;

        // Worker thread 2: Ordered radial lifecycle (Started -> ReleaseArmed -> Committed / Cancelled)
        // Guarantees 60ms blind flicks ALWAYS complete Started's context capture before Committed runs!
        std::thread::Builder::new()
            .name("omni-radial-worker".to_string())
            .spawn(move || {
                while let Ok(ev) = radial_lifecycle_rx.recv() {
                    on_radial(ev);
                }
            })
            .map_err(|e| format!("failed to spawn radial worker thread: {e}"))?;

        // Worker thread 3: Lightweight live cursor vector stream for 60fps SVG highlight
        std::thread::Builder::new()
            .name("omni-radial-move-worker".to_string())
            .spawn(move || {
                while let Ok(upd) = radial_move_rx.recv() {
                    on_radial_move(upd);
                }
            })
            .map_err(|e| format!("failed to spawn radial move worker thread: {e}"))?;

        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();
        let cfg_clone = Arc::clone(&shared_cfg);
        let own_ui_clone = Arc::clone(&own_ui);
        let live_radial_clone = Arc::clone(&live_radial);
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
                RADIAL_ACTIVE.store(false, Ordering::Relaxed);
                INSPECT_WHEEL.store(false, Ordering::Relaxed);
                let allow_inj_test = std::env::var("OMNI_TEST_ALLOW_INJECTED_MOUSE")
                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
                ALLOW_INJECTED_BUTTONS_FOR_TEST.store(allow_inj_test, Ordering::Relaxed);
                HOOK_STATE.with(|slot| {
                    *slot.borrow_mut() = Some(HookThreadState {
                        machine,
                        ctrl_machine: DoubleTapCtrlMachine::new(init_cfg.double_tap_ctrl_enabled),
                        shared_cfg: cfg_clone,
                        own_ui: own_ui_clone,
                        ahk_detected: ahk_clone,
                        live_radial: live_radial_clone,
                        trigger_tx,
                        radial_lifecycle_tx,
                        radial_move_tx,
                        on_coexist_right_up: on_coexist_arc,
                        start_instant: Instant::now(),
                        active_timer_id: 0,
                        last_move_emit_ms: 0,
                        last_move_state: (None, true, true),
                    });
                });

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
                    } else if msg.message == WM_OMNI_CANCEL_RADIAL {
                        HOOK_STATE.with(|slot| {
                            if let Some(state) = slot.borrow_mut().as_mut() {
                                state.machine.cancel_hover_radial();
                                if let Ok(mut guard) = state.live_radial.lock() {
                                    *guard = None;
                                }
                                TRACKING_MOTION
                                    .store(state.machine.is_tracking_motion(), Ordering::Relaxed);
                                RADIAL_ACTIVE
                                    .store(state.machine.is_radial_active(), Ordering::Relaxed);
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
                RADIAL_ACTIVE.store(false, Ordering::Relaxed);
                INSPECT_WHEEL.store(false, Ordering::Relaxed);
                ALLOW_INJECTED_BUTTONS_FOR_TEST.store(false, Ordering::Relaxed);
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
            live_radial,
            raw_input_active,
            ahk_watcher_stop,
        })
    }

    pub fn radial_live_state(&self) -> RadialLiveState {
        match self.live_radial.lock().ok().and_then(|g| *g) {
            Some((scale_factor_pct, latest_move)) => RadialLiveState::Active {
                scale_factor_pct,
                latest_move,
            },
            None => RadialLiveState::Inactive,
        }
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

    pub fn cancel_radial(&self) {
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_OMNI_CANCEL_RADIAL, WPARAM(0), LPARAM(0));
            }
        }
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
        usUsagePage: 0x01,
        usUsage: 0x02,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    }];
    if RegisterRawInputDevices(&rid, std::mem::size_of::<RAWINPUTDEVICE>() as u32).is_err() {
        let _ = DestroyWindow(hwnd);
        return None;
    }
    Some((hwnd, hinst))
}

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
                        state
                            .machine
                            .set_active_monitor(foreground::monitor_work_area_at(
                                cursor.x, cursor.y,
                            ));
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

unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code < 0 {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let msg_id = w_param.0 as u32;

    // Ultra-fast path for idle WM_MOUSEMOVE
    if msg_id == WM_MOUSEMOVE && !TRACKING_MOTION.load(Ordering::Relaxed) {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    // Wheel events:
    // - Pre-threshold right-hold -> cancels long-press and passes 100% through to AHK!
    // - Post-trigger (`LongTriggered` + 450ms post-release) -> actively swallows `LLMHF_INJECTED`
    //   wheel events so AHK's drag-scroll loop never jumps Chrome down a page when lifting RButton!
    if matches!(msg_id, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
        let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
        let injected = (info.flags & LLMHF_INJECTED) != 0;
        let inspect =
            INSPECT_WHEEL.load(Ordering::Relaxed) || TRACKING_MOTION.load(Ordering::Relaxed);
        let swallow = HOOK_STATE.with(|slot| {
            let Ok(mut guard) = slot.try_borrow_mut() else {
                return false;
            };
            let Some(state) = guard.as_mut() else {
                return false;
            };
            let now_ms = state.now_ms();
            if state.ctrl_machine.is_enabled() {
                let _ = state
                    .ctrl_machine
                    .handle(CtrlKeyEvent::OtherInput { now_ms });
            }
            if inspect {
                let d = state
                    .machine
                    .handle_with_guard(MouseEvent::Wheel { now_ms, injected }, false);
                return state.dispatch_decision(d);
            }
            false
        });
        return if swallow {
            LRESULT(1)
        } else {
            CallNextHookEx(None, n_code, w_param, l_param)
        };
    }

    if msg_id == WM_LBUTTONDOWN {
        let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
        let x = info.pt.x;
        let y = info.pt.y;
        let injected = (info.flags & LLMHF_INJECTED) != 0;
        let radial_on = RADIAL_ACTIVE.load(Ordering::Relaxed);
        let swallow = HOOK_STATE.with(|slot| {
            let Ok(mut guard) = slot.try_borrow_mut() else {
                return false;
            };
            let Some(state) = guard.as_mut() else {
                return false;
            };
            let now_ms = state.now_ms();
            if state.ctrl_machine.is_enabled() {
                let _ = state
                    .ctrl_machine
                    .handle(CtrlKeyEvent::OtherInput { now_ms });
            }
            if radial_on {
                let d = state.machine.handle_with_guard(
                    MouseEvent::LeftDown {
                        x,
                        y,
                        now_ms,
                        injected,
                    },
                    false,
                );
                return state.dispatch_decision(d);
            }
            false
        });
        return if swallow {
            LRESULT(1)
        } else {
            CallNextHookEx(None, n_code, w_param, l_param)
        };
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
    let raw_injected = (info.flags & LLMHF_INJECTED) != 0;
    let injected = raw_injected && !ALLOW_INJECTED_BUTTONS_FOR_TEST.load(Ordering::Relaxed);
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
            state
                .machine
                .set_active_monitor(foreground::monitor_work_area_at(x, y));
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
            let is_esc = vk == VK_ESCAPE.0 as u32;
            let is_down = matches!(msg_id, WM_KEYDOWN | WM_SYSKEYDOWN);
            let injected = info.flags.contains(LLKHF_INJECTED);

            HOOK_STATE.with(|slot| {
                let Ok(mut guard) = slot.try_borrow_mut() else {
                    return;
                };
                let Some(state) = guard.as_mut() else {
                    return;
                };
                let now_ms = state.now_ms();
                if is_esc && is_down && !injected {
                    let _ = crate::platform::windows::quick_popup::check_and_arm_escape_dismiss();
                }
                if is_esc && is_down && RADIAL_ACTIVE.load(Ordering::Relaxed) {
                    let d = state
                        .machine
                        .handle_with_guard(MouseEvent::EscapePressed { now_ms }, false);
                    let _ = state.dispatch_decision(d);
                }
                if is_ctrl && is_down {
                    state.sync_config();
                }
                if !state.ctrl_machine.is_enabled() {
                    return;
                }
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
