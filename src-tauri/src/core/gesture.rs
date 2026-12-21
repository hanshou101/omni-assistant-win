use crate::core::protocol::{CursorPos, TriggerSource};

/// Maximum duration (ms) a button hold state can stay active before being treated as stale
/// (e.g., when a UAC Secure Desktop switch swallows the physical WM_*BUTTONUP event).
pub const STALE_HOLD_RESET_MS: u64 = 5_000;

/// Maximum duration (ms) of a single Ctrl key press to count as a tap (not a hold).
pub const DOUBLE_TAP_CTRL_MAX_HOLD_MS: u64 = 280;

/// Maximum interval (ms) between the first Ctrl release and the second Ctrl press.
pub const DOUBLE_TAP_CTRL_MAX_GAP_MS: u64 = 360;

/// Cooldown (ms) after a successful double-tap Ctrl trigger so 3x/4x rapid taps do not double-fire.
pub const DOUBLE_TAP_CTRL_COOLDOWN_MS: u64 = 450;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SideButtonTrigger {
    #[default]
    None,
    XButton1,
    XButton2,
}

impl SideButtonTrigger {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "xbutton1" | "x1" | "back" => Self::XButton1,
            "xbutton2" | "x2" | "forward" => Self::XButton2,
            _ => Self::None,
        }
    }

    pub fn as_config_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::XButton1 => "xbutton1",
            Self::XButton2 => "xbutton2",
        }
    }

    pub fn matches_xbutton(self, button: u16) -> bool {
        matches!((self, button), (Self::XButton1, 1) | (Self::XButton2, 2))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureConfig {
    pub long_right_click_enabled: bool,
    pub long_right_click_ms: u64,
    pub move_tolerance_px: i32,
    pub middle_click_enabled: bool,
    pub double_tap_ctrl_enabled: bool,
    pub side_button_trigger: SideButtonTrigger,
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self {
            long_right_click_enabled: true,
            long_right_click_ms: 260,
            move_tolerance_px: 8,
            middle_click_enabled: true,
            double_tap_ctrl_enabled: true,
            side_button_trigger: SideButtonTrigger::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEvent {
    RightDown {
        x: i32,
        y: i32,
        now_ms: u64,
        injected: bool,
    },
    RightUp {
        x: i32,
        y: i32,
        now_ms: u64,
        injected: bool,
    },
    MouseMove {
        x: i32,
        y: i32,
        now_ms: u64,
    },
    TimerTick {
        now_ms: u64,
    },
    MiddleDown {
        x: i32,
        y: i32,
        now_ms: u64,
        injected: bool,
    },
    MiddleUp {
        x: i32,
        y: i32,
        now_ms: u64,
        injected: bool,
    },
    XButtonDown {
        /// 1 = XBUTTON1 (Back), 2 = XBUTTON2 (Forward)
        button: u16,
        x: i32,
        y: i32,
        now_ms: u64,
        injected: bool,
    },
    XButtonUp {
        button: u16,
        x: i32,
        y: i32,
        now_ms: u64,
        injected: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggerActivation {
    pub source: TriggerSource,
    pub cursor: CursorPos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GestureDecision {
    /// If true, the WH_MOUSE_LL hook should swallow the event (return 1) instead of CallNextHookEx.
    pub swallow: bool,
    /// If Some, invoke the super-panel capture pipeline on a worker thread (NEVER inside hook proc).
    pub trigger: Option<TriggerActivation>,
    /// If Some, arm a non-blocking OS timer for this many milliseconds.
    pub arm_timer_ms: Option<u64>,
    /// If true, cancel any armed long-press timer.
    pub cancel_timer: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightState {
    Idle,
    Holding { anchor: CursorPos, down_ms: u64 },
    CancelledByDrag,
    LongTriggered { down_ms: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MiddleState {
    Idle,
    Holding { anchor: CursorPos, down_ms: u64 },
    CancelledByDrag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XButtonState {
    Idle,
    Holding {
        button: u16,
        anchor: CursorPos,
        down_ms: u64,
    },
    CancelledByDrag {
        button: u16,
    },
}

/// Deterministic, lock-free-friendly mouse gesture state machine for WH_MOUSE_LL.
///
/// Key safety invariants (v0.1.2):
/// 1. When `in_own_ui` is true (cursor inside OmniAssistant's Super Panel or an overlay is active),
///    no new gesture is armed and no button event is swallowed — preventing WebView2 self-reentry
///    freezes and right-button-drag scroll conflicts inside the panel.
/// 2. When `long_right_click_enabled` is false (recommended for users running AHK right-drag-scroll
///    scripts), right-mouse events pass through 100% untouched.
/// 3. Stale button holds (> 5s, e.g. after a UAC Secure Desktop switch drops WM_*BUTTONUP) auto-reset.
#[derive(Debug, Clone)]
pub struct MouseGestureMachine {
    config: GestureConfig,
    right: RightState,
    middle: MiddleState,
    xbutton: XButtonState,
}

impl MouseGestureMachine {
    pub fn new(config: GestureConfig) -> Self {
        Self {
            config,
            right: RightState::Idle,
            middle: MiddleState::Idle,
            xbutton: XButtonState::Idle,
        }
    }

    pub fn update_config(&mut self, config: GestureConfig) {
        self.config = config;
        if !config.long_right_click_enabled {
            self.right = RightState::Idle;
        }
        if !config.middle_click_enabled {
            self.middle = MiddleState::Idle;
        }
        if config.side_button_trigger == SideButtonTrigger::None {
            self.xbutton = XButtonState::Idle;
        }
    }

    pub fn config(&self) -> GestureConfig {
        self.config
    }

    /// True only while a button press is actively being tracked for drag cancellation.
    /// Allows WH_MOUSE_LL to fast-path idle WM_MOUSEMOVE in nanoseconds.
    pub fn is_tracking_motion(&self) -> bool {
        matches!(self.right, RightState::Holding { .. })
            || matches!(self.middle, MiddleState::Holding { .. })
            || matches!(self.xbutton, XButtonState::Holding { .. })
    }

    pub fn reset_all(&mut self) {
        self.right = RightState::Idle;
        self.middle = MiddleState::Idle;
        self.xbutton = XButtonState::Idle;
    }

    pub fn within_tolerance(&self, anchor: CursorPos, x: i32, y: i32) -> bool {
        let dx = (x as i64) - (anchor.x as i64);
        let dy = (y as i64) - (anchor.y as i64);
        let tol = self.config.move_tolerance_px.max(0) as i64;
        dx * dx + dy * dy <= tol * tol
    }

    pub fn handle(&mut self, event: MouseEvent) -> GestureDecision {
        self.handle_with_guard(event, false)
    }

    pub fn handle_with_guard(&mut self, event: MouseEvent, in_own_ui: bool) -> GestureDecision {
        match event {
            MouseEvent::RightDown {
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected || in_own_ui || !self.config.long_right_click_enabled {
                    return GestureDecision::default();
                }
                self.right = RightState::Holding {
                    anchor: CursorPos { x, y },
                    down_ms: now_ms,
                };
                GestureDecision {
                    swallow: false,
                    trigger: None,
                    arm_timer_ms: Some(self.config.long_right_click_ms),
                    cancel_timer: false,
                }
            }
            MouseEvent::MouseMove { x, y, now_ms } => {
                let mut cancel_timer = false;
                if let RightState::Holding { anchor, down_ms } = self.right {
                    if now_ms.saturating_sub(down_ms) > STALE_HOLD_RESET_MS {
                        self.right = RightState::Idle;
                        cancel_timer = true;
                    } else if !self.within_tolerance(anchor, x, y) {
                        self.right = RightState::CancelledByDrag;
                        cancel_timer = true;
                    }
                }
                if let MiddleState::Holding { anchor, down_ms } = self.middle {
                    if now_ms.saturating_sub(down_ms) > STALE_HOLD_RESET_MS {
                        self.middle = MiddleState::Idle;
                    } else if !self.within_tolerance(anchor, x, y) {
                        self.middle = MiddleState::CancelledByDrag;
                    }
                }
                if let XButtonState::Holding {
                    button,
                    anchor,
                    down_ms,
                } = self.xbutton
                {
                    if now_ms.saturating_sub(down_ms) > STALE_HOLD_RESET_MS {
                        self.xbutton = XButtonState::Idle;
                    } else if !self.within_tolerance(anchor, x, y) {
                        self.xbutton = XButtonState::CancelledByDrag { button };
                    }
                }
                GestureDecision {
                    swallow: false,
                    trigger: None,
                    arm_timer_ms: None,
                    cancel_timer,
                }
            }
            MouseEvent::TimerTick { now_ms } => {
                if !self.config.long_right_click_enabled || in_own_ui {
                    self.right = RightState::Idle;
                    return GestureDecision {
                        cancel_timer: true,
                        ..Default::default()
                    };
                }
                if let RightState::Holding { anchor, down_ms } = self.right {
                    let elapsed = now_ms.saturating_sub(down_ms);
                    if elapsed > STALE_HOLD_RESET_MS {
                        self.right = RightState::Idle;
                        return GestureDecision {
                            cancel_timer: true,
                            ..Default::default()
                        };
                    }
                    if elapsed >= self.config.long_right_click_ms {
                        self.right = RightState::LongTriggered { down_ms };
                        return GestureDecision {
                            swallow: false,
                            trigger: Some(TriggerActivation {
                                source: TriggerSource::LongRightClick,
                                cursor: anchor,
                            }),
                            arm_timer_ms: None,
                            cancel_timer: true,
                        };
                    }
                }
                GestureDecision::default()
            }
            MouseEvent::RightUp {
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected {
                    return GestureDecision::default();
                }
                let prev = self.right;
                self.right = RightState::Idle;
                match prev {
                    RightState::Idle => GestureDecision::default(),
                    RightState::CancelledByDrag => GestureDecision {
                        swallow: false,
                        trigger: None,
                        arm_timer_ms: None,
                        cancel_timer: true,
                    },
                    RightState::LongTriggered { down_ms } => {
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        // Only swallow the immediate trailing WM_RBUTTONUP outside our own panel so
                        // the host app doesn't open a native menu on top; never swallow inside our
                        // own WebView2 window or after stale timeout.
                        GestureDecision {
                            swallow: fresh && !in_own_ui,
                            trigger: None,
                            arm_timer_ms: None,
                            cancel_timer: true,
                        }
                    }
                    RightState::Holding { anchor, down_ms } => {
                        let elapsed = now_ms.saturating_sub(down_ms);
                        if self.config.long_right_click_enabled
                            && !in_own_ui
                            && elapsed >= self.config.long_right_click_ms
                            && elapsed <= STALE_HOLD_RESET_MS
                            && self.within_tolerance(anchor, x, y)
                        {
                            GestureDecision {
                                swallow: true,
                                trigger: Some(TriggerActivation {
                                    source: TriggerSource::LongRightClick,
                                    cursor: CursorPos { x, y },
                                }),
                                arm_timer_ms: None,
                                cancel_timer: true,
                            }
                        } else {
                            GestureDecision {
                                swallow: false,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: true,
                            }
                        }
                    }
                }
            }
            MouseEvent::MiddleDown {
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected || in_own_ui || !self.config.middle_click_enabled {
                    return GestureDecision::default();
                }
                self.middle = MiddleState::Holding {
                    anchor: CursorPos { x, y },
                    down_ms: now_ms,
                };
                GestureDecision {
                    swallow: true,
                    trigger: None,
                    arm_timer_ms: None,
                    cancel_timer: false,
                }
            }
            MouseEvent::MiddleUp {
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected {
                    return GestureDecision::default();
                }
                let prev = self.middle;
                self.middle = MiddleState::Idle;
                match prev {
                    MiddleState::Holding { anchor, down_ms } => {
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        if fresh
                            && !in_own_ui
                            && self.config.middle_click_enabled
                            && self.within_tolerance(anchor, x, y)
                        {
                            GestureDecision {
                                swallow: true,
                                trigger: Some(TriggerActivation {
                                    source: TriggerSource::MiddleClick,
                                    cursor: CursorPos { x, y },
                                }),
                                arm_timer_ms: None,
                                cancel_timer: false,
                            }
                        } else {
                            GestureDecision {
                                swallow: fresh && !in_own_ui,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: false,
                            }
                        }
                    }
                    MiddleState::CancelledByDrag => GestureDecision {
                        swallow: !in_own_ui,
                        trigger: None,
                        arm_timer_ms: None,
                        cancel_timer: false,
                    },
                    MiddleState::Idle => GestureDecision::default(),
                }
            }
            MouseEvent::XButtonDown {
                button,
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected || in_own_ui || !self.config.side_button_trigger.matches_xbutton(button)
                {
                    return GestureDecision::default();
                }
                self.xbutton = XButtonState::Holding {
                    button,
                    anchor: CursorPos { x, y },
                    down_ms: now_ms,
                };
                GestureDecision {
                    swallow: true,
                    trigger: None,
                    arm_timer_ms: None,
                    cancel_timer: false,
                }
            }
            MouseEvent::XButtonUp {
                button,
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected {
                    return GestureDecision::default();
                }
                let prev = self.xbutton;
                match prev {
                    XButtonState::Holding {
                        button: b,
                        anchor,
                        down_ms,
                    } if b == button => {
                        self.xbutton = XButtonState::Idle;
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        if fresh
                            && !in_own_ui
                            && self.config.side_button_trigger.matches_xbutton(button)
                            && self.within_tolerance(anchor, x, y)
                        {
                            GestureDecision {
                                swallow: true,
                                trigger: Some(TriggerActivation {
                                    source: TriggerSource::SideButton,
                                    cursor: CursorPos { x, y },
                                }),
                                arm_timer_ms: None,
                                cancel_timer: false,
                            }
                        } else {
                            GestureDecision {
                                swallow: fresh && !in_own_ui,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: false,
                            }
                        }
                    }
                    XButtonState::CancelledByDrag { button: b } if b == button => {
                        self.xbutton = XButtonState::Idle;
                        GestureDecision {
                            swallow: !in_own_ui,
                            trigger: None,
                            arm_timer_ms: None,
                            cancel_timer: false,
                        }
                    }
                    _ => GestureDecision::default(),
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtrlKeyEvent {
    CtrlDown {
        now_ms: u64,
        injected: bool,
    },
    CtrlUp {
        now_ms: u64,
        injected: bool,
    },
    /// Any other key press, mouse button click, or wheel scroll invalidates an in-progress Ctrl tap.
    OtherInput {
        now_ms: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CtrlTapState {
    Idle,
    FirstHolding { down_ms: u64, polluted: bool },
    WaitingSecondDown { first_up_ms: u64 },
    SecondHolding { down_ms: u64, polluted: bool },
}

/// Pure, non-swallowing double-tap Ctrl detector.
/// Zero conflict with mouse hooks (AHK right-drag-scroll, etc.) and zero false positives on
/// Ctrl+C / Ctrl+V / Ctrl+Click / Ctrl+Wheel / long Ctrl holds.
#[derive(Debug, Clone)]
pub struct DoubleTapCtrlMachine {
    enabled: bool,
    state: CtrlTapState,
    last_trigger_ms: Option<u64>,
}

impl DoubleTapCtrlMachine {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            state: CtrlTapState::Idle,
            last_trigger_ms: None,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.state = CtrlTapState::Idle;
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Process a keyboard/mouse observation event. Returns `true` ONLY when a clean double-tap Ctrl
    /// completes. Never instructs the hook to swallow any key.
    pub fn handle(&mut self, event: CtrlKeyEvent) -> bool {
        if !self.enabled {
            return false;
        }
        match event {
            CtrlKeyEvent::OtherInput { .. } => {
                match self.state {
                    CtrlTapState::FirstHolding { down_ms, .. } => {
                        self.state = CtrlTapState::FirstHolding {
                            down_ms,
                            polluted: true,
                        };
                    }
                    CtrlTapState::SecondHolding { down_ms, .. } => {
                        self.state = CtrlTapState::SecondHolding {
                            down_ms,
                            polluted: true,
                        };
                    }
                    CtrlTapState::WaitingSecondDown { .. } => {
                        self.state = CtrlTapState::Idle;
                    }
                    CtrlTapState::Idle => {}
                }
                false
            }
            CtrlKeyEvent::CtrlDown { now_ms, injected } => {
                if injected {
                    // Simulated Ctrl+C from OmniAssistant or another tool must invalidate, never trigger!
                    self.state = CtrlTapState::Idle;
                    return false;
                }
                match self.state {
                    CtrlTapState::FirstHolding { .. } | CtrlTapState::SecondHolding { .. } => {
                        // OS key auto-repeat while holding Ctrl: ignore.
                    }
                    CtrlTapState::WaitingSecondDown { first_up_ms } => {
                        if now_ms.saturating_sub(first_up_ms) <= DOUBLE_TAP_CTRL_MAX_GAP_MS {
                            self.state = CtrlTapState::SecondHolding {
                                down_ms: now_ms,
                                polluted: false,
                            };
                        } else {
                            self.state = CtrlTapState::FirstHolding {
                                down_ms: now_ms,
                                polluted: false,
                            };
                        }
                    }
                    CtrlTapState::Idle => {
                        self.state = CtrlTapState::FirstHolding {
                            down_ms: now_ms,
                            polluted: false,
                        };
                    }
                }
                false
            }
            CtrlKeyEvent::CtrlUp { now_ms, injected } => {
                if injected {
                    self.state = CtrlTapState::Idle;
                    return false;
                }
                match self.state {
                    CtrlTapState::FirstHolding { down_ms, polluted } => {
                        let held = now_ms.saturating_sub(down_ms);
                        if !polluted && held <= DOUBLE_TAP_CTRL_MAX_HOLD_MS {
                            self.state = CtrlTapState::WaitingSecondDown {
                                first_up_ms: now_ms,
                            };
                        } else {
                            self.state = CtrlTapState::Idle;
                        }
                        false
                    }
                    CtrlTapState::SecondHolding { down_ms, polluted } => {
                        let held = now_ms.saturating_sub(down_ms);
                        self.state = CtrlTapState::Idle;
                        if !polluted && held <= DOUBLE_TAP_CTRL_MAX_HOLD_MS {
                            let in_cooldown = self
                                .last_trigger_ms
                                .map(|last| {
                                    now_ms.saturating_sub(last) < DOUBLE_TAP_CTRL_COOLDOWN_MS
                                })
                                .unwrap_or(false);
                            if !in_cooldown {
                                self.last_trigger_ms = Some(now_ms);
                                return true;
                            }
                        }
                        false
                    }
                    CtrlTapState::WaitingSecondDown { .. } | CtrlTapState::Idle => {
                        self.state = CtrlTapState::Idle;
                        false
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn short_right_click_passes_through_completely() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());
        let d1 = sm.handle(MouseEvent::RightDown {
            x: 100,
            y: 100,
            now_ms: 1000,
            injected: false,
        });
        assert!(!d1.swallow);
        assert_eq!(d1.arm_timer_ms, Some(260));
        assert!(d1.trigger.is_none());
        assert!(sm.is_tracking_motion());

        let d2 = sm.handle(MouseEvent::RightUp {
            x: 101,
            y: 101,
            now_ms: 1120,
            injected: false,
        });
        assert!(!d2.swallow);
        assert!(d2.trigger.is_none());
        assert!(d2.cancel_timer);
        assert!(!sm.is_tracking_motion());
    }

    #[test]
    fn long_right_press_triggers_on_timer_and_swallows_up_outside_own_ui() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());
        sm.handle(MouseEvent::RightDown {
            x: 500,
            y: 300,
            now_ms: 1000,
            injected: false,
        });
        sm.handle(MouseEvent::MouseMove {
            x: 503,
            y: 304,
            now_ms: 1100,
        });
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1260 });
        assert_eq!(
            tick.trigger,
            Some(TriggerActivation {
                source: TriggerSource::LongRightClick,
                cursor: CursorPos { x: 500, y: 300 }
            })
        );
        let up = sm.handle(MouseEvent::RightUp {
            x: 503,
            y: 304,
            now_ms: 1320,
            injected: false,
        });
        assert!(up.swallow);
        assert!(up.trigger.is_none());
    }

    #[test]
    fn own_ui_guard_prevents_middle_and_right_interception_inside_super_panel() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());

        // Clicking middle or holding right inside our own panel MUST pass through untouched
        let md = sm.handle_with_guard(
            MouseEvent::MiddleDown {
                x: 200,
                y: 200,
                now_ms: 100,
                injected: false,
            },
            true,
        );
        let mu = sm.handle_with_guard(
            MouseEvent::MiddleUp {
                x: 200,
                y: 200,
                now_ms: 140,
                injected: false,
            },
            true,
        );
        assert!(!md.swallow && !mu.swallow && mu.trigger.is_none());

        let rd = sm.handle_with_guard(
            MouseEvent::RightDown {
                x: 220,
                y: 220,
                now_ms: 200,
                injected: false,
            },
            true,
        );
        assert!(!rd.swallow && rd.arm_timer_ms.is_none());
    }

    #[test]
    fn disabled_long_right_click_leaves_ahk_right_button_completely_untouched() {
        let mut sm = MouseGestureMachine::new(GestureConfig {
            long_right_click_enabled: false,
            ..Default::default()
        });
        let d1 = sm.handle(MouseEvent::RightDown {
            x: 100,
            y: 100,
            now_ms: 1000,
            injected: false,
        });
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1400 });
        let d2 = sm.handle(MouseEvent::RightUp {
            x: 100,
            y: 100,
            now_ms: 1500,
            injected: false,
        });
        assert!(!d1.swallow && d1.arm_timer_ms.is_none());
        assert!(tick.trigger.is_none());
        assert!(!d2.swallow && d2.trigger.is_none());
    }

    #[test]
    fn stale_hold_after_uac_switch_auto_resets_without_swallowing() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());
        sm.handle(MouseEvent::RightDown {
            x: 100,
            y: 100,
            now_ms: 1000,
            injected: false,
        });
        // Simulate 6s UAC pause where RightUp was lost, then user moves/releases later
        let up = sm.handle(MouseEvent::RightUp {
            x: 100,
            y: 100,
            now_ms: 7000,
            injected: false,
        });
        assert!(!up.swallow);
        assert!(up.trigger.is_none());
    }

    #[test]
    fn side_button_trigger_respects_selected_xbutton() {
        let mut sm = MouseGestureMachine::new(GestureConfig {
            side_button_trigger: SideButtonTrigger::XButton2,
            ..Default::default()
        });

        // XButton1 must pass through untouched
        let b1 = sm.handle(MouseEvent::XButtonDown {
            button: 1,
            x: 10,
            y: 10,
            now_ms: 100,
            injected: false,
        });
        assert!(!b1.swallow);

        // XButton2 triggers SideButton
        let b2d = sm.handle(MouseEvent::XButtonDown {
            button: 2,
            x: 300,
            y: 400,
            now_ms: 200,
            injected: false,
        });
        let b2u = sm.handle(MouseEvent::XButtonUp {
            button: 2,
            x: 301,
            y: 399,
            now_ms: 240,
            injected: false,
        });
        assert!(b2d.swallow && b2u.swallow);
        assert_eq!(
            b2u.trigger,
            Some(TriggerActivation {
                source: TriggerSource::SideButton,
                cursor: CursorPos { x: 301, y: 399 }
            })
        );
    }

    #[test]
    fn double_tap_ctrl_triggers_cleanly_and_ignores_ctrl_c_and_long_holds() {
        let mut dt = DoubleTapCtrlMachine::new(true);

        // Clean double tap -> triggers once
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 1000,
            injected: false
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlUp {
            now_ms: 1070,
            injected: false
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 1200,
            injected: false
        }));
        assert!(dt.handle(CtrlKeyEvent::CtrlUp {
            now_ms: 1260,
            injected: false
        }));

        // Ctrl+C twice in quick succession -> MUST NOT trigger
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 2000,
            injected: false
        }));
        assert!(!dt.handle(CtrlKeyEvent::OtherInput { now_ms: 2030 }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlUp {
            now_ms: 2080,
            injected: false
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 2150,
            injected: false
        }));
        assert!(!dt.handle(CtrlKeyEvent::OtherInput { now_ms: 2170 }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlUp {
            now_ms: 2210,
            injected: false
        }));

        // Key auto-repeat while holding Ctrl -> MUST NOT trigger
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 3000,
            injected: false
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 3050,
            injected: false
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlUp {
            now_ms: 3100,
            injected: false
        }));

        // Injected Ctrl+C (simulated copy) -> MUST NOT trigger
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 4000,
            injected: true
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlUp {
            now_ms: 4020,
            injected: true
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlDown {
            now_ms: 4080,
            injected: true
        }));
        assert!(!dt.handle(CtrlKeyEvent::CtrlUp {
            now_ms: 4100,
            injected: true
        }));
    }

    #[test]
    fn right_drag_cancels_long_press_and_passes_through() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());
        sm.handle(MouseEvent::RightDown {
            x: 100,
            y: 100,
            now_ms: 1000,
            injected: false,
        });
        let mv = sm.handle(MouseEvent::MouseMove {
            x: 120,
            y: 100,
            now_ms: 1050,
        });
        assert!(mv.cancel_timer);
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1500 });
        assert!(tick.trigger.is_none());
        let up = sm.handle(MouseEvent::RightUp {
            x: 120,
            y: 100,
            now_ms: 1550,
            injected: false,
        });
        assert!(!up.swallow);
        assert!(up.trigger.is_none());
    }

    #[test]
    fn middle_click_respects_enabled_toggle() {
        let mut sm = MouseGestureMachine::new(GestureConfig {
            middle_click_enabled: false,
            ..Default::default()
        });
        let d1 = sm.handle(MouseEvent::MiddleDown {
            x: 50,
            y: 50,
            now_ms: 10,
            injected: false,
        });
        let d2 = sm.handle(MouseEvent::MiddleUp {
            x: 50,
            y: 50,
            now_ms: 40,
            injected: false,
        });
        assert!(!d1.swallow && !d2.swallow && d2.trigger.is_none());

        sm.update_config(GestureConfig {
            middle_click_enabled: true,
            ..Default::default()
        });
        let e1 = sm.handle(MouseEvent::MiddleDown {
            x: 50,
            y: 50,
            now_ms: 100,
            injected: false,
        });
        let e2 = sm.handle(MouseEvent::MiddleUp {
            x: 52,
            y: 49,
            now_ms: 150,
            injected: false,
        });
        assert!(e1.swallow && e2.swallow);
        assert_eq!(
            e2.trigger,
            Some(TriggerActivation {
                source: TriggerSource::MiddleClick,
                cursor: CursorPos { x: 52, y: 49 }
            })
        );
    }

    proptest! {
        #[test]
        fn short_press_never_triggers_and_never_swallows(
            threshold in 150u64..800u64,
            duration in 0u64..149u64,
            x in -2000i32..2000i32,
            y in -2000i32..2000i32,
        ) {
            let mut sm = MouseGestureMachine::new(GestureConfig {
                long_right_click_enabled: true,
                long_right_click_ms: threshold,
                move_tolerance_px: 8,
                middle_click_enabled: true,
                double_tap_ctrl_enabled: true,
                side_button_trigger: SideButtonTrigger::None,
            });
            let d1 = sm.handle(MouseEvent::RightDown { x, y, now_ms: 10_000, injected: false });
            let d2 = sm.handle(MouseEvent::RightUp { x, y, now_ms: 10_000 + duration, injected: false });
            prop_assert!(!d1.swallow);
            prop_assert!(!d2.swallow);
            prop_assert!(d1.trigger.is_none());
            prop_assert!(d2.trigger.is_none());
        }

        #[test]
        fn injected_events_are_always_ignored(
            x in -1000i32..1000i32,
            y in -1000i32..1000i32,
            t in 0u64..100_000u64,
        ) {
            let mut sm = MouseGestureMachine::new(GestureConfig::default());
            for ev in [
                MouseEvent::RightDown { x, y, now_ms: t, injected: true },
                MouseEvent::RightUp { x, y, now_ms: t + 500, injected: true },
                MouseEvent::MiddleDown { x, y, now_ms: t + 600, injected: true },
                MouseEvent::MiddleUp { x, y, now_ms: t + 650, injected: true },
                MouseEvent::XButtonDown { button: 1, x, y, now_ms: t + 700, injected: true },
                MouseEvent::XButtonUp { button: 1, x, y, now_ms: t + 750, injected: true },
            ] {
                let d = sm.handle(ev);
                prop_assert!(!d.swallow);
                prop_assert!(d.trigger.is_none());
            }
        }

        #[test]
        fn ctrl_combo_with_other_input_never_triggers_double_tap(
            t0 in 1000u64..50_000u64,
            hold1 in 10u64..250u64,
            gap in 20u64..300u64,
            hold2 in 10u64..250u64,
        ) {
            let mut dt = DoubleTapCtrlMachine::new(true);
            let t1 = t0 + hold1;
            let t2 = t1 + gap;
            let t3 = t2 + hold2;
            let r1 = dt.handle(CtrlKeyEvent::CtrlDown { now_ms: t0, injected: false });
            let r2 = dt.handle(CtrlKeyEvent::OtherInput { now_ms: t0 + hold1 / 2 });
            let r3 = dt.handle(CtrlKeyEvent::CtrlUp { now_ms: t1, injected: false });
            let r4 = dt.handle(CtrlKeyEvent::CtrlDown { now_ms: t2, injected: false });
            let r5 = dt.handle(CtrlKeyEvent::CtrlUp { now_ms: t3, injected: false });
            prop_assert!(!r1 && !r2 && !r3 && !r4 && !r5);
        }
    }
}
