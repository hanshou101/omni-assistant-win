use crate::core::protocol::{CursorPos, ScreenRect};

/// Physical work area of a display monitor (excluding taskbar) plus its DPI scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorWorkArea {
    pub work_area: ScreenRect,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelPlacement {
    /// Physical pixel top-left coordinate suitable for `PhysicalPosition`.
    pub x: i32,
    pub y: i32,
    /// Scaled physical panel dimensions.
    pub width: i32,
    pub height: i32,
}

/// Cursor-anchored compact panel placement (Scheme B: "指针即首项", 0px travel to Row #1).
/// When the cursor is near the bottom of the screen and the panel flips upward, `reverse_order`
/// becomes `true` so the frontend renders Action #1 at the bottom row — keeping Action #1 centered
/// directly under the mouse cursor (`0px` distance) across the entire screen!
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnchoredPanelPlacement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub reverse_order: bool,
    pub logical_width: i32,
    pub logical_height: i32,
}

/// Compute zero-distance cursor-anchored placement for the compact Super Panel:
/// - Places the center of Action #1 directly at `cursor` (`0px` distance).
/// - If growing downward would exceed the monitor's bottom work edge, flips upward and sets
///   `reverse_order = true` so Action #1 sits at the bottom row, still centered at `cursor.y`.
/// - Strictly clamps inside the monitor's work area across multi-monitor & 100%-200% DPI setups.
pub fn compute_cursor_anchored_panel_position(
    cursor: CursorPos,
    logical_width: i32,
    item_count: usize,
    row_height_logical: i32,
    chrome_height_logical: i32,
    monitors: &[MonitorWorkArea],
) -> AnchoredPanelPlacement {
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

    let rows = item_count.clamp(1, 6) as i32;
    let row_h = row_height_logical.max(32);
    let chrome_h = chrome_height_logical.max(24);
    let log_w = logical_width.max(280);
    // 10px vertical padding around the compact list
    let list_pad_top = 5;
    let log_h = rows * row_h + chrome_h + list_pad_top * 2;

    let work = monitor.work_area;
    let phys_w = ((log_w as f64) * scale).round() as i32;
    let phys_h = ((log_h as f64) * scale).round() as i32;
    let eff_w = phys_w.min(work.width.max(1));
    let eff_h = phys_h.min(work.height.max(1));

    let half_row_phys = (((row_h as f64) * 0.5 + (list_pad_top as f64)) * scale).round() as i32;
    let right_limit = work.x + work.width;
    let bottom_limit = work.y + work.height;

    // Horizontally align cursor at ~42% across the panel so pointer sits squarely on Action #1 text
    let anchor_x_offset = ((eff_w as f64) * 0.42).round() as i32;
    let max_x = (right_limit - eff_w).max(work.x);
    let x = (cursor.x - anchor_x_offset).clamp(work.x, max_x);

    // Check if growing downward from Row #1 (centered at cursor.y) fits inside work area
    let down_y = cursor.y - half_row_phys;
    let fits_down = down_y >= work.y && down_y + eff_h <= bottom_limit;

    let (raw_y, reverse_order) = if fits_down {
        (down_y, false)
    } else {
        // Flip upward with reversed list order: Row #1 sits at the bottom row (above bottom padding),
        // centered directly at cursor.y!
        let up_y = cursor.y - (eff_h - half_row_phys);
        let space_above = cursor.y - work.y;
        let space_below = bottom_limit - cursor.y;
        if space_above >= space_below {
            (up_y, true)
        } else {
            (down_y, false)
        }
    };

    let max_y = (bottom_limit - eff_h).max(work.y);
    let y = raw_y.clamp(work.y, max_y);

    AnchoredPanelPlacement {
        x,
        y,
        width: eff_w,
        height: eff_h,
        reverse_order,
        logical_width: log_w,
        logical_height: log_h,
    }
}

