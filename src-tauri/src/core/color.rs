use serde::{Deserialize, Serialize};

use crate::core::protocol::{format_rgb_hex, ScreenRect};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampledColor {
    pub hex: String,
    pub rgb: [u8; 3],
    pub rgb_css: String,
    pub hsl_css: String,
    pub contrast_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PixelMagnifierPatch {
    pub center_x: i32,
    pub center_y: i32,
    pub grid_size: usize,
    pub pixels_hex: Vec<String>,
    pub center_color: SampledColor,
}

pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let rf = (r as f64) / 255.0;
    let gf = (g as f64) / 255.0;
    let bf = (b as f64) / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    let l = (max + min) / 2.0;
    let s = if delta == 0.0 {
        0.0
    } else {
        delta / (1.0 - (2.0 * l - 1.0).abs())
    };

    let h = if delta == 0.0 {
        0.0
    } else if (max - rf).abs() < f64::EPSILON {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max - gf).abs() < f64::EPSILON {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };

    (
        (h.round() as u16) % 360,
        (s * 100.0).round().clamp(0.0, 100.0) as u8,
        (l * 100.0).round().clamp(0.0, 100.0) as u8,
    )
}

pub fn color_from_rgb(r: u8, g: u8, b: u8) -> SampledColor {
    let hex = format_rgb_hex(r, g, b);
    let (h, s, l) = rgb_to_hsl(r, g, b);
    // Relative perceived brightness for readable overlay text
    let yiq = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
    let contrast_hex = if yiq >= 145 { "#0F172A" } else { "#F8FAFC" }.to_string();

    SampledColor {
        hex,
        rgb: [r, g, b],
        rgb_css: format!("rgb({r}, {g}, {b})"),
        hsl_css: format!("hsl({h}, {s}%, {l}%)"),
        contrast_hex,
    }
}

/// Extract a `(2*radius + 1) x (2*radius + 1)` pixel grid around virtual screen coordinates `(x, y)`
/// for the Eyedropper magnifier loupe. Clamps cleanly at virtual screen borders.
pub fn extract_pixel_patch(
    full_rgba: &[u8],
    bounds: ScreenRect,
    x: i32,
    y: i32,
    radius: usize,
) -> Result<PixelMagnifierPatch, String> {
    if bounds.width <= 0 || bounds.height <= 0 {
        return Err("empty screen buffer".into());
    }
    let full_width = bounds.width as u32;
    let full_height = bounds.height as u32;
    let virtual_origin_x = bounds.x;
    let virtual_origin_y = bounds.y;
    let expected = (full_width as usize) * (full_height as usize) * 4;
    if full_rgba.len() < expected {
        return Err("truncated screen buffer".into());
    }

    let grid_size = radius * 2 + 1;
    let mut pixels_hex = Vec::with_capacity(grid_size * grid_size);
    let max_x = (full_width as i32) - 1;
    let max_y = (full_height as i32) - 1;

    let sample_at = |vx: i32, vy: i32| -> [u8; 3] {
        let rx = (vx - virtual_origin_x).clamp(0, max_x) as usize;
        let ry = (vy - virtual_origin_y).clamp(0, max_y) as usize;
        let idx = (ry * (full_width as usize) + rx) * 4;
        [full_rgba[idx], full_rgba[idx + 1], full_rgba[idx + 2]]
    };

    let r_i32 = radius as i32;
    for dy in -r_i32..=r_i32 {
        for dx in -r_i32..=r_i32 {
            let [r, g, b] = sample_at(x + dx, y + dy);
            pixels_hex.push(format_rgb_hex(r, g, b));
        }
    }

    let [cr, cg, cb] = sample_at(x, y);
    Ok(PixelMagnifierPatch {
        center_x: x,
        center_y: y,
        grid_size,
        pixels_hex,
        center_color: color_from_rgb(cr, cg, cb),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn color_from_rgb_computes_hex_rgb_hsl_and_contrast() {
        let blue = color_from_rgb(0x2F, 0x81, 0xF7);
        assert_eq!(blue.hex, "#2F81F7");
        assert_eq!(blue.rgb_css, "rgb(47, 129, 247)");
        assert_eq!(blue.hsl_css, "hsl(215, 93%, 58%)");
        assert_eq!(blue.contrast_hex, "#F8FAFC");

        let white = color_from_rgb(255, 255, 255);
        assert_eq!(white.contrast_hex, "#0F172A");
    }

    #[test]
    fn pixel_patch_extracts_11x11_grid_and_clamps_edges() {
        let mut rgba = vec![0u8; 4 * 4 * 4];
        // (1, 1) -> red
        rgba[(4 + 1) * 4..(4 + 1) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        let patch = extract_pixel_patch(
            &rgba,
            ScreenRect {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
            },
            1,
            1,
            5,
        )
        .unwrap();
        assert_eq!(patch.grid_size, 11);
        assert_eq!(patch.pixels_hex.len(), 121);
        assert_eq!(patch.center_color.hex, "#FF0000");
        assert_eq!(patch.pixels_hex[60], "#FF0000"); // center of 11x11 = index 60
    }

    proptest! {
        #[test]
        fn rgb_to_hsl_ranges_are_always_valid(r in any::<u8>(), g in any::<u8>(), b in any::<u8>()) {
            let (h, s, l) = rgb_to_hsl(r, g, b);
            prop_assert!(h < 360);
            prop_assert!(s <= 100);
            prop_assert!(l <= 100);
        }
    }
}
