use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::core::actions::{filter_and_rank_actions, ActionItem, ActionsConfig};
use crate::core::positioning::{select_monitor_for_cursor, MonitorWorkArea};
use crate::core::protocol::{ContextKind, CursorPos, ScreenRect};

/// Special reserved action ID for the fixed radial sector (`↖`) that expands the full Super Panel.
pub const OPEN_FULL_PANEL_ACTION_ID: &str = "__open_full_panel__";

/// Special reserved action ID for the Quick Ask Compose card (add your own question around
/// selected text and send straight to Google AI `udm=50` / dual AI).
pub const ASK_AI_COMPOSE_ACTION_ID: &str = "__ask_google_ai__";

/// Logical square side length (px) of the transparent 8-direction radial overlay window.
pub const RADIAL_WINDOW_LOGICAL_SIZE: i32 = 320;

/// Clockwise 8 direction arrows starting from North (`↑`, index 0).
pub const RADIAL_DIRECTIONS: [&str; 8] = ["↑", "↗", "→", "↘", "↓", "↙", "←", "↖"];

/// Clockwise center angles (degrees, screen coordinates where +Y is down, -90 is straight up).
pub const RADIAL_ANGLES_DEG: [f64; 8] = [-90.0, -45.0, 0.0, 45.0, 90.0, 135.0, 180.0, -135.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RadialInteractionMode {
    /// v0.2.2 Unified 8-direction wheel across ALL triggers (Right-long-press, Middle, Side):
    /// 1. Drag past outer dashed boundary (`>= radial_hover_trigger_px`) -> immediate auto-commit;
    /// 2. Release inside any sector (`deadzone..outer`) -> commit that sector;
    /// 3. Release inside center circle (`< deadzone`) -> pure cancel (nothing happens).
    Unified,
    /// Legacy alias kept for protocol compatibility.
    HoldDragAutoOuter,
    /// Legacy alias kept for protocol compatibility.
    HoldFlickRelease,
    /// Legacy alias kept for protocol compatibility.
    HoverExitWaitingRelease,
    /// Legacy alias kept for protocol compatibility.
    HoverExitActive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadialSlotItem {
    pub index: usize,
    pub dir: String,
    pub action_id: String,
    pub label: String,
    pub subtitle: String,
    pub icon: String,
    pub is_open_panel: bool,
    /// True when the underlying toggle action is currently active (e.g. foreground window is already pinned TopMost).
    #[serde(default)]
    pub is_active_state: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadialPlacement {
    /// Physical window top-left coordinate.
    pub x: i32,
    pub y: i32,
    /// Physical square window side length.
    pub size: i32,
    /// Logical window side length.
    pub logical_size: i32,
    /// Logical wheel center inside the window (typically `logical_size / 2`).
    pub center_x_logical: i32,
    pub center_y_logical: i32,
    /// DPI scale factor of the selected monitor.
    pub scale_factor_pct: u32,
    /// Physical screen coordinate of the displayed wheel's geometric center (`x + size / 2`, `y + size / 2`).
    /// Single source of truth shared between backend sector hit-testing and frontend SVG rendering.
    pub visual_center: CursorPos,
    /// True when clamping to the monitor work area shifted `visual_center` away from the trigger cursor.
    pub is_clamped: bool,
}

/// Map a cursor displacement vector `(dx, dy)` (screen coordinates: +X right, +Y down) to one of
/// 8 equal 45-degree clockwise sectors starting at `0 = ↑ (-90°)`.
/// Returns `None` when inside the circular deadzone `hypot(dx, dy) < deadzone_px`.
pub fn sector_from_delta(dx: i32, dy: i32, deadzone_px: i32) -> Option<usize> {
    let dz = deadzone_px.max(1) as f64;
    let fx = dx as f64;
    let fy = dy as f64;
    let dist = fx.hypot(fy);
    if !dist.is_finite() || dist < dz {
        return None;
    }
    // atan2(dy, dx): -90° = Up, 0° = Right, 90° = Down, ±180° = Left
    let deg = fy.atan2(fx).to_degrees();
    // Shift so sector 0 spans [-112.5°, -67.5°) -> [0°, 45°)
    let shifted = (deg + 90.0 + 22.5).rem_euclid(360.0);
    let idx = (shifted / 45.0).floor() as usize;
    Some(idx % 8)
}

/// Compute physical placement of the transparent radial wheel window centered directly at `cursor`,
/// strictly clamped inside the cursor's monitor work area so no sector is ever clipped off-screen.
pub fn compute_radial_window_placement(
    cursor: CursorPos,
    logical_size: i32,
    monitors: &[MonitorWorkArea],
) -> RadialPlacement {
    let fallback_monitor = MonitorWorkArea {
        work_area: ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        },
        scale_factor: 1.0,
    };
    let monitor = select_monitor_for_cursor(cursor, monitors).unwrap_or(fallback_monitor);
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.25 {
        monitor.scale_factor
    } else {
        1.0
    };

    let logical = logical_size.max(200);
    let work = monitor.work_area;
    let phys_size = ((logical as f64) * scale)
        .round()
        .max(120.0)
        .min(work.width.min(work.height).max(120) as f64) as i32;

    let half = phys_size / 2;
    let desired_x = cursor.x - half;
    let desired_y = cursor.y - half;

    let max_x = (work.x + work.width - phys_size).max(work.x);
    let max_y = (work.y + work.height - phys_size).max(work.y);
    let clamped_x = desired_x.clamp(work.x, max_x);
    let clamped_y = desired_y.clamp(work.y, max_y);
    let visual_center = CursorPos {
        x: clamped_x + half,
        y: clamped_y + half,
    };
    let is_clamped = visual_center != cursor;

    RadialPlacement {
        x: clamped_x,
        y: clamped_y,
        size: phys_size,
        logical_size: logical,
        center_x_logical: logical / 2,
        center_y_logical: logical / 2,
        scale_factor_pct: (scale * 100.0).round() as u32,
        visual_center,
        is_clamped,
    }
}

/// Build an unclamped `RadialPlacement` centered directly at `cursor` using `dpi_scale_pct`.
/// Used as a pure fallback when no monitor bounds are configured (e.g. headless unit tests).
pub fn unclamped_radial_placement(
    cursor: CursorPos,
    logical_size: i32,
    dpi_scale_pct: u32,
) -> RadialPlacement {
    let pct = dpi_scale_pct.clamp(100, 400);
    let scale = (pct as f64) / 100.0;
    let logical = logical_size.max(200);
    let phys_size = ((logical as f64) * scale).round().max(120.0) as i32;
    let half = phys_size / 2;
    RadialPlacement {
        x: cursor.x - half,
        y: cursor.y - half,
        size: phys_size,
        logical_size: logical,
        center_x_logical: logical / 2,
        center_y_logical: logical / 2,
        scale_factor_pct: pct,
        visual_center: cursor,
        is_clamped: false,
    }
}

/// Dynamically reflect live runtime window states onto resolved radial slots (e.g. turning
/// `win-toggle-topmost` into `取消置顶` / `📌 已置顶` when the target foreground window is already TopMost).
pub fn apply_radial_runtime_states(slots: &mut [RadialSlotItem], foreground_is_topmost: bool) {
    for slot in slots.iter_mut() {
        if slot.action_id == "win-toggle-topmost" {
            if foreground_is_topmost {
                slot.label = "取消置顶".to_string();
                slot.subtitle = "📌 已置顶".to_string();
                slot.is_active_state = true;
            } else {
                slot.label = "窗口置顶".to_string();
                slot.subtitle = "TopMost".to_string();
                slot.is_active_state = false;
            }
        }
    }
}

pub fn default_slot_ids_for_profile(profile_key: &str) -> [&'static str; 8] {
    match profile_key {
        "image" => [
            "ocr-local-slot",
            "vlm-ask-slot",
            "qr-decode-slot",
            "file-process-slot",
            "snip-pin-slot",
            "color-pick-cursor",
            "obsidian-archive",
            OPEN_FULL_PANEL_ACTION_ID,
        ],
        "files" => [
            "obsidian-archive",
            "file-process-slot",
            "win-copy-path",
            "win-open-terminal",
            "ocr-local-slot",
            "vlm-ask-slot",
            "qr-decode-slot",
            OPEN_FULL_PANEL_ACTION_ID,
        ],
        "empty" => [
            "google-ai-search",
            "ocr-local-slot",
            "snip-pin-slot",
            "obsidian-buerguo",
            "win-toggle-topmost",
            "color-pick-cursor",
            "qr-decode-slot",
            OPEN_FULL_PANEL_ACTION_ID,
        ],
        // "text" / "default" (also used for fixed_global)
        _ => [
            "google-ai-search",
            ASK_AI_COMPOSE_ACTION_ID,
            "obsidian-buerguo",
            "obsidian-inbox",
            "dual-ai-compare",
            "google-web-udm14",
            "snip-pin-slot",
            OPEN_FULL_PANEL_ACTION_ID,
        ],
    }
}

fn context_profile_key(context_mode: &str, kind: ContextKind) -> &'static str {
    if context_mode.eq_ignore_ascii_case("fixed_global") {
        return "default";
    }
    match kind {
        ContextKind::Text | ContextKind::Url => "text",
        ContextKind::Image => "image",
        ContextKind::Files | ContextKind::Audio | ContextKind::Video => "files",
        ContextKind::Empty | ContextKind::Window | ContextKind::Color => "empty",
    }
}

fn short_radial_label_and_sub(action: &ActionItem) -> (String, String) {
    match action.id.as_str() {
        "google-ai-search" => ("Google AI".into(), "udm=50".into()),
        "dual-ai-compare" => ("双引擎".into(), "AI + Px".into()),
        "google-web-udm14" => ("纯网页".into(), "udm=14".into()),
        "perplexity-search" => ("Perplexity".into(), "溯源搜".into()),
        "chatgpt-search" => ("ChatGPT".into(), "直达问".into()),
        "claude-search" => ("Claude".into(), "新建问".into()),
        "grok-search" => ("Grok".into(), "实时搜".into()),
        "obsidian-buerguo" => ("不贰过".into(), "beg 避坑".into()),
        "obsidian-inbox" => ("收件箱".into(), "2A-META".into()),
        "obsidian-archive" => ("归档Vault".into(), "双链".into()),
        "win-copy-path" => ("复制路径".into(), "绝对路径".into()),
        "win-open-terminal" => ("开终端".into(), "WT/PS".into()),
        "win-toggle-topmost" => ("窗口置顶".into(), "TopMost".into()),
        "win-clean-clipboard" => ("纯文本".into(), "洗剪贴板".into()),
        "obsidian-cockpit-dashboard" => ("驾驶舱".into(), "LifeCopilot".into()),
        "color-pick-cursor" => ("取色器".into(), "HEX/RGB".into()),
        "ocr-local-slot" => ("离线 OCR".into(), "WinRT".into()),
        "vlm-ask-slot" => ("AI 看图".into(), "VLM 解释".into()),
        "snip-pin-slot" => ("吸框贴图".into(), "Pin".into()),
        "qr-decode-slot" => ("二维码".into(), "离线扫".into()),
        "file-process-slot" => ("文件处理".into(), "图/PDF".into()),
        _ => {
            let trimmed = action.name.trim();
            let short: String = trimmed.chars().take(6).collect();
            let sub = action
                .prefix
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| match action.layer {
                    crate::core::actions::ActionLayer::L1 => "L1 秒开".to_string(),
                    crate::core::actions::ActionLayer::L2 => "Obsidian".to_string(),
                });
            (short, sub)
        }
    }
}

