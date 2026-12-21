use crate::core::protocol::{CursorPos, TriggerSource};

/// Maximum duration (ms) a button hold state can stay active before being treated as stale
/// (e.g., when a UAC Secure Desktop switch swallows the physical WM_*BUTTONUP event).
pub const STALE_HOLD_RESET_MS: u64 = 5_000;

/// Maximum window (ms) within which `WM_INPUT` (`RawRightDown`) and `WH_MOUSE_LL` (`RightDown`)
/// are correlated as the same physical right-button press.
pub const RAW_LL_CORRELATION_WINDOW_MS: u64 = 45;

/// Window (ms) after releasing a long-press right-click in AHK/gesture coexistence mode during
/// which an upstream/downstream tool's trailing fallback `Send {RButton}` (`LLMHF_INJECTED`)
/// is cleanly swallowed so no native context menu pops on top of the Super Panel.
pub const COEXIST_INJECTED_SUPPRESS_MS: u64 = 320;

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
    /// Opt-in only (default `false` in v0.1.3+): Windows WeChat IME (微信输入法) uses `Ctrl`
    /// by default to toggle Chinese/English, so default-on double-tap Ctrl causes false triggers.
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
            double_tap_ctrl_enabled: false,
            side_button_trigger: SideButtonTrigger::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEvent {
    /// Physical hardware right-button press observed directly from Windows Raw Input (`WM_INPUT`).
    /// Delivered even when an upstream `WH_MOUSE_LL` hook (e.g., AHK right-drag-scroll) swallows
    /// `WM_RBUTTONDOWN`.
    RawRightDown {
        cursor_x: i32,
        cursor_y: i32,
        now_ms: u64,
    },
    /// Physical hardware right-button release observed from Windows Raw Input (`WM_INPUT`).
    RawRightUp {
        cursor_x: i32,
        cursor_y: i32,
        now_ms: u64,
    },
    /// Raw hardware mouse movement delta (`RAWMOUSE.lLastX` / `lLastY`) alongside current cursor
    /// coordinates. Detects dragging even when an AHK drag-scroll script freezes the screen cursor.
    RawMouseDelta {
        dx: i32,
        dy: i32,
        cursor_x: i32,
        cursor_y: i32,
        now_ms: u64,
    },
    /// Vertical or horizontal wheel event (hardware OR injected by an AHK drag-scroll script).
    /// Immediately cancels any active right-button hold so drag-scrolling never false-triggers.
    Wheel {
        now_ms: u64,
        injected: bool,
    },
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
    /// True when a coexistence-mode long right-press just released physical RButton, telling the
    /// window manager to shield the newly opened Super Panel for ~380ms against any transient
    /// focus bounce caused by an elevated AHK script's fallback `Send {RButton}`.
    pub post_coexist_right_up_shield: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightState {
    Idle,
    Holding {
        anchor: CursorPos,
        down_ms: u64,
        /// Whether `WH_MOUSE_LL` also saw the physical `WM_RBUTTONDOWN`.
        /// If `false`, an upstream hook (e.g., AHK `RButton::`) swallowed it and Raw Input caught it.
        saw_ll_down: bool,
        raw_dx: i64,
        raw_dy: i64,
    },
    CancelledByDrag {
        saw_ll_down: bool,
    },
    LongTriggered {
        down_ms: u64,
        saw_ll_down: bool,
        coexist_mode: bool,
    },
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

/// Deterministic, lock-free-friendly hybrid Raw Input + `WH_MOUSE_LL` gesture state machine.
///
/// Key coexistence & safety invariants (v0.1.3):
/// 1. **Zero-edit AHK right-drag-scroll coexistence**:
///    - Physical `RawRightDown` / `RawRightUp` / `RawMouseDelta` from `WM_INPUT` (`RIDEV_INPUTSINK`)
///      cannot be swallowed by upstream `WH_MOUSE_LL` hooks (like AHK `RButton::`).
///    - When user drags to scroll (screen move > tol, raw HID counts > `max(tol*4, 32)`, OR any
///      `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` fires), long-press cancels immediately and AHK scrolls
///      100% natively — even for cursor-locking drag-scroll scripts.
///    - When user holds stationary `>= long_right_click_ms`:
///      * Super Panel triggers cleanly.
///      * In coexistence mode (`!saw_ll_down` or `external_rbutton_tool`), physical `WM_RBUTTONUP`
///        is NEVER swallowed (so AHK never gets stuck in `KeyWait RButton`), while AHK's trailing
///        fallback `Send {RButton}` (`LLMHF_INJECTED`) is cleanly swallowed within a tight 320ms
///        window + `post_coexist_right_up_shield` guards against elevated-AHK focus steal.
/// 2. **Own-UI guard**: Never intercepts or swallows mouse actions inside our own Super Panel or
///    overlays (prevents WebView2 self-reentry freezes).
/// 3. **Stale timeout**: Any button hold > 5s (e.g., lost `Up` across UAC Secure Desktop) auto-resets.
#[derive(Debug, Clone)]
pub struct MouseGestureMachine {
    config: GestureConfig,
    right: RightState,
    middle: MiddleState,
    xbutton: XButtonState,
    /// True once we observe an external right-button interceptor (AHK / gesture tool) in action
    /// (swallowed `WM_RBUTTONDOWN`, injected wheel during right-hold, or injected right-click
    /// right after physical release) or seeded from AHK process detection.
    external_rbutton_tool: bool,
    suppress_injected_rclick_until_ms: Option<u64>,
    suppress_injected_rdown_seen: bool,
    last_physical_right_up_ms: Option<u64>,
}

impl MouseGestureMachine {
    pub fn new(config: GestureConfig) -> Self {
        Self {
            config,
            right: RightState::Idle,
            middle: MiddleState::Idle,
            xbutton: XButtonState::Idle,
            external_rbutton_tool: false,
            suppress_injected_rclick_until_ms: None,
            suppress_injected_rdown_seen: false,
            last_physical_right_up_ms: None,
        }
    }

    pub fn set_external_rbutton_hint(&mut self, active: bool) {
        if active {
            self.external_rbutton_tool = true;
        }
    }

    pub fn is_external_rbutton_tool_detected(&self) -> bool {
        self.external_rbutton_tool
    }

    pub fn update_config(&mut self, config: GestureConfig) {
        self.config = config;
        if !config.long_right_click_enabled {
            self.right = RightState::Idle;
            self.suppress_injected_rclick_until_ms = None;
            self.suppress_injected_rdown_seen = false;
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
    /// Allows WH_MOUSE_LL and WM_INPUT to fast-path idle mouse motion in nanoseconds.
    pub fn is_tracking_motion(&self) -> bool {
        matches!(self.right, RightState::Holding { .. })
            || matches!(self.middle, MiddleState::Holding { .. })
            || matches!(self.xbutton, XButtonState::Holding { .. })
    }

    pub fn reset_all(&mut self) {
        self.right = RightState::Idle;
        self.middle = MiddleState::Idle;
        self.xbutton = XButtonState::Idle;
        self.suppress_injected_rclick_until_ms = None;
        self.suppress_injected_rdown_seen = false;
    }

    pub fn within_tolerance(&self, anchor: CursorPos, x: i32, y: i32) -> bool {
        let dx = (x as i64) - (anchor.x as i64);
        let dy = (y as i64) - (anchor.y as i64);
        let tol = self.config.move_tolerance_px.max(0) as i64;
        dx * dx + dy * dy <= tol * tol
    }

    fn within_raw_tolerance(&self, raw_dx: i64, raw_dy: i64) -> bool {
        // High-DPI mice emit 2x-4x more raw HID counts than screen pixels; allow 4x screen
        // tolerance (minimum 32 counts) so finger micro-tremors never cancel a stationary hold,
        // while cursor-freezing AHK drag-scroll scripts still cancel immediately on drag.
        let raw_tol = ((self.config.move_tolerance_px.max(0) as i64) * 4).max(32);
        raw_dx * raw_dx + raw_dy * raw_dy <= raw_tol * raw_tol
    }

    fn is_suppressing_injected_rclick(&self, now_ms: u64) -> bool {
        self.suppress_injected_rclick_until_ms
            .map(|until| now_ms <= until)
            .unwrap_or(false)
    }

    pub fn handle(&mut self, event: MouseEvent) -> GestureDecision {
        self.handle_with_guard(event, false)
    }

    pub fn handle_with_guard(&mut self, event: MouseEvent, in_own_ui: bool) -> GestureDecision {
        match event {
            MouseEvent::RawRightDown {
                cursor_x,
                cursor_y,
                now_ms,
            } => {
                if in_own_ui || !self.config.long_right_click_enabled {
                    return GestureDecision::default();
                }
                // If WH_MOUSE_LL already delivered physical RightDown moments earlier, correlate
                // without resetting anchor or re-arming timer.
                if let RightState::Holding {
                    down_ms,
                    saw_ll_down: true,
                    ..
                } = self.right
                {
                    if now_ms.saturating_sub(down_ms) <= RAW_LL_CORRELATION_WINDOW_MS {
                        return GestureDecision::default();
                    }
                }
                self.right = RightState::Holding {
                    anchor: CursorPos {
                        x: cursor_x,
                        y: cursor_y,
                    },
                    down_ms: now_ms,
                    saw_ll_down: false,
                    raw_dx: 0,
                    raw_dy: 0,
                };
                GestureDecision {
                    swallow: false,
                    trigger: None,
                    arm_timer_ms: Some(self.config.long_right_click_ms),
                    cancel_timer: false,
                    post_coexist_right_up_shield: false,
                }
            }
            MouseEvent::RawMouseDelta {
                dx,
                dy,
                cursor_x,
                cursor_y,
                now_ms,
            } => {
                if let RightState::Holding {
                    anchor,
                    down_ms,
                    saw_ll_down,
                    ref mut raw_dx,
                    ref mut raw_dy,
                } = self.right
                {
                    if now_ms.saturating_sub(down_ms) > STALE_HOLD_RESET_MS {
                        self.right = RightState::Idle;
                        return GestureDecision {
                            cancel_timer: true,
                            ..Default::default()
                        };
                    }
                    *raw_dx = raw_dx.saturating_add(dx as i64);
                    *raw_dy = raw_dy.saturating_add(dy as i64);
                    let cur_raw_dx = *raw_dx;
                    let cur_raw_dy = *raw_dy;
                    if !self.within_tolerance(anchor, cursor_x, cursor_y)
                        || !self.within_raw_tolerance(cur_raw_dx, cur_raw_dy)
                    {
                        self.right = RightState::CancelledByDrag { saw_ll_down };
                        return GestureDecision {
                            cancel_timer: true,
                            ..Default::default()
                        };
                    }
                }
                GestureDecision::default()
            }
            MouseEvent::Wheel { now_ms, injected } => {
                let _ = now_ms;
                if let RightState::Holding { saw_ll_down, .. } = self.right {
                    if injected {
                        self.external_rbutton_tool = true;
                    }
                    self.right = RightState::CancelledByDrag { saw_ll_down };
                    return GestureDecision {
                        swallow: false,
                        trigger: None,
                        arm_timer_ms: None,
                        cancel_timer: true,
                        post_coexist_right_up_shield: false,
                    };
                }
                GestureDecision::default()
            }
            MouseEvent::RawRightUp {
                cursor_x,
                cursor_y,
                now_ms,
            } => {
                self.last_physical_right_up_ms = Some(now_ms);
                match self.right {
                    RightState::Idle => GestureDecision::default(),
                    RightState::CancelledByDrag { saw_ll_down } => {
                        if !saw_ll_down {
                            self.right = RightState::Idle;
                        }
                        GestureDecision {
                            cancel_timer: true,
                            ..Default::default()
                        }
                    }
                    RightState::LongTriggered {
                        down_ms,
                        saw_ll_down,
                        coexist_mode,
                    } => {
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        if coexist_mode {
                            self.right = RightState::Idle;
                            if fresh {
                                self.suppress_injected_rclick_until_ms =
                                    Some(now_ms.saturating_add(COEXIST_INJECTED_SUPPRESS_MS));
                                self.suppress_injected_rdown_seen = false;
                            }
                            GestureDecision {
                                swallow: false,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: fresh,
                            }
                        } else if !saw_ll_down {
                            self.right = RightState::Idle;
                            GestureDecision {
                                cancel_timer: true,
                                ..Default::default()
                            }
                        } else {
                            // Standard non-AHK mode: keep `LongTriggered` briefly so the matching
                            // physical `RightUp` arriving in `WH_MOUSE_LL` gets swallowed cleanly.
                            GestureDecision::default()
                        }
                    }
                    RightState::Holding {
                        anchor,
                        down_ms,
                        saw_ll_down,
                        ..
                    } => {
                        if saw_ll_down {
                            // Let physical `WH_MOUSE_LL` `RightUp` finalize standard presses.
                            return GestureDecision::default();
                        }
                        // Upstream hook (e.g. AHK) swallowed physical RightDown/RightUp.
                        self.right = RightState::Idle;
                        let elapsed = now_ms.saturating_sub(down_ms);
                        if self.config.long_right_click_enabled
                            && !in_own_ui
                            && elapsed >= self.config.long_right_click_ms
                            && elapsed <= STALE_HOLD_RESET_MS
                            && self.within_tolerance(anchor, cursor_x, cursor_y)
                        {
                            self.external_rbutton_tool = true;
                            self.suppress_injected_rclick_until_ms =
                                Some(now_ms.saturating_add(COEXIST_INJECTED_SUPPRESS_MS));
                            self.suppress_injected_rdown_seen = false;
                            GestureDecision {
                                swallow: false,
                                trigger: Some(TriggerActivation {
                                    source: TriggerSource::LongRightClick,
                                    cursor: CursorPos {
                                        x: cursor_x,
                                        y: cursor_y,
                                    },
                                }),
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: true,
                            }
                        } else {
                            // Short click (< threshold): leave AHK's fallback right-click 100% intact.
                            GestureDecision {
                                cancel_timer: true,
                                ..Default::default()
                            }
                        }
                    }
                }
            }
            MouseEvent::RightDown {
                x,
                y,
                now_ms,
                injected,
            } => {
                if injected {
                    if self.is_suppressing_injected_rclick(now_ms)
                        || matches!(
                            self.right,
                            RightState::LongTriggered {
                                coexist_mode: true,
                                ..
                            }
                        )
                    {
                        self.suppress_injected_rdown_seen = true;
                        return GestureDecision {
                            swallow: true,
                            ..Default::default()
                        };
                    }
                    // Auto-learn downstream AHK right-button tool when an injected right-click
                    // follows a normal physical right-button release within 150ms.
                    if let Some(last_up) = self.last_physical_right_up_ms {
                        if now_ms.saturating_sub(last_up) <= 150 {
                            self.external_rbutton_tool = true;
                        }
                    }
                    return GestureDecision::default();
                }
                if in_own_ui || !self.config.long_right_click_enabled {
                    return GestureDecision::default();
                }
                // Correlate if `WM_INPUT` (`RawRightDown`) already arrived moments before `WH_MOUSE_LL`.
                if let RightState::Holding {
                    down_ms,
                    ref mut saw_ll_down,
                    ..
                } = self.right
                {
                    if now_ms.saturating_sub(down_ms) <= RAW_LL_CORRELATION_WINDOW_MS {
                        *saw_ll_down = true;
                        return GestureDecision::default();
                    }
                }
                self.right = RightState::Holding {
                    anchor: CursorPos { x, y },
                    down_ms: now_ms,
                    saw_ll_down: true,
                    raw_dx: 0,
                    raw_dy: 0,
                };
                GestureDecision {
                    swallow: false,
                    trigger: None,
                    arm_timer_ms: Some(self.config.long_right_click_ms),
                    cancel_timer: false,
                    post_coexist_right_up_shield: false,
                }
            }
            MouseEvent::MouseMove { x, y, now_ms } => {
                let mut cancel_timer = false;
                if let RightState::Holding {
                    anchor,
                    down_ms,
                    saw_ll_down,
                    ..
                } = self.right
                {
                    if now_ms.saturating_sub(down_ms) > STALE_HOLD_RESET_MS {
                        self.right = RightState::Idle;
                        cancel_timer = true;
                    } else if !self.within_tolerance(anchor, x, y) {
                        self.right = RightState::CancelledByDrag { saw_ll_down };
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
                    post_coexist_right_up_shield: false,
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
                if let RightState::Holding {
                    anchor,
                    down_ms,
                    saw_ll_down,
                    ..
                } = self.right
                {
                    let elapsed = now_ms.saturating_sub(down_ms);
                    if elapsed > STALE_HOLD_RESET_MS {
                        self.right = RightState::Idle;
                        return GestureDecision {
                            cancel_timer: true,
                            ..Default::default()
                        };
                    }
                    if elapsed >= self.config.long_right_click_ms {
                        if !saw_ll_down {
                            // Upstream hook definitely swallowed WM_RBUTTONDOWN -> prove AHK/gesture tool
                            self.external_rbutton_tool = true;
                        }
                        let coexist_mode = !saw_ll_down || self.external_rbutton_tool;
                        self.right = RightState::LongTriggered {
                            down_ms,
                            saw_ll_down,
                            coexist_mode,
                        };
                        if coexist_mode {
                            // Arm broad suppression while held; narrowed to 320ms on actual release.
                            self.suppress_injected_rclick_until_ms =
                                Some(now_ms.saturating_add(STALE_HOLD_RESET_MS));
                            self.suppress_injected_rdown_seen = false;
                        }
                        return GestureDecision {
                            swallow: false,
                            trigger: Some(TriggerActivation {
                                source: TriggerSource::LongRightClick,
                                cursor: anchor,
                            }),
                            arm_timer_ms: None,
                            cancel_timer: true,
                            post_coexist_right_up_shield: false,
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
                    if self.is_suppressing_injected_rclick(now_ms) {
                        if self.suppress_injected_rdown_seen {
                            // Swallowed the exact 1 injected Down+Up fallback pair; disarm immediately.
                            self.suppress_injected_rclick_until_ms = None;
                            self.suppress_injected_rdown_seen = false;
                        }
                        return GestureDecision {
                            swallow: true,
                            ..Default::default()
                        };
                    }
                    return GestureDecision::default();
                }

                self.last_physical_right_up_ms = Some(now_ms);
                let prev = self.right;
                self.right = RightState::Idle;
                match prev {
                    RightState::Idle => GestureDecision::default(),
                    RightState::CancelledByDrag { .. } => GestureDecision {
                        swallow: false,
                        trigger: None,
                        arm_timer_ms: None,
                        cancel_timer: true,
                        post_coexist_right_up_shield: false,
                    },
                    RightState::LongTriggered {
                        down_ms,
                        coexist_mode,
                        ..
                    } => {
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        if coexist_mode {
                            // Never swallow physical WM_RBUTTONUP when an external RButton tool
                            // (e.g. AHK) is active — let AHK exit KeyWait cleanly, and swallow
                            // only its trailing injected `Send {RButton}` instead!
                            if fresh {
                                self.suppress_injected_rclick_until_ms =
                                    Some(now_ms.saturating_add(COEXIST_INJECTED_SUPPRESS_MS));
                                self.suppress_injected_rdown_seen = false;
                            }
                            GestureDecision {
                                swallow: false,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: fresh,
                            }
                        } else {
                            // Standard non-AHK mode: swallow physical WM_RBUTTONUP so host app
                            // does not open a native context menu on top of our Super Panel.
                            GestureDecision {
                                swallow: fresh && !in_own_ui,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: false,
                            }
                        }
                    }
                    RightState::Holding {
                        anchor, down_ms, ..
                    } => {
                        let elapsed = now_ms.saturating_sub(down_ms);
                        if self.config.long_right_click_enabled
                            && !in_own_ui
                            && elapsed >= self.config.long_right_click_ms
                            && elapsed <= STALE_HOLD_RESET_MS
                            && self.within_tolerance(anchor, x, y)
                        {
                            if self.external_rbutton_tool {
                                self.suppress_injected_rclick_until_ms =
                                    Some(now_ms.saturating_add(COEXIST_INJECTED_SUPPRESS_MS));
                                self.suppress_injected_rdown_seen = false;
                                GestureDecision {
                                    swallow: false,
                                    trigger: Some(TriggerActivation {
                                        source: TriggerSource::LongRightClick,
                                        cursor: CursorPos { x, y },
                                    }),
                                    arm_timer_ms: None,
                                    cancel_timer: true,
                                    post_coexist_right_up_shield: true,
                                }
                            } else {
                                GestureDecision {
                                    swallow: true,
                                    trigger: Some(TriggerActivation {
                                        source: TriggerSource::LongRightClick,
                                        cursor: CursorPos { x, y },
                                    }),
                                    arm_timer_ms: None,
                                    cancel_timer: true,
                                    post_coexist_right_up_shield: false,
                                }
                            }
                        } else {
                            GestureDecision {
                                swallow: false,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: false,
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
                    post_coexist_right_up_shield: false,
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
                                post_coexist_right_up_shield: false,
                            }
                        } else {
                            GestureDecision {
                                swallow: fresh && !in_own_ui,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: false,
                                post_coexist_right_up_shield: false,
                            }
                        }
                    }
                    MiddleState::CancelledByDrag => GestureDecision {
                        swallow: !in_own_ui,
                        trigger: None,
                        arm_timer_ms: None,
                        cancel_timer: false,
                        post_coexist_right_up_shield: false,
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
                    post_coexist_right_up_shield: false,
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
                                post_coexist_right_up_shield: false,
                            }
                        } else {
                            GestureDecision {
                                swallow: fresh && !in_own_ui,
                                trigger: None,
                                arm_timer_ms: None,
                                cancel_timer: false,
                                post_coexist_right_up_shield: false,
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
                            post_coexist_right_up_shield: false,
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

/// Pure, non-swallowing double-tap Ctrl detector (opt-in only since v0.1.3 to avoid colliding
/// with WeChat IME's default single-Ctrl Chinese/English toggle).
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
                    self.state = CtrlTapState::Idle;
                    return false;
                }
                match self.state {
                    CtrlTapState::FirstHolding { .. } | CtrlTapState::SecondHolding { .. } => {}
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
    fn default_config_disables_double_tap_ctrl_for_wechat_ime_safety() {
        let cfg = GestureConfig::default();
        assert!(!cfg.double_tap_ctrl_enabled);
        assert!(cfg.long_right_click_enabled);
        assert!(cfg.middle_click_enabled);
    }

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
    fn raw_input_coexists_with_upstream_ahk_swallowing_rbutton_stationary_long_press() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());

        // 1. AHK's WH_MOUSE_LL swallowed physical WM_RBUTTONDOWN, so only WM_INPUT RawRightDown arrives!
        let d_down = sm.handle(MouseEvent::RawRightDown {
            cursor_x: 640,
            cursor_y: 420,
            now_ms: 1000,
        });
        assert_eq!(d_down.arm_timer_ms, Some(260));
        assert!(sm.is_tracking_motion());

        // 2. Stationary hold for 260ms -> triggers Super Panel & auto-detects external RButton tool
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1260 });
        assert_eq!(
            tick.trigger,
            Some(TriggerActivation {
                source: TriggerSource::LongRightClick,
                cursor: CursorPos { x: 640, y: 420 }
            })
        );
        assert!(sm.is_external_rbutton_tool_detected());

        // 3. User releases physical RButton -> RawRightUp arms injected-click suppression & focus shield
        let raw_up = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 640,
            cursor_y: 420,
            now_ms: 1350,
        });
        assert!(raw_up.post_coexist_right_up_shield);
        assert!(!raw_up.swallow);

        // 4. AHK emits its fallback `Send {RButton}` (LLMHF_INJECTED Down+Up) -> BOTH are cleanly swallowed!
        let inj_down = sm.handle(MouseEvent::RightDown {
            x: 640,
            y: 420,
            now_ms: 1355,
            injected: true,
        });
        let inj_up = sm.handle(MouseEvent::RightUp {
            x: 640,
            y: 420,
            now_ms: 1365,
            injected: true,
        });
        assert!(inj_down.swallow);
        assert!(inj_up.swallow);
        assert!(inj_down.trigger.is_none() && inj_up.trigger.is_none());

        // 5. Subsequent unrelated injected right-click (e.g. a later short right-click) passes through!
        let later_inj = sm.handle(MouseEvent::RightDown {
            x: 640,
            y: 420,
            now_ms: 1390,
            injected: true,
        });
        assert!(!later_inj.swallow);
    }

    #[test]
    fn raw_input_cancels_immediately_on_ahk_cursor_locked_drag_scroll_and_wheel() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());

        // Scenario A: Cursor stays frozen at (500, 500) by AHK, but raw HID mouse moves 40 counts
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 500,
            cursor_y: 500,
            now_ms: 1000,
        });
        let mv = sm.handle(MouseEvent::RawMouseDelta {
            dx: 0,
            dy: 40,
            cursor_x: 500,
            cursor_y: 500,
            now_ms: 1040,
        });
        assert!(mv.cancel_timer);
        assert!(sm
            .handle(MouseEvent::TimerTick { now_ms: 1400 })
            .trigger
            .is_none());
        let up = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 500,
            cursor_y: 500,
            now_ms: 1500,
        });
        assert!(!up.post_coexist_right_up_shield);

        // Scenario B: AHK emits an injected WM_MOUSEWHEEL during right-hold -> instant cancel
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 500,
            cursor_y: 500,
            now_ms: 2000,
        });
        let wh = sm.handle(MouseEvent::Wheel {
            now_ms: 2050,
            injected: true,
        });
        assert!(wh.cancel_timer);
        assert!(sm.is_external_rbutton_tool_detected());
        assert!(sm
            .handle(MouseEvent::TimerTick { now_ms: 2400 })
            .trigger
            .is_none());
    }

    #[test]
    fn short_right_click_under_ahk_does_not_suppress_fallback_context_menu() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());

        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 300,
            cursor_y: 300,
            now_ms: 1000,
        });
        let raw_up = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 300,
            cursor_y: 300,
            now_ms: 1110,
        });
        assert!(raw_up.trigger.is_none());
        assert!(!raw_up.post_coexist_right_up_shield);

        // AHK's normal fallback right-click MUST pass through untouched!
        let inj_down = sm.handle(MouseEvent::RightDown {
            x: 300,
            y: 300,
            now_ms: 1115,
            injected: true,
        });
        let inj_up = sm.handle(MouseEvent::RightUp {
            x: 300,
            y: 300,
            now_ms: 1120,
            injected: true,
        });
        assert!(!inj_down.swallow && !inj_up.swallow);
    }

    #[test]
    fn downstream_ahk_never_gets_stuck_because_physical_right_up_passes_through() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());
        sm.set_external_rbutton_hint(true);

        // OmniAssistant is ahead of AHK: both RawRightDown and physical RightDown arrive
        sm.handle(MouseEvent::RightDown {
            x: 400,
            y: 400,
            now_ms: 1000,
            injected: false,
        });
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 400,
            cursor_y: 400,
            now_ms: 1002,
        });
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1260 });
        assert!(tick.trigger.is_some());

        // Physical RightUp MUST NOT be swallowed so downstream AHK finishes KeyWait cleanly!
        let phys_up = sm.handle(MouseEvent::RightUp {
            x: 400,
            y: 400,
            now_ms: 1320,
            injected: false,
        });
        assert!(!phys_up.swallow);
        assert!(phys_up.post_coexist_right_up_shield);

        // Trailing injected fallback `Send {RButton}` from AHK IS swallowed!
        let inj_down = sm.handle(MouseEvent::RightDown {
            x: 400,
            y: 400,
            now_ms: 1325,
            injected: true,
        });
        let inj_up = sm.handle(MouseEvent::RightUp {
            x: 400,
            y: 400,
            now_ms: 1330,
            injected: true,
        });
        assert!(inj_down.swallow && inj_up.swallow);
    }

    #[test]
    fn own_ui_guard_prevents_middle_and_right_interception_inside_super_panel() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());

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
        let raw_rd = sm.handle_with_guard(
            MouseEvent::RawRightDown {
                cursor_x: 220,
                cursor_y: 220,
                now_ms: 201,
            },
            true,
        );
        assert!(!rd.swallow && rd.arm_timer_ms.is_none());
        assert!(raw_rd.arm_timer_ms.is_none());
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
        let r1 = sm.handle(MouseEvent::RawRightDown {
            cursor_x: 100,
            cursor_y: 100,
            now_ms: 1001,
        });
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1400 });
        let d2 = sm.handle(MouseEvent::RightUp {
            x: 100,
            y: 100,
            now_ms: 1500,
            injected: false,
        });
        assert!(!d1.swallow && d1.arm_timer_ms.is_none());
        assert!(r1.arm_timer_ms.is_none());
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

        let b1 = sm.handle(MouseEvent::XButtonDown {
            button: 1,
            x: 10,
            y: 10,
            now_ms: 100,
            injected: false,
        });
        assert!(!b1.swallow);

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
                double_tap_ctrl_enabled: false,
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
        fn injected_events_without_prior_coexist_trigger_are_never_swallowed(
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