/// Compute high-DPI multi-monitor cursor-anchored placement for the super panel.
/// - Picks the monitor containing `cursor`, or the nearest monitor if cursor is outside all bounds.
/// - Converts logical panel dimensions to physical pixels via the target monitor's DPI scale factor.
/// - Offsets slightly down-right from cursor, flips left/up near edges, and clamps strictly inside
///   the monitor's work area so the panel never clips off-screen or behind the taskbar.
pub fn compute_panel_position(
    cursor: CursorPos,
    logical_width: i32,
    logical_height: i32,
    monitors: &[MonitorWorkArea],
    logical_offset: (i32, i32),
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

    let monitor = select_monitor_for_cursor(cursor, monitors).unwrap_or(fallback_monitor);
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.25 {
        monitor.scale_factor
    } else {
        1.0
    };

    let work = monitor.work_area;
    let phys_w = ((logical_width.max(1) as f64) * scale).round() as i32;
    let phys_h = ((logical_height.max(1) as f64) * scale).round() as i32;
    let eff_w = phys_w.min(work.width.max(1));
    let eff_h = phys_h.min(work.height.max(1));

    let off_x = ((logical_offset.0 as f64) * scale).round() as i32;
    let off_y = ((logical_offset.1 as f64) * scale).round() as i32;

    let right_limit = work.x + work.width;
    let bottom_limit = work.y + work.height;

    let mut x = cursor.x + off_x;
    if x + eff_w > right_limit {
        x = cursor.x - off_x - eff_w;
    }

    let mut y = cursor.y + off_y;
    if y + eff_h > bottom_limit {
        y = cursor.y - off_y - eff_h;
    }

    let max_x = (right_limit - eff_w).max(work.x);
    let max_y = (bottom_limit - eff_h).max(work.y);

    PanelPlacement {
        x: x.clamp(work.x, max_x),
        y: y.clamp(work.y, max_y),
        width: eff_w,
        height: eff_h,
    }
}

/// Result of placing a quick-search popup near the cursor while reserving space for an optional
/// docked companion bar directly above the popup (e.g., 34px in `browser_app` mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickPopupPlacement {
    /// Physical rectangle for the main popup body window.
    pub body: PanelPlacement,
    /// Physical rectangle for the docked top bar (height = 0 when `top_bar_logical_h == 0`).
    pub top_bar: PanelPlacement,
    /// Effective monitor DPI scale percentage (e.g. 100, 125, 150).
    pub scale_pct: u32,
}

fn overlap_area(a: ScreenRect, b: ScreenRect) -> i64 {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.width).min(b.x + b.width);
    let y2 = (a.y + a.height).min(b.y + b.height);
    if x2 <= x1 || y2 <= y1 {
        0
    } else {
        (x2 - x1) as i64 * (y2 - y1) as i64
    }
}

