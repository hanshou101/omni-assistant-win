use crate::core::positioning::MonitorWorkArea;
use crate::core::protocol::{CursorPos, TriggerSource};
use crate::core::radial::{
    compute_radial_window_placement, sector_from_delta, unclamped_radial_placement,
    RadialInteractionMode, RadialPlacement, RADIAL_WINDOW_LOGICAL_SIZE,
};

/// Minimum cursor travel (logical px from press `anchor`) required before a screen-edge-clamped
/// radial wheel arms sector selection. Releasing before reaching this threshold always cancels
/// cleanly so accidental edge holds never misfire a sector.
pub const CLAMPED_INTENT_MIN_MOVE_LOGICAL_PX: i32 = 12;

/// Hysteresis margin (logical px inside `outerTriggerR`) that a cursor starting outside the outer
/// boundary on an edge-clamped wheel must enter before outer-ring auto-commit unlocks.
pub const CLAMPED_OUTER_UNLOCK_HYSTERESIS_LOGICAL_PX: i32 = 6;

/// Maximum duration (ms) a button hold state can stay active before being treated as stale
/// (e.g., when a UAC Secure Desktop switch swallows the physical WM_*BUTTONUP event).
pub const STALE_HOLD_RESET_MS: u64 = 5_000;

/// Maximum duration (ms) a hover-exit radial menu can stay open without user action before auto-cancelling.
pub const STALE_HOVER_RADIAL_MS: u64 = 15_000;

/// Maximum window (ms) within which `WM_INPUT` (`RawRightDown`) and `WH_MOUSE_LL` (`RightDown`)
/// are correlated as the same physical right-button press.
pub const RAW_LL_CORRELATION_WINDOW_MS: u64 = 45;

/// Window (ms) after releasing a long-press right-click in AHK/gesture coexistence mode during
/// which an upstream/downstream tool's trailing fallback `Send {RButton}` (`LLMHF_INJECTED`)
/// is cleanly swallowed so no native context menu pops on top of the Super Panel or Radial Menu.
pub const COEXIST_INJECTED_SUPPRESS_MS: u64 = 320;

/// Window (ms) after releasing a long-press right-click during which any trailing `LLMHF_INJECTED`
/// `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` from an AHK right-drag-scroll loop is cleanly swallowed so
/// Chrome / web pages never accidentally jump down a full screen when lifting RButton.
pub const COEXIST_INJECTED_WHEEL_SUPPRESS_MS: u64 = 450;

/// Hold duration (ms) while holding Middle / Side button stationary before displaying the unified
/// 8-direction radial wheel (short stationary tap < 120ms & inside center opens Compact Panel).
pub const RADIAL_NOVICE_SHOW_DELAY_MS: u64 = 120;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MiddleButtonMode {
    /// Hold + flick >= deadzone = 0ms 8-dir blind radial fire; stationary short click < deadzone = Super Panel.
    #[default]
    RadialOrPanel,
    /// Classic v0.1.4 behavior: stationary middle click opens Super Panel only.
    PanelOnly,
    /// Hold + flick >= deadzone = 8-dir radial fire; stationary release cancels without opening panel.
    RadialOnly,
}

