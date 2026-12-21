use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::core::color::{extract_pixel_patch, PixelMagnifierPatch};
use crate::core::protocol::{encode_rgba_to_png, ScreenRect};
use crate::core::snip::{crop_rgba_region, SnapCandidateRect, SnipMode};
use crate::platform::VirtualDesktopFrame;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnipSessionSnapshot {
    pub bounds: ScreenRect,
    pub mode: SnipMode,
    pub wgc_supported: bool,
    pub background_data_url: String,
    pub uia_rects: Vec<SnapCandidateRect>,
    pub window_rects: Vec<SnapCandidateRect>,
}

#[derive(Debug, Clone)]
pub struct ActiveSnipSession {
    pub frame: VirtualDesktopFrame,
    pub mode: SnipMode,
    pub background_data_url: String,
    pub uia_rects: Vec<SnapCandidateRect>,
    pub window_rects: Vec<SnapCandidateRect>,
}

#[derive(Debug, Clone)]
pub struct PinnedImageEntry {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub data_url: String,
    pub temp_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinImagePayload {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub data_url: String,
    pub temp_path: String,
}

#[derive(Debug, Clone)]
pub struct CroppedRegionImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub data_url: String,
    pub temp_path: PathBuf,
}

pub struct SnipSessionStore {
    active_session: Mutex<Option<ActiveSnipSession>>,
    pins: Mutex<HashMap<String, PinnedImageEntry>>,
    counter: AtomicU64,
}

impl Default for SnipSessionStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SnipSessionStore {
    pub fn new() -> Self {
        Self {
            active_session: Mutex::new(None),
            pins: Mutex::new(HashMap::new()),
            counter: AtomicU64::new(1),
        }
    }

    pub fn set_active_session(
        &self,
        frame: VirtualDesktopFrame,
        mode: SnipMode,
        uia_rects: Vec<SnapCandidateRect>,
        window_rects: Vec<SnapCandidateRect>,
    ) -> Result<SnipSessionSnapshot, String> {
        let png = encode_rgba_to_png(frame.width, frame.height, &frame.rgba)?;
        let background_data_url = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&png));

        let snapshot = SnipSessionSnapshot {
            bounds: frame.bounds,
            mode,
            wgc_supported: frame.wgc_supported,
            background_data_url: background_data_url.clone(),
            uia_rects: uia_rects.clone(),
            window_rects: window_rects.clone(),
        };

        let session = ActiveSnipSession {
            frame,
            mode,
            background_data_url,
            uia_rects,
            window_rects,
        };
        if let Ok(mut guard) = self.active_session.lock() {
            *guard = Some(session);
        }
        Ok(snapshot)
    }

    pub fn get_active_snapshot(&self) -> Result<SnipSessionSnapshot, String> {
        let guard = self
            .active_session
            .lock()
            .map_err(|_| "snip session lock poisoned".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "当前没有活跃的截图/取色会话".to_string())?;
        Ok(SnipSessionSnapshot {
            bounds: session.frame.bounds,
            mode: session.mode,
            wgc_supported: session.frame.wgc_supported,
            background_data_url: session.background_data_url.clone(),
            uia_rects: session.uia_rects.clone(),
            window_rects: session.window_rects.clone(),
        })
    }

    pub fn clear_active_session(&self) {
        if let Ok(mut guard) = self.active_session.lock() {
            *guard = None;
        }
    }

    pub fn sample_active_pixel_patch(
        &self,
        virtual_x: i32,
        virtual_y: i32,
        radius: usize,
    ) -> Result<PixelMagnifierPatch, String> {
        let guard = self
            .active_session
            .lock()
            .map_err(|_| "snip session lock poisoned".to_string())?;
        let session = guard.as_ref().ok_or_else(|| "取色会话未就绪".to_string())?;
        extract_pixel_patch(
            &session.frame.rgba,
            session.frame.bounds,
            virtual_x,
            virtual_y,
            radius,
        )
    }

    pub fn crop_from_active_session(
        &self,
        region: ScreenRect,
    ) -> Result<CroppedRegionImage, String> {
        let guard = self
            .active_session
            .lock()
            .map_err(|_| "snip session lock poisoned".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "截图会话未就绪，请重新发起截图".to_string())?;

        let (cw, ch, rgba) = crop_rgba_region(
            &session.frame.rgba,
            session.frame.width,
            session.frame.height,
            session.frame.bounds.x,
            session.frame.bounds.y,
            region,
        )?;
        let png_bytes = encode_rgba_to_png(cw, ch, &rgba)?;
        let seq = self.counter.fetch_add(1, Ordering::Relaxed);
        let temp_path = std::env::temp_dir().join(format!(
            "omni-assistant-snip-{}-{seq}.png",
            Local::now().format("%Y%m%d-%H%M%S")
        ));
        fs::write(&temp_path, &png_bytes).map_err(|e| format!("写入截图临时文件失败: {e}"))?;
        let data_url = format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(&png_bytes)
        );

        Ok(CroppedRegionImage {
            width: cw,
            height: ch,
            rgba,
            png_bytes,
            data_url,
            temp_path,
        })
    }

    pub fn register_pin(&self, img: CroppedRegionImage) -> Result<PinImagePayload, String> {
        let id = format!("pin-{}", self.counter.fetch_add(1, Ordering::Relaxed));
        let payload = PinImagePayload {
            id: id.clone(),
            width: img.width,
            height: img.height,
            data_url: img.data_url.clone(),
            temp_path: img.temp_path.to_string_lossy().into_owned(),
        };
        let entry = PinnedImageEntry {
            id: id.clone(),
            width: img.width,
            height: img.height,
            rgba: img.rgba,
            png_bytes: img.png_bytes,
            data_url: img.data_url,
            temp_path: img.temp_path,
        };
        let mut pins = self
            .pins
            .lock()
            .map_err(|_| "pin store lock poisoned".to_string())?;
        pins.insert(id, entry);
        Ok(payload)
    }

    pub fn get_pin(&self, pin_id: &str) -> Result<PinnedImageEntry, String> {
        let pins = self
            .pins
            .lock()
            .map_err(|_| "pin store lock poisoned".to_string())?;
        pins.get(pin_id)
            .cloned()
            .ok_or_else(|| format!("未找到贴图窗口: {pin_id}"))
    }

    pub fn remove_pin(&self, pin_id: &str) {
        if let Ok(mut pins) = self.pins.lock() {
            pins.remove(pin_id);
        }
    }

    /// Save a pinned PNG permanently into `<Pictures>/OmniAssistant/OmniPin-YYYYMMDD-HHMMSS.png`.
    pub fn save_pin_to_pictures(&self, pin_id: &str) -> Result<PathBuf, String> {
        let entry = self.get_pin(pin_id)?;
        let base_dir = dirs::picture_dir()
            .or_else(dirs::desktop_dir)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let save_dir = base_dir.join("OmniAssistant");
        fs::create_dir_all(&save_dir).map_err(|e| format!("创建截图保存目录失败: {e}"))?;
        let file_name = format!(
            "OmniPin-{}-{pin_id}.png",
            Local::now().format("%Y%m%d-%H%M%S")
        );
        let dest = save_dir.join(file_name);
        fs::write(&dest, &entry.png_bytes).map_err(|e| format!("保存贴图失败: {e}"))?;
        Ok(dest)
    }
}