/// Place a lightweight tool result popup (e.g. OCR / QR after snipping a screen rectangle)
/// strictly BESIDE `anchor_rect` so the user can read the result without occluding the original
/// source text on screen.
///
/// Priority order for zero-overlap placement: Right -> Below -> Left -> Above.
/// If `anchor_rect` is so large that no side fits with zero overlap, picks the clamped candidate
/// with minimum overlap area. Always stays strictly inside the monitor's work area.
pub fn compute_side_popup_for_rect(
    anchor_rect: ScreenRect,
    logical_width: i32,
    logical_height: i32,
    monitors: &[MonitorWorkArea],
    gap_logical: i32,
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

    let center = CursorPos {
        x: anchor_rect.x + anchor_rect.width / 2,
        y: anchor_rect.y + anchor_rect.height / 2,
    };
    let monitor = select_monitor_for_cursor(center, monitors).unwrap_or(fallback_monitor);
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.25 {
        monitor.scale_factor
    } else {
        1.0
    };

    let work = monitor.work_area;
    let phys_w = ((logical_width.max(240) as f64) * scale).round() as i32;
    let phys_h = ((logical_height.max(180) as f64) * scale).round() as i32;
    let eff_w = phys_w.min(work.width.max(1));
    let eff_h = phys_h.min(work.height.max(1));
    let gap = ((gap_logical.max(4) as f64) * scale).round() as i32;

    let right_limit = work.x + work.width;
    let bottom_limit = work.y + work.height;
    let max_x = (right_limit - eff_w).max(work.x);
    let max_y = (bottom_limit - eff_h).max(work.y);

    let anchor_right = anchor_rect.x + anchor_rect.width;
    let anchor_bottom = anchor_rect.y + anchor_rect.height;

    // 4 candidate placements in priority order: Right, Below, Left, Above
    let candidates: [(bool, i32, i32); 4] = [
        // 1) Right of selection
        (
            anchor_right + gap + eff_w <= right_limit,
            (anchor_right + gap).clamp(work.x, max_x),
            anchor_rect.y.clamp(work.y, max_y),
        ),
        // 2) Below selection
        (
            anchor_bottom + gap + eff_h <= bottom_limit,
            anchor_rect.x.clamp(work.x, max_x),
            (anchor_bottom + gap).clamp(work.y, max_y),
        ),
        // 3) Left of selection
        (
            anchor_rect.x - gap - eff_w >= work.x,
            (anchor_rect.x - gap - eff_w).clamp(work.x, max_x),
            anchor_rect.y.clamp(work.y, max_y),
        ),
        // 4) Above selection
        (
            anchor_rect.y - gap - eff_h >= work.y,
            anchor_rect.x.clamp(work.x, max_x),
            (anchor_rect.y - gap - eff_h).clamp(work.y, max_y),
        ),
    ];

    // Prefer the first candidate that fits cleanly with zero overlap
    for &(fits, cx, cy) in &candidates {
        if fits {
            let rect = ScreenRect {
                x: cx,
                y: cy,
                width: eff_w,
                height: eff_h,
            };
            if overlap_area(rect, anchor_rect) == 0 {
                return PanelPlacement {
                    x: cx,
                    y: cy,
                    width: eff_w,
                    height: eff_h,
                };
            }
        }
    }

    // Fallback: pick candidate minimizing overlap with anchor_rect (stable priority Right > Below > Left > Above)
    let mut best = (i64::MAX, candidates[0].1, candidates[0].2);
    for &(_, cx, cy) in &candidates {
        let rect = ScreenRect {
            x: cx,
            y: cy,
            width: eff_w,
            height: eff_h,
        };
        let area = overlap_area(rect, anchor_rect);
        if area < best.0 {
            best = (area, cx, cy);
        }
    }

    PanelPlacement {
        x: best.1,
        y: best.2,
        width: eff_w,
        height: eff_h,
    }
}

/// Compute cursor-adjacent placement for a quick-search popup window (with optional docked top bar).
/// Prefers placing the popup to the right of the cursor (so selected text on the left remains readable),
/// flipping to the left near the right screen edge, and clamping strictly inside the monitor work area.
pub fn compute_quick_search_popup_position(
    cursor: CursorPos,
    logical_width: i32,
    logical_height: i32,
    monitors: &[MonitorWorkArea],
    top_bar_logical_h: i32,
) -> QuickPopupPlacement {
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
    let scale_pct = (scale * 100.0).round().clamp(100.0, 400.0) as u32;

    let work = monitor.work_area;
    let bar_h = if top_bar_logical_h > 0 {
        ((top_bar_logical_h as f64) * scale).round() as i32
    } else {
        0
    };
    let max_body_h = (work.height - bar_h).max(160);
    let phys_w = ((logical_width.max(320) as f64) * scale).round() as i32;
    let phys_h = ((logical_height.max(260) as f64) * scale).round() as i32;
    let eff_w = phys_w.min(work.width.max(1));
    let eff_h = phys_h.min(max_body_h);

    let gap_x = (18.0 * scale).round() as i32;
    let lift_y = (42.0 * scale).round() as i32;
    let right_limit = work.x + work.width;
    let bottom_limit = work.y + work.height;
    let min_body_y = work.y + bar_h;
    let max_body_y = (bottom_limit - eff_h).max(min_body_y);
    let max_x = (right_limit - eff_w).max(work.x);

    let raw_x = if cursor.x + gap_x + eff_w <= right_limit {
        cursor.x + gap_x
    } else if cursor.x - gap_x - eff_w >= work.x {
        cursor.x - gap_x - eff_w
    } else {
        cursor.x - eff_w / 2
    };
    let x = raw_x.clamp(work.x, max_x);
    let body_y = (cursor.y - lift_y).clamp(min_body_y, max_body_y);

    QuickPopupPlacement {
        body: PanelPlacement {
            x,
            y: body_y,
            width: eff_w,
            height: eff_h,
        },
        top_bar: PanelPlacement {
            x,
            y: (body_y - bar_h).max(work.y),
            width: eff_w,
            height: bar_h,
        },
        scale_pct,
    }
}