impl MiddleButtonMode {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "panel_only" | "panel" => Self::PanelOnly,
            "radial_only" | "radial" => Self::RadialOnly,
            _ => Self::RadialOrPanel,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LongRightClickMode {
    /// Hold >= threshold → centered 8-dir wheel pops → release RButton cleanly (AHK exits!) → glide past ring to auto-fire.
    #[default]
    RadialHoverExit,
    /// Classic behavior: hold >= threshold opens Super Panel (zero-distance compact or classic full).
    Panel,
}

impl LongRightClickMode {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "panel" | "super_panel" => Self::Panel,
            _ => Self::RadialHoverExit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SideButtonMode {
    #[default]
    Radial,
    Panel,
}

impl SideButtonMode {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "panel" | "super_panel" => Self::Panel,
            _ => Self::Radial,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureConfig {
    pub long_right_click_enabled: bool,
    pub long_right_click_ms: u64,
    pub move_tolerance_px: i32,
    pub long_right_click_mode: LongRightClickMode,
    pub middle_click_enabled: bool,
    pub middle_button_mode: MiddleButtonMode,
    /// Opt-in only (default `false` in v0.1.3+): Windows WeChat IME (微信输入法) uses `Ctrl`
    /// by default to toggle Chinese/English, so default-on double-tap Ctrl causes false triggers.
    pub double_tap_ctrl_enabled: bool,
    pub side_button_trigger: SideButtonTrigger,
    pub side_button_mode: SideButtonMode,
    pub radial_deadzone_px: i32,
    pub radial_hover_trigger_px: i32,
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self {
            long_right_click_enabled: true,
            long_right_click_ms: 260,
            move_tolerance_px: 8,
            long_right_click_mode: LongRightClickMode::RadialHoverExit,
            middle_click_enabled: true,
            middle_button_mode: MiddleButtonMode::RadialOrPanel,
            double_tap_ctrl_enabled: false,
            side_button_trigger: SideButtonTrigger::None,
            side_button_mode: SideButtonMode::Radial,
            radial_deadzone_px: 26,
            radial_hover_trigger_px: 128,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEvent {
    /// Physical hardware right-button press observed directly from Windows Raw Input (`WM_INPUT`).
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
    LeftDown {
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
    EscapePressed {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadialMoveUpdate {
    /// Physical displacement `cursor.x - visual_center.x` (exact match to SVG center).
    pub dx: i32,
    /// Physical displacement `cursor.y - visual_center.y` (exact match to SVG center).
    pub dy: i32,
    /// Active highlighted sector (`None` when in center deadzone or before clamped intent arming).
    pub sector: Option<usize>,
    /// True when the wheel is armed for sector highlight/commit (`false` while stationary at an edge).
    pub armed: bool,
    /// True when dragging past the outer dashed boundary will auto-commit immediately.
    pub outer_unlocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialHookEvent {
    Started {
        source: TriggerSource,
        anchor: CursorPos,
        placement: RadialPlacement,
        mode: RadialInteractionMode,
        /// Optional initial cursor vector relative to `placement.visual_center` (present when
        /// opening clamped near an edge/corner or immediately upon crossing deadzone on Middle/Side).
        initial_move: Option<RadialMoveUpdate>,
    },
    Moved(RadialMoveUpdate),
    /// Legacy variant kept for protocol compatibility.
    ReleaseArmed {
        anchor: CursorPos,
    },
    /// Emitted when user commits an 8-direction sector (crossing outer boundary OR releasing in sector).
    Committed {
        source: TriggerSource,
        anchor: CursorPos,
        sector: usize,
    },
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GestureDecision {
    /// If true, the WH_MOUSE_LL hook should swallow the event (return 1) instead of CallNextHookEx.
    pub swallow: bool,
    /// If Some, invoke the super-panel capture pipeline on a worker thread (NEVER inside hook proc).
    pub trigger: Option<TriggerActivation>,
    /// If Some, dispatch an 8-direction radial wheel lifecycle event off the hook thread.
    pub radial: Option<RadialHookEvent>,
    /// If Some, arm a non-blocking OS timer for this many milliseconds.
    pub arm_timer_ms: Option<u64>,
    /// If true, cancel any armed timer.
    pub cancel_timer: bool,
    /// True when a coexistence-mode long right-press just released physical RButton, telling the
    /// window manager to shield the newly opened UI against transient elevated-AHK focus bounce.
    pub post_coexist_right_up_shield: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightState {
    Idle,
    Holding {
        anchor: CursorPos,
        down_ms: u64,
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

/// Shared per-session radial coordinate & edge-clamp guard state used identically across
/// Long-Right-Click, Middle-Button, and Side-Button (guaranteed 3-button equivalence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RadialTrackState {
    anchor: CursorPos,
    placement: RadialPlacement,
    armed: bool,
    outer_unlocked: bool,
}

impl RadialTrackState {
    fn new(anchor: CursorPos, placement: RadialPlacement, outer_phys: f64) -> Self {
        if !placement.is_clamped {
            return Self {
                anchor,
                placement,
                armed: true,
                outer_unlocked: true,
            };
        }
        let init_dx = anchor.x - placement.visual_center.x;
        let init_dy = anchor.y - placement.visual_center.y;
        let init_dist = (init_dx as f64).hypot(init_dy as f64);
        Self {
            anchor,
            placement,
            armed: false,
            outer_unlocked: init_dist < outer_phys,
        }
    }

    fn initial_unarmed_move(&self) -> Option<RadialMoveUpdate> {
        if !self.placement.is_clamped {
            return None;
        }
        Some(RadialMoveUpdate {
            dx: self.anchor.x - self.placement.visual_center.x,
            dy: self.anchor.y - self.placement.visual_center.y,
            sector: None,
            armed: self.armed,
            outer_unlocked: self.outer_unlocked,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MiddleState {
    Idle,
    Holding {
        track: RadialTrackState,
        down_ms: u64,
        radial_shown: bool,
    },
    /// Outer-boundary auto-commit already fired while Middle button is still held:
    /// swallow the trailing physical `MiddleUp` cleanly with zero double-fire & zero panel popup.
    CommittedAuto {
        committed_ms: u64,
    },
    CancelledByDrag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XButtonState {
    Idle,
    Holding {
        button: u16,
        track: RadialTrackState,
        down_ms: u64,
        radial_shown: bool,
    },
    /// Outer-boundary auto-commit already fired while Side button is still held:
    /// swallow the trailing physical `XButtonUp` cleanly with zero double-fire & zero panel popup.
    CommittedAuto {
        button: u16,
        committed_ms: u64,
    },
    CancelledByDrag {
        button: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RadialMoveStep {
    /// Cursor crossed outer dashed boundary (`>= outer_phys`) while armed & unlocked: auto-commit!
    AutoCommit(usize),
    /// Cursor is inside wheel (or clamped-locked): update highlight (`sector` is `None` in deadzone/unarmed).
    Highlight(RadialMoveUpdate),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoverRadialState {
    Idle,
    /// Unified Long-right-click wheel active while physical RButton is held:
    /// - Dragging past outer boundary (`radial_hover_trigger_px` logical) auto-commits when unlocked;
    /// - Releasing RButton on a sector (`>= deadzone` & armed) commits that sector;
    /// - Releasing RButton in center deadzone or stationary when edge-clamped cancels cleanly.
    Holding {
        track: RadialTrackState,
        opened_ms: u64,
    },
}

/// Deterministic, lock-free-friendly hybrid Raw Input + `WH_MOUSE_LL` gesture & 8-dir radial state machine.
///
/// Key v0.2.0 guarantees:
/// 1. **Zero-edit AHK right-drag-scroll coexistence + Chrome scroll-leak fix**:
///    - Dragging right-button `< long_right_click_ms` cancels immediately and passes 100% through to AHK.
///    - Once `LongTriggered` is reached, `LLMHF_INJECTED` `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` events
///      are actively swallowed while RButton is still held AND for `450ms` after physical release,
///      preventing accidental full-page scrolls in Chrome when lifting RButton!
///    - In `RadialHoverExit` mode, the wheel opens centered directly under `(cx, cy)` and waits for
///      physical `RButton` release (`WaitingRightRelease` -> `Active`) before arming hover-exit glide.
/// 2. **0ms Blind Marking-Menu Flick on Middle / Side Button**:
///    - Holding Middle (or Side) button and flicking >= `radial_deadzone_px` commits the sector on
///      release even if the user flicks in 50ms before the UI finishes painting!
///    - Stationary short Middle click (< `radial_deadzone_px`) falls back to the Zero-Distance Panel.
/// 3. **Own-UI guard & stale hold protection**:
///    - Never intercepts button presses inside our own Super Panel / Overlays.
///    - Any button hold > 5s (e.g. lost Up across UAC Secure Desktop) auto-resets cleanly.
#[derive(Debug, Clone)]
pub struct MouseGestureMachine {
    config: GestureConfig,
    right: RightState,
    middle: MiddleState,
    xbutton: XButtonState,
    hover_radial: HoverRadialState,
    external_rbutton_tool: bool,
    suppress_injected_rclick_until_ms: Option<u64>,
    suppress_injected_rdown_seen: bool,
    suppress_injected_wheel_until_ms: Option<u64>,
    last_physical_right_up_ms: Option<u64>,
    dpi_scale_pct: u32,
    active_monitor: Option<MonitorWorkArea>,
}

impl MouseGestureMachine {
    pub fn new(config: GestureConfig) -> Self {
        Self {
            config,
            right: RightState::Idle,
            middle: MiddleState::Idle,
            xbutton: XButtonState::Idle,
            hover_radial: HoverRadialState::Idle,
            external_rbutton_tool: false,
            suppress_injected_rclick_until_ms: None,
            suppress_injected_rdown_seen: false,
            suppress_injected_wheel_until_ms: None,
            last_physical_right_up_ms: None,
            dpi_scale_pct: 100,
            active_monitor: None,
        }
    }

    pub fn set_dpi_scale_pct(&mut self, pct: u32) {
        self.dpi_scale_pct = pct.clamp(100, 400);
        if let Some(ref mut mon) = self.active_monitor {
            mon.scale_factor = (self.dpi_scale_pct as f64) / 100.0;
        }
    }

    /// Update the active monitor work area & DPI scale synchronously on button press so the
    /// radial wheel's window placement (`visual_center`) is computed once as the single source of truth.
    pub fn set_active_monitor(&mut self, monitor: MonitorWorkArea) {
        let pct = (monitor.scale_factor * 100.0).round().clamp(100.0, 400.0) as u32;
        self.dpi_scale_pct = pct;
        self.active_monitor = Some(monitor);
    }

    pub fn clear_active_monitor(&mut self) {
        self.active_monitor = None;
    }

    fn scaled_px_for_pct(logical_px: i32, pct: u32) -> i32 {
        ((logical_px.max(1) as f64) * (pct.clamp(100, 400) as f64 / 100.0))
            .round()
            .max(1.0) as i32
    }

    fn compute_radial_track(&self, anchor: CursorPos) -> RadialTrackState {
        let placement = match self.active_monitor {
            Some(mon) => {
                compute_radial_window_placement(anchor, RADIAL_WINDOW_LOGICAL_SIZE, &[mon])
            }
            None => {
                unclamped_radial_placement(anchor, RADIAL_WINDOW_LOGICAL_SIZE, self.dpi_scale_pct)
            }
        };
        let outer_logical = self
            .config
            .radial_hover_trigger_px
            .max(self.config.radial_deadzone_px + 20);
        let outer_phys = Self::scaled_px_for_pct(outer_logical, placement.scale_factor_pct) as f64;
        RadialTrackState::new(anchor, placement, outer_phys)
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
            self.hover_radial = HoverRadialState::Idle;
            self.suppress_injected_rclick_until_ms = None;
            self.suppress_injected_rdown_seen = false;
            self.suppress_injected_wheel_until_ms = None;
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

    /// True while tracking motion for hold-drag cancellation OR any active 8-direction radial session.
    /// Allows WH_MOUSE_LL and WM_INPUT to fast-path idle mouse motion in nanoseconds.
    pub fn is_tracking_motion(&self) -> bool {
        matches!(self.right, RightState::Holding { .. })
            || matches!(self.middle, MiddleState::Holding { .. })
            || matches!(self.xbutton, XButtonState::Holding { .. })
            || !matches!(self.hover_radial, HoverRadialState::Idle)
    }

    /// True when an 8-direction radial interaction is currently active (hold-flick or hover-exit).
    pub fn is_radial_active(&self) -> bool {
        matches!(
            self.middle,
            MiddleState::Holding {
                radial_shown: true,
                ..
            }
        ) || matches!(
            self.xbutton,
            XButtonState::Holding {
                radial_shown: true,
                ..
            }
        ) || !matches!(self.hover_radial, HoverRadialState::Idle)
    }

    /// True while the hook should check `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` for either drag-cancel
    /// or post-long-right-click injected-wheel suppression.
    pub fn should_inspect_wheel(&self) -> bool {
        matches!(
            self.right,
            RightState::Holding { .. } | RightState::LongTriggered { .. }
        ) || self.suppress_injected_wheel_until_ms.is_some()
    }

    pub fn reset_all(&mut self) {
        self.right = RightState::Idle;
        self.middle = MiddleState::Idle;
        self.xbutton = XButtonState::Idle;
        self.hover_radial = HoverRadialState::Idle;
        self.suppress_injected_rclick_until_ms = None;
        self.suppress_injected_rdown_seen = false;
        self.suppress_injected_wheel_until_ms = None;
    }

    pub fn cancel_hover_radial(&mut self) {
        self.hover_radial = HoverRadialState::Idle;
    }

    pub fn within_tolerance(&self, anchor: CursorPos, x: i32, y: i32) -> bool {
        let dx = (x as i64) - (anchor.x as i64);
        let dy = (y as i64) - (anchor.y as i64);
        let tol = self.config.move_tolerance_px.max(0) as i64;
        dx * dx + dy * dy <= tol * tol
    }

    fn within_raw_tolerance(&self, raw_dx: i64, raw_dy: i64) -> bool {
        let raw_tol = ((self.config.move_tolerance_px.max(0) as i64) * 4).max(32);
        raw_dx * raw_dx + raw_dy * raw_dy <= raw_tol * raw_tol
    }

    fn is_suppressing_injected_rclick(&self, now_ms: u64) -> bool {
        self.suppress_injected_rclick_until_ms
            .map(|until| now_ms <= until)
            .unwrap_or(false)
    }

    fn is_suppressing_injected_wheel(&self, now_ms: u64) -> bool {
        matches!(self.right, RightState::LongTriggered { .. })
            || self
                .suppress_injected_wheel_until_ms
                .map(|until| now_ms <= until)
                .unwrap_or(false)
    }

    fn arm_post_release_wheel_suppress(&mut self, now_ms: u64) {
        self.suppress_injected_wheel_until_ms =
            Some(now_ms.saturating_add(COEXIST_INJECTED_WHEEL_SUPPRESS_MS));
    }

    fn middle_uses_radial(&self) -> bool {
        matches!(
            self.config.middle_button_mode,
            MiddleButtonMode::RadialOrPanel | MiddleButtonMode::RadialOnly
        )
    }

    fn side_uses_radial(&self) -> bool {
        self.config.side_button_mode == SideButtonMode::Radial
    }

    /// Single source of truth for ALL 8-direction radial wheel motion (Right, Middle, Side):
    /// 1. Uses `track.placement.visual_center` so pointer position & highlighted wedge match 1:1
    ///    even when clamped against any screen edge or corner.
    /// 2. When edge-clamped, requires moving `>= CLAMPED_INTENT_MIN_MOVE_LOGICAL_PX` from `anchor`
    ///    before arming sector selection, and requires first entering inside `outerTriggerR` before
    ///    outer-ring auto-commit unlocks if the cursor started on/outside the outer ring.
    /// 3. Non-clamped center screen (`visual_center == anchor`) is 100% identical to v0.2.5.
    fn eval_radial_move(&self, track: &mut RadialTrackState, x: i32, y: i32) -> RadialMoveStep {
        let pct = track.placement.scale_factor_pct;
        let deadzone_phys = Self::scaled_px_for_pct(self.config.radial_deadzone_px, pct);
        let outer_logical = self
            .config
            .radial_hover_trigger_px
            .max(self.config.radial_deadzone_px + 20);
        let outer_phys = Self::scaled_px_for_pct(outer_logical, pct) as f64;

        let dx = x - track.placement.visual_center.x;
        let dy = y - track.placement.visual_center.y;
        let dist = (dx as f64).hypot(dy as f64);

        if track.placement.is_clamped {
            if !track.armed {
                let min_intent =
                    Self::scaled_px_for_pct(CLAMPED_INTENT_MIN_MOVE_LOGICAL_PX, pct) as f64;
                let travel = ((x - track.anchor.x) as f64).hypot((y - track.anchor.y) as f64);
                if travel >= min_intent {
                    track.armed = true;
                }
            }
            if !track.outer_unlocked {
                let hyst =
                    Self::scaled_px_for_pct(CLAMPED_OUTER_UNLOCK_HYSTERESIS_LOGICAL_PX, pct) as f64;
                if dist <= (outer_phys - hyst).max(deadzone_phys as f64) {
                    track.outer_unlocked = true;
                }
            }
        }

        if !track.armed {
            return RadialMoveStep::Highlight(RadialMoveUpdate {
                dx,
                dy,
                sector: None,
                armed: false,
                outer_unlocked: track.outer_unlocked,
            });
        }

        let sector = sector_from_delta(dx, dy, deadzone_phys);
        if track.outer_unlocked && dist >= outer_phys {
            if let Some(sec) = sector {
                return RadialMoveStep::AutoCommit(sec);
            }
        }
        RadialMoveStep::Highlight(RadialMoveUpdate {
            dx,
            dy,
            sector,
            armed: true,
            outer_unlocked: track.outer_unlocked,
        })
    }

    /// Single source of truth for releasing ANY radial wheel button (Right, Middle, Side):
    /// - When edge-clamped and cursor never moved `>= CLAMPED_INTENT_MIN_MOVE_LOGICAL_PX` -> `Cancelled`
    /// - Inside a sector relative to `visual_center` (`>= deadzone`) -> `Committed(sector)`
    /// - Inside center circle (`< deadzone`) -> `Cancelled` (nothing happens)
    fn eval_radial_release(
        &self,
        source: TriggerSource,
        track: &RadialTrackState,
        x: i32,
        y: i32,
    ) -> RadialHookEvent {
        let pct = track.placement.scale_factor_pct;
        if track.placement.is_clamped && !track.armed {
            let min_intent =
                Self::scaled_px_for_pct(CLAMPED_INTENT_MIN_MOVE_LOGICAL_PX, pct) as f64;
            let travel = ((x - track.anchor.x) as f64).hypot((y - track.anchor.y) as f64);
            if travel < min_intent {
                return RadialHookEvent::Cancelled;
            }
        }
        let dx = x - track.placement.visual_center.x;
        let dy = y - track.placement.visual_center.y;
        let deadzone_phys = Self::scaled_px_for_pct(self.config.radial_deadzone_px, pct);
        if let Some(sector) = sector_from_delta(dx, dy, deadzone_phys) {
            RadialHookEvent::Committed {
                source,
                anchor: track.anchor,
                sector,
            }
        } else {
            RadialHookEvent::Cancelled
        }
    }

    pub fn handle(&mut self, event: MouseEvent) -> GestureDecision {
        self.handle_with_guard(event, false)
    }

    pub fn handle_with_guard(&mut self, event: MouseEvent, in_own_ui: bool) -> GestureDecision {
        // Expire stale wheel suppression timestamp automatically
        let ev_now = match event {
            MouseEvent::RawRightDown { now_ms, .. }
            | MouseEvent::RawRightUp { now_ms, .. }
            | MouseEvent::RawMouseDelta { now_ms, .. }
            | MouseEvent::Wheel { now_ms, .. }
            | MouseEvent::RightDown { now_ms, .. }
            | MouseEvent::RightUp { now_ms, .. }
            | MouseEvent::LeftDown { now_ms, .. }
            | MouseEvent::MouseMove { now_ms, .. }
            | MouseEvent::TimerTick { now_ms }
            | MouseEvent::EscapePressed { now_ms }
            | MouseEvent::MiddleDown { now_ms, .. }
            | MouseEvent::MiddleUp { now_ms, .. }
            | MouseEvent::XButtonDown { now_ms, .. }
            | MouseEvent::XButtonUp { now_ms, .. } => now_ms,
        };
        if let Some(until) = self.suppress_injected_wheel_until_ms {
            if ev_now > until && !matches!(self.right, RightState::LongTriggered { .. }) {
                self.suppress_injected_wheel_until_ms = None;
            }
        }

        match event {
            MouseEvent::EscapePressed { .. } => {
                let mut cancelled = false;
                if !matches!(self.hover_radial, HoverRadialState::Idle) {
                    self.hover_radial = HoverRadialState::Idle;
                    cancelled = true;
                }
                if matches!(self.middle, MiddleState::Holding { .. }) {
                    self.middle = MiddleState::CancelledByDrag;
                    cancelled = true;
                }
                if let XButtonState::Holding { button, .. } = self.xbutton {
                    self.xbutton = XButtonState::CancelledByDrag { button };
                    cancelled = true;
                }
                if cancelled {
                    GestureDecision {
                        radial: Some(RadialHookEvent::Cancelled),
                        cancel_timer: true,
                        ..Default::default()
                    }
                } else {
                    GestureDecision::default()
                }
            }
            MouseEvent::LeftDown {
                now_ms, injected, ..
            } => {
                if injected {
                    return GestureDecision::default();
                }
                // Keep Right/Middle/Side 100% symmetric: LeftDown never commits a sector mid-hold;
                // only clear a stale wheel if physical button-up was ever dropped across UAC.
                if let HoverRadialState::Holding { opened_ms, .. } = self.hover_radial {
                    if now_ms.saturating_sub(opened_ms) > STALE_HOVER_RADIAL_MS {
                        self.hover_radial = HoverRadialState::Idle;
                        return GestureDecision {
                            radial: Some(RadialHookEvent::Cancelled),
                            ..Default::default()
                        };
                    }
                }
                GestureDecision::default()
            }
            MouseEvent::RawRightDown {
                cursor_x,
                cursor_y,
                now_ms,
            } => {
                if !matches!(self.hover_radial, HoverRadialState::Idle) {
                    self.hover_radial = HoverRadialState::Idle;
                    return GestureDecision {
                        radial: Some(RadialHookEvent::Cancelled),
                        ..Default::default()
                    };
                }
                if in_own_ui || !self.config.long_right_click_enabled {
                    return GestureDecision::default();
                }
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
                    radial: None,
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
                // 1) Pre-threshold hold: AHK drag-scroll started -> cancel long-press & pass through!
                if let RightState::Holding { saw_ll_down, .. } = self.right {
                    if injected {
                        self.external_rbutton_tool = true;
                    }
                    self.right = RightState::CancelledByDrag { saw_ll_down };
                    return GestureDecision {
                        swallow: false,
                        trigger: None,
                        radial: None,
                        arm_timer_ms: None,
                        cancel_timer: true,
                        post_coexist_right_up_shield: false,
                    };
                }
                // 2) Post-trigger (or within 450ms of releasing a long-right-click):
                // Swallow trailing `LLMHF_INJECTED` wheel events from AHK so Chrome never scrolls!
                if injected && self.is_suppressing_injected_wheel(now_ms) {
                    return GestureDecision {
                        swallow: true,
                        ..Default::default()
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
                let release_radial_event = match self.hover_radial {
                    HoverRadialState::Holding { track, .. } => {
                        self.hover_radial = HoverRadialState::Idle;
                        Some(self.eval_radial_release(
                            TriggerSource::LongRightClick,
                            &track,
                            cursor_x,
                            cursor_y,
                        ))
                    }
                    HoverRadialState::Idle => None,
                };

                match self.right {
                    RightState::Idle => GestureDecision {
                        radial: release_radial_event,
                        ..Default::default()
                    },
                    RightState::CancelledByDrag { saw_ll_down } => {
                        if !saw_ll_down {
                            self.right = RightState::Idle;
                        }
                        GestureDecision {
                            cancel_timer: true,
                            radial: release_radial_event,
                            ..Default::default()
                        }
                    }
                    RightState::LongTriggered {
                        down_ms,
                        saw_ll_down,
                        coexist_mode,
                    } => {
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        if fresh {
                            self.arm_post_release_wheel_suppress(now_ms);
                        }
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
                                radial: release_radial_event,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: fresh,
                            }
                        } else if !saw_ll_down {
                            self.right = RightState::Idle;
                            GestureDecision {
                                cancel_timer: true,
                                radial: release_radial_event,
                                ..Default::default()
                            }
                        } else {
                            // Standard non-AHK mode: keep `LongTriggered` briefly so the matching
                            // physical `RightUp` arriving in `WH_MOUSE_LL` gets swallowed cleanly.
                            GestureDecision {
                                radial: release_radial_event,
                                ..Default::default()
                            }
                        }
                    }
                    RightState::Holding {
                        anchor,
                        down_ms,
                        saw_ll_down,
                        ..
                    } => {
                        if saw_ll_down {
                            return GestureDecision {
                                radial: release_radial_event,
                                ..Default::default()
                            };
                        }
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
                            self.arm_post_release_wheel_suppress(now_ms);
                            let pos = CursorPos {
                                x: cursor_x,
                                y: cursor_y,
                            };
                            if self.config.long_right_click_mode
                                == LongRightClickMode::RadialHoverExit
                            {
                                // Released stationary inside center without selecting any sector:
                                // cleanly cancel rather than opening a lingering hover trap!
                                GestureDecision {
                                    swallow: false,
                                    trigger: None,
                                    radial: None,
                                    arm_timer_ms: None,
                                    cancel_timer: true,
                                    post_coexist_right_up_shield: true,
                                }
                            } else {
                                GestureDecision {
                                    swallow: false,
                                    trigger: Some(TriggerActivation {
                                        source: TriggerSource::LongRightClick,
                                        cursor: pos,
                                    }),
                                    radial: None,
                                    arm_timer_ms: None,
                                    cancel_timer: true,
                                    post_coexist_right_up_shield: true,
                                }
                            }
                        } else {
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
                    if let Some(last_up) = self.last_physical_right_up_ms {
                        if now_ms.saturating_sub(last_up) <= 150 {
                            self.external_rbutton_tool = true;
                        }
                    }
                    return GestureDecision::default();
                }

                // Physical right-click cancels any active Middle/Side/Hover radial session cleanly!
                if matches!(self.middle, MiddleState::Holding { .. }) {
                    self.middle = MiddleState::CancelledByDrag;
                    return GestureDecision {
                        swallow: true,
                        radial: Some(RadialHookEvent::Cancelled),
                        cancel_timer: true,
                        ..Default::default()
                    };
                }
                if let XButtonState::Holding { button, .. } = self.xbutton {
                    self.xbutton = XButtonState::CancelledByDrag { button };
                    return GestureDecision {
                        swallow: true,
                        radial: Some(RadialHookEvent::Cancelled),
                        cancel_timer: true,
                        ..Default::default()
                    };
                }
                if !matches!(self.hover_radial, HoverRadialState::Idle) {
                    self.hover_radial = HoverRadialState::Idle;
                    return GestureDecision {
                        swallow: true,
                        radial: Some(RadialHookEvent::Cancelled),
                        ..Default::default()
                    };
                }

                if in_own_ui || !self.config.long_right_click_enabled {
                    return GestureDecision::default();
                }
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
                    radial: None,
                    arm_timer_ms: Some(self.config.long_right_click_ms),
                    cancel_timer: false,
                    post_coexist_right_up_shield: false,
                }
            }
            MouseEvent::MouseMove { x, y, now_ms } => {
                let mut cancel_timer = false;
                let mut radial_ev: Option<RadialHookEvent> = None;

                // 1) Long-right-click pre-threshold drag cancellation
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

                // 2) Unified 8-direction radial wheel tracking for Right-button long-press
                if let HoverRadialState::Holding {
                    mut track,
                    opened_ms,
                } = self.hover_radial
                {
                    if now_ms.saturating_sub(opened_ms) > STALE_HOVER_RADIAL_MS {
                        self.hover_radial = HoverRadialState::Idle;
                        radial_ev = Some(RadialHookEvent::Cancelled);
                    } else {
                        match self.eval_radial_move(&mut track, x, y) {
                            RadialMoveStep::AutoCommit(sec) => {
                                self.hover_radial = HoverRadialState::Idle;
                                radial_ev = Some(RadialHookEvent::Committed {
                                    source: TriggerSource::LongRightClick,
                                    anchor: track.anchor,
                                    sector: sec,
                                });
                            }
                            RadialMoveStep::Highlight(upd) => {
                                self.hover_radial = HoverRadialState::Holding { track, opened_ms };
                                radial_ev = Some(RadialHookEvent::Moved(upd));
                            }
                        }
                    }
                }

                // 3) Unified 8-direction radial wheel tracking for Middle button (100% same rules as Right!)
                let middle_radial = self.middle_uses_radial();
                let tol_px = self.config.move_tolerance_px;
                if let MiddleState::Holding {
                    mut track,
                    down_ms,
                    radial_shown,
                } = self.middle
                {
                    if now_ms.saturating_sub(down_ms) > STALE_HOLD_RESET_MS {
                        self.middle = MiddleState::Idle;
                        if radial_shown {
                            radial_ev = Some(RadialHookEvent::Cancelled);
                        }
                        cancel_timer = true;
                    } else if middle_radial {
                        match self.eval_radial_move(&mut track, x, y) {
                            RadialMoveStep::AutoCommit(sec) => {
                                self.middle = MiddleState::CommittedAuto {
                                    committed_ms: now_ms,
                                };
                                cancel_timer = true;
                                radial_ev = Some(RadialHookEvent::Committed {
                                    source: TriggerSource::MiddleClick,
                                    anchor: track.anchor,
                                    sector: sec,
                                });
                            }
                            RadialMoveStep::Highlight(upd) => {
                                if !radial_shown && upd.sector.is_some() {
                                    self.middle = MiddleState::Holding {
                                        track,
                                        down_ms,
                                        radial_shown: true,
                                    };
                                    cancel_timer = true;
                                    radial_ev = Some(RadialHookEvent::Started {
                                        source: TriggerSource::MiddleClick,
                                        anchor: track.anchor,
                                        placement: track.placement,
                                        mode: RadialInteractionMode::Unified,
                                        initial_move: Some(upd),
                                    });
                                } else {
                                    self.middle = MiddleState::Holding {
                                        track,
                                        down_ms,
                                        radial_shown,
                                    };
                                    if radial_shown {
                                        radial_ev = Some(RadialHookEvent::Moved(upd));
                                    }
                                }
                            }
                        }
                    } else {
                        let dx = (x as i64) - (track.anchor.x as i64);
                        let dy = (y as i64) - (track.anchor.y as i64);
                        let tol = tol_px.max(0) as i64;
                        if dx * dx + dy * dy > tol * tol {
                            self.middle = MiddleState::CancelledByDrag;
                        }
                    }
                }

                // 4) Unified 8-direction radial wheel tracking for Side button (100% same rules as Right & Middle!)
                let side_radial = self.side_uses_radial();
                if let XButtonState::Holding {
                    button,
                    mut track,
                    down_ms,
                    radial_shown,
                } = self.xbutton
                {
                    if now_ms.saturating_sub(down_ms) > STALE_HOLD_RESET_MS {
                        self.xbutton = XButtonState::Idle;
                        if radial_shown {
                            radial_ev = Some(RadialHookEvent::Cancelled);
                        }
                        cancel_timer = true;
                    } else if side_radial {
                        match self.eval_radial_move(&mut track, x, y) {
                            RadialMoveStep::AutoCommit(sec) => {
                                self.xbutton = XButtonState::CommittedAuto {
                                    button,
                                    committed_ms: now_ms,
                                };
                                cancel_timer = true;
                                radial_ev = Some(RadialHookEvent::Committed {
                                    source: TriggerSource::SideButton,
                                    anchor: track.anchor,
                                    sector: sec,
                                });
                            }
                            RadialMoveStep::Highlight(upd) => {
                                if !radial_shown && upd.sector.is_some() {
                                    self.xbutton = XButtonState::Holding {
                                        button,
                                        track,
                                        down_ms,
                                        radial_shown: true,
                                    };
                                    cancel_timer = true;
                                    radial_ev = Some(RadialHookEvent::Started {
                                        source: TriggerSource::SideButton,
                                        anchor: track.anchor,
                                        placement: track.placement,
                                        mode: RadialInteractionMode::Unified,
                                        initial_move: Some(upd),
                                    });
                                } else {
                                    self.xbutton = XButtonState::Holding {
                                        button,
                                        track,
                                        down_ms,
                                        radial_shown,
                                    };
                                    if radial_shown {
                                        radial_ev = Some(RadialHookEvent::Moved(upd));
                                    }
                                }
                            }
                        }
                    } else {
                        let dx = (x as i64) - (track.anchor.x as i64);
                        let dy = (y as i64) - (track.anchor.y as i64);
                        let tol = tol_px.max(0) as i64;
                        if dx * dx + dy * dy > tol * tol {
                            self.xbutton = XButtonState::CancelledByDrag { button };
                        }
                    }
                }

                GestureDecision {
                    swallow: false,
                    trigger: None,
                    radial: radial_ev,
                    arm_timer_ms: None,
                    cancel_timer,
                    post_coexist_right_up_shield: false,
                }
            }
            MouseEvent::TimerTick { now_ms } => {
                // Stationary hold timer for Middle / Side button unified 8-direction radial wheel
                let middle_radial = self.middle_uses_radial();
                if let MiddleState::Holding {
                    track,
                    down_ms,
                    ref mut radial_shown,
                } = self.middle
                {
                    if middle_radial
                        && !*radial_shown
                        && now_ms.saturating_sub(down_ms) >= RADIAL_NOVICE_SHOW_DELAY_MS
                    {
                        *radial_shown = true;
                        return GestureDecision {
                            radial: Some(RadialHookEvent::Started {
                                source: TriggerSource::MiddleClick,
                                anchor: track.anchor,
                                placement: track.placement,
                                mode: RadialInteractionMode::Unified,
                                initial_move: track.initial_unarmed_move(),
                            }),
                            cancel_timer: true,
                            ..Default::default()
                        };
                    }
                }
                let side_radial = self.side_uses_radial();
                if let XButtonState::Holding {
                    track,
                    down_ms,
                    ref mut radial_shown,
                    ..
                } = self.xbutton
                {
                    if side_radial
                        && !*radial_shown
                        && now_ms.saturating_sub(down_ms) >= RADIAL_NOVICE_SHOW_DELAY_MS
                    {
                        *radial_shown = true;
                        return GestureDecision {
                            radial: Some(RadialHookEvent::Started {
                                source: TriggerSource::SideButton,
                                anchor: track.anchor,
                                placement: track.placement,
                                mode: RadialInteractionMode::Unified,
                                initial_move: track.initial_unarmed_move(),
                            }),
                            cancel_timer: true,
                            ..Default::default()
                        };
                    }
                }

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
                            self.external_rbutton_tool = true;
                        }
                        let coexist_mode = !saw_ll_down || self.external_rbutton_tool;
                        self.right = RightState::LongTriggered {
                            down_ms,
                            saw_ll_down,
                            coexist_mode,
                        };
                        // Suppress any trailing injected AHK wheel bursts while RButton is held!
                        self.suppress_injected_wheel_until_ms =
                            Some(now_ms.saturating_add(STALE_HOLD_RESET_MS));
                        if coexist_mode {
                            self.suppress_injected_rclick_until_ms =
                                Some(now_ms.saturating_add(STALE_HOLD_RESET_MS));
                            self.suppress_injected_rdown_seen = false;
                        }
                        if self.config.long_right_click_mode == LongRightClickMode::RadialHoverExit
                        {
                            let track = self.compute_radial_track(anchor);
                            let initial_move = track.initial_unarmed_move();
                            let placement = track.placement;
                            self.hover_radial = HoverRadialState::Holding {
                                track,
                                opened_ms: now_ms,
                            };
                            return GestureDecision {
                                swallow: false,
                                trigger: None,
                                radial: Some(RadialHookEvent::Started {
                                    source: TriggerSource::LongRightClick,
                                    anchor,
                                    placement,
                                    mode: RadialInteractionMode::Unified,
                                    initial_move,
                                }),
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: false,
                            };
                        }
                        return GestureDecision {
                            swallow: false,
                            trigger: Some(TriggerActivation {
                                source: TriggerSource::LongRightClick,
                                cursor: anchor,
                            }),
                            radial: None,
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
                let release_radial_event = match self.hover_radial {
                    HoverRadialState::Holding { track, .. } => {
                        self.hover_radial = HoverRadialState::Idle;
                        Some(self.eval_radial_release(TriggerSource::LongRightClick, &track, x, y))
                    }
                    HoverRadialState::Idle => None,
                };

                let prev = self.right;
                self.right = RightState::Idle;
                match prev {
                    RightState::Idle => GestureDecision {
                        radial: release_radial_event,
                        ..Default::default()
                    },
                    RightState::CancelledByDrag { .. } => GestureDecision {
                        swallow: false,
                        trigger: None,
                        radial: release_radial_event,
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
                        if fresh {
                            self.arm_post_release_wheel_suppress(now_ms);
                        }
                        if coexist_mode {
                            if fresh {
                                self.suppress_injected_rclick_until_ms =
                                    Some(now_ms.saturating_add(COEXIST_INJECTED_SUPPRESS_MS));
                                self.suppress_injected_rdown_seen = false;
                            }
                            GestureDecision {
                                swallow: false,
                                trigger: None,
                                radial: release_radial_event,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: fresh,
                            }
                        } else {
                            GestureDecision {
                                swallow: fresh && !in_own_ui,
                                trigger: None,
                                radial: release_radial_event,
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
                            self.arm_post_release_wheel_suppress(now_ms);
                            let pos = CursorPos { x, y };
                            let use_hover_radial = self.config.long_right_click_mode
                                == LongRightClickMode::RadialHoverExit;
                            let trigger = if use_hover_radial {
                                // Stationary release in radial mode = clean cancel (zero hover trap).
                                None
                            } else {
                                Some(TriggerActivation {
                                    source: TriggerSource::LongRightClick,
                                    cursor: pos,
                                })
                            };
                            if self.external_rbutton_tool {
                                self.suppress_injected_rclick_until_ms =
                                    Some(now_ms.saturating_add(COEXIST_INJECTED_SUPPRESS_MS));
                                self.suppress_injected_rdown_seen = false;
                                GestureDecision {
                                    swallow: false,
                                    trigger,
                                    radial: None,
                                    arm_timer_ms: None,
                                    cancel_timer: true,
                                    post_coexist_right_up_shield: true,
                                }
                            } else {
                                GestureDecision {
                                    swallow: true,
                                    trigger,
                                    radial: None,
                                    arm_timer_ms: None,
                                    cancel_timer: true,
                                    post_coexist_right_up_shield: false,
                                }
                            }
                        } else {
                            GestureDecision {
                                swallow: false,
                                trigger: None,
                                radial: None,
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
                self.hover_radial = HoverRadialState::Idle;
                let track = self.compute_radial_track(CursorPos { x, y });
                self.middle = MiddleState::Holding {
                    track,
                    down_ms: now_ms,
                    radial_shown: false,
                };
                GestureDecision {
                    swallow: true,
                    trigger: None,
                    radial: None,
                    arm_timer_ms: if self.middle_uses_radial() {
                        Some(RADIAL_NOVICE_SHOW_DELAY_MS)
                    } else {
                        None
                    },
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
                    MiddleState::Holding {
                        track,
                        down_ms,
                        radial_shown,
                    } => {
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        if !fresh || !self.config.middle_click_enabled {
                            return GestureDecision {
                                swallow: false,
                                radial: if radial_shown {
                                    Some(RadialHookEvent::Cancelled)
                                } else {
                                    None
                                },
                                cancel_timer: true,
                                ..Default::default()
                            };
                        }
                        if self.middle_uses_radial() {
                            match self.eval_radial_release(TriggerSource::MiddleClick, &track, x, y)
                            {
                                ev @ RadialHookEvent::Committed { .. } => GestureDecision {
                                    swallow: true,
                                    trigger: None,
                                    radial: Some(ev),
                                    cancel_timer: true,
                                    ..Default::default()
                                },
                                RadialHookEvent::Cancelled => {
                                    // Released inside center deadzone (or stationary when edge-clamped):
                                    // - Once the wheel opened (`radial_shown == true`), releasing cancels
                                    //   cleanly (100% identical to Right-button wheel!).
                                    // - Quick stationary tap (`!radial_shown`) opens Compact Panel.
                                    let trigger = if !radial_shown
                                        && self.config.middle_button_mode
                                            == MiddleButtonMode::RadialOrPanel
                                        && !in_own_ui
                                    {
                                        Some(TriggerActivation {
                                            source: TriggerSource::MiddleClick,
                                            cursor: CursorPos { x, y },
                                        })
                                    } else {
                                        None
                                    };
                                    GestureDecision {
                                        swallow: true,
                                        trigger,
                                        radial: if radial_shown {
                                            Some(RadialHookEvent::Cancelled)
                                        } else {
                                            None
                                        },
                                        cancel_timer: true,
                                        ..Default::default()
                                    }
                                }
                                _ => unreachable!(),
                            }
                        } else if !in_own_ui && self.within_tolerance(track.anchor, x, y) {
                            GestureDecision {
                                swallow: true,
                                trigger: Some(TriggerActivation {
                                    source: TriggerSource::MiddleClick,
                                    cursor: CursorPos { x, y },
                                }),
                                radial: None,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: false,
                            }
                        } else {
                            GestureDecision {
                                swallow: !in_own_ui,
                                trigger: None,
                                radial: None,
                                arm_timer_ms: None,
                                cancel_timer: true,
                                post_coexist_right_up_shield: false,
                            }
                        }
                    }
                    MiddleState::CommittedAuto { committed_ms } => GestureDecision {
                        // Always swallow the trailing release of an auto-committed wheel (even if
                        // a newly opened AskCompose/Panel window now sits under cursor!).
                        swallow: now_ms.saturating_sub(committed_ms) <= STALE_HOLD_RESET_MS,
                        cancel_timer: true,
                        ..Default::default()
                    },
                    MiddleState::CancelledByDrag => GestureDecision {
                        swallow: !in_own_ui,
                        cancel_timer: true,
                        ..Default::default()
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
                self.hover_radial = HoverRadialState::Idle;
                let track = self.compute_radial_track(CursorPos { x, y });
                self.xbutton = XButtonState::Holding {
                    button,
                    track,
                    down_ms: now_ms,
                    radial_shown: false,
                };
                GestureDecision {
                    swallow: true,
                    arm_timer_ms: if self.side_uses_radial() {
                        Some(RADIAL_NOVICE_SHOW_DELAY_MS)
                    } else {
                        None
                    },
                    ..Default::default()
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
                        track,
                        down_ms,
                        radial_shown,
                    } if b == button => {
                        self.xbutton = XButtonState::Idle;
                        let fresh = now_ms.saturating_sub(down_ms) <= STALE_HOLD_RESET_MS;
                        if !fresh || !self.config.side_button_trigger.matches_xbutton(button) {
                            return GestureDecision {
                                radial: if radial_shown {
                                    Some(RadialHookEvent::Cancelled)
                                } else {
                                    None
                                },
                                cancel_timer: true,
                                ..Default::default()
                            };
                        }
                        if self.side_uses_radial() {
                            match self.eval_radial_release(TriggerSource::SideButton, &track, x, y)
                            {
                                ev @ RadialHookEvent::Committed { .. } => {
                                    return GestureDecision {
                                        swallow: true,
                                        radial: Some(ev),
                                        cancel_timer: true,
                                        ..Default::default()
                                    };
                                }
                                RadialHookEvent::Cancelled => {
                                    return GestureDecision {
                                        swallow: true,
                                        trigger: if !radial_shown && !in_own_ui {
                                            Some(TriggerActivation {
                                                source: TriggerSource::SideButton,
                                                cursor: CursorPos { x, y },
                                            })
                                        } else {
                                            None
                                        },
                                        radial: if radial_shown {
                                            Some(RadialHookEvent::Cancelled)
                                        } else {
                                            None
                                        },
                                        cancel_timer: true,
                                        ..Default::default()
                                    };
                                }
                                _ => unreachable!(),
                            }
                        }
                        if !in_own_ui && self.within_tolerance(track.anchor, x, y) {
                            GestureDecision {
                                swallow: true,
                                trigger: Some(TriggerActivation {
                                    source: TriggerSource::SideButton,
                                    cursor: CursorPos { x, y },
                                }),
                                cancel_timer: true,
                                ..Default::default()
                            }
                        } else {
                            GestureDecision {
                                swallow: !in_own_ui,
                                cancel_timer: true,
                                ..Default::default()
                            }
                        }
                    }
                    XButtonState::CommittedAuto {
                        button: b,
                        committed_ms,
                    } if b == button => {
                        self.xbutton = XButtonState::Idle;
                        GestureDecision {
                            swallow: now_ms.saturating_sub(committed_ms) <= STALE_HOLD_RESET_MS,
                            cancel_timer: true,
                            ..Default::default()
                        }
                    }
                    XButtonState::CancelledByDrag { button: b } if b == button => {
                        self.xbutton = XButtonState::Idle;
                        GestureDecision {
                            swallow: !in_own_ui,
                            cancel_timer: true,
                            ..Default::default()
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

    fn panel_mode_config() -> GestureConfig {
        GestureConfig {
            long_right_click_mode: LongRightClickMode::Panel,
            middle_button_mode: MiddleButtonMode::PanelOnly,
            side_button_mode: SideButtonMode::Panel,
            ..Default::default()
        }
    }

    #[test]
    fn default_config_enables_v020_radial_and_disables_double_tap_ctrl() {
        let cfg = GestureConfig::default();
        assert!(!cfg.double_tap_ctrl_enabled);
        assert!(cfg.long_right_click_enabled);
        assert_eq!(
            cfg.long_right_click_mode,
            LongRightClickMode::RadialHoverExit
        );
        assert!(cfg.middle_click_enabled);
        assert_eq!(cfg.middle_button_mode, MiddleButtonMode::RadialOrPanel);
        assert_eq!(cfg.radial_deadzone_px, 26);
        assert_eq!(cfg.radial_hover_trigger_px, 128);
    }

    #[test]
    fn middle_hold_flick_commits_blind_at_0ms_short_click_opens_panel_and_wheel_center_release_cancels(
    ) {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());

        // 1. Ultra-fast 55ms flick UP -> commits sector 0 (Google AI) even before novice timer!
        let d1 = sm.handle(MouseEvent::MiddleDown {
            x: 500,
            y: 500,
            now_ms: 1000,
            injected: false,
        });
        assert!(d1.swallow);
        let d2 = sm.handle(MouseEvent::MiddleUp {
            x: 500,
            y: 440, // dy = -60 -> sector 0 (↑)
            now_ms: 1055,
            injected: false,
        });
        assert!(d2.swallow);
        assert!(d2.trigger.is_none());
        assert_eq!(
            d2.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::MiddleClick,
                anchor: CursorPos { x: 500, y: 500 },
                sector: 0,
            })
        );

        // 2. Quick stationary short click (< novice timer, radial NOT shown) -> opens Zero-Distance Panel!
        sm.handle(MouseEvent::MiddleDown {
            x: 400,
            y: 400,
            now_ms: 2000,
            injected: false,
        });
        let up_short = sm.handle(MouseEvent::MiddleUp {
            x: 404,
            y: 403,
            now_ms: 2060,
            injected: false,
        });
        assert!(up_short.swallow);
        assert_eq!(
            up_short.trigger,
            Some(TriggerActivation {
                source: TriggerSource::MiddleClick,
                cursor: CursorPos { x: 404, y: 403 }
            })
        );

        // 3. Hold Middle until radial wheel opens, then release inside center "取消" deadzone ->
        //    MUST PURELY CANCEL (NEVER unexpectedly open Compact Panel!)
        sm.handle(MouseEvent::MiddleDown {
            x: 400,
            y: 400,
            now_ms: 3000,
            injected: false,
        });
        let shown = sm.handle(MouseEvent::TimerTick { now_ms: 3150 });
        assert!(matches!(
            shown.radial,
            Some(RadialHookEvent::Started { .. })
        ));
        let cancel_release = sm.handle(MouseEvent::MiddleUp {
            x: 405,
            y: 405,
            now_ms: 3300,
            injected: false,
        });
        assert!(cancel_release.swallow);
        assert!(
            cancel_release.trigger.is_none(),
            "releasing in center after radial wheel opened must NOT open Compact Panel"
        );
        assert_eq!(cancel_release.radial, Some(RadialHookEvent::Cancelled));
    }

    #[test]
    fn long_right_click_radial_auto_commits_on_outer_boundary_commits_on_release_and_cancels_in_center(
    ) {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());
        sm.set_dpi_scale_pct(150); // 150% DPI: deadzone=39px phys, outer=192px phys

        // Case A: Hold >= 260ms -> drag into sector (80px phys) -> release RButton -> COMMITS sector 2 (→)!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 600,
            cursor_y: 400,
            now_ms: 1000,
        });
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1260 });
        assert_eq!(
            tick.radial,
            Some(RadialHookEvent::Started {
                source: TriggerSource::LongRightClick,
                anchor: CursorPos { x: 600, y: 400 },
                placement: unclamped_radial_placement(
                    CursorPos { x: 600, y: 400 },
                    RADIAL_WINDOW_LOGICAL_SIZE,
                    150
                ),
                mode: RadialInteractionMode::Unified,
                initial_move: None,
            })
        );

        // Move 80px RIGHT (between 39px deadzone and 192px outer boundary): highlights sector 2, does NOT auto-commit yet
        let mv = sm.handle(MouseEvent::MouseMove {
            x: 680,
            y: 400,
            now_ms: 1290,
        });
        assert_eq!(
            mv.radial,
            Some(RadialHookEvent::Moved(RadialMoveUpdate {
                dx: 80,
                dy: 0,
                sector: Some(2),
                armed: true,
                outer_unlocked: true,
            }))
        );

        // Release RButton while pointing at sector 2 -> COMMITS immediately & wheel closes!
        let up_commit = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 680,
            cursor_y: 400,
            now_ms: 1320,
        });
        assert!(up_commit.post_coexist_right_up_shield);
        assert_eq!(
            up_commit.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::LongRightClick,
                anchor: CursorPos { x: 600, y: 400 },
                sector: 2,
            })
        );

        // Case B: Hold >= 260ms -> release RButton right in center (< 39px phys) -> PURE CANCEL (zero trap)!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 600,
            cursor_y: 400,
            now_ms: 2000,
        });
        sm.handle(MouseEvent::TimerTick { now_ms: 2260 });
        let up_cancel = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 610,
            cursor_y: 405,
            now_ms: 2350,
        });
        assert_eq!(up_cancel.radial, Some(RadialHookEvent::Cancelled));
        assert!(
            !sm.is_radial_active(),
            "wheel must be completely closed after RButton up"
        );

        // Case C: Hold >= 260ms -> drag past outer boundary (>= 192px phys at 150% DPI) -> AUTO-COMMITS while holding!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 600,
            cursor_y: 400,
            now_ms: 3000,
        });
        sm.handle(MouseEvent::TimerTick { now_ms: 3260 });
        let outer = sm.handle(MouseEvent::MouseMove {
            x: 600,
            y: 200, // dy = -200 >= 192 -> sector 0 (↑)
            now_ms: 3310,
        });
        assert_eq!(
            outer.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::LongRightClick,
                anchor: CursorPos { x: 600, y: 400 },
                sector: 0,
            })
        );
        // Trailing AHK wheel while finger is still holding RButton MUST STILL be swallowed!
        let ahk_wheel = sm.handle(MouseEvent::Wheel {
            now_ms: 3320,
            injected: true,
        });
        assert!(ahk_wheel.swallow);
        // Releasing RButton afterwards does NOT double-commit!
        let up_after_outer = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 600,
            cursor_y: 200,
            now_ms: 3380,
        });
        assert!(up_after_outer.radial.is_none());
    }

    #[test]
    fn ahk_injected_wheel_is_swallowed_after_long_trigger_but_passes_during_normal_drag_scroll() {
        let mut sm = MouseGestureMachine::new(panel_mode_config());

        // Case A: Normal AHK drag-scroll BEFORE 260ms -> cancels long-press and MUST NOT swallow wheel!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 500,
            cursor_y: 500,
            now_ms: 1000,
        });
        let early_wheel = sm.handle(MouseEvent::Wheel {
            now_ms: 1080,
            injected: true,
        });
        assert!(!early_wheel.swallow, "normal AHK scroll must pass through");
        assert!(early_wheel.cancel_timer);
        sm.handle(MouseEvent::RawRightUp {
            cursor_x: 500,
            cursor_y: 620,
            now_ms: 1200,
        });

        // Case B: Stationary hold reaches 260ms (LongTriggered) -> trailing AHK injected wheel IS SWALLOWED!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 500,
            cursor_y: 500,
            now_ms: 2000,
        });
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 2260 });
        assert!(tick.trigger.is_some());

        // While RButton is still held (e.g. hand twitches before lifting) -> injected wheel SWALLOWED!
        let during_hold_wheel = sm.handle(MouseEvent::Wheel {
            now_ms: 2300,
            injected: true,
        });
        assert!(
            during_hold_wheel.swallow,
            "AHK injected wheel during LongTriggered must be swallowed to prevent Chrome page jump"
        );

        // Physical hardware wheel is NEVER swallowed
        let phys_wheel = sm.handle(MouseEvent::Wheel {
            now_ms: 2305,
            injected: false,
        });
        assert!(!phys_wheel.swallow);

        // Right after RButton lifts (within 450ms) -> trailing injected wheel STILL SWALLOWED!
        sm.handle(MouseEvent::RawRightUp {
            cursor_x: 505,
            cursor_y: 515,
            now_ms: 2350,
        });
        let post_up_wheel = sm.handle(MouseEvent::Wheel {
            now_ms: 2500,
            injected: true,
        });
        assert!(
            post_up_wheel.swallow,
            "trailing AHK injected wheel within 450ms post-release must be swallowed"
        );

        // After 450ms expires -> normal wheel events pass through again
        let later_wheel = sm.handle(MouseEvent::Wheel {
            now_ms: 2900,
            injected: true,
        });
        assert!(!later_wheel.swallow);
    }

    #[test]
    fn short_right_click_passes_through_completely() {
        let mut sm = MouseGestureMachine::new(panel_mode_config());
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
        let mut sm = MouseGestureMachine::new(panel_mode_config());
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
        let mut sm = MouseGestureMachine::new(panel_mode_config());

        let d_down = sm.handle(MouseEvent::RawRightDown {
            cursor_x: 640,
            cursor_y: 420,
            now_ms: 1000,
        });
        assert_eq!(d_down.arm_timer_ms, Some(260));
        assert!(sm.is_tracking_motion());

        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1260 });
        assert_eq!(
            tick.trigger,
            Some(TriggerActivation {
                source: TriggerSource::LongRightClick,
                cursor: CursorPos { x: 640, y: 420 }
            })
        );
        assert!(sm.is_external_rbutton_tool_detected());

        let raw_up = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 640,
            cursor_y: 420,
            now_ms: 1350,
        });
        assert!(raw_up.post_coexist_right_up_shield);
        assert!(!raw_up.swallow);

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
        let mut sm = MouseGestureMachine::new(panel_mode_config());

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
        assert!(!wh.swallow);
        assert!(sm.is_external_rbutton_tool_detected());
    }

