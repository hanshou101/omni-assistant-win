use serde::{Deserialize, Serialize};

use crate::core::protocol::ScreenRect;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrWordBox {
    pub text: String,
    pub rect: ScreenRect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLineResult {
    pub text: String,
    pub raw_text: String,
    pub words: Vec<OcrWordBox>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrResultPayload {
    pub text: String,
    pub raw_text: String,
    pub language: String,
    pub lines: Vec<OcrLineResult>,
    pub elapsed_ms: u64,
    pub source_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_temp_path: Option<String>,
    pub image_width: u32,
    pub image_height: u32,
}

/// Returns true when a character belongs to CJK ideographs, Kana, Hangul, or fullwidth CJK punctuation
/// where Windows.Media.Ocr spuriously inserts ASCII spaces between adjacent glyphs.
pub fn is_cjk_or_fullwidth_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F   // CJK Symbols and Punctuation
            | 0x3040..=0x30FF // Hiragana & Katakana
            | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFF01..=0xFF60 // Fullwidth ASCII / Punctuation
            | 0xFFE0..=0xFFEF // Fullwidth symbols
    )
}

/// Normalize a single OCR line returned by `Windows.Media.Ocr`:
/// - Collapses repeated horizontal spaces/tabs to a single space
/// - Removes spurious spaces inserted between adjacent CJK / fullwidth glyphs
///   (e.g. `"你 好 世 界"` -> `"你好世界"`, `"第 1 章 测 试"` -> `"第 1 章测试"` / `"错误： 找不到 文件"` -> `"错误：找不到文件"`)
/// - Preserves spaces between ASCII/Latin words and numbers (`"Hello World 2026"`)
pub fn postprocess_ocr_line(raw: &str) -> String {
    let chars: Vec<char> = raw.trim().chars().collect();
    if chars.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == ' ' || ch == '\t' {
            // Skip consecutive horizontal whitespace
            let mut j = i + 1;
            while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t') {
                j += 1;
            }
            let prev = out.chars().last();
            let next = chars.get(j).copied();
            let drop_space = match (prev, next) {
                (Some(p), Some(n)) => is_cjk_or_fullwidth_char(p) && is_cjk_or_fullwidth_char(n),
                _ => true,
            };
            if !drop_space {
                out.push(' ');
            }
            i = j;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

/// Post-process multi-line OCR text while preserving line structure and removing empty leading/trailing lines.
pub fn postprocess_ocr_text(raw: &str) -> String {
    let processed_lines: Vec<String> = raw
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(postprocess_ocr_line)
        .collect();

    // Trim leading/trailing blank lines while preserving intentional paragraph breaks inside
    let first = processed_lines.iter().position(|l| !l.is_empty());
    let last = processed_lines.iter().rposition(|l| !l.is_empty());
    match (first, last) {
        (Some(s), Some(e)) => processed_lines[s..=e].join("\n"),
        _ => String::new(),
    }
}

/// Select the best available WinRT OCR language tag according to priority:
/// 1. Explicit requested tag (case-insensitive exact or prefix match)
/// 2. Simplified Chinese (`zh-Hans*`, `zh-CN`)
/// 3. Traditional Chinese / generic Chinese (`zh*`)
/// 4. English (`en-US`, then any `en*`)
/// 5. First installed recognizer language
pub fn select_preferred_ocr_language(
    requested: Option<&str>,
    available: &[String],
) -> Option<String> {
    if available.is_empty() {
        return None;
    }

    if let Some(req) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        let req_lower = req.to_ascii_lowercase();
        if let Some(exact) = available
            .iter()
            .find(|t| t.to_ascii_lowercase() == req_lower)
        {
            return Some(exact.clone());
        }
        if let Some(prefix) = available
            .iter()
            .find(|t| t.to_ascii_lowercase().starts_with(&req_lower))
        {
            return Some(prefix.clone());
        }
    }

    let find_matching = |pred: fn(&str) -> bool| -> Option<String> {
        available
            .iter()
            .find(|t| pred(&t.to_ascii_lowercase()))
            .cloned()
    };

    find_matching(|t| t.starts_with("zh-hans") || t == "zh-cn")
        .or_else(|| find_matching(|t| t.starts_with("zh")))
        .or_else(|| find_matching(|t| t == "en-us"))
        .or_else(|| find_matching(|t| t.starts_with("en")))
        .or_else(|| available.first().cloned())
}