/// Compute placement for a dual-engine (`ActionKind::UrlMulti`) quick-search popup pair.
/// Tiles two popups cleanly side-by-side when the monitor has room for two `>= 400px` logical panes;
/// otherwise stacks them cleanly (`tiled = false`) to be switched via the docked bar's engine tabs.
pub fn compute_dual_quick_popup_positions(
    cursor: CursorPos,
    logical_width: i32,
    logical_height: i32,
    monitors: &[MonitorWorkArea],
    top_bar_logical_h: i32,
) -> (QuickPopupPlacement, PanelPlacement, bool) {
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
    let scale_pct = (scale * 100.0).round().clamp(100.0, 400.0) as u32;
    let work = monitor.work_area;
    let gap = (10.0 * scale).round() as i32;
    let min_tile_w = (400.0 * scale).round() as i32;
    let bar_h = if top_bar_logical_h > 0 {
        ((top_bar_logical_h as f64) * scale).round() as i32
    } else {
        0
    };

    let max_each_w = (work.width - gap - (24.0 * scale).round() as i32) / 2;
    if max_each_w >= min_tile_w {
        let desired_w = ((logical_width.max(400) as f64) * scale).round() as i32;
        let each_w = desired_w.min(max_each_w);
        let total_w = each_w * 2 + gap;
        let max_body_h = (work.height - bar_h).max(160);
        let eff_h = (((logical_height.max(260) as f64) * scale).round() as i32).min(max_body_h);
        let min_body_y = work.y + bar_h;
        let max_body_y = (work.y + work.height - eff_h).max(min_body_y);
        let max_left_x = (work.x + work.width - total_w).max(work.x);

        let left_x = (cursor.x - total_w / 2).clamp(work.x, max_left_x);
        let body_y = (cursor.y - (42.0 * scale).round() as i32).clamp(min_body_y, max_body_y);

        let first = QuickPopupPlacement {
            body: PanelPlacement {
                x: left_x,
                y: body_y,
                width: each_w,
                height: eff_h,
            },
            top_bar: PanelPlacement {
                x: left_x,
                y: (body_y - bar_h).max(work.y),
                width: total_w,
                height: bar_h,
            },
            scale_pct,
        };
        let second = PanelPlacement {
            x: left_x + each_w + gap,
            y: body_y,
            width: each_w,
            height: eff_h,
        };
        (first, second, true)
    } else {
        let single = compute_quick_search_popup_position(
            cursor,
            logical_width,
            logical_height,
            monitors,
            top_bar_logical_h,
        );
        (single, single.body, false)
    }
}

