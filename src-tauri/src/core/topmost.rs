use serde::{Deserialize, Serialize};

use crate::core::positioning::{select_monitor_for_cursor, MonitorWorkArea, PanelPlacement};
use crate::core::protocol::{CursorPos, ScreenRect};

pub const DEFAULT_TOPMOST_BORDER_COLOR: &str = "#2F81F7";
pub const TOPMOST_HUD_LOGICAL_WIDTH: i32 = 444;
pub const TOPMOST_HUD_LOGICAL_HEIGHT: i32 = 66;
pub const TOPMOST_BADGE_LOGICAL_WIDTH: i32 = 88;
pub const TOPMOST_BADGE_LOGICAL_HEIGHT: i32 = 22;
pub const TOPMOST_BORDER_LOGICAL_THICKNESS: i32 = 3;
/// Keep at least 162 logical px clear of the right window edge so Windows titlebar
/// Minimize / Maximize / Close buttons are NEVER occluded by the pinned badge.
pub const TOPMOST_TITLEBAR_BUTTONS_CLEARANCE_LOGICAL: i32 = 162;

pub const OWN_TOPMOST_BORDER_CLASS: &str = "OmniTopmostBorderV1";
pub const OWN_TOPMOST_BADGE_CLASS: &str = "OmniTopmostBadgeV1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopmostWindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe: String,
    pub pid: u32,
    pub managed_by_us: bool,
    #[serde(default)]
    pub is_minimized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopmostHudPayload {
    pub hwnd: isize,
    pub is_topmost: bool,
    pub app_name: String,
    pub window_title: String,
    pub theme: String,
    pub sequence: u64,
    /// Optional bulk summary message (e.g. "已一键取消全部 3 个窗口置顶") where single-window Undo does not apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopmostStateSnapshot {
    pub windows: Vec<TopmostWindowInfo>,
    pub foreground_is_topmost: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopmostVisualConfig {
    pub border_enabled: bool,
    pub badge_enabled: bool,
    pub border_color: String,
}

impl Default for TopmostVisualConfig {
    fn default() -> Self {
        Self {
            border_enabled: true,
            badge_enabled: true,
            border_color: DEFAULT_TOPMOST_BORDER_COLOR.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowCandidateMeta {
    pub hwnd: isize,
    pub pid: u32,
    pub own_pid: u32,
    pub title: String,
    pub class_name: String,
    pub exe: String,
    pub is_visible: bool,
    pub is_minimized: bool,
    pub is_cloaked: bool,
    pub is_topmost: bool,
    pub is_tool_window: bool,
    pub is_no_activate: bool,
    pub has_owner: bool,
    pub rect: ScreenRect,
    pub managed_by_us: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopmostIndicatorLayout {
    pub border_rect: ScreenRect,
    pub border_thickness: i32,
    pub badge_rect: ScreenRect,
    pub badge_above_window: bool,
}

/// Normalize a user-supplied hex border color into uppercase `#RRGGBB`, falling back to `#2F81F7`.
pub fn normalize_topmost_border_color(raw: &str) -> String {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("#{}", hex.to_ascii_uppercase())
    } else {
        DEFAULT_TOPMOST_BORDER_COLOR.to_string()
    }
}

/// Parse `#RRGGBB` into `(r, g, b)` bytes, falling back to `#2F81F7` `(47, 129, 247)`.
pub fn parse_hex_color_rgb(raw: &str) -> (u8, u8, u8) {
    let norm = normalize_topmost_border_color(raw);
    let hex = &norm[1..];
    let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0x2F);
    let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0x81);
    let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0xF7);
    (r, g, b)
}

/// Pure classifier deciding whether an OS top-level window is a genuine user application window
/// that should appear in OmniAssistant's TopMost inventory & receive visual border/badge overlays.
/// Strictly filters out Windows taskbar, desktop, shell overlays, IME candidates, tooltips,
/// cloaked UWP background windows, and OmniAssistant's own windows.
pub fn should_track_topmost_window(meta: &WindowCandidateMeta) -> bool {
    if meta.hwnd == 0 || !meta.is_topmost || !meta.is_visible || meta.is_cloaked {
        return false;
    }
    if meta.pid == 0 || meta.pid == meta.own_pid {
        return false;
    }

    let cls_lower = meta.class_name.trim().to_ascii_lowercase();
    let exe_lower = meta.exe.trim().to_ascii_lowercase();

    // Always exclude Windows shell, taskbar, desktop, IME, tooltip, and our own native overlay classes
    if matches!(
        cls_lower.as_str(),
        "shell_traywnd"
            | "shell_secondarytraywnd"
            | "notifyiconoverflowwindow"
            | "tasklistthumbnailwnd"
            | "mstaskswwclass"
            | "rebarwindow32"
            | "progman"
            | "workerw"
            | "tooltips_class32"
            | "ime"
            | "msctfime ui"
            | "cicerouiwndframe"
            | "sysshadow"
            | "xaml_windowedpopupclass"
            | "foregroundstaging"
            | "applicationmanager_desktopshellwindow"
            | "edgeuiinputtopwndclass"
            | "multitaskingviewframe"
            | "taskswitcherwnd"
            | "alttab"
            | "windows.ui.core.corewindow"
            | "omnitopmostborderv1"
            | "omnitopmostbadgev1"
            | "omniassistantrawinputsinkv1"
            | "autohotkey"
    ) {
        return false;
    }

    if cls_lower.contains("ime")
        || cls_lower.contains("candidate")
        || cls_lower.contains("tooltip")
        || cls_lower.contains("traywnd")
    {
        return false;
    }

    if matches!(
        exe_lower.as_str(),
        "searchhost.exe"
            | "searchapp.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "textinputhost.exe"
            | "lockapp.exe"
            | "ctfmon.exe"
            | "dwm.exe"
            | "csrss.exe"
            | "winlogon.exe"
            | "sihost.exe"
            | "fontdrvhost.exe"
            | "nvidia overlay.exe"
            | "gamebar.exe"
    ) {
        return false;
    }

    if exe_lower.starts_with("wechatinput")
        || exe_lower.starts_with("sogou")
        || exe_lower.starts_with("baiduime")
        || exe_lower.starts_with("qqpinyin")
        || exe_lower.starts_with("chsimetip")
    {
        return false;
    }

    // Non-managed transient popups, tooltips, owned floating chrome, and titleless helper windows
    if !meta.managed_by_us {
        if meta.is_tool_window || meta.is_no_activate || meta.has_owner {
            return false;
        }
        if meta.title.trim().is_empty() {
            return false;
        }
    }

    // When NOT minimized, reject zero/tiny helper rectangles (< 60x40 physical px)
    meta.is_minimized || (meta.rect.width >= 60 && meta.rect.height >= 40)
}

/// Produce a crisp, user-friendly short application label for HUD & tray display.
pub fn format_topmost_app_label(exe: &str) -> String {
    let trimmed = exe.trim();
    if trimmed.is_empty() {
        return "窗口".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "chrome.exe" => "Chrome".to_string(),
        "msedge.exe" => "Edge".to_string(),
        "firefox.exe" => "Firefox".to_string(),
        "notepad.exe" => "记事本".to_string(),
        "notepad++.exe" => "Notepad++".to_string(),
        "obsidian.exe" => "Obsidian".to_string(),
        "code.exe" => "VS Code".to_string(),
        "explorer.exe" => "资源管理器".to_string(),
        "windowsterminal.exe" => "终端".to_string(),
        "wechat.exe" | "weixin.exe" => "微信".to_string(),
        "qq.exe" => "QQ".to_string(),
        "feishu.exe" | "lark.exe" => "飞书".to_string(),
        "dingtalk.exe" => "钉钉".to_string(),
        "winword.exe" => "Word".to_string(),
        "excel.exe" => "Excel".to_string(),
        "powerpnt.exe" => "PowerPoint".to_string(),
        "calc.exe" | "calculatorapp.exe" => "计算器".to_string(),
        _ => {
            let stem = trimmed
                .strip_suffix(".exe")
                .or_else(|| trimmed.strip_suffix(".EXE"))
                .unwrap_or(trimmed);
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "窗口".to_string(),
            }
        }
    }
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let clean = text.trim();
    let count = clean.chars().count();
    if count <= max_chars || max_chars < 2 {
        return clean.to_string();
    }
    let prefix: String = clean.chars().take(max_chars - 1).collect();
    format!("{prefix}…")
}