    #[test]
    fn side_button_radial_flick_and_short_click() {
        let mut sm = MouseGestureMachine::new(GestureConfig {
            side_button_trigger: SideButtonTrigger::XButton2,
            side_button_mode: SideButtonMode::Radial,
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

        // Flick DOWN (sector 4)
        let b2d = sm.handle(MouseEvent::XButtonDown {
            button: 2,
            x: 300,
            y: 400,
            now_ms: 200,
            injected: false,
        });
        let b2u = sm.handle(MouseEvent::XButtonUp {
            button: 2,
            x: 300,
            y: 465,
            now_ms: 270,
            injected: false,
        });
        assert!(b2d.swallow && b2u.swallow);
        assert_eq!(
            b2u.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::SideButton,
                anchor: CursorPos { x: 300, y: 400 },
                sector: 4,
            })
        );
    }

    #[test]
    fn unified_radial_wheel_behaves_identically_across_right_middle_and_side_buttons() {
        let mut sm = MouseGestureMachine::new(GestureConfig {
            side_button_trigger: SideButtonTrigger::XButton2,
            side_button_mode: SideButtonMode::Radial,
            ..Default::default()
        });
        sm.set_dpi_scale_pct(150); // 150% DPI: deadzone=39px phys, outer=192px phys

        // --- 1) MIDDLE BUTTON: outer boundary auto-commit + release swallow even inside own UI! ---
        sm.handle(MouseEvent::MiddleDown {
            x: 500,
            y: 500,
            now_ms: 1000,
            injected: false,
        });
        // Small jitter (< 39px phys) does NOT prematurely flash wheel
        let jitter = sm.handle(MouseEvent::MouseMove {
            x: 520,
            y: 500,
            now_ms: 1020,
        });
        assert!(jitter.radial.is_none());
        // Cross 39px center circle -> opens unified wheel immediately with initial_move highlighting sector 2 (→)!
        let enter_sec = sm.handle(MouseEvent::MouseMove {
            x: 560,
            y: 500,
            now_ms: 1040,
        });
        assert_eq!(
            enter_sec.radial,
            Some(RadialHookEvent::Started {
                source: TriggerSource::MiddleClick,
                anchor: CursorPos { x: 500, y: 500 },
                placement: unclamped_radial_placement(
                    CursorPos { x: 500, y: 500 },
                    RADIAL_WINDOW_LOGICAL_SIZE,
                    150
                ),
                mode: RadialInteractionMode::Unified,
                initial_move: Some(RadialMoveUpdate {
                    dx: 60,
                    dy: 0,
                    sector: Some(2),
                    armed: true,
                    outer_unlocked: true,
                }),
            })
        );
        assert!(enter_sec.cancel_timer);
        // Drag past 192px outer boundary -> IMMEDIATELY auto-commits sector 2 (same as Right!)
        let mid_outer = sm.handle(MouseEvent::MouseMove {
            x: 700,
            y: 500,
            now_ms: 1080,
        });
        assert_eq!(
            mid_outer.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::MiddleClick,
                anchor: CursorPos { x: 500, y: 500 },
                sector: 2,
            })
        );
        // Releasing Middle button afterwards (even if AskComposePanel opened right under cursor, in_own_ui=true!)
        // MUST swallow cleanly, NEVER double-commit and NEVER pop Compact Panel!
        let mid_up_after = sm.handle_with_guard(
            MouseEvent::MiddleUp {
                x: 700,
                y: 500,
                now_ms: 1120,
                injected: false,
            },
            true,
        );
        assert!(mid_up_after.swallow);
        assert!(mid_up_after.radial.is_none());
        assert!(mid_up_after.trigger.is_none());