fn open_panel_slot(index: usize) -> RadialSlotItem {
    RadialSlotItem {
        index,
        dir: RADIAL_DIRECTIONS[index].to_string(),
        action_id: OPEN_FULL_PANEL_ACTION_ID.to_string(),
        label: "更多".to_string(),
        subtitle: "详细操作".to_string(),
        icon: "search".to_string(),
        is_open_panel: true,
        is_active_state: false,
    }
}

fn ask_compose_slot(index: usize) -> RadialSlotItem {
    RadialSlotItem {
        index,
        dir: RADIAL_DIRECTIONS[index].to_string(),
        action_id: ASK_AI_COMPOSE_ACTION_ID.to_string(),
        label: "补充提问".to_string(),
        subtitle: "带选字问 AI".to_string(),
        icon: "message".to_string(),
        is_open_panel: false,
        is_active_state: false,
    }
}

/// Resolve exactly 8 radial wheel slots for the given `context_kind` and user configuration:
/// - Honors custom `settings.radial_slots[profile_key]` (or `["default"]`) when configured.
/// - In `hybrid_anchored` (default), guarantees index 7 (`↖`) stays anchored to `__open_full_panel__`
///   unless explicitly overridden in `settings.radial_slots`.
/// - Gracefully backfills any missing/disabled action IDs with ranked context actions so all 8
///   sectors are always valid and clickable.
pub fn resolve_radial_slots(cfg: &ActionsConfig, context_kind: ContextKind) -> Vec<RadialSlotItem> {
    let mode = cfg.settings.radial_context_mode.as_str();
    let profile_key = context_profile_key(mode, context_kind);

    let custom_ids = cfg
        .settings
        .radial_slots
        .get(profile_key)
        .or_else(|| cfg.settings.radial_slots.get("default"));

    let desired: Vec<String> = if let Some(list) = custom_ids {
        let mut out: Vec<String> = list.iter().take(8).cloned().collect();
        let fallback_defaults = default_slot_ids_for_profile(profile_key);
        while out.len() < 8 {
            out.push(fallback_defaults[out.len()].to_string());
        }
        out
    } else {
        default_slot_ids_for_profile(profile_key)
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    };

    // Build fallback pool: context-ranked enabled actions first, then all enabled actions
    let mut fallback_pool: Vec<&ActionItem> = filter_and_rank_actions(cfg, context_kind, "");
    for a in &cfg.actions {
        if a.enabled && !fallback_pool.iter().any(|x| x.id == a.id) {
            fallback_pool.push(a);
        }
    }

    let mut used_ids: HashSet<String> = HashSet::new();
    let mut resolved: Vec<Option<RadialSlotItem>> = vec![None; 8];

    // First pass: resolve explicit & default desired IDs in place
    for (idx, wanted_id) in desired.iter().enumerate().take(8) {
        if wanted_id == OPEN_FULL_PANEL_ACTION_ID {
            used_ids.insert(OPEN_FULL_PANEL_ACTION_ID.to_string());
            resolved[idx] = Some(open_panel_slot(idx));
            continue;
        }
        if wanted_id == ASK_AI_COMPOSE_ACTION_ID {
            used_ids.insert(ASK_AI_COMPOSE_ACTION_ID.to_string());
            resolved[idx] = Some(ask_compose_slot(idx));
            continue;
        }
        if let Some(act) = cfg.actions.iter().find(|a| a.enabled && a.id == *wanted_id) {
            used_ids.insert(act.id.clone());
            let (label, subtitle) = short_radial_label_and_sub(act);
            resolved[idx] = Some(RadialSlotItem {
                index: idx,
                dir: RADIAL_DIRECTIONS[idx].to_string(),
                action_id: act.id.clone(),
                label,
                subtitle,
                icon: act.icon.clone(),
                is_open_panel: false,
                is_active_state: false,
            });
        }
    }

    // Second pass: backfill any unresolved slot (e.g. legacy actions.yaml missing a newer ID)
    let mut fb_cursor = 0usize;
    for (idx, slot) in resolved.iter_mut().enumerate() {
        if slot.is_some() {
            continue;
        }
        if idx == 7 && !used_ids.contains(OPEN_FULL_PANEL_ACTION_ID) {
            used_ids.insert(OPEN_FULL_PANEL_ACTION_ID.to_string());
            *slot = Some(open_panel_slot(idx));
            continue;
        }
        let mut chosen: Option<&ActionItem> = None;
        while fb_cursor < fallback_pool.len() {
            let cand = fallback_pool[fb_cursor];
            fb_cursor += 1;
            if used_ids.insert(cand.id.clone()) {
                chosen = Some(cand);
                break;
            }
        }
        if let Some(act) = chosen {
            let (label, subtitle) = short_radial_label_and_sub(act);
            *slot = Some(RadialSlotItem {
                index: idx,
                dir: RADIAL_DIRECTIONS[idx].to_string(),
                action_id: act.id.clone(),
                label,
                subtitle,
                icon: act.icon.clone(),
                is_open_panel: false,
                is_active_state: false,
            });
        } else {
            *slot = Some(open_panel_slot(idx));
        }
    }

    resolved.into_iter().map(|s| s.unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::actions::default_actions_config;
    use proptest::prelude::*;

    #[test]
    fn sector_from_delta_maps_all_eight_cardinal_and_diagonal_directions() {
        assert_eq!(sector_from_delta(0, 0, 26), None);
        assert_eq!(sector_from_delta(10, -20, 26), None); // hypot = 22.36 < 26
        assert_eq!(sector_from_delta(0, -60, 26), Some(0)); // ↑
        assert_eq!(sector_from_delta(50, -50, 26), Some(1)); // ↗
        assert_eq!(sector_from_delta(60, 0, 26), Some(2)); // →
        assert_eq!(sector_from_delta(50, 50, 26), Some(3)); // ↘
        assert_eq!(sector_from_delta(0, 60, 26), Some(4)); // ↓
        assert_eq!(sector_from_delta(-50, 50, 26), Some(5)); // ↙
        assert_eq!(sector_from_delta(-60, 0, 26), Some(6)); // ←
        assert_eq!(sector_from_delta(-50, -50, 26), Some(7)); // ↖
    }

    #[test]
    fn resolve_radial_slots_adapts_to_context_and_keeps_top_left_open_panel_anchor() {
        let cfg = default_actions_config();

        let text_slots = resolve_radial_slots(&cfg, ContextKind::Text);
        assert_eq!(text_slots.len(), 8);
        assert_eq!(text_slots[0].action_id, "google-ai-search");
        assert_eq!(text_slots[1].action_id, ASK_AI_COMPOSE_ACTION_ID);
        assert_eq!(text_slots[2].action_id, "obsidian-buerguo");
        assert_eq!(text_slots[7].action_id, OPEN_FULL_PANEL_ACTION_ID);
        assert!(text_slots[7].is_open_panel);

        let img_slots = resolve_radial_slots(&cfg, ContextKind::Image);
        assert_eq!(img_slots.len(), 8);
        assert_eq!(img_slots[0].action_id, "ocr-local-slot");
        assert_eq!(img_slots[1].action_id, "vlm-ask-slot");
        assert_eq!(img_slots[7].action_id, OPEN_FULL_PANEL_ACTION_ID);

        let file_slots = resolve_radial_slots(&cfg, ContextKind::Files);
        assert_eq!(file_slots[0].action_id, "obsidian-archive");
        assert_eq!(file_slots[7].action_id, OPEN_FULL_PANEL_ACTION_ID);

        // Unselected (empty) default wheel keeps Google AI Search in front (#1 ↑) and 更多 in last slot (↖)
        let empty_slots = resolve_radial_slots(&cfg, ContextKind::Empty);
        assert_eq!(empty_slots[0].action_id, "google-ai-search");
        assert_eq!(empty_slots[1].action_id, "ocr-local-slot");
        assert_eq!(empty_slots[7].action_id, OPEN_FULL_PANEL_ACTION_ID);
        assert_eq!(empty_slots[7].label, "更多");
        assert!(empty_slots[7].is_open_panel);
    }

    #[test]
    fn custom_per_scene_radial_slots_override_specific_context_cleanly() {
        let mut cfg = default_actions_config();
        cfg.settings.radial_slots.insert(
            "empty".to_string(),
            vec![
                "google-web-udm14".into(),
                "google-ai-search".into(),
                "ocr-local-slot".into(),
                "snip-pin-slot".into(),
                "color-pick-cursor".into(),
                "qr-decode-slot".into(),
                "win-open-terminal".into(),
                OPEN_FULL_PANEL_ACTION_ID.into(),
            ],
        );

        let empty_slots = resolve_radial_slots(&cfg, ContextKind::Empty);
        assert_eq!(empty_slots[0].action_id, "google-web-udm14");
        assert_eq!(empty_slots[1].action_id, "google-ai-search");
        assert_eq!(empty_slots[7].action_id, OPEN_FULL_PANEL_ACTION_ID);

        // Text context remains unaffected by empty-only override
        let text_slots = resolve_radial_slots(&cfg, ContextKind::Text);
        assert_eq!(text_slots[0].action_id, "google-ai-search");
        assert_eq!(text_slots[1].action_id, ASK_AI_COMPOSE_ACTION_ID);
    }

    #[test]
    fn fixed_global_mode_keeps_identical_slots_across_all_contexts() {
        let mut cfg = default_actions_config();
        cfg.settings.radial_context_mode = "fixed_global".into();
        let t = resolve_radial_slots(&cfg, ContextKind::Text);
        let i = resolve_radial_slots(&cfg, ContextKind::Image);
        let e = resolve_radial_slots(&cfg, ContextKind::Empty);
        assert_eq!(t, i);
        assert_eq!(t, e);
    }

    #[test]
    fn clamped_radial_placement_and_runtime_topmost_slot_state() {
        let mon = MonitorWorkArea {
            work_area: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            scale_factor: 1.25,
        };
        // Center screen -> unclamped, visual_center == cursor
        let center = compute_radial_window_placement(
            CursorPos { x: 960, y: 520 },
            RADIAL_WINDOW_LOGICAL_SIZE,
            &[mon],
        );
        assert!(!center.is_clamped);
        assert_eq!(center.visual_center, CursorPos { x: 960, y: 520 });
        assert_eq!(center.size, 400);

        // Top edge (y=12) -> clamped downward to visual_center.y = 200
        let top = compute_radial_window_placement(
            CursorPos { x: 960, y: 12 },
            RADIAL_WINDOW_LOGICAL_SIZE,
            &[mon],
        );
        assert!(top.is_clamped);
        assert_eq!(top.y, 0);
        assert_eq!(top.visual_center, CursorPos { x: 960, y: 200 });

        // Top-left corner -> clamped on both axes
        let corner = compute_radial_window_placement(
            CursorPos { x: 10, y: 10 },
            RADIAL_WINDOW_LOGICAL_SIZE,
            &[mon],
        );
        assert!(corner.is_clamped);
        assert_eq!(corner.x, 0);
        assert_eq!(corner.y, 0);
        assert_eq!(corner.visual_center, CursorPos { x: 200, y: 200 });

        // Runtime TopMost dynamic slot state
        let cfg = default_actions_config();
        let mut slots = resolve_radial_slots(&cfg, ContextKind::Empty);
        assert_eq!(slots[4].action_id, "win-toggle-topmost");
        assert_eq!(slots[4].label, "窗口置顶");
        assert!(!slots[4].is_active_state);

        apply_radial_runtime_states(&mut slots, true);
        assert_eq!(slots[4].label, "取消置顶");
        assert_eq!(slots[4].subtitle, "📌 已置顶");
        assert!(slots[4].is_active_state);

        apply_radial_runtime_states(&mut slots, false);
        assert_eq!(slots[4].label, "窗口置顶");
        assert!(!slots[4].is_active_state);
    }

    proptest! {
        #[test]
        fn sector_math_never_panics_and_respects_deadzone(
            dx in -2000i32..2000i32,
            dy in -2000i32..2000i32,
            dz in 12i32..80i32,
        ) {
            let res = sector_from_delta(dx, dy, dz);
            let dist = (dx as f64).hypot(dy as f64);
            if dist < dz as f64 {
                prop_assert_eq!(res, None);
            } else {
                let idx = res.expect("outside deadzone must map to a sector");
                prop_assert!(idx < 8);
            }
        }

        #[test]
        fn radial_window_never_overflows_monitor_work_area(
            mon_x in -3840i32..3840i32,
            mon_y in -2160i32..2160i32,
            mon_w in 800i32..3840i32,
            mon_h in 600i32..2160i32,
            scale_pct in 100u32..200u32,
            cx in -5000i32..5000i32,
            cy in -3000i32..3000i32,
        ) {
            let mon = MonitorWorkArea {
                work_area: ScreenRect { x: mon_x, y: mon_y, width: mon_w, height: mon_h },
                scale_factor: (scale_pct as f64) / 100.0,
            };
            let p = compute_radial_window_placement(
                CursorPos { x: cx, y: cy },
                RADIAL_WINDOW_LOGICAL_SIZE,
                &[mon],
            );
            prop_assert!(p.x >= mon_x);
            prop_assert!(p.y >= mon_y);
            prop_assert!(p.x + p.size <= mon_x + mon_w);
            prop_assert!(p.y + p.size <= mon_y + mon_h);
        }
    }
}