/// Compute centered high-DPI physical placement for an attention-grabbing alert or standalone
/// foreground browser app window on the active monitor (or primary monitor fallback).
/// Guarantees strict clamping inside the monitor work area with margin on small screens.
pub fn compute_centered_window_placement(
    cursor: CursorPos,
    logical_width: i32,
    logical_height: i32,
    monitors: &[MonitorWorkArea],
    min_margin_logical: i32,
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

    let monitor = select_monitor_for_cursor(cursor, monitors).unwrap_or(fallback_monitor);
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.25 {
        monitor.scale_factor
    } else {
        1.0
    };
    let work = monitor.work_area;
    let margin = ((min_margin_logical.max(0) as f64) * scale).round() as i32;
    let max_w = (work.width - margin * 2).max(280).min(work.width.max(1));
    let max_h = (work.height - margin * 2).max(220).min(work.height.max(1));

    let phys_w = ((logical_width.max(280) as f64) * scale).round() as i32;
    let phys_h = ((logical_height.max(220) as f64) * scale).round() as i32;
    let eff_w = phys_w.min(max_w);
    let eff_h = phys_h.min(max_h);

    let x = work.x + ((work.width - eff_w) / 2).max(0);
    let y = work.y + ((work.height - eff_h) / 2).max(0);

    PanelPlacement {
        x,
        y,
        width: eff_w,
        height: eff_h,
    }
}

pub(crate) fn select_monitor_for_cursor(
    cursor: CursorPos,
    monitors: &[MonitorWorkArea],
) -> Option<MonitorWorkArea> {
    if monitors.is_empty() {
        return None;
    }
    if let Some(hit) = monitors.iter().find(|m| {
        let r = m.work_area;
        cursor.x >= r.x && cursor.x < r.x + r.width && cursor.y >= r.y && cursor.y < r.y + r.height
    }) {
        return Some(*hit);
    }

    monitors
        .iter()
        .copied()
        .min_by_key(|m| squared_distance_to_rect(cursor, m.work_area))
}

