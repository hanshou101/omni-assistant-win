use crate::core::protocol::{CursorPos, TriggerSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureConfig {
    pub long_right_click_ms: u64,
    pub move_tolerance_px: i32,
    pub middle_click_enabled: bool,
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self {
            long_right_click_ms: 260,
            move_tolerance_px: 8,
            middle_click_enabled: true,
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
    LongTriggered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MiddleState {
    Idle,
    Holding { anchor: CursorPos },
    CancelledByDrag,
}

/// Deterministic, lock-free-friendly mouse gesture state machine for WH_MOUSE_LL.
/// Short right clicks and right-drags pass through untouched; long right press (>=260ms, <=8px)
/// activates the super panel and swallows only the trailing WM_RBUTTONUP so the host context menu
/// does not fight the panel.
#[derive(Debug, Clone)]
pub struct MouseGestureMachine {
    config: GestureConfig,
    right: RightState,
    middle: MiddleState,
}

impl MouseGestureMachine {
    pub fn new(config: GestureConfig) -> Self {
        Self {
            config,
            right: RightState::Idle,
            middle: MiddleState::Idle,
        }
    }

    pub fn update_config(&mut self, config: GestureConfig) {
        self.config = config;
        if !config.middle_click_enabled {
            self.middle = MiddleState::Idle;
        }
    }

    pub fn config(&self) -> GestureConfig {
        self.config
    }

    pub fn within_tolerance(&self, anchor: CursorPos, x: i32, y: i32) -> bool {
        let dx = (x as i64) - (anchor.x as i64);
        let dy = (y as i64) - (anchor.y as i64);
        let tol = self.config.move_tolerance_px.max(0) as i64;
        dx * dx + dy * dy <= tol * tol
    }

    pub fn handle(&mut self, event: MouseEvent) -> GestureDecision {
        match event {
            MouseEvent::RightDown {
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected {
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
            MouseEvent::MouseMove { x, y, .. } => {
                let mut cancel_timer = false;
                if let RightState::Holding { anchor, .. } = self.right {
                    if !self.within_tolerance(anchor, x, y) {
                        self.right = RightState::CancelledByDrag;
                        cancel_timer = true;
                    }
                }
                if let MiddleState::Holding { anchor } = self.middle {
                    if !self.within_tolerance(anchor, x, y) {
                        self.middle = MiddleState::CancelledByDrag;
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
                if let RightState::Holding { anchor, down_ms } = self.right {
                    if now_ms.saturating_sub(down_ms) >= self.config.long_right_click_ms {
                        self.right = RightState::LongTriggered;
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
                    RightState::LongTriggered => GestureDecision {
                        // Swallow trailing WM_RBUTTONUP so host app doesn't open native menu on top.
                        swallow: true,
                        trigger: None,
                        arm_timer_ms: None,
                        cancel_timer: true,
                    },
                    RightState::Holding { anchor, down_ms } => {
                        let elapsed = now_ms.saturating_sub(down_ms);
                        if elapsed >= self.config.long_right_click_ms
                            && self.within_tolerance(anchor, x, y)
                        {
                            // Timer tick raced slightly behind WM_RBUTTONUP: still treat as long press.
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
                            // Normal short right-click: pass straight through.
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
            MouseEvent::MiddleDown { x, y, injected, .. } => {
                if injected || !self.config.middle_click_enabled {
                    return GestureDecision::default();
                }
                self.middle = MiddleState::Holding {
                    anchor: CursorPos { x, y },
                };
                GestureDecision {
                    swallow: true,
                    trigger: None,
                    arm_timer_ms: None,
                    cancel_timer: false,
                }
            }
            MouseEvent::MiddleUp { x, y, injected, .. } => {
                if injected || !self.config.middle_click_enabled {
                    return GestureDecision::default();
                }
                let prev = self.middle;
                self.middle = MiddleState::Idle;
                match prev {
                    MiddleState::Holding { anchor } if self.within_tolerance(anchor, x, y) => {
                        GestureDecision {
                            swallow: true,
                            trigger: Some(TriggerActivation {
                                source: TriggerSource::MiddleClick,
                                cursor: CursorPos { x, y },
                            }),
                            arm_timer_ms: None,
                            cancel_timer: false,
                        }
                    }
                    MiddleState::Holding { .. } | MiddleState::CancelledByDrag => GestureDecision {
                        swallow: true,
                        trigger: None,
                        arm_timer_ms: None,
                        cancel_timer: false,
                    },
                    MiddleState::Idle => GestureDecision::default(),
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

        let d2 = sm.handle(MouseEvent::RightUp {
            x: 101,
            y: 101,
            now_ms: 1120,
            injected: false,
        });
        assert!(!d2.swallow);
        assert!(d2.trigger.is_none());
        assert!(d2.cancel_timer);
    }

    #[test]
    fn long_right_press_triggers_on_timer_and_swallows_up() {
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
                long_right_click_ms: threshold,
                move_tolerance_px: 8,
                middle_click_enabled: true,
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
            ] {
                let d = sm.handle(ev);
                prop_assert!(!d.swallow);
                prop_assert!(d.trigger.is_none());
            }
        }
    }
}
