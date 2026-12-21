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

fn select_monitor_for_cursor(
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
    }
}
