use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ImageEncoder, ImageFormat};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageProcessOp {
    CompressLossless,
    CompressLossy,
    ConvertWebp,
    ToDataUriBase64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageProcessResult {
    pub op: ImageProcessOp,
    pub source_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    pub original_bytes: usize,
    pub output_bytes: usize,
    pub savings_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_uri: Option<String>,
    pub width: u32,
    pub height: u32,
    pub mime: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfQuickInfo {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub pdf_version: String,
    pub page_count_estimate: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub text_preview: String,
    pub can_send_to_vlm: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaQuickInfo {
    pub path: String,
    pub file_name: String,
    pub ext: String,
    /// `"audio"` or `"video"`
    pub media_kind: String,
    pub mime: String,
    pub size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate_hz: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<u16>,
    pub container_summary: String,
    pub transcribe_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MultimodalFileInspect {
    Image {
        path: String,
        #[serde(rename = "fileName")]
        file_name: String,
        #[serde(rename = "sizeBytes")]
        size_bytes: u64,
        width: u32,
        height: u32,
        mime: String,
        #[serde(rename = "previewDataUrl")]
        preview_data_url: String,
    },
    Pdf(PdfQuickInfo),
    Media(MediaQuickInfo),
    Unsupported {
        path: String,
        #[serde(rename = "fileName")]
        file_name: String,
        #[serde(rename = "sizeBytes")]
        size_bytes: u64,
        message: String,
    },
}

pub fn mime_from_extension(ext: &str) -> &'static str {
    match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "pdf" => "application/pdf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "opus" => "audio/opus",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        _ => "application/octet-stream",
    }
}

/// Choose a collision-free output path next to `source` without ever overwriting existing files.
pub fn unique_sibling_path(source: &Path, suffix: &str, new_ext: &str) -> PathBuf {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("output");
    let clean_ext = new_ext.trim_start_matches('.');

    let candidate = parent.join(format!("{stem}{suffix}.{clean_ext}"));
    if !candidate.exists() {
        return candidate;
    }
    for n in 1..1000 {
        let next = parent.join(format!("{stem}{suffix}-{n}.{clean_ext}"));
        if !next.exists() {
            return next;
        }
    }
    parent.join(format!("{stem}{suffix}-copy.{clean_ext}"))
}

/// Process a local image file (`.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.gif`):
/// - `CompressLossless`: PNG Best + Adaptive filter optimization (non-destructive `<stem>.min.png`)
/// - `CompressLossy`: JPEG quality re-encode (default quality 82, `<stem>.q82.jpg`)
/// - `ConvertWebp`: Pure-Rust WebP encoding (`<stem>.webp`)
/// - `ToDataUriBase64`: Builds `data:<mime>;base64,...` ready to copy to clipboard
pub fn process_image_file(
    source_path: &Path,
    op: ImageProcessOp,
    quality: Option<u8>,
) -> Result<ImageProcessResult, String> {
    let raw_bytes = fs::read(source_path)
        .map_err(|e| format!("读取图片文件失败 ({}): {e}", source_path.display()))?;
    let original_bytes = raw_bytes.len();
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    let img = image::load_from_memory(&raw_bytes)
        .map_err(|e| format!("无法解析图片 ({}): {e}", source_path.display()))?;
    let width = img.width();
    let height = img.height();

    match op {
        ImageProcessOp::ToDataUriBase64 => {
            let mime = mime_from_extension(&ext);
            let encoded = BASE64_STANDARD.encode(&raw_bytes);
            let data_uri = format!("data:{mime};base64,{encoded}");
            let out_len = data_uri.len();
            Ok(ImageProcessResult {
                op,
                source_path: source_path.to_string_lossy().into_owned(),
                output_path: None,
                original_bytes,
                output_bytes: out_len,
                savings_percent: 0.0,
                data_uri: Some(data_uri),
                width,
                height,
                mime: mime.to_string(),
                message: format!(
                    "已生成 Data URI Base64（{width}×{height}，{} 字符）",
                    out_len
                ),
            })
        }
        ImageProcessOp::CompressLossless => {
            let rgba = img.to_rgba8();
            let mut out_bytes = Vec::new();
            let encoder = PngEncoder::new_with_quality(
                &mut out_bytes,
                CompressionType::Best,
                FilterType::Adaptive,
            );
            encoder
                .write_image(
                    rgba.as_raw(),
                    width,
                    height,
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(|e| format!("无损 PNG 压缩失败: {e}"))?;

            let out_path = unique_sibling_path(source_path, ".min", "png");
            fs::write(&out_path, &out_bytes)
                .map_err(|e| format!("写出压缩文件失败 ({}): {e}", out_path.display()))?;
            let savings = calc_savings_percent(original_bytes, out_bytes.len());
            Ok(ImageProcessResult {
                op,
                source_path: source_path.to_string_lossy().into_owned(),
                output_path: Some(out_path.to_string_lossy().into_owned()),
                original_bytes,
                output_bytes: out_bytes.len(),
                savings_percent: savings,
                data_uri: None,
                width,
                height,
                mime: "image/png".to_string(),
                message: format!(
                    "无损压缩完成: {} → {} ({:+.1}%) → {}",
                    format_bytes(original_bytes),
                    format_bytes(out_bytes.len()),
                    -savings,
                    out_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("output.png")
                ),
            })
        }
        ImageProcessOp::CompressLossy => {
            let q = quality.unwrap_or(82).clamp(20, 98);
            let rgb = img.to_rgb8();
            let mut out_bytes = Vec::new();
            let mut encoder = JpegEncoder::new_with_quality(&mut out_bytes, q);
            encoder
                .encode(rgb.as_raw(), width, height, image::ExtendedColorType::Rgb8)
                .map_err(|e| format!("有损 JPEG 压缩失败: {e}"))?;

            let out_path = unique_sibling_path(source_path, &format!(".q{q}"), "jpg");
            fs::write(&out_path, &out_bytes)
                .map_err(|e| format!("写出 JPEG 文件失败 ({}): {e}", out_path.display()))?;
            let savings = calc_savings_percent(original_bytes, out_bytes.len());
            Ok(ImageProcessResult {
                op,
                source_path: source_path.to_string_lossy().into_owned(),
                output_path: Some(out_path.to_string_lossy().into_owned()),
                original_bytes,
                output_bytes: out_bytes.len(),
                savings_percent: savings,
                data_uri: None,
                width,
                height,
                mime: "image/jpeg".to_string(),
                message: format!(
                    "有损压缩 (Q={q}) 完成: {} → {} ({:+.1}%) → {}",
                    format_bytes(original_bytes),
                    format_bytes(out_bytes.len()),
                    -savings,
                    out_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("output.jpg")
                ),
            })
        }
        ImageProcessOp::ConvertWebp => {
            let mut out_bytes = Vec::new();
            img.write_to(&mut Cursor::new(&mut out_bytes), ImageFormat::WebP)
                .map_err(|e| format!("转换 WebP 失败: {e}"))?;

            let out_path = unique_sibling_path(source_path, "", "webp");
            fs::write(&out_path, &out_bytes)
                .map_err(|e| format!("写出 WebP 文件失败 ({}): {e}", out_path.display()))?;
            let savings = calc_savings_percent(original_bytes, out_bytes.len());
            Ok(ImageProcessResult {
                op,
                source_path: source_path.to_string_lossy().into_owned(),
                output_path: Some(out_path.to_string_lossy().into_owned()),
                original_bytes,
                output_bytes: out_bytes.len(),
                savings_percent: savings,
                data_uri: None,
                width,
                height,
                mime: "image/webp".to_string(),
                message: format!(
                    "已转为 WebP: {} → {} ({:+.1}%) → {}",
                    format_bytes(original_bytes),
                    format_bytes(out_bytes.len()),
                    -savings,
                    out_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("output.webp")
                ),
            })
        }
    }
}

/// Inspect any supported multimodal file (Image / PDF / Audio / Video) into structured quick-view metadata.
pub fn inspect_multimodal_file(path: &Path) -> Result<MultimodalFileInspect, String> {
    let meta = fs::metadata(path).map_err(|e| format!("无法访问文件 ({}): {e}", path.display()))?;
    let size_bytes = meta.len();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" => {
            let bytes = fs::read(path).map_err(|e| format!("读取图片失败: {e}"))?;
            let img = image::load_from_memory(&bytes).map_err(|e| format!("解析图片失败: {e}"))?;
            let (width, height) = (img.width(), img.height());
            // Build lightweight thumbnail data URL for instant UI preview
            let thumb = if width > 640 || height > 480 {
                img.thumbnail(640, 480)
            } else {
                img
            };
            let mut png_buf = Vec::new();
            thumb
                .write_to(&mut Cursor::new(&mut png_buf), ImageFormat::Png)
                .map_err(|e| format!("生成缩略图失败: {e}"))?;
            let preview_data_url =
                format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&png_buf));
            Ok(MultimodalFileInspect::Image {
                path: path.to_string_lossy().into_owned(),
                file_name,
                size_bytes,
                width,
                height,
                mime: mime_from_extension(&ext).to_string(),
                preview_data_url,
            })
        }
        "pdf" => Ok(MultimodalFileInspect::Pdf(inspect_pdf_file(path)?)),
        "mp3" | "wav" | "m4a" | "flac" | "ogg" | "opus" | "mp4" | "mkv" | "mov" | "avi"
        | "webm" | "m4v" => Ok(MultimodalFileInspect::Media(inspect_media_file(path)?)),
        _ => Ok(MultimodalFileInspect::Unsupported {
            path: path.to_string_lossy().into_owned(),
            file_name,
            size_bytes,
            message: format!(
                "文件类型 .{ext} 暂未绑定专属多模态处理器，可直接归档到 Obsidian Vault 或复制路径"
            ),
        }),
    }
}