/// Format an unambiguous tray menu label for unpinning a single topmost window.
pub fn format_topmost_tray_label(win: &TopmostWindowInfo) -> String {
    let app = format_topmost_app_label(&win.exe);
    let title = truncate_chars(
        if win.title.trim().is_empty() {
            &app
        } else {
            &win.title
        },
        32,
    );
    if win.is_minimized {
        format!("取消置顶 · [{app}] {title}（已最小化）")
    } else {
        format!("取消置顶 · [{app}] {title}")
    }
}

/// Compute physical geometry for a pinned window's border frame and clickable `已置顶` pill badge:
/// - Border frame aligns tightly with `target_rect` (`DWMWA_EXTENDED_FRAME_BOUNDS`) clamped inside
///   `monitor.work_area`, remaining 100% visible even on maximized windows.
/// - Clickable pill badge prefers sitting like a sleek tab directly above the top border (0px
///   titlebar overlap!); when near the top of the screen or maximized, it tucks flush inside the
///   top edge while staying at least `162` logical px left of the right window edge so Windows
///   Minimize / Maximize / Close buttons are NEVER occluded.
pub fn compute_topmost_indicator_layout(
    target_rect: ScreenRect,
    monitor: MonitorWorkArea,
) -> TopmostIndicatorLayout {
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.25 {
        monitor.scale_factor
    } else {
        1.0
    };
    let work = monitor.work_area;
    let thickness = ((TOPMOST_BORDER_LOGICAL_THICKNESS as f64) * scale)
        .round()
        .clamp(2.0, 8.0) as i32;

    // Clamp border frame strictly inside monitor work area so maximized windows show all 4 edges cleanly
    let work_right = work.x + work.width;
    let work_bottom = work.y + work.height;
    let bx1 = target_rect.x.max(work.x);
    let by1 = target_rect.y.max(work.y);
    let bx2 = (target_rect.x + target_rect.width).min(work_right);
    let by2 = (target_rect.y + target_rect.height).min(work_bottom);
    let border_rect = ScreenRect {
        x: bx1,
        y: by1,
        width: (bx2 - bx1).max(thickness * 2 + 4),
        height: (by2 - by1).max(thickness * 2 + 4),
    };

    let badge_w = ((TOPMOST_BADGE_LOGICAL_WIDTH as f64) * scale).round() as i32;
    let badge_h = ((TOPMOST_BADGE_LOGICAL_HEIGHT as f64) * scale).round() as i32;
    let clearance_right =
        ((TOPMOST_TITLEBAR_BUTTONS_CLEARANCE_LOGICAL as f64) * scale).round() as i32;
    let margin_left = (8.0 * scale).round() as i32;

    // Center horizontally along the window's top edge, then clamp strictly left of the titlebar
    // Minimize/Maximize/Close button zone.
    let centered_x = border_rect.x + (border_rect.width - badge_w) / 2;
    let safe_max_x = (border_rect.x + border_rect.width - clearance_right - badge_w)
        .max(border_rect.x + margin_left);
    let min_x = (border_rect.x + margin_left).max(work.x + 2);
    let max_x = safe_max_x.min((work_right - badge_w - 2).max(work.x));
    let badge_x = if min_x <= max_x {
        centered_x.clamp(min_x, max_x)
    } else {
        min_x.min((work_right - badge_w - 2).max(work.x))
    };

    // Prefer sitting just above the top border (tab-style, zero titlebar coverage!) whenever room permits.
    let above_y = border_rect.y - badge_h + thickness;
    let badge_above_window = above_y >= work.y;
    let badge_y = if badge_above_window {
        above_y
    } else {
        // Maximized or hugging top of screen: tuck neatly right under top border
        (border_rect.y + thickness + 1).min((work_bottom - badge_h).max(work.y))
    };

    TopmostIndicatorLayout {
        border_rect,
        border_thickness: thickness,
        badge_rect: ScreenRect {
            x: badge_x,
            y: badge_y,
            width: badge_w,
            height: badge_h,
        },
        badge_above_window,
    }
}

