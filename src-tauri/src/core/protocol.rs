use chrono::Utc;
use serde::{Deserialize, Serialize};
use url::Url;

pub const PROTOCOL_VERSION: &str = "1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerSource {
    LongRightClick,
    MiddleClick,
    DoubleTapCtrl,
    SideButton,
    HotkeyClipboard,
    ShellContextMenu,
    Cli,
    AudioHotkey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextKind {
    Text,
    Url,
    Image,
    Files,
    Audio,
    Video,
    Color,
    Window,
    Empty,
}

impl ContextKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ContextKind::Text => "text",
            ContextKind::Url => "url",
            ContextKind::Image => "image",
            ContextKind::Files => "files",
            ContextKind::Audio => "audio",
            ContextKind::Video => "video",
            ContextKind::Color => "color",
            ContextKind::Window => "window",
            ContextKind::Empty => "empty",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSource {
    Clipboard,
    File,
    RegionCapture,
    UiaElement,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageContext {
    pub mime: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_path: Option<String>,
    pub width: u32,
    pub height: u32,
    pub source: ImageSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileCategory {
    Image,
    Pdf,
    Audio,
    Video,
    Text,
    Code,
    Folder,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub is_dir: bool,
    pub category: FileCategory,
}

impl FileEntry {
    pub fn from_path_str(path: &str, is_dir: bool) -> Self {
        let trimmed = path.trim_end_matches(['\\', '/']);
        let name = trimmed
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(path)
            .to_string();

        let ext = if is_dir {
            String::new()
        } else {
            match name.rsplit_once('.') {
                Some((stem, suffix)) if !stem.is_empty() && !suffix.is_empty() => {
                    format!(".{}", suffix.to_ascii_lowercase())
                }
                _ => String::new(),
            }
        };

        let category = classify_file_category(&ext, is_dir);
        Self {
            path: path.to_string(),
            name,
            ext,
            is_dir,
            category,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CursorPos {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForegroundApp {
    pub exe: String,
    pub title: String,
    pub pid: u32,
    pub is_terminal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPayload {
    pub version: String,
    pub captured_at: String,
    pub trigger: TriggerSource,
    pub kind: ContextKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<FileEntry>>,
    pub cursor: CursorPos,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_rect: Option<ScreenRect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground_app: Option<ForegroundApp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_guarded: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guard_reason: Option<String>,
}

impl ContextPayload {
    pub fn empty(trigger: TriggerSource, cursor: CursorPos) -> Self {
        Self {
            version: PROTOCOL_VERSION.to_string(),
            captured_at: Utc::now().to_rfc3339(),
            trigger,
            kind: ContextKind::Empty,
            text: None,
            url: None,
            image: None,
            files: None,
            cursor,
            target_rect: None,
            pixel_hex: None,
            foreground_app: None,
            terminal_guarded: None,
            guard_reason: None,
        }
    }

    pub fn from_text(trigger: TriggerSource, cursor: CursorPos, raw: String) -> Self {
        let mut payload = Self::empty(trigger, cursor);
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return payload;
        }
        if let Some(url) = extract_http_url(trimmed) {
            payload.kind = ContextKind::Url;
            payload.url = Some(url);
            payload.text = Some(trimmed.to_string());
        } else {
            payload.kind = ContextKind::Text;
            payload.text = Some(raw);
        }
        payload
    }

    pub fn from_files(trigger: TriggerSource, cursor: CursorPos, files: Vec<FileEntry>) -> Self {
        let mut payload = Self::empty(trigger, cursor);
        if files.is_empty() {
            return payload;
        }
        payload.kind = ContextKind::Files;
        payload.files = Some(files);
        payload
    }

    pub fn from_image(trigger: TriggerSource, cursor: CursorPos, image: ImageContext) -> Self {
        let mut payload = Self::empty(trigger, cursor);
        payload.kind = ContextKind::Image;
        payload.image = Some(image);
        payload
    }
}

/// Extract a valid http(s) URL when the text itself represents a single URL.
pub fn extract_http_url(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some() => Some(trimmed.to_string()),
        _ => None,
    }
}

pub fn classify_file_category(ext: &str, is_dir: bool) -> FileCategory {
    if is_dir {
        return FileCategory::Folder;
    }
    let normalized = ext.trim_start_matches('.').to_ascii_lowercase();
    match normalized.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "tiff" | "tif"
        | "avif" | "heic" => FileCategory::Image,
        "pdf" => FileCategory::Pdf,
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => FileCategory::Audio,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" => FileCategory::Video,
        "txt" | "md" | "markdown" | "rtf" | "log" | "csv" | "tsv" | "org" => FileCategory::Text,
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "java" | "c" | "cc"
        | "cpp" | "h" | "hpp" | "cs" | "rb" | "php" | "swift" | "kt" | "sh" | "ps1" | "bat"
        | "cmd" | "json" | "yaml" | "yml" | "toml" | "xml" | "html" | "css" | "scss" | "sql" => {
            FileCategory::Code
        }
        _ => FileCategory::Other,
    }
}

pub fn format_rgb_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Pure-Rust Windows CF_DIB / BITMAPINFOHEADER decoder (24bpp & 32bpp BI_RGB / BI_BITFIELDS)
/// returning `(width, height, rgba_bytes)`.
pub fn decode_dib_to_rgba(dib: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if dib.len() < 40 {
        return Err("DIB buffer smaller than BITMAPINFOHEADER (40 bytes)".to_string());
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().unwrap()) as usize;
    if header_size < 40 || header_size > dib.len() {
        return Err(format!("invalid DIB header size: {header_size}"));
    }
    let width_i32 = i32::from_le_bytes(dib[4..8].try_into().unwrap());
    let height_i32 = i32::from_le_bytes(dib[8..12].try_into().unwrap());
    let bpp = u16::from_le_bytes(dib[14..16].try_into().unwrap());
    let compression = u32::from_le_bytes(dib[16..20].try_into().unwrap());

    if width_i32 <= 0 || height_i32 == 0 {
        return Err(format!("invalid DIB dimensions: {width_i32}x{height_i32}"));
    }
    let width = width_i32 as u32;
    let top_down = height_i32 < 0;
    let height = height_i32.unsigned_abs();

    // Guard against absurd allocations (> 16K x 16K)
    if width > 16_384 || height > 16_384 {
        return Err(format!(
            "DIB dimensions exceed safe limit: {width}x{height}"
        ));
    }

    // BI_RGB = 0, BI_BITFIELDS = 3
    if compression != 0 && compression != 3 {
        return Err(format!("unsupported DIB compression: {compression}"));
    }
    if bpp != 24 && bpp != 32 {
        return Err(format!("unsupported DIB bit depth: {bpp}"));
    }

    let extra_masks = if compression == 3 && header_size == 40 {
        12usize
    } else {
        0usize
    };
    let pixel_offset = header_size + extra_masks;
    let bytes_per_pixel = (bpp / 8) as usize;
    let stride = (width as usize * bytes_per_pixel).div_ceil(4) * 4;
    let needed = pixel_offset
        .checked_add(
            stride
                .checked_mul(height as usize)
                .ok_or("DIB size overflow")?,
        )
        .ok_or("DIB offset overflow")?;

    if dib.len() < needed {
        return Err(format!(
            "truncated DIB pixel buffer: have {} bytes, need {}",
            dib.len(),
            needed
        ));
    }

    let pixels = &dib[pixel_offset..];
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for row in 0..height as usize {
        let src_row = if top_down {
            row
        } else {
            (height as usize) - 1 - row
        };
        let src_line = &pixels[src_row * stride..(src_row + 1) * stride];
        let dst_line = &mut rgba[row * (width as usize) * 4..(row + 1) * (width as usize) * 4];
        for col in 0..width as usize {
            let s = col * bytes_per_pixel;
            let d = col * 4;
            // Windows DIB stores BGR(A)
            dst_line[d] = src_line[s + 2];
            dst_line[d + 1] = src_line[s + 1];
            dst_line[d + 2] = src_line[s];
            dst_line[d + 3] = if bpp == 32 {
                // Many Win32 screenshot DIBs put 0 in the alpha channel; treat all-zero alpha cleanly later.
                src_line[s + 3]
            } else {
                255
            };
        }
    }

    // If 32bpp DIB had alpha == 0 for every single pixel (classic GDI BitBlt behavior), make opaque.
    if bpp == 32 && rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }

    Ok((width, height, rgba))
}

pub fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("png header error: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("png write error: {e}"))?;
    }
    Ok(buf)
}

/// Pure-Rust encoder producing a standard Windows 32bpp bottom-up `CF_DIB` (`BITMAPINFOHEADER` + BGRA pixels)
/// suitable for `SetClipboardData(CF_DIB, ...)`.
pub fn encode_rgba_to_dib(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("cannot encode empty image to DIB".into());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "DIB dimensions overflow".to_string())?;
    if rgba.len() < expected {
        return Err(format!(
            "RGBA buffer too small for {width}x{height}: {} < {expected}",
            rgba.len()
        ));
    }

    let image_size = expected as u32;
    let mut dib = vec![0u8; 40 + expected];
    // BITMAPINFOHEADER (40 bytes)
    dib[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
    dib[4..8].copy_from_slice(&(width as i32).to_le_bytes()); // biWidth
    dib[8..12].copy_from_slice(&(height as i32).to_le_bytes()); // biHeight (>0 = bottom-up)
    dib[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib[14..16].copy_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib[16..20].copy_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    dib[20..24].copy_from_slice(&image_size.to_le_bytes()); // biSizeImage

    let row_bytes = (width as usize) * 4;
    for row in 0..height as usize {
        let src_row = (height as usize) - 1 - row;
        let src_line = &rgba[src_row * row_bytes..(src_row + 1) * row_bytes];
        let dst_line = &mut dib[40 + row * row_bytes..40 + (row + 1) * row_bytes];
        for col in 0..width as usize {
            let s = col * 4;
            dst_line[s] = src_line[s + 2]; // B
            dst_line[s + 1] = src_line[s + 1]; // G
            dst_line[s + 2] = src_line[s]; // R
            dst_line[s + 3] = src_line[s + 3]; // A
        }
    }

    Ok(dib)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn context_payload_matches_protocol_camel_case_schema() {
        let mut payload = ContextPayload::from_text(
            TriggerSource::LongRightClick,
            CursorPos { x: 1200, y: 640 },
            "https://example.com/a?b=1".into(),
        );
        payload.target_rect = Some(ScreenRect {
            x: 900,
            y: 400,
            width: 600,
            height: 420,
        });
        payload.pixel_hex = Some(format_rgb_hex(0x2F, 0x81, 0xF7));
        payload.foreground_app = Some(ForegroundApp {
            exe: "chrome.exe".into(),
            title: "Example".into(),
            pid: 12345,
            is_terminal: false,
        });

        let json = serde_json::to_value(&payload).unwrap();
        assert_eq!(json["version"], "1.0");
        assert_eq!(json["trigger"], "long_right_click");
        assert_eq!(json["kind"], "url");
        assert_eq!(json["url"], "https://example.com/a?b=1");
        assert_eq!(json["pixelHex"], "#2F81F7");
        assert_eq!(json["targetRect"]["width"], 600);
        assert_eq!(json["foregroundApp"]["isTerminal"], false);
        assert!(json.get("capturedAt").is_some());

        let roundtrip: ContextPayload = serde_json::from_value(json).unwrap();
        assert_eq!(roundtrip, payload);
    }

    #[test]
    fn file_entry_classifies_windows_and_posix_paths() {
        let img = FileEntry::from_path_str(r"C:\Users\demo\Desktop\Shot.PNG", false);
        assert_eq!(img.name, "Shot.PNG");
        assert_eq!(img.ext, ".png");
        assert_eq!(img.category, FileCategory::Image);

        let dir = FileEntry::from_path_str(r"D:\Workspace\Project\", true);
        assert_eq!(dir.name, "Project");
        assert_eq!(dir.ext, "");
        assert_eq!(dir.category, FileCategory::Folder);

        let pdf = FileEntry::from_path_str("/tmp/report.pdf", false);
        assert_eq!(pdf.category, FileCategory::Pdf);

        let code = FileEntry::from_path_str(r"C:\src\main.rs", false);
        assert_eq!(code.category, FileCategory::Code);
    }

    #[test]
    fn extract_http_url_rejects_non_urls_and_multiline_text() {
        assert_eq!(
            extract_http_url("https://www.google.com/search?udm=50&q=rust"),
            Some("https://www.google.com/search?udm=50&q=rust".to_string())
        );
        assert_eq!(extract_http_url("hello https://example.com"), None);
        assert_eq!(extract_http_url("file:///C:/test.txt"), None);
        assert_eq!(extract_http_url("javascript:alert(1)"), None);
    }

    #[test]
    fn dib_decoder_and_png_encoder_roundtrip() {
        // 2x1 32bpp bottom-up DIB with BGR0 pixels: Red (0,0,255,0) and Blue (255,0,0,0)
        let mut dib = vec![0u8; 40 + 8];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
        dib[4..8].copy_from_slice(&2i32.to_le_bytes()); // width = 2
        dib[8..12].copy_from_slice(&1i32.to_le_bytes()); // height = 1
        dib[12..14].copy_from_slice(&1u16.to_le_bytes()); // planes = 1
        dib[14..16].copy_from_slice(&32u16.to_le_bytes()); // bpp = 32
        dib[16..20].copy_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dib[40..44].copy_from_slice(&[0, 0, 255, 0]);
        dib[44..48].copy_from_slice(&[255, 0, 0, 0]);

        let (w, h, rgba) = decode_dib_to_rgba(&dib).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, vec![255, 0, 0, 255, 0, 0, 255, 255]);

        let png_bytes = encode_rgba_to_png(w, h, &rgba).unwrap();
        assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");

        let re_dib = encode_rgba_to_dib(w, h, &rgba).unwrap();
        let (rw, rh, re_rgba) = decode_dib_to_rgba(&re_dib).unwrap();
        assert_eq!((rw, rh), (2, 1));
        assert_eq!(re_rgba, rgba);
    }

    proptest! {
        #[test]
        fn format_rgb_hex_always_valid_seven_chars(r in any::<u8>(), g in any::<u8>(), b in any::<u8>()) {
            let hex = format_rgb_hex(r, g, b);
            prop_assert_eq!(hex.len(), 7);
            prop_assert!(hex.starts_with('#'));
            prop_assert!(hex[1..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));
        }

        #[test]
        fn context_payload_json_roundtrip_arbitrary_text(
            text in ".{0,200}",
            x in -5000i32..5000i32,
            y in -5000i32..5000i32,
        ) {
            let payload = ContextPayload::from_text(TriggerSource::HotkeyClipboard, CursorPos { x, y }, text);
            let encoded = serde_json::to_string(&payload).unwrap();
            let decoded: ContextPayload = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, payload);
        }
    }
}