/// Convert tightly packed RGBA8 pixels into premultiplied BGRA8 bytes required by
/// `Windows::Graphics::Imaging::SoftwareBitmap` (`BitmapPixelFormat::Bgra8`, `Premultiplied`).
pub fn rgba_to_premultiplied_bgra(rgba: &[u8]) -> Result<Vec<u8>, String> {
    if !rgba.len().is_multiple_of(4) {
        return Err(format!(
            "RGBA buffer length ({}) is not a multiple of 4",
            rgba.len()
        ));
    }
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3] as u16;
        let r = ((px[0] as u16 * a + 127) / 255) as u8;
        let g = ((px[1] as u16 * a + 127) / 255) as u8;
        let b = ((px[2] as u16 * a + 127) / 255) as u8;
        bgra.push(b);
        bgra.push(g);
        bgra.push(r);
        bgra.push(px[3]);
    }
    Ok(bgra)
}

/// Compute safe dimensions when an image exceeds `OcrEngine::MaxImageDimension` (typically 2600px on Win10).
/// Returns `(target_width, target_height, scale_back_factor)`.
pub fn compute_ocr_downscale_dimensions(width: u32, height: u32, max_dim: u32) -> (u32, u32, f64) {
    if width == 0 || height == 0 || max_dim == 0 {
        return (width.max(1), height.max(1), 1.0);
    }
    let largest = width.max(height);
    if largest <= max_dim {
        return (width, height, 1.0);
    }
    let ratio = (max_dim as f64) / (largest as f64);
    let new_w = ((width as f64) * ratio).floor().max(1.0) as u32;
    let new_h = ((height as f64) * ratio).floor().max(1.0) as u32;
    (new_w, new_h, 1.0 / ratio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn postprocess_collapses_cjk_spaces_while_preserving_english_and_numbers() {
        assert_eq!(postprocess_ocr_line("你 好 世 界"), "你好世界");
        assert_eq!(
            postprocess_ocr_line("万 能 助 手  Windows 10  离 线 OCR  测 试"),
            "万能助手 Windows 10 离线 OCR 测试"
        );
        assert_eq!(
            postprocess_ocr_line("错 误 ： 找 不 到 文 件 Cargo.toml"),
            "错误：找不到文件 Cargo.toml"
        );
        assert_eq!(
            postprocess_ocr_text("\n  第 一 行 文 本 \r\n\r\n  Hello   World  \n\n"),
            "第一行文本\n\nHello World"
        );
    }

    #[test]
    fn preferred_language_follows_requested_then_zh_hans_then_en_us() {
        let langs = vec![
            "ja".to_string(),
            "en-US".to_string(),
            "zh-Hans-CN".to_string(),
        ];
        assert_eq!(
            select_preferred_ocr_language(None, &langs).as_deref(),
            Some("zh-Hans-CN")
        );
        assert_eq!(
            select_preferred_ocr_language(Some("ja"), &langs).as_deref(),
            Some("ja")
        );
        let en_only = vec!["fr-FR".to_string(), "en-US".to_string()];
        assert_eq!(
            select_preferred_ocr_language(None, &en_only).as_deref(),
            Some("en-US")
        );
        assert_eq!(select_preferred_ocr_language(None, &[]), None);
    }

    #[test]
    fn premultiplied_bgra_swaps_channels_and_scales_by_alpha() {
        // Pixel 1: opaque red (255, 0, 0, 255) -> BGRA (0, 0, 255, 255)
        // Pixel 2: half-alpha white (255, 255, 255, 128) -> BGRA (128, 128, 128, 128)
        let bgra = rgba_to_premultiplied_bgra(&[255, 0, 0, 255, 255, 255, 255, 128]).unwrap();
        assert_eq!(bgra, vec![0, 0, 255, 255, 128, 128, 128, 128]);
    }

    #[test]
    fn downscale_respects_max_dimension_for_4k_captures() {
        let (w, h, scale_back) = compute_ocr_downscale_dimensions(3840, 2160, 2600);
        assert!(w <= 2600 && h <= 2600);
        assert_eq!(w, 2600);
        assert!((scale_back - (3840.0 / 2600.0)).abs() < 1e-6);

        assert_eq!(
            compute_ocr_downscale_dimensions(1920, 1080, 2600),
            (1920, 1080, 1.0)
        );
    }

    proptest! {
        #[test]
        fn postprocess_never_introduces_consecutive_spaces(input in "[a-zA-Z0-9 \t\u{4e00}-\u{4e20}\n]{0,120}") {
            let out = postprocess_ocr_text(&input);
            prop_assert!(!out.contains("  "));
            prop_assert!(!out.contains('\t'));
        }

        #[test]
        fn downscale_never_exceeds_max_dim(w in 1u32..16384u32, h in 1u32..16384u32, max_dim in 64u32..4096u32) {
            let (nw, nh, back) = compute_ocr_downscale_dimensions(w, h, max_dim);
            prop_assert!(nw >= 1 && nh >= 1);
            prop_assert!(nw <= max_dim && nh <= max_dim);
            prop_assert!(back >= 1.0);
        }
    }
}