/// Compute top-center placement for the non-activating floating TopMost HUD on the target window's
/// monitor (or cursor's monitor if no target rect is available).
pub fn compute_topmost_hud_placement(
    target_rect: Option<ScreenRect>,
    cursor: CursorPos,
    monitors: &[MonitorWorkArea],
) -> PanelPlacement {
    let fallback_monitor = MonitorWorkArea {
        work_area: ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        },
        scale_factor: 1.0,
    };
    let anchor = target_rect
        .map(|r| CursorPos {
            x: r.x + r.width / 2,
            y: r.y + r.height / 2,
        })
        .unwrap_or(cursor);
    let monitor = select_monitor_for_cursor(anchor, monitors).unwrap_or(fallback_monitor);
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.25 {
        monitor.scale_factor
    } else {
        1.0
    };
    let work = monitor.work_area;
    let phys_w = ((TOPMOST_HUD_LOGICAL_WIDTH as f64) * scale)
        .round()
        .min((work.width - 16).max(240) as f64) as i32;
    let phys_h = ((TOPMOST_HUD_LOGICAL_HEIGHT as f64) * scale).round() as i32;
    let top_margin = (16.0 * scale).round() as i32;

    let x = work.x + (work.width - phys_w) / 2;
    let y = (work.y + top_margin).min((work.y + work.height - phys_h).max(work.y));

    PanelPlacement {
        x,
        y,
        width: phys_w,
        height: phys_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_meta() -> WindowCandidateMeta {
        WindowCandidateMeta {
            hwnd: 0x1001,
            pid: 5000,
            own_pid: 9999,
            title: "无标题 - 记事本".into(),
            class_name: "Notepad".into(),
            exe: "notepad.exe".into(),
            is_visible: true,
            is_minimized: false,
            is_cloaked: false,
            is_topmost: true,
            is_tool_window: false,
            is_no_activate: false,
            has_owner: false,
            rect: ScreenRect {
                x: 200,
                y: 120,
                width: 800,
                height: 600,
            },
            managed_by_us: false,
        }
    }

    #[test]
    fn topmost_filter_accepts_user_apps_and_rejects_system_shell_ime_own_windows() {
        assert!(should_track_topmost_window(&base_meta()));

        // Chrome & Obsidian & Explorer user windows accepted
        let mut chrome = base_meta();
        chrome.exe = "chrome.exe".into();
        chrome.class_name = "Chrome_WidgetWin_1".into();
        chrome.title = "Google AI - Google Chrome".into();
        assert!(should_track_topmost_window(&chrome));

        // Minimized user topmost window stays in inventory (even though GetWindowRect returns -32000 / tiny)
        let mut minimized = base_meta();
        minimized.is_minimized = true;
        minimized.rect = ScreenRect {
            x: -32000,
            y: -32000,
            width: 160,
            height: 28,
        };
        assert!(should_track_topmost_window(&minimized));

        // System taskbar, desktop, tooltip, IME, UWP shell, cloaked, own PID, own overlays all filtered out
        for (cls, exe) in [
            ("Shell_TrayWnd", "explorer.exe"),
            ("Shell_SecondaryTrayWnd", "explorer.exe"),
            ("Progman", "explorer.exe"),
            ("WorkerW", "explorer.exe"),
            ("tooltips_class32", "explorer.exe"),
            ("MSCTFIME UI", "notepad.exe"),
            ("CiceroUIWndFrame", "ctfmon.exe"),
            ("Windows.UI.Core.CoreWindow", "SearchHost.exe"),
            ("ApplicationFrameWindow", "StartMenuExperienceHost.exe"),
            ("Chrome_WidgetWin_1", "TextInputHost.exe"),
            (OWN_TOPMOST_BORDER_CLASS, "omni-assistant.exe"),
            (OWN_TOPMOST_BADGE_CLASS, "omni-assistant.exe"),
            ("WeChatInputCandidate", "WeChatInput.exe"),
        ] {
            let mut bad = base_meta();
            bad.class_name = cls.into();
            bad.exe = exe.into();
            assert!(
                !should_track_topmost_window(&bad),
                "system/shell window ({cls}, {exe}) must be filtered out"
            );
        }

        // Own process window always filtered
        let mut own = base_meta();
        own.pid = own.own_pid;
        assert!(!should_track_topmost_window(&own));

        // Cloaked UWP window filtered
        let mut cloaked = base_meta();
        cloaked.is_cloaked = true;
        assert!(!should_track_topmost_window(&cloaked));

        // Unmanaged toolwindow / noactivate / owned popup / titleless filtered
        let mut tool = base_meta();
        tool.is_tool_window = true;
        assert!(!should_track_topmost_window(&tool));

        let mut owned = base_meta();
        owned.has_owner = true;
        assert!(!should_track_topmost_window(&owned));

        let mut no_title = base_meta();
        no_title.title = "   ".into();
        assert!(!should_track_topmost_window(&no_title));

        // Tiny non-minimized helper rect filtered
        let mut tiny = base_meta();
        tiny.rect.width = 20;
        tiny.rect.height = 20;
        assert!(!should_track_topmost_window(&tiny));
    }

    #[test]
    fn indicator_layout_avoids_titlebar_buttons_and_handles_maximized_and_high_dpi() {
        let mon = MonitorWorkArea {
            work_area: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            scale_factor: 1.25,
        };

        // 1. Floating window in middle of screen -> badge sits cleanly ABOVE top border (0px overlap)
        let floating = ScreenRect {
            x: 300,
            y: 160,
            width: 900,
            height: 600,
        };
        let lay_float = compute_topmost_indicator_layout(floating, mon);
        assert!(lay_float.badge_above_window);
        assert_eq!(lay_float.border_rect, floating);
        assert!(lay_float.badge_rect.y < floating.y);
        let clearance = ((TOPMOST_TITLEBAR_BUTTONS_CLEARANCE_LOGICAL as f64) * 1.25).round() as i32;
        assert!(
            lay_float.badge_rect.x + lay_float.badge_rect.width
                <= floating.x + floating.width - clearance
        );

        // 2. Maximized window hugging top work edge -> badge tucks cleanly inside top border, still clears right buttons!
        let maximized = ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let lay_max = compute_topmost_indicator_layout(maximized, mon);
        assert!(!lay_max.badge_above_window);
        assert_eq!(lay_max.border_rect, maximized);
        assert!(lay_max.badge_rect.y >= 0 && lay_max.badge_rect.y <= 10);
        assert!(lay_max.badge_rect.x + lay_max.badge_rect.width <= 1920 - clearance);

        // 3. Narrow window -> badge shifts left to protect right-side close/max/min buttons
        let narrow = ScreenRect {
            x: 500,
            y: 200,
            width: 320,
            height: 300,
        };
        let lay_narrow = compute_topmost_indicator_layout(narrow, mon);
        assert!(lay_narrow.badge_rect.x >= narrow.x);
        assert!(
            lay_narrow.badge_rect.x + lay_narrow.badge_rect.width
                <= narrow.x + narrow.width - clearance
                || lay_narrow.badge_rect.x <= narrow.x + 15
        );
    }

    #[test]
    fn hex_color_and_labels_format_safely_with_unicode() {
        assert_eq!(normalize_topmost_border_color("#f59e0b"), "#F59E0B");
        assert_eq!(normalize_topmost_border_color("invalid"), "#2F81F7");
        assert_eq!(parse_hex_color_rgb("#10B981"), (0x10, 0xB9, 0x81));
        assert_eq!(format_topmost_app_label("chrome.exe"), "Chrome");
        assert_eq!(format_topmost_app_label("notepad.exe"), "记事本");

        let info = TopmostWindowInfo {
            hwnd: 42,
            title: "一个非常非常非常长而且包含中文的浏览器窗口标题用来测试安全截断行为".into(),
            exe: "chrome.exe".into(),
            pid: 123,
            managed_by_us: true,
            is_minimized: false,
        };
        let label = format_topmost_tray_label(&info);
        assert!(label.starts_with("取消置顶 · [Chrome] "));
        assert!(label.ends_with('…'));
    }
}