        // --- 2) MIDDLE BUTTON: single ultra-fast swipe straight past outer boundary (>= 192px) ---
        sm.handle(MouseEvent::MiddleDown {
            x: 500,
            y: 500,
            now_ms: 2000,
            injected: false,
        });
        let mid_fast_outer = sm.handle(MouseEvent::MouseMove {
            x: 500,
            y: 280, // dy = -220 >= 192 -> sector 0 (↑)
            now_ms: 2025,
        });
        assert_eq!(
            mid_fast_outer.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::MiddleClick,
                anchor: CursorPos { x: 500, y: 500 },
                sector: 0,
            })
        );
        let mid_fast_up = sm.handle(MouseEvent::MiddleUp {
            x: 500,
            y: 280,
            now_ms: 2060,
            injected: false,
        });
        assert!(mid_fast_up.swallow);
        assert!(mid_fast_up.radial.is_none());
        assert!(mid_fast_up.trigger.is_none());

        // --- 3) MIDDLE BUTTON: quick stationary tap with slight 18px slip (< 39px deadzone) opens Compact Panel ---
        sm.handle(MouseEvent::MiddleDown {
            x: 400,
            y: 400,
            now_ms: 3000,
            injected: false,
        });
        sm.handle(MouseEvent::MouseMove {
            x: 418,
            y: 405,
            now_ms: 3030,
        });
        let tap_up = sm.handle(MouseEvent::MiddleUp {
            x: 415,
            y: 404,
            now_ms: 3060,
            injected: false,
        });
        assert!(tap_up.trigger.is_some());
        assert!(tap_up.radial.is_none());

        // --- 4) SIDE BUTTON: outer boundary auto-commit + release swallow (100% same as Right & Middle!) ---
        sm.handle(MouseEvent::XButtonDown {
            button: 2,
            x: 500,
            y: 500,
            now_ms: 4000,
            injected: false,
        });
        let side_outer = sm.handle(MouseEvent::MouseMove {
            x: 500,
            y: 710, // dy = +210 >= 192 -> sector 4 (↓)
            now_ms: 4040,
        });
        assert_eq!(
            side_outer.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::SideButton,
                anchor: CursorPos { x: 500, y: 500 },
                sector: 4,
            })
        );
        let side_up_after = sm.handle_with_guard(
            MouseEvent::XButtonUp {
                button: 2,
                x: 500,
                y: 710,
                now_ms: 4080,
                injected: false,
            },
            true,
        );
        assert!(side_up_after.swallow);
        assert!(side_up_after.radial.is_none());
        assert!(side_up_after.trigger.is_none());

        // --- 5) SIDE BUTTON: hold >= 120ms (wheel opens Unified) -> return to center -> release cancels ---
        sm.handle(MouseEvent::XButtonDown {
            button: 2,
            x: 500,
            y: 500,
            now_ms: 5000,
            injected: false,
        });
        let side_tick = sm.handle(MouseEvent::TimerTick { now_ms: 5130 });
        assert_eq!(
            side_tick.radial,
            Some(RadialHookEvent::Started {
                source: TriggerSource::SideButton,
                anchor: CursorPos { x: 500, y: 500 },
                placement: unclamped_radial_placement(
                    CursorPos { x: 500, y: 500 },
                    RADIAL_WINDOW_LOGICAL_SIZE,
                    150
                ),
                mode: RadialInteractionMode::Unified,
                initial_move: None,
            })
        );
        let side_cancel = sm.handle(MouseEvent::XButtonUp {
            button: 2,
            x: 508,
            y: 505,
            now_ms: 5250,
            injected: false,
        });
        assert_eq!(side_cancel.radial, Some(RadialHookEvent::Cancelled));
        assert!(side_cancel.trigger.is_none());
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
    }

    #[test]
    fn clamped_top_edge_prevents_downward_misfire_aligns_wysiwyg_and_guards_frame0_outer_commit() {
        let mut sm = MouseGestureMachine::new(GestureConfig::default());
        sm.set_active_monitor(MonitorWorkArea {
            work_area: crate::core::protocol::ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            scale_factor: 1.0,
        });

        // 1. Long-right-click at top screen edge (960, 12): visual_center = (960, 160), is_clamped = true
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 960,
            cursor_y: 12,
            now_ms: 1000,
        });
        let tick = sm.handle(MouseEvent::TimerTick { now_ms: 1260 });
        match tick.radial {
            Some(RadialHookEvent::Started {
                placement,
                initial_move: Some(init),
                ..
            }) => {
                assert!(placement.is_clamped);
                assert_eq!(placement.visual_center, CursorPos { x: 960, y: 160 });
                assert_eq!(init.dx, 0);
                assert_eq!(init.dy, -148);
                assert_eq!(
                    init.sector, None,
                    "frame 0 clamped wheel must start unarmed"
                );
                assert!(!init.armed);
                assert!(!init.outer_unlocked);
            }
            other => panic!("expected clamped Started event, got {other:?}"),
        }

        // Release in place (or tiny 5px hand jitter) -> 100% PURE CANCEL, zero misfire!
        let up_cancel = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 963,
            cursor_y: 16,
            now_ms: 1320,
        });
        assert_eq!(up_cancel.radial, Some(RadialHookEvent::Cancelled));

        // 2. Top edge: user moves DOWN toward the wheel (960, 12) -> (960, 48).
        // Old v0.2.5 bug: dy_anchor = +36 -> MISFIRED sector 4 (↓ win-toggle-topmost)!
        // v0.2.6 WYSIWYG: dy_visual = 48 - 160 = -112 -> highlights sector 0 (↑ Google AI)!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 960,
            cursor_y: 12,
            now_ms: 2000,
        });
        sm.handle(MouseEvent::TimerTick { now_ms: 2260 });

        // First sideways nudge at y=12 (dist_vis = 148 >= 128 outer): armed=true, but outer_unlocked=false
        // so it MUST NOT prematurely auto-commit while user is still adjusting near top edge!
        let mv_edge = sm.handle(MouseEvent::MouseMove {
            x: 976,
            y: 12,
            now_ms: 2280,
        });
        assert_eq!(
            mv_edge.radial,
            Some(RadialHookEvent::Moved(RadialMoveUpdate {
                dx: 16,
                dy: -148,
                sector: Some(0),
                armed: true,
                outer_unlocked: false,
            }))
        );

        // Move into ↑ wedge (960, 48): dist_vis = 112 < 122 -> unlocks outer ring cleanly, highlights ↑ (0)!
        let mv_up = sm.handle(MouseEvent::MouseMove {
            x: 960,
            y: 48,
            now_ms: 2300,
        });
        assert_eq!(
            mv_up.radial,
            Some(RadialHookEvent::Moved(RadialMoveUpdate {
                dx: 0,
                dy: -112,
                sector: Some(0),
                armed: true,
                outer_unlocked: true,
            }))
        );

        // Release on ↑ -> commits sector 0 (Google AI), NEVER sector 4 (window topmost)!
        let up_commit = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 960,
            cursor_y: 48,
            now_ms: 2340,
        });
        assert_eq!(
            up_commit.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::LongRightClick,
                anchor: CursorPos { x: 960, y: 12 },
                sector: 0,
            })
        );

        // 3. Top edge -> move into visual center (960, 160) -> release cancels cleanly!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 960,
            cursor_y: 12,
            now_ms: 3000,
        });
        sm.handle(MouseEvent::TimerTick { now_ms: 3260 });
        let mv_center = sm.handle(MouseEvent::MouseMove {
            x: 960,
            y: 160,
            now_ms: 3300,
        });
        assert_eq!(
            mv_center.radial,
            Some(RadialHookEvent::Moved(RadialMoveUpdate {
                dx: 0,
                dy: 0,
                sector: None,
                armed: true,
                outer_unlocked: true,
            }))
        );
        let up_center_cancel = sm.handle(MouseEvent::RawRightUp {
            cursor_x: 960,
            cursor_y: 160,
            now_ms: 3340,
        });
        assert_eq!(up_center_cancel.radial, Some(RadialHookEvent::Cancelled));

        // 4. Top edge -> pass through interior -> glide out right past outer ring -> auto-commits → (sector 2)!
        sm.handle(MouseEvent::RawRightDown {
            cursor_x: 960,
            cursor_y: 12,
            now_ms: 4000,
        });
        sm.handle(MouseEvent::TimerTick { now_ms: 4260 });
        sm.handle(MouseEvent::MouseMove {
            x: 1000,
            y: 120,
            now_ms: 4290,
        });
        let auto_right = sm.handle(MouseEvent::MouseMove {
            x: 1100, // dx_vis = +140 >= 128 outer
            y: 160,
            now_ms: 4320,
        });
        assert_eq!(
            auto_right.radial,
            Some(RadialHookEvent::Committed {
                source: TriggerSource::LongRightClick,
                anchor: CursorPos { x: 960, y: 12 },
                sector: 2,
            })
        );
    }

    #[test]
    fn clamped_all_four_edges_four_corners_multi_dpi_and_three_button_equivalence() {
        let monitors = [
            // 100% DPI primary
            MonitorWorkArea {
                work_area: crate::core::protocol::ScreenRect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1040,
                },
                scale_factor: 1.0,
            },
            // 125% DPI primary
            MonitorWorkArea {
                work_area: crate::core::protocol::ScreenRect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1040,
                },
                scale_factor: 1.25,
            },
            // 150% DPI negative left secondary monitor
            MonitorWorkArea {
                work_area: crate::core::protocol::ScreenRect {
                    x: -2560,
                    y: 0,
                    width: 2560,
                    height: 1400,
                },
                scale_factor: 1.5,
            },
        ];

        for mon in monitors {
            let w = mon.work_area;
            let scale = mon.scale_factor;
            let half = ((320.0 * scale).round() as i32) / 2;
            let intent_step = ((24.0 * scale).round() as i32).max(20);

            // (name, anchor, target_inward_point, expected_sector)
            let cases = [
                (
                    "top-edge",
                    CursorPos {
                        x: w.x + w.width / 2,
                        y: w.y + 8,
                    },
                    CursorPos {
                        x: w.x + w.width / 2,
                        y: w.y + half - intent_step * 2,
                    },
                    0usize, // ↑
                ),
                (
                    "bottom-edge",
                    CursorPos {
                        x: w.x + w.width / 2,
                        y: w.y + w.height - 8,
                    },
                    CursorPos {
                        x: w.x + w.width / 2,
                        y: w.y + w.height - half + intent_step * 2,
                    },
                    4usize, // ↓
                ),
                (
                    "left-edge",
                    CursorPos {
                        x: w.x + 8,
                        y: w.y + w.height / 2,
                    },
                    CursorPos {
                        x: w.x + half - intent_step * 2,
                        y: w.y + w.height / 2,
                    },
                    6usize, // ←
                ),
                (
                    "right-edge",
                    CursorPos {
                        x: w.x + w.width - 8,
                        y: w.y + w.height / 2,
                    },
                    CursorPos {
                        x: w.x + w.width - half + intent_step * 2,
                        y: w.y + w.height / 2,
                    },
                    2usize, // →
                ),
                (
                    "top-left-corner",
                    CursorPos {
                        x: w.x + 8,
                        y: w.y + 8,
                    },
                    CursorPos {
                        x: w.x + half - intent_step * 2,
                        y: w.y + half - intent_step * 2,
                    },
                    7usize, // ↖
                ),
                (
                    "top-right-corner",
                    CursorPos {
                        x: w.x + w.width - 8,
                        y: w.y + 8,
                    },
                    CursorPos {
                        x: w.x + w.width - half + intent_step * 2,
                        y: w.y + half - intent_step * 2,
                    },
                    1usize, // ↗
                ),
                (
                    "bottom-left-corner",
                    CursorPos {
                        x: w.x + 8,
                        y: w.y + w.height - 8,
                    },
                    CursorPos {
                        x: w.x + half - intent_step * 2,
                        y: w.y + w.height - half + intent_step * 2,
                    },
                    5usize, // ↙
                ),
                (
                    "bottom-right-corner",
                    CursorPos {
                        x: w.x + w.width - 8,
                        y: w.y + w.height - 8,
                    },
                    CursorPos {
                        x: w.x + w.width - half + intent_step * 2,
                        y: w.y + w.height - half + intent_step * 2,
                    },
                    3usize, // ↘
                ),
            ];

            for (name, anchor, target, expected_sector) in cases {
                let mut sm = MouseGestureMachine::new(GestureConfig {
                    side_button_trigger: SideButtonTrigger::XButton2,
                    side_button_mode: SideButtonMode::Radial,
                    ..Default::default()
                });
                sm.set_active_monitor(mon);

                // A. Right-long-press: stationary cancels, moving to target commits exact WYSIWYG sector
                sm.handle(MouseEvent::RawRightDown {
                    cursor_x: anchor.x,
                    cursor_y: anchor.y,
                    now_ms: 1000,
                });
                sm.handle(MouseEvent::TimerTick { now_ms: 1260 });
                let r_cancel = sm.handle(MouseEvent::RawRightUp {
                    cursor_x: anchor.x,
                    cursor_y: anchor.y,
                    now_ms: 1320,
                });
                assert_eq!(
                    r_cancel.radial,
                    Some(RadialHookEvent::Cancelled),
                    "right stationary release at {name} must cancel"
                );

                sm.handle(MouseEvent::RawRightDown {
                    cursor_x: anchor.x,
                    cursor_y: anchor.y,
                    now_ms: 2000,
                });
                sm.handle(MouseEvent::TimerTick { now_ms: 2260 });
                sm.handle(MouseEvent::MouseMove {
                    x: target.x,
                    y: target.y,
                    now_ms: 2290,
                });
                let r_commit = sm.handle(MouseEvent::RawRightUp {
                    cursor_x: target.x,
                    cursor_y: target.y,
                    now_ms: 2320,
                });
                assert_eq!(
                    r_commit.radial,
                    Some(RadialHookEvent::Committed {
                        source: TriggerSource::LongRightClick,
                        anchor,
                        sector: expected_sector,
                    }),
                    "right WYSIWYG commit mismatch at {name} (scale={scale})"
                );

                // B. Middle button: short stationary tap opens Compact Panel (never misfires sector!),
                // held stationary cancels cleanly, and moving to target commits IDENTICAL sector!
                sm.handle(MouseEvent::MiddleDown {
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 3000,
                    injected: false,
                });
                let m_short = sm.handle(MouseEvent::MiddleUp {
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 3050,
                    injected: false,
                });
                assert!(
                    m_short.trigger.is_some() && m_short.radial.is_none(),
                    "short stationary middle click at {name} must open compact panel without misfiring sector"
                );

                sm.handle(MouseEvent::MiddleDown {
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 4000,
                    injected: false,
                });
                sm.handle(MouseEvent::TimerTick { now_ms: 4140 });
                let m_cancel = sm.handle(MouseEvent::MiddleUp {
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 4200,
                    injected: false,
                });
                assert_eq!(m_cancel.radial, Some(RadialHookEvent::Cancelled));
                assert!(m_cancel.trigger.is_none());

                sm.handle(MouseEvent::MiddleDown {
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 5000,
                    injected: false,
                });
                sm.handle(MouseEvent::TimerTick { now_ms: 5140 });
                sm.handle(MouseEvent::MouseMove {
                    x: target.x,
                    y: target.y,
                    now_ms: 5180,
                });
                let m_commit = sm.handle(MouseEvent::MiddleUp {
                    x: target.x,
                    y: target.y,
                    now_ms: 5220,
                    injected: false,
                });
                assert_eq!(
                    m_commit.radial,
                    Some(RadialHookEvent::Committed {
                        source: TriggerSource::MiddleClick,
                        anchor,
                        sector: expected_sector,
                    }),
                    "middle WYSIWYG commit mismatch at {name}"
                );

                // C. Side button (XButton2): 100% identical to Right & Middle!
                sm.handle(MouseEvent::XButtonDown {
                    button: 2,
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 6000,
                    injected: false,
                });
                sm.handle(MouseEvent::TimerTick { now_ms: 6140 });
                let s_cancel = sm.handle(MouseEvent::XButtonUp {
                    button: 2,
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 6200,
                    injected: false,
                });
                assert_eq!(s_cancel.radial, Some(RadialHookEvent::Cancelled));

                sm.handle(MouseEvent::XButtonDown {
                    button: 2,
                    x: anchor.x,
                    y: anchor.y,
                    now_ms: 7000,
                    injected: false,
                });
                sm.handle(MouseEvent::TimerTick { now_ms: 7140 });
                sm.handle(MouseEvent::MouseMove {
                    x: target.x,
                    y: target.y,
                    now_ms: 7180,
                });
                let s_commit = sm.handle(MouseEvent::XButtonUp {
                    button: 2,
                    x: target.x,
                    y: target.y,
                    now_ms: 7220,
                    injected: false,
                });
                assert_eq!(
                    s_commit.radial,
                    Some(RadialHookEvent::Committed {
                        source: TriggerSource::SideButton,
                        anchor,
                        sector: expected_sector,
                    }),
                    "side WYSIWYG commit mismatch at {name}"
                );
            }
        }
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
                ..Default::default()
            });
            let d1 = sm.handle(MouseEvent::RightDown { x, y, now_ms: 10_000, injected: false });
            let d2 = sm.handle(MouseEvent::RightUp { x, y, now_ms: 10_000 + duration, injected: false });
            prop_assert!(!d1.swallow);
            prop_assert!(!d2.swallow);
            prop_assert!(d1.trigger.is_none());
            prop_assert!(d2.trigger.is_none());
            prop_assert!(d1.radial.is_none());
            prop_assert!(d2.radial.is_none());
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
                MouseEvent::Wheel { now_ms: t + 550, injected: true },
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
    }
}