/// Pure-Rust PDF quick inspector: verifies `%PDF-` header, extracts version, estimates page count,
/// parses Info dictionary `/Title` & `/Author`, and extracts readable uncompressed text preview.
pub fn inspect_pdf_file(path: &Path) -> Result<PdfQuickInfo, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取 PDF 失败 ({}): {e}", path.display()))?;
    let size_bytes = bytes.len() as u64;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.pdf")
        .to_string();

    if !bytes.starts_with(b"%PDF-") {
        return Err("文件头不是合法的 %PDF- 文档".into());
    }

    let header_slice = &bytes[..bytes.len().min(16)];
    let header_str = String::from_utf8_lossy(header_slice);
    let pdf_version = header_str
        .strip_prefix("%PDF-")
        .and_then(|s| s.lines().next())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "1.x".to_string());

    // Scan ASCII-safe latin1 representation for lightweight structural metadata
    let latin1: String = bytes.iter().map(|&b| b as char).collect();
    let page_count_estimate = count_pdf_pages(&latin1);
    let title = extract_pdf_info_field(&latin1, "/Title");
    let author = extract_pdf_info_field(&latin1, "/Author");
    let text_preview = extract_pdf_plain_text_preview(&latin1, 600);

    // Gemini inlineData handles PDFs directly up to 20 MiB; larger PDFs still show metadata summary
    let can_send_to_vlm = size_bytes <= 20 * 1024 * 1024;

    Ok(PdfQuickInfo {
        path: path.to_string_lossy().into_owned(),
        file_name,
        size_bytes,
        pdf_version,
        page_count_estimate,
        title,
        author,
        text_preview,
        can_send_to_vlm,
    })
}

