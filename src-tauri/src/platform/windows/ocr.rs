use std::time::Instant;

use image::imageops::FilterType;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use crate::core::ocr::{
    compute_ocr_downscale_dimensions, postprocess_ocr_line, postprocess_ocr_text,
    rgba_to_premultiplied_bgra, select_preferred_ocr_language, OcrLineResult, OcrResultPayload,
    OcrWordBox,
};
use crate::core::protocol::ScreenRect;

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

fn create_ocr_engine(preferred_lang: Option<&str>) -> Result<(OcrEngine, String), String> {
    // Collect installed WinRT OCR recognizer language tags
    let mut available_tags = Vec::new();
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        if let Ok(count) = langs.Size() {
            for i in 0..count {
                if let Ok(lang) = langs.GetAt(i) {
                    if let Ok(tag) = lang.LanguageTag() {
                        available_tags.push(tag.to_string_lossy());
                    }
                }
            }
        }
    }

    // 1) If explicit language requested, try that first
    if let Some(req) = preferred_lang.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(chosen) = select_preferred_ocr_language(Some(req), &available_tags) {
            if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(chosen.as_str())) {
                if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                    return Ok((engine, chosen));
                }
            }
        }
    }

    // 2) Try Windows user profile preferred languages
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        let tag = engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .map(|h| h.to_string_lossy())
            .unwrap_or_else(|_| "user-profile".to_string());
        return Ok((engine, tag));
    }

    // 3) Fallback priority: zh-Hans -> zh -> en-US -> en -> first installed
    if let Some(chosen) = select_preferred_ocr_language(None, &available_tags) {
        if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(chosen.as_str())) {
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Ok((engine, chosen));
            }
        }
    }

    Err(
        "当前 Windows 系统未安装可用的离线 OCR 语言包；请在「设置 → 时间和语言 → 语言」中为中文（简体）或英语安装基本输入/OCR 组件后重试。"
            .to_string(),
    )
}

/// Run genuine Windows 10/11 built-in offline OCR via `Windows::Media::Ocr::OcrEngine`.
/// Automatically handles 4K downscaling if image exceeds `OcrEngine::MaxImageDimension()`,
/// converts RGBA8 -> premultiplied BGRA8 `SoftwareBitmap`, and applies CJK whitespace post-processing.
pub fn run_winrt_ocr_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    preferred_lang: Option<&str>,
    source_label: &str,
) -> Result<OcrResultPayload, String> {
    if width == 0 || height == 0 {
        return Err("待识别图像尺寸为空".to_string());
    }
    let started = Instant::now();
    let _com = ComGuard::init();

    let (engine, language) = create_ocr_engine(preferred_lang)?;
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600);

    let (ocr_w, ocr_h, scale_back, working_rgba): (u32, u32, f64, Vec<u8>) =
        if width.max(height) > max_dim {
            let (nw, nh, back) = compute_ocr_downscale_dimensions(width, height, max_dim);
            let src_img = image::RgbaImage::from_raw(width, height, rgba.to_vec())
                .ok_or_else(|| "无效 RGBA 缓冲，无法缩放进行 OCR".to_string())?;
            let resized = image::imageops::resize(&src_img, nw, nh, FilterType::Triangle);
            (nw, nh, back, resized.into_raw())
        } else {
            (width, height, 1.0, rgba.to_vec())
        };

    let bgra = rgba_to_premultiplied_bgra(&working_rgba)?;
    let writer = DataWriter::new().map_err(|e| format!("创建 WinRT DataWriter 失败: {e}"))?;
    writer
        .WriteBytes(&bgra)
        .map_err(|e| format!("写入像素缓冲失败: {e}"))?;
    let ibuffer = writer
        .DetachBuffer()
        .map_err(|e| format!("获取 IBuffer 失败: {e}"))?;

    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &ibuffer,
        BitmapPixelFormat::Bgra8,
        ocr_w as i32,
        ocr_h as i32,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| format!("构建 SoftwareBitmap 失败: {e}"))?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("启动 Windows.Media.Ocr 识别失败: {e}"))?
        .join()
        .map_err(|e| format!("Windows.Media.Ocr 识别执行失败: {e}"))?;

    let winrt_lines = result
        .Lines()
        .map_err(|e| format!("读取 OCR 行结果失败: {e}"))?;
    let line_count = winrt_lines.Size().unwrap_or(0);

    let mut lines = Vec::with_capacity(line_count as usize);
    let mut raw_lines = Vec::with_capacity(line_count as usize);

    for i in 0..line_count {
        let Ok(line) = winrt_lines.GetAt(i) else {
            continue;
        };
        let raw_line = line.Text().map(|h| h.to_string_lossy()).unwrap_or_default();
        let cleaned_line = postprocess_ocr_line(&raw_line);
        raw_lines.push(raw_line.clone());

        let mut words = Vec::new();
        if let Ok(winrt_words) = line.Words() {
            let word_count = winrt_words.Size().unwrap_or(0);
            for j in 0..word_count {
                if let Ok(word) = winrt_words.GetAt(j) {
                    let text = word.Text().map(|h| h.to_string_lossy()).unwrap_or_default();
                    if let Ok(r) = word.BoundingRect() {
                        words.push(OcrWordBox {
                            text,
                            rect: ScreenRect {
                                x: ((r.X as f64) * scale_back).round() as i32,
                                y: ((r.Y as f64) * scale_back).round() as i32,
                                width: ((r.Width as f64) * scale_back).round().max(1.0) as i32,
                                height: ((r.Height as f64) * scale_back).round().max(1.0) as i32,
                            },
                        });
                    }
                }
            }
        }

        lines.push(OcrLineResult {
            text: cleaned_line,
            raw_text: raw_line,
            words,
        });
    }

    let raw_text = raw_lines.join("\n");
    let text = postprocess_ocr_text(&raw_text);

    Ok(OcrResultPayload {
        text,
        raw_text,
        language,
        lines,
        elapsed_ms: started.elapsed().as_millis() as u64,
        source_label: source_label.to_string(),
        image_data_url: None,
        image_temp_path: None,
        image_width: width,
        image_height: height,
    })
}
