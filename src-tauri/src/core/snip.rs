use serde::{Deserialize, Serialize};

use crate::core::protocol::ScreenRect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapCandidateKind {
    UiaElement,
    Window,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapCandidateRect {
    pub rect: ScreenRect,
    pub kind: SnapCandidateKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnipMode {
    Toolbar,
    Ocr,
    Vlm,
    Qr,
    Pin,
}

/// Normalize any drag gesture `(start -> end)` into a positive-width/height `ScreenRect`.
pub fn normalize_drag_rect(start_x: i32, start_y: i32, end_x: i32, end_y: i32) -> ScreenRect {
    let left = start_x.min(end_x);
    let top = start_y.min(end_y);
    let right = start_x.max(end_x);
    let bottom = start_y.max(end_y);
    ScreenRect {
        x: left,
        y: top,
        width: (right - left).max(1),
        height: (bottom - top).max(1),
    }
}

/// Returns true when cursor movement exceeds `threshold_px`, seamlessly transitioning from
/// UIA click-to-snap into free-form drag selection (handles Chrome canvas / WeChat DirectUI).
pub fn is_drag_selection(
    start_x: i32,
    start_y: i32,
    curr_x: i32,
    curr_y: i32,
    threshold_px: i32,
) -> bool {
    let dx = (curr_x - start_x).abs();
    let dy = (curr_y - start_y).abs();
    dx >= threshold_px.max(1) || dy >= threshold_px.max(1)
}

fn rect_contains(r: ScreenRect, x: i32, y: i32) -> bool {
    r.width > 0 && r.height > 0 && x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

fn rect_area(r: ScreenRect) -> i128 {
    (r.width.max(0) as i128) * (r.height.max(0) as i128)
}

/// Hit-test the best UIA element or window rectangle under `(cursor_x, cursor_y)` in virtual desktop coords:
/// - Prefers the smallest valid UIA element rect (`>= 8x8`) containing the cursor
/// - Falls back to the topmost Z-order window rect containing the cursor
pub fn hit_test_snap_rect(
    cursor_x: i32,
    cursor_y: i32,
    uia_rects: &[SnapCandidateRect],
    window_rects: &[SnapCandidateRect],
) -> Option<SnapCandidateRect> {
    let best_uia = uia_rects
        .iter()
        .filter(|c| {
            c.rect.width >= 8 && c.rect.height >= 8 && rect_contains(c.rect, cursor_x, cursor_y)
        })
        .min_by_key(|c| rect_area(c.rect))
        .cloned();

    if best_uia.is_some() {
        return best_uia;
    }

    window_rects
        .iter()
        .find(|c| {
            c.rect.width >= 16 && c.rect.height >= 16 && rect_contains(c.rect, cursor_x, cursor_y)
        })
        .cloned()
}

/// Crop an RGBA8 region from a multi-monitor virtual desktop buffer (supports negative virtual origin,
/// e.g. a secondary monitor located to the left of the primary display at `x = -2560`).
pub fn crop_rgba_region(
    full_rgba: &[u8],
    full_width: u32,
    full_height: u32,
    virtual_origin_x: i32,
    virtual_origin_y: i32,
    region: ScreenRect,
) -> Result<(u32, u32, Vec<u8>), String> {
    if full_width == 0 || full_height == 0 {
        return Err("source screen capture buffer is empty".into());
    }
    let expected_len = (full_width as usize)
        .checked_mul(full_height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "screen buffer size overflow".to_string())?;
    if full_rgba.len() < expected_len {
        return Err(format!(
            "screen buffer too small: have {} bytes, need {}",
            full_rgba.len(),
            expected_len
        ));
    }

    let rel_x1 = (region.x - virtual_origin_x).clamp(0, full_width as i32);
    let rel_y1 = (region.y - virtual_origin_y).clamp(0, full_height as i32);
    let rel_x2 = (region.x + region.width - virtual_origin_x).clamp(0, full_width as i32);
    let rel_y2 = (region.y + region.height - virtual_origin_y).clamp(0, full_height as i32);

    let crop_w = (rel_x2 - rel_x1).max(0) as u32;
    let crop_h = (rel_y2 - rel_y1).max(0) as u32;
    if crop_w == 0 || crop_h == 0 {
        return Err("选区面积为空或超出虚拟桌面范围".into());
    }

    let mut out = vec![0u8; (crop_w as usize) * (crop_h as usize) * 4];
    let src_stride = (full_width as usize) * 4;
    let dst_stride = (crop_w as usize) * 4;

    for row in 0..crop_h as usize {
        let src_y = (rel_y1 as usize) + row;
        let src_start = src_y * src_stride + (rel_x1 as usize) * 4;
        let dst_start = row * dst_stride;
        out[dst_start..dst_start + dst_stride]
            .copy_from_slice(&full_rgba[src_start..src_start + dst_stride]);
    }

    Ok((crop_w, crop_h, out))
}

/// Compute next Pin window zoom scale from a mouse wheel delta (`delta_y < 0` zooms in, `> 0` zooms out).
pub fn compute_pin_zoom(current_scale: f64, wheel_delta_y: f64) -> f64 {
    let step = if wheel_delta_y < 0.0 {
        1.10
    } else if wheel_delta_y > 0.0 {
        1.0 / 1.10
    } else {
        1.0
    };
    (current_scale * step).clamp(0.25, 4.0)
}

/// Compute next Pin window opacity from `Ctrl + mouse wheel` (`delta_y < 0` more opaque, `> 0` more transparent).
pub fn compute_pin_opacity(current_opacity: f64, wheel_delta_y: f64) -> f64 {
    let delta = if wheel_delta_y < 0.0 {
        0.08
    } else if wheel_delta_y > 0.0 {
        -0.08
    } else {
        0.0
    };
    (current_opacity + delta).clamp(0.20, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn hit_test_prefers_smallest_uia_control_then_falls_back_to_window() {
        let uia = vec![
            SnapCandidateRect {
                rect: ScreenRect {
                    x: 100,
                    y: 100,
                    width: 800,
                    height: 600,
                },
                kind: SnapCandidateKind::UiaElement,
                label: Some("panel".into()),
            },
            SnapCandidateRect {
                rect: ScreenRect {
                    x: 200,
                    y: 200,
                    width: 120,
                    height: 40,
                },
                kind: SnapCandidateKind::UiaElement,
                label: Some("button".into()),
            },
        ];
        let windows = vec![SnapCandidateRect {
            rect: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            kind: SnapCandidateKind::Window,
            label: Some("desktop-app".into()),
        }];

        let hit_btn = hit_test_snap_rect(250, 220, &uia, &windows).unwrap();
        assert_eq!(hit_btn.label.as_deref(), Some("button"));

        let hit_win = hit_test_snap_rect(50, 50, &uia, &windows).unwrap();
        assert_eq!(hit_win.kind, SnapCandidateKind::Window);
    }

    #[test]
    fn crop_handles_negative_multi_monitor_coordinates() {
        // 4x2 virtual desktop anchored at x=-1920, y=0
        let mut buf = vec![0u8; 4 * 2 * 4];
        // Pixel at (2, 1) -> virtual (-1918, 1) set to bright green
        let idx = (4 + 2) * 4;
        buf[idx..idx + 4].copy_from_slice(&[0, 255, 0, 255]);

        let (cw, ch, cropped) = crop_rgba_region(
            &buf,
            4,
            2,
            -1920,
            0,
            ScreenRect {
                x: -1918,
                y: 1,
                width: 1,
                height: 1,
            },
        )
        .unwrap();
        assert_eq!((cw, ch), (1, 1));
        assert_eq!(cropped, vec![0, 255, 0, 255]);
    }

    #[test]
    fn drag_normalization_and_pin_zoom_opacity_clamp_cleanly() {
        assert_eq!(
            normalize_drag_rect(500, 400, 300, 150),
            ScreenRect {
                x: 300,
                y: 150,
                width: 200,
                height: 250
            }
        );
        assert!(!is_drag_selection(100, 100, 102, 103, 5));
        assert!(is_drag_selection(100, 100, 106, 100, 5));

        assert!((compute_pin_zoom(4.0, -120.0) - 4.0).abs() < 1e-6);
        assert!((compute_pin_zoom(0.25, 120.0) - 0.25).abs() < 1e-6);
        assert!((compute_pin_opacity(0.20, 120.0) - 0.20).abs() < 1e-6);
        assert!((compute_pin_opacity(1.0, -120.0) - 1.0).abs() < 1e-6);
    }

    proptest! {
        #[test]
        fn normalized_drag_rect_always_has_positive_dimensions(
            x1 in -4000i32..4000i32,
            y1 in -4000i32..4000i32,
            x2 in -4000i32..4000i32,
            y2 in -4000i32..4000i32,
        ) {
            let r = normalize_drag_rect(x1, y1, x2, y2);
            prop_assert!(r.width >= 1 && r.height >= 1);
            prop_assert!(r.x <= x1 && r.x <= x2);
            prop_assert!(r.y <= y1 && r.y <= y2);
        }
    }
}