fn squared_distance_to_rect(p: CursorPos, r: ScreenRect) -> i128 {
    let min_x = r.x as i128;
    let max_x = (r.x as i128) + (r.width.max(1) as i128) - 1;
    let min_y = r.y as i128;
    let max_y = (r.y as i128) + (r.height.max(1) as i128) - 1;

    let cx = (p.x as i128).clamp(min_x, max_x);
    let cy = (p.y as i128).clamp(min_y, max_y);
    let dx = (p.x as i128) - cx;
    let dy = (p.y as i128) - cy;
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn flips_left_and_up_near_bottom_right_corner() {
        let monitors = vec![MonitorWorkArea {
            work_area: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            scale_factor: 1.0,
        }];
        let p = compute_panel_position(
            CursorPos { x: 1890, y: 1010 },
            560,
            480,
            &monitors,
            (12, 12),
        );
        assert!(p.x >= 0 && p.x + p.width <= 1920);
        assert!(p.y >= 0 && p.y + p.height <= 1040);
        assert!(p.x < 1890);
        assert!(p.y < 1010);
    }

    #[test]
    fn handles_left_negative_monitor_with_150_percent_dpi() {
        let monitors = vec![
            MonitorWorkArea {
                work_area: ScreenRect {
                    x: -2560,
                    y: 0,
                    width: 2560,
                    height: 1400,
                },
                scale_factor: 1.5,
            },
            MonitorWorkArea {
                work_area: ScreenRect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1040,
                },
                scale_factor: 1.0,
            },
        ];

        let p = compute_panel_position(
            CursorPos { x: -100, y: 1350 },
            560,
            480,
            &monitors,
            (12, 12),
        );
        assert_eq!(p.width, 840); // 560 * 1.5
        assert_eq!(p.height, 720); // 480 * 1.5
        assert!(p.x >= -2560 && p.x + p.width <= 0);
        assert!(p.y >= 0 && p.y + p.height <= 1400);
    }

    proptest! {
        #[test]
        fn panel_never_overflows_selected_monitor_work_area(
            mon_x in -3840i32..3840i32,
            mon_y in -2160i32..2160i32,
            mon_w in 900i32..3840i32,
            mon_h in 700i32..2160i32,
            scale_pct in 100u32..200u32,
            cx in -5000i32..5000i32,
            cy in -3000i32..3000i32,
        ) {
            let mon = MonitorWorkArea {
                work_area: ScreenRect { x: mon_x, y: mon_y, width: mon_w, height: mon_h },
                scale_factor: (scale_pct as f64) / 100.0,
            };
            let p = compute_panel_position(CursorPos { x: cx, y: cy }, 560, 480, &[mon], (12, 12));
            prop_assert!(p.x >= mon_x);
            prop_assert!(p.y >= mon_y);
            prop_assert!(p.x + p.width <= mon_x + mon_w);
            prop_assert!(p.y + p.height <= mon_y + mon_h);
        }

        #[test]
        fn cursor_anchored_panel_keeps_row1_under_cursor_and_stays_in_bounds(
            mon_x in -2560i32..2560i32,
            mon_y in -1440i32..1440i32,
            mon_w in 1000i32..3840i32,
            mon_h in 720i32..2160i32,
            scale_pct in 100u32..175u32,
            rows in 1usize..=6usize,
            rel_x in 0i32..1000i32,
            rel_y in 80i32..640i32,
        ) {
            let scale = (scale_pct as f64) / 100.0;
            let mon = MonitorWorkArea {
                work_area: ScreenRect { x: mon_x, y: mon_y, width: mon_w, height: mon_h },
                scale_factor: scale,
            };
            let cx = mon_x + (rel_x * mon_w / 1000);
            let cy = mon_y + (rel_y * mon_h / 720);
            let p = compute_cursor_anchored_panel_position(
                CursorPos { x: cx, y: cy },
                380,
                rows,
                40,
                38,
                &[mon],
            );
            prop_assert!(p.x >= mon_x);
            prop_assert!(p.y >= mon_y);
            prop_assert!(p.x + p.width <= mon_x + mon_w);
            prop_assert!(p.y + p.height <= mon_y + mon_h);

            // Whenever either downward or upward placement fits completely inside the monitor
            // without clamping, Row #1 center MUST land directly under cursor.y (<= 2px rounding).
            let half_row = ((40.0 * 0.5 + 5.0) * scale).round() as i32;
            let fits_down = cy - half_row >= mon_y && cy - half_row + p.height <= mon_y + mon_h;
            let fits_up = cy + half_row <= mon_y + mon_h && cy + half_row - p.height >= mon_y;
            if fits_down || fits_up {
                let row1_center_y = if p.reverse_order {
                    p.y + p.height - half_row
                } else {
                    p.y + half_row
                };
                prop_assert!((row1_center_y - cy).abs() <= 2);
            }
        }
    }

    #[test]
    fn cursor_anchored_panel_flips_and_reverses_near_bottom_at_150_dpi() {
        // 1920x1080 laptop at 150% DPI (work area 1920x1040 physical): cursor at y=860 (lower screen)
        let monitors = vec![MonitorWorkArea {
            work_area: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            scale_factor: 1.5,
        }];
        let p = compute_cursor_anchored_panel_position(
            CursorPos { x: 1100, y: 860 },
            380,
            6,
            40,
            38,
            &monitors,
        );
        assert!(
            p.reverse_order,
            "near bottom edge must reverse order so Row #1 stays at cursor"
        );
        assert!(p.y >= 0 && p.y + p.height <= 1040);
        let half_row = ((40.0 * 0.5 + 5.0) * 1.5_f64).round() as i32;
        let row1_center_y = p.y + p.height - half_row;
        assert!((row1_center_y - 860).abs() <= 1);
    }

    #[test]
    fn side_popup_for_rect_avoids_occluding_snipped_region_on_all_edges() {
        let mon = vec![MonitorWorkArea {
            work_area: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            scale_factor: 1.0,
        }];

        // Case 1: Center-left selection -> lands cleanly to the RIGHT with zero overlap
        let r1 = ScreenRect {
            x: 200,
            y: 300,
            width: 400,
            height: 160,
        };
        let p1 = compute_side_popup_for_rect(r1, 420, 340, &mon, 12);
        assert_eq!(p1.x, 200 + 400 + 12);
        assert_eq!(
            overlap_area(
                ScreenRect {
                    x: p1.x,
                    y: p1.y,
                    width: p1.width,
                    height: p1.height
                },
                r1
            ),
            0
        );

        // Case 2: Far-right selection near top -> Right won't fit -> lands BELOW with zero overlap
        let r2 = ScreenRect {
            x: 1480,
            y: 120,
            width: 380,
            height: 140,
        };
        let p2 = compute_side_popup_for_rect(r2, 420, 340, &mon, 12);
        assert_eq!(p2.y, 120 + 140 + 12);
        assert_eq!(
            overlap_area(
                ScreenRect {
                    x: p2.x,
                    y: p2.y,
                    width: p2.width,
                    height: p2.height
                },
                r2
            ),
            0
        );

        // Case 3: Bottom-right corner selection -> Right & Below won't fit -> lands LEFT with zero overlap
        let r3 = ScreenRect {
            x: 1500,
            y: 780,
            width: 380,
            height: 220,
        };
        let p3 = compute_side_popup_for_rect(r3, 420, 340, &mon, 12);
        assert_eq!(p3.x, 1500 - 12 - 420);
        assert_eq!(
            overlap_area(
                ScreenRect {
                    x: p3.x,
                    y: p3.y,
                    width: p3.width,
                    height: p3.height
                },
                r3
            ),
            0
        );
    }

    #[test]
    fn quick_search_and_dual_popups_stay_strictly_inside_work_area() {
        let mon = vec![MonitorWorkArea {
            work_area: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            scale_factor: 1.25,
        }];

        let single =
            compute_quick_search_popup_position(CursorPos { x: 1850, y: 10 }, 540, 640, &mon, 34);
        assert!(single.top_bar.y >= 0);
        assert_eq!(single.top_bar.y + single.top_bar.height, single.body.y);
        assert!(single.body.x >= 0 && single.body.x + single.body.width <= 1920);
        assert!(single.body.y + single.body.height <= 1040);

        let (first, second, tiled) =
            compute_dual_quick_popup_positions(CursorPos { x: 960, y: 400 }, 540, 640, &mon, 34);
        assert!(tiled);
        assert!(first.body.x >= 0);
        assert!(second.x >= first.body.x + first.body.width);
        assert!(second.x + second.width <= 1920);
        assert_eq!(first.top_bar.width, second.x + second.width - first.body.x);

        let alert_pos =
            compute_centered_window_placement(CursorPos { x: 400, y: 400 }, 580, 490, &mon, 24);
        assert!(alert_pos.x >= 0 && alert_pos.x + alert_pos.width <= 1920);
        assert!(alert_pos.y >= 0 && alert_pos.y + alert_pos.height <= 1040);
        assert!(((alert_pos.x + alert_pos.width / 2) - 960).abs() <= 1);
        assert!(((alert_pos.y + alert_pos.height / 2) - 520).abs() <= 1);

        let browser_pos =
            compute_centered_window_placement(CursorPos { x: 400, y: 400 }, 1280, 860, &mon, 36);
        assert!(browser_pos.x >= 0 && browser_pos.x + browser_pos.width <= 1920);
        assert!(browser_pos.y >= 0 && browser_pos.y + browser_pos.height <= 1040);
    }

    proptest! {
        #[test]
        fn side_popup_never_overflows_work_area_and_avoids_overlap_when_space_exists(
            ax in 0i32..1600i32,
            ay in 0i32..800i32,
            aw in 40i32..320i32,
            ah in 30i32..240i32,
        ) {
            let mon = MonitorWorkArea {
                work_area: ScreenRect { x: 0, y: 0, width: 1920, height: 1040 },
                scale_factor: 1.0,
            };
            let anchor = ScreenRect { x: ax, y: ay, width: aw, height: ah };
            let p = compute_side_popup_for_rect(anchor, 420, 340, &[mon], 12);
            prop_assert!(p.x >= 0 && p.y >= 0);
            prop_assert!(p.x + p.width <= 1920);
            prop_assert!(p.y + p.height <= 1040);
            // Since anchor <= 320x240 inside 1920x1040, at least one side always fits without overlap!
            prop_assert_eq!(
                overlap_area(ScreenRect { x: p.x, y: p.y, width: p.width, height: p.height }, anchor),
                0
            );
        }
    }
}
