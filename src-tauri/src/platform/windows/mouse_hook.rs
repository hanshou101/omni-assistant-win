use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KillTimer, PostThreadMessageW, SetTimer,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT,
    WH_MOUSE_LL, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_TIMER,
};

use crate::core::gesture::{GestureConfig, MouseEvent, MouseGestureMachine, TriggerActivation};

struct SharedHookConfig {
    long_right_click_ms: AtomicU64,
    move_tolerance_px: AtomicI32,
    middle_click_enabled: AtomicBool,
}

impl SharedHookConfig {
    fn new(cfg: GestureConfig) -> Self {
        Self {
            long_right_click_ms: AtomicU64::new(cfg.long_right_click_ms),
            move_tolerance_px: AtomicI32::new(cfg.move_tolerance_px),
            middle_click_enabled: AtomicBool::new(cfg.middle_click_enabled),
        }
    }

    fn load(&self) -> GestureConfig {
        GestureConfig {
            long_right_click_ms: self.long_right_click_ms.load(Ordering::Relaxed),
            move_tolerance_px: self.move_tolerance_px.load(Ordering::Relaxed),
            middle_click_enabled: self.middle_click_enabled.load(Ordering::Relaxed),
        }
    }

    fn store(&self, cfg: GestureConfig) {
        self.long_right_click_ms
            .store(cfg.long_right_click_ms, Ordering::Relaxed);
        self.move_tolerance_px
            .store(cfg.move_tolerance_px, Ordering::Relaxed);
        self.middle_click_enabled
            .store(cfg.middle_click_enabled, Ordering::Relaxed);
    }
}

struct HookThreadState {
    machine: MouseGestureMachine,
    shared_cfg: Arc<SharedHookConfig>,
    trigger_tx: mpsc::SyncSender<TriggerActivation>,
    start_instant: Instant,
    active_timer_id: usize,
}

impl HookThreadState {
    fn now_ms(&self) -> u64 {
        self.start_instant.elapsed().as_millis() as u64
    }

    fn sync_config(&mut self) {
        self.machine.update_config(self.shared_cfg.load());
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

thread_local! {
    static HOOK_STATE: RefCell<Option<HookThreadState>> = const { RefCell::new(None) };
}

/// Dedicated OS thread hosting `WH_MOUSE_LL` with non-blocking O(1) callback + separate worker dispatch.
pub struct WinMouseHook {
    thread_id: Arc<AtomicU32>,
    shared_cfg: Arc<SharedHookConfig>,
}

impl WinMouseHook {
    pub fn start<F>(config: GestureConfig, on_trigger: F) -> Result<Self, String>
    where
        F: Fn(TriggerActivation) + Send + 'static,
    {
        let shared_cfg = Arc::new(SharedHookConfig::new(config));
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
        let tid_clone = Arc::clone(&thread_id);

        std::thread::Builder::new()
            .name("omni-mouse-hook".to_string())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_clone.store(tid, Ordering::SeqCst);

                HOOK_STATE.with(|slot| {
                    *slot.borrow_mut() = Some(HookThreadState {
                        machine: MouseGestureMachine::new(cfg_clone.load()),
                        shared_cfg: cfg_clone,
                        trigger_tx,
                        start_instant: Instant::now(),
                        active_timer_id: 0,
                    });
                });

                let hook = match unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0)
                } {
                    Ok(h) => {
                        let _ = init_tx.send(Ok(()));
                        h
                    }
                    Err(e) => {
                        let _ =
                            init_tx.send(Err(format!("SetWindowsHookExW(WH_MOUSE_LL) 失败: {e}")));
                        return;
                    }
                };

                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
                    if msg.message == WM_TIMER {
                        HOOK_STATE.with(|slot| {
                            if let Some(state) = slot.borrow_mut().as_mut() {
                                if state.active_timer_id != 0
                                    && msg.wParam.0 == state.active_timer_id
                                {
                                    let now_ms = state.now_ms();
                                    let decision =
                                        state.machine.handle(MouseEvent::TimerTick { now_ms });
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

                unsafe {
                    let _ = UnhookWindowsHookEx(hook);
                }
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
        })
    }

    pub fn update_config(&self, config: GestureConfig) {
        self.shared_cfg.store(config);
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
/// Microsecond O(1) non-blocking execution: updates thread-local state machine and dispatches
/// triggers asynchronously via `try_send` so Windows never kicks the hook (300ms timeout guard).
unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code < 0 {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let msg_id = w_param.0 as u32;
    if !matches!(
        msg_id,
        WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MOUSEMOVE | WM_MBUTTONDOWN | WM_MBUTTONUP
    ) {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
    let x = info.pt.x;
    let y = info.pt.y;
    let injected = (info.flags & LLMHF_INJECTED) != 0;

    let swallow = HOOK_STATE.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(state) = guard.as_mut() else {
            return false;
        };

        if matches!(msg_id, WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
            state.sync_config();
        }

        let now_ms = state.now_ms();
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
            _ => return false,
        };

        let decision = state.machine.handle(event);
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
