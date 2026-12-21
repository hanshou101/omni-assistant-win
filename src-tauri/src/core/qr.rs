use std::collections::HashSet;
use std::time::Instant;

use image::GrayImage;
use serde::{Deserialize, Serialize};

use crate::core::protocol::{extract_http_url, CursorPos};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrCodeMatch {
    pub content: String,
    pub is_url: bool,
    pub version: usize,
    pub ecc_level: u16,
    pub bounds: [CursorPos; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrScanResult {
    pub codes: Vec<QrCodeMatch>,
    pub elapsed_ms: u64,
    pub source_label: String,
    pub image_width: u32,
    pub image_height: u32,
}

fn scan_gray_image(gray: &GrayImage) -> Vec<QrCodeMatch> {
    let mut prepared = rqrr::PreparedImage::prepare(gray.clone());
    let grids = prepared.detect_grids();
    let mut seen = HashSet::new();
    let mut matches = Vec::new();

    for grid in grids {
        if let Ok((meta, content)) = grid.decode() {
            let trimmed = content.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !seen.insert(content.clone()) {
                continue;
            }
            let bounds = [
                CursorPos {
                    x: grid.bounds[0].x,
                    y: grid.bounds[0].y,
                },
                CursorPos {
                    x: grid.bounds[1].x,
                    y: grid.bounds[1].y,
                },
                CursorPos {
                    x: grid.bounds[2].x,
                    y: grid.bounds[2].y,
                },
                CursorPos {
                    x: grid.bounds[3].x,
                    y: grid.bounds[3].y,
                },
            ];
            let is_url = extract_http_url(trimmed).is_some();
            matches.push(QrCodeMatch {
                content,
                is_url,
                version: meta.version.0,
                ecc_level: meta.ecc_level,
                bounds,
            });
        }
    }
    matches
}

fn invert_gray(gray: &GrayImage) -> GrayImage {
    let mut inverted = gray.clone();
    for px in inverted.pixels_mut() {
        px.0[0] = 255u8.saturating_sub(px.0[0]);
    }
    inverted
}

/// Decode all QR codes from raw RGBA8 pixels (supports multi-QR and dark-mode inverted QR fallback).
pub fn decode_qr_from_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    source_label: &str,
) -> Result<QrScanResult, String> {
    let started = Instant::now();
    let img = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| format!("无效 RGBA 像素缓冲 ({width}x{height})"))?;
    let gray = image::DynamicImage::ImageRgba8(img).to_luma8();

    let mut codes = scan_gray_image(&gray);
    if codes.is_empty() {
        // Fallback for dark-mode / white-on-black QR codes
        let inv = invert_gray(&gray);
        codes = scan_gray_image(&inv);
    }

    Ok(QrScanResult {
        codes,
        elapsed_ms: started.elapsed().as_millis() as u64,
        source_label: source_label.to_string(),
        image_width: width,
        image_height: height,
    })
}

/// Decode all QR codes from encoded image bytes (PNG / JPG / WebP / BMP / GIF).
pub fn decode_qr_from_image_bytes(
    bytes: &[u8],
    source_label: &str,
) -> Result<QrScanResult, String> {
    let started = Instant::now();
    let dyn_img =
        image::load_from_memory(bytes).map_err(|e| format!("无法解码图像以识别二维码: {e}"))?;
    let width = dyn_img.width();
    let height = dyn_img.height();
    let gray = dyn_img.to_luma8();

    let mut codes = scan_gray_image(&gray);
    if codes.is_empty() {
        let inv = invert_gray(&gray);
        codes = scan_gray_image(&inv);
    }

    Ok(QrScanResult {
        codes,
        elapsed_ms: started.elapsed().as_millis() as u64,
        source_label: source_label.to_string(),
        image_width: width,
        image_height: height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, RgbImage};
    use qrcode::QrCode;

    fn render_qr_luma(payload: &str, scale: u32, dark: u8, light: u8) -> GrayImage {
        let code = QrCode::new(payload.as_bytes()).unwrap();
        let quiet = 4u32;
        let side = code.width() as u32;
        let img_side = (side + quiet * 2) * scale;
        let mut img = GrayImage::from_pixel(img_side, img_side, Luma([light]));
        for y in 0..side {
            for x in 0..side {
                let is_dark = code[(x as usize, y as usize)] == qrcode::Color::Dark;
                let color = if is_dark { dark } else { light };
                for dy in 0..scale {
                    for dx in 0..scale {
                        img.put_pixel(
                            (x + quiet) * scale + dx,
                            (y + quiet) * scale + dy,
                            Luma([color]),
                        );
                    }
                }
            }
        }
        img
    }

    #[test]
    fn decodes_single_url_qr_and_inverted_dark_mode_qr() {
        let qr = render_qr_luma("https://www.google.com/search?udm=50&q=rust", 6, 0, 255);
        let rgba = image::DynamicImage::ImageLuma8(qr).to_rgba8();
        let res = decode_qr_from_rgba(rgba.width(), rgba.height(), rgba.as_raw(), "test").unwrap();
        assert_eq!(res.codes.len(), 1);
        assert_eq!(
            res.codes[0].content,
            "https://www.google.com/search?udm=50&q=rust"
        );
        assert!(res.codes[0].is_url);

        // Dark-mode inverted QR (white modules on black background)
        let dark_qr = render_qr_luma("OmniAssistant-Offline-QR", 6, 255, 0);
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageLuma8(dark_qr)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let res_dark = decode_qr_from_image_bytes(&png_bytes, "dark-png").unwrap();
        assert_eq!(res_dark.codes.len(), 1);
        assert_eq!(res_dark.codes[0].content, "OmniAssistant-Offline-QR");
        assert!(!res_dark.codes[0].is_url);
    }

    #[test]
    fn decodes_multiple_qr_codes_on_single_canvas() {
        let q1 = render_qr_luma("https://example.com/first", 5, 0, 255);
        let q2 = render_qr_luma("第二枚二维码内容", 5, 0, 255);
        let w = q1.width() + q2.width() + 40;
        let h = q1.height().max(q2.height()) + 40;
        let mut canvas = RgbImage::from_pixel(w, h, image::Rgb([255, 255, 255]));

        for (x, y, px) in q1.enumerate_pixels() {
            canvas.put_pixel(x + 10, y + 20, image::Rgb([px.0[0], px.0[0], px.0[0]]));
        }
        let offset_x = q1.width() + 30;
        for (x, y, px) in q2.enumerate_pixels() {
            canvas.put_pixel(
                x + offset_x,
                y + 20,
                image::Rgb([px.0[0], px.0[0], px.0[0]]),
            );
        }

        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgb8(canvas)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .unwrap();

        let res = decode_qr_from_image_bytes(&png_bytes, "multi-qr").unwrap();
        assert_eq!(res.codes.len(), 2);
        let contents: HashSet<&str> = res.codes.iter().map(|c| c.content.as_str()).collect();
        assert!(contents.contains("https://example.com/first"));
        assert!(contents.contains("第二枚二维码内容"));
    }
}