fn count_pdf_pages(latin1: &str) -> usize {
    // Match `/Type /Page` or `/Type/Page` while excluding `/Type /Pages`
    let mut count = 0usize;
    let mut rest = latin1;
    while let Some(pos) = rest.find("/Type") {
        let after = &rest[pos + 5..];
        let trimmed = after.trim_start_matches([' ', '\t', '\r', '\n']);
        if let Some(after_page) = trimmed.strip_prefix("/Page") {
            let next_char = after_page.chars().next();
            if !matches!(
                next_char,
                Some('s') | Some('S') | Some('a'..='z') | Some('A'..='Z')
            ) {
                count += 1;
            }
        }
        rest = &rest[pos + 5..];
    }
    count
}

fn extract_pdf_info_field(latin1: &str, key: &str) -> Option<String> {
    let pos = latin1.find(key)?;
    let after = latin1[pos + key.len()..].trim_start();
    if !after.starts_with('(') {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    let mut depth = 0i32;
    for ch in after.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '(' => {
                if depth > 0 {
                    out.push(ch);
                }
                depth += 1;
            }
            ')' => {
                depth -= 1;
                if depth <= 0 {
                    break;
                }
                out.push(ch);
            }
            _ if depth > 0 => out.push(ch),
            _ => {}
        }
        if out.len() >= 200 {
            break;
        }
    }
    let cleaned = out.trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn extract_pdf_plain_text_preview(latin1: &str, max_chars: usize) -> String {
    // Extract literal strings preceding `Tj` operators in uncompressed content streams
    let mut snippets = Vec::new();
    let mut total_chars = 0usize;
    let bytes = latin1.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && total_chars < max_chars {
        if bytes[i] == b'(' {
            let start = i + 1;
            let mut j = start;
            let mut escaped = false;
            while j < bytes.len() {
                if escaped {
                    escaped = false;
                } else if bytes[j] == b'\\' {
                    escaped = true;
                } else if bytes[j] == b')' {
                    break;
                }
                j += 1;
            }
            if j < bytes.len() {
                let tail = &latin1[j + 1..latin1.len().min(j + 8)];
                if tail.trim_start().starts_with("Tj") {
                    let piece: String = latin1[start..j]
                        .chars()
                        .filter(|c| !c.is_control() || *c == ' ')
                        .collect();
                    let trimmed = piece.trim();
                    if !trimmed.is_empty() {
                        total_chars += trimmed.chars().count();
                        snippets.push(trimmed.to_string());
                    }
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    if snippets.is_empty() {
        "（正文为压缩流或扫描件，可直接点击「发送 PDF 给 VLM 解析」由多模态模型阅读全文）".into()
    } else {
        snippets.join(" ")
    }
}

/// Pure-Rust audio/video container quick inspector (WAV RIFF, MP4/M4A `mvhd`, MP3 ID3/frame).
pub fn inspect_media_file(path: &Path) -> Result<MediaQuickInfo, String> {
    let meta =
        fs::metadata(path).map_err(|e| format!("无法读取音视频文件 ({}): {e}", path.display()))?;
    let size_bytes = meta.len();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("media")
        .to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = mime_from_extension(&ext).to_string();
    let media_kind = match ext.as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" => "video".to_string(),
        _ => "audio".to_string(),
    };

    // Read up to 256 KiB header chunk for container parsing without loading gigabyte videos into RAM
    let header_bytes = read_prefix_bytes(path, 256 * 1024)?;

    let mut duration_secs = None;
    let mut sample_rate_hz = None;
    let mut channels = None;
    let mut container_summary = format!(
        "{} · {}",
        ext.to_ascii_uppercase(),
        format_bytes(size_bytes as usize)
    );

    if ext == "wav" {
        if let Some((sr, ch, dur)) = parse_wav_header(&header_bytes) {
            sample_rate_hz = Some(sr);
            channels = Some(ch);
            duration_secs = Some(dur);
            container_summary = format!("WAV PCM · {sr} Hz · {ch}ch · {:.1}s", dur);
        }
    } else if ext == "mp4" || ext == "m4a" || ext == "mov" || ext == "m4v" {
        if let Some(dur) = parse_mp4_mvhd_duration(&header_bytes) {
            duration_secs = Some(dur);
            container_summary = format!("ISO BMFF ({}) · {:.1}s", ext.to_ascii_uppercase(), dur);
        }
    } else if ext == "mp3" {
        let has_id3 = header_bytes.starts_with(b"ID3");
        container_summary = if has_id3 {
            format!("MP3 (ID3v2) · {}", format_bytes(size_bytes as usize))
        } else {
            format!("MP3 Audio · {}", format_bytes(size_bytes as usize))
        };
    }

    Ok(MediaQuickInfo {
        path: path.to_string_lossy().into_owned(),
        file_name,
        ext: format!(".{ext}"),
        media_kind,
        mime,
        size_bytes,
        duration_secs,
        sample_rate_hz,
        channels,
        container_summary,
        transcribe_supported: true,
    })
}

fn read_prefix_bytes(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| format!("打开文件失败: {e}"))?;
    let mut buf = vec![0u8; limit];
    let n = file
        .read(&mut buf)
        .map_err(|e| format!("读取文件头失败: {e}"))?;
    buf.truncate(n);
    Ok(buf)
}

/// Parse standard RIFF/WAVE header returning `(sample_rate_hz, channels, duration_secs)`.
pub fn parse_wav_header(buf: &[u8]) -> Option<(u32, u16, f64)> {
    if buf.len() < 44 || &buf[0..4] != b"RIFF" || &buf[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12usize;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut byte_rate = 0u32;
    let mut data_size = 0u32;

    while offset + 8 <= buf.len() {
        let chunk_id = &buf[offset..offset + 4];
        let chunk_size = u32::from_le_bytes(buf[offset + 4..offset + 8].try_into().ok()?);
        let payload_start = offset + 8;
        if chunk_id == b"fmt " && payload_start + 16 <= buf.len() {
            channels =
                u16::from_le_bytes(buf[payload_start + 2..payload_start + 4].try_into().ok()?);
            sample_rate =
                u32::from_le_bytes(buf[payload_start + 4..payload_start + 8].try_into().ok()?);
            byte_rate =
                u32::from_le_bytes(buf[payload_start + 8..payload_start + 12].try_into().ok()?);
        } else if chunk_id == b"data" {
            data_size = chunk_size;
            break;
        }
        let advance = 8usize.saturating_add(chunk_size as usize);
        offset = offset.saturating_add(if advance.is_multiple_of(2) {
            advance
        } else {
            advance + 1
        });
    }

    if sample_rate == 0 || byte_rate == 0 {
        return None;
    }
    let duration = (data_size as f64) / (byte_rate as f64);
    Some((sample_rate, channels, duration))
}

/// Locate MP4/M4A `mvhd` box and parse movie duration in seconds (version 0 and version 1).
pub fn parse_mp4_mvhd_duration(buf: &[u8]) -> Option<f64> {
    let idx = buf.windows(4).position(|w| w == b"mvhd")?;
    let payload = buf.get(idx + 4..)?;
    if payload.len() < 20 {
        return None;
    }
    let version = payload[0];
    if version == 0 && payload.len() >= 20 {
        let timescale = u32::from_be_bytes(payload[12..16].try_into().ok()?);
        let duration = u32::from_be_bytes(payload[16..20].try_into().ok()?);
        if timescale > 0 {
            return Some((duration as f64) / (timescale as f64));
        }
    } else if version == 1 && payload.len() >= 32 {
        let timescale = u32::from_be_bytes(payload[20..24].try_into().ok()?);
        let duration = u64::from_be_bytes(payload[24..32].try_into().ok()?);
        if timescale > 0 {
            return Some((duration as f64) / (timescale as f64));
        }
    }
    None
}

fn calc_savings_percent(original: usize, output: usize) -> f64 {
    if original == 0 {
        return 0.0;
    }
    let diff = (original as f64) - (output as f64);
    ((diff / (original as f64)) * 1000.0).round() / 10.0
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", (bytes as f64) / 1024.0)
    } else {
        format!("{:.2} MB", (bytes as f64) / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use tempfile::TempDir;

    fn write_sample_png(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let mut img = RgbaImage::new(64, 48);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = Rgba([(x * 4) as u8, (y * 5) as u8, 180, 255]);
        }
        img.save_with_format(&path, ImageFormat::Png).unwrap();
        path
    }

    #[test]
    fn image_processor_handles_lossless_lossy_webp_and_data_uri() {
        let dir = TempDir::new().unwrap();
        let src = write_sample_png(dir.path(), "sample.png");

        let lossless = process_image_file(&src, ImageProcessOp::CompressLossless, None).unwrap();
        assert!(Path::new(lossless.output_path.as_ref().unwrap()).exists());
        assert_eq!((lossless.width, lossless.height), (64, 48));

        let lossy = process_image_file(&src, ImageProcessOp::CompressLossy, Some(75)).unwrap();
        assert!(lossy.output_path.as_ref().unwrap().ends_with(".q75.jpg"));
        assert!(Path::new(lossy.output_path.as_ref().unwrap()).exists());

        let webp = process_image_file(&src, ImageProcessOp::ConvertWebp, None).unwrap();
        assert!(webp.output_path.as_ref().unwrap().ends_with(".webp"));
        assert_eq!(webp.mime, "image/webp");
        let webp_bytes = fs::read(webp.output_path.as_ref().unwrap()).unwrap();
        assert_eq!(&webp_bytes[0..4], b"RIFF");
        assert_eq!(&webp_bytes[8..12], b"WEBP");

        let b64 = process_image_file(&src, ImageProcessOp::ToDataUriBase64, None).unwrap();
        assert!(b64
            .data_uri
            .as_ref()
            .unwrap()
            .starts_with("data:image/png;base64,"));
    }

    #[test]
    fn pdf_quick_inspector_reads_version_pages_metadata_and_text() {
        let dir = TempDir::new().unwrap();
        let pdf_path = dir.path().join("demo.pdf");
        let sample_pdf = concat!(
            "%PDF-1.7\n",
            "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n",
            "2 0 obj << /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >> endobj\n",
            "3 0 obj << /Type /Page /Parent 2 0 R >> endobj\n",
            "4 0 obj << /Type /Page /Parent 2 0 R >> endobj\n",
            "5 0 obj << /Title (OmniAssistant Spec) /Author (Demo) >> endobj\n",
            "6 0 obj stream BT (Hello OmniAssistant PDF) Tj ET endstream endobj\n",
            "%%EOF\n"
        );
        fs::write(&pdf_path, sample_pdf.as_bytes()).unwrap();

        let info = inspect_pdf_file(&pdf_path).unwrap();
        assert_eq!(info.pdf_version, "1.7");
        assert_eq!(info.page_count_estimate, 2);
        assert_eq!(info.title.as_deref(), Some("OmniAssistant Spec"));
        assert_eq!(info.author.as_deref(), Some("Demo"));
        assert!(info.text_preview.contains("Hello OmniAssistant PDF"));
        assert!(info.can_send_to_vlm);
    }

    #[test]
    fn media_inspector_parses_wav_and_mp4_headers() {
        let dir = TempDir::new().unwrap();

        // Synthetic 1.0 second 16kHz mono 16-bit PCM WAV header
        let wav_path = dir.path().join("voice.wav");
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36u32 + 32000u32).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // 1 channel
        wav.extend_from_slice(&16000u32.to_le_bytes()); // 16kHz
        wav.extend_from_slice(&32000u32.to_le_bytes()); // byte rate
        wav.extend_from_slice(&2u16.to_le_bytes()); // block align
        wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&32000u32.to_le_bytes());
        fs::write(&wav_path, &wav).unwrap();

        let wav_info = inspect_media_file(&wav_path).unwrap();
        assert_eq!(wav_info.media_kind, "audio");
        assert_eq!(wav_info.sample_rate_hz, Some(16000));
        assert_eq!(wav_info.channels, Some(1));
        assert!((wav_info.duration_secs.unwrap() - 1.0).abs() < 1e-6);

        // Synthetic MP4 mvhd box (timescale = 1000, duration = 12500 -> 12.5s)
        let mp4_path = dir.path().join("clip.mp4");
        let mut mp4 = Vec::new();
        mp4.extend_from_slice(&[0, 0, 0, 28]);
        mp4.extend_from_slice(b"mvhd");
        mp4.push(0); // version 0
        mp4.extend_from_slice(&[0, 0, 0]); // flags
        mp4.extend_from_slice(&0u32.to_be_bytes()); // creation
        mp4.extend_from_slice(&0u32.to_be_bytes()); // modification
        mp4.extend_from_slice(&1000u32.to_be_bytes()); // timescale
        mp4.extend_from_slice(&12500u32.to_be_bytes()); // duration
        fs::write(&mp4_path, &mp4).unwrap();

        let mp4_info = inspect_media_file(&mp4_path).unwrap();
        assert_eq!(mp4_info.media_kind, "video");
        assert!((mp4_info.duration_secs.unwrap() - 12.5).abs() < 1e-6);
    }
}
