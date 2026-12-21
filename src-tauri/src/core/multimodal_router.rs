use serde::{Deserialize, Serialize};

use crate::core::protocol::{ContextKind, ContextPayload, FileCategory, FileEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultimodalCategory {
    Image,
    Pdf,
    Audio,
    Video,
    TextOrUrl,
    MixedFiles,
    Empty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultimodalRouteHint {
    pub category: MultimodalCategory,
    pub badge_label: String,
    pub recommended_action_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_file_path: Option<String>,
    pub supports_ocr: bool,
    pub supports_vlm: bool,
    pub supports_qr: bool,
    pub supports_image_process: bool,
    pub supports_media_transcribe: bool,
}

/// Inspect a `ContextPayload` (including `.png/.jpg/.webp/.bmp`, `.pdf`, `.mp3/.wav/.m4a/.mp4`)
/// and determine multimodal routing hints so future modalities plug in with zero architectural refactoring.
pub fn route_context_modality(context: &ContextPayload) -> MultimodalRouteHint {
    if context.kind == ContextKind::Image && context.image.is_some() {
        return MultimodalRouteHint {
            category: MultimodalCategory::Image,
            badge_label: "图像上下文".into(),
            recommended_action_ids: vec![
                "ocr-local-slot".into(),
                "vlm-ask-slot".into(),
                "qr-decode-slot".into(),
                "snip-pin-slot".into(),
            ],
            primary_file_path: context.image.as_ref().and_then(|i| i.temp_path.clone()),
            supports_ocr: true,
            supports_vlm: true,
            supports_qr: true,
            supports_image_process: context
                .image
                .as_ref()
                .and_then(|i| i.temp_path.as_ref())
                .is_some(),
            supports_media_transcribe: false,
        };
    }

    if context.kind == ContextKind::Files {
        if let Some(files) = context.files.as_ref().filter(|f| !f.is_empty()) {
            return classify_files_modality(files);
        }
    }

    if context.kind == ContextKind::Audio {
        return MultimodalRouteHint {
            category: MultimodalCategory::Audio,
            badge_label: "音频上下文".into(),
            recommended_action_ids: vec![
                "media-transcribe-slot".into(),
                "file-process-slot".into(),
            ],
            primary_file_path: None,
            supports_ocr: false,
            supports_vlm: true,
            supports_qr: false,
            supports_image_process: false,
            supports_media_transcribe: true,
        };
    }

    if context.kind == ContextKind::Video {
        return MultimodalRouteHint {
            category: MultimodalCategory::Video,
            badge_label: "视频上下文".into(),
            recommended_action_ids: vec![
                "media-transcribe-slot".into(),
                "file-process-slot".into(),
            ],
            primary_file_path: None,
            supports_ocr: false,
            supports_vlm: true,
            supports_qr: false,
            supports_image_process: false,
            supports_media_transcribe: true,
        };
    }

    if matches!(context.kind, ContextKind::Text | ContextKind::Url) {
        return MultimodalRouteHint {
            category: MultimodalCategory::TextOrUrl,
            badge_label: "文本 / 链接".into(),
            recommended_action_ids: vec![
                "google-ai-search".into(),
                "obsidian-buerguo".into(),
                "obsidian-inbox".into(),
            ],
            primary_file_path: None,
            supports_ocr: false,
            supports_vlm: true,
            supports_qr: false,
            supports_image_process: false,
            supports_media_transcribe: false,
        };
    }

    MultimodalRouteHint {
        category: MultimodalCategory::Empty,
        badge_label: "多模态就绪".into(),
        recommended_action_ids: vec![
            "snip-pin-slot".into(),
            "ocr-local-slot".into(),
            "color-pick-cursor".into(),
            "qr-decode-slot".into(),
        ],
        primary_file_path: None,
        supports_ocr: true,
        supports_vlm: false,
        supports_qr: true,
        supports_image_process: false,
        supports_media_transcribe: false,
    }
}

fn classify_files_modality(files: &[FileEntry]) -> MultimodalRouteHint {
    let first = &files[0];
    let all_same = files.iter().all(|f| f.category == first.category);

    if all_same {
        match first.category {
            FileCategory::Image => MultimodalRouteHint {
                category: MultimodalCategory::Image,
                badge_label: format!("图片文件 ({})", first.ext),
                recommended_action_ids: vec![
                    "ocr-local-slot".into(),
                    "vlm-ask-slot".into(),
                    "qr-decode-slot".into(),
                    "file-process-slot".into(),
                    "obsidian-archive".into(),
                ],
                primary_file_path: Some(first.path.clone()),
                supports_ocr: true,
                supports_vlm: true,
                supports_qr: true,
                supports_image_process: true,
                supports_media_transcribe: false,
            },
            FileCategory::Pdf => MultimodalRouteHint {
                category: MultimodalCategory::Pdf,
                badge_label: "PDF 文档".into(),
                recommended_action_ids: vec![
                    "file-process-slot".into(),
                    "vlm-ask-slot".into(),
                    "obsidian-archive".into(),
                ],
                primary_file_path: Some(first.path.clone()),
                supports_ocr: false,
                supports_vlm: true,
                supports_qr: false,
                supports_image_process: false,
                supports_media_transcribe: false,
            },
            FileCategory::Audio => MultimodalRouteHint {
                category: MultimodalCategory::Audio,
                badge_label: format!("音频文件 ({})", first.ext),
                recommended_action_ids: vec![
                    "media-transcribe-slot".into(),
                    "file-process-slot".into(),
                    "obsidian-archive".into(),
                ],
                primary_file_path: Some(first.path.clone()),
                supports_ocr: false,
                supports_vlm: true,
                supports_qr: false,
                supports_image_process: false,
                supports_media_transcribe: true,
            },
            FileCategory::Video => MultimodalRouteHint {
                category: MultimodalCategory::Video,
                badge_label: format!("视频文件 ({})", first.ext),
                recommended_action_ids: vec![
                    "media-transcribe-slot".into(),
                    "file-process-slot".into(),
                    "obsidian-archive".into(),
                ],
                primary_file_path: Some(first.path.clone()),
                supports_ocr: false,
                supports_vlm: true,
                supports_qr: false,
                supports_image_process: false,
                supports_media_transcribe: true,
            },
            _ => MultimodalRouteHint {
                category: MultimodalCategory::MixedFiles,
                badge_label: format!("文件 ({})", first.ext),
                recommended_action_ids: vec![
                    "obsidian-archive".into(),
                    "win-copy-path".into(),
                    "win-open-terminal".into(),
                ],
                primary_file_path: Some(first.path.clone()),
                supports_ocr: false,
                supports_vlm: false,
                supports_qr: false,
                supports_image_process: false,
                supports_media_transcribe: false,
            },
        }
    } else {
        MultimodalRouteHint {
            category: MultimodalCategory::MixedFiles,
            badge_label: format!("{} 个混合文件", files.len()),
            recommended_action_ids: vec!["obsidian-archive".into(), "win-copy-path".into()],
            primary_file_path: Some(first.path.clone()),
            supports_ocr: files.iter().any(|f| f.category == FileCategory::Image),
            supports_vlm: files.iter().any(|f| {
                matches!(
                    f.category,
                    FileCategory::Image
                        | FileCategory::Pdf
                        | FileCategory::Audio
                        | FileCategory::Video
                )
            }),
            supports_qr: files.iter().any(|f| f.category == FileCategory::Image),
            supports_image_process: files.iter().any(|f| f.category == FileCategory::Image),
            supports_media_transcribe: files
                .iter()
                .any(|f| matches!(f.category, FileCategory::Audio | FileCategory::Video)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::protocol::{CursorPos, TriggerSource};

    #[test]
    fn routes_pdf_audio_video_and_image_files_accurately() {
        let pdf_ctx = ContextPayload::from_files(
            TriggerSource::ShellContextMenu,
            CursorPos::default(),
            vec![FileEntry::from_path_str(r"C:\docs\paper.pdf", false)],
        );
        let pdf_route = route_context_modality(&pdf_ctx);
        assert_eq!(pdf_route.category, MultimodalCategory::Pdf);
        assert!(pdf_route.supports_vlm);
        assert!(!pdf_route.supports_ocr);

        for (path, expected_cat) in [
            (r"C:\audio\meeting.mp3", MultimodalCategory::Audio),
            (r"C:\audio\clip.wav", MultimodalCategory::Audio),
            (r"C:\audio\memo.m4a", MultimodalCategory::Audio),
            (r"C:\video\demo.mp4", MultimodalCategory::Video),
        ] {
            let ctx = ContextPayload::from_files(
                TriggerSource::ShellContextMenu,
                CursorPos::default(),
                vec![FileEntry::from_path_str(path, false)],
            );
            let route = route_context_modality(&ctx);
            assert_eq!(route.category, expected_cat);
            assert!(route.supports_media_transcribe);
            assert!(route
                .recommended_action_ids
                .contains(&"media-transcribe-slot".to_string()));
        }

        let img_ctx = ContextPayload::from_files(
            TriggerSource::ShellContextMenu,
            CursorPos::default(),
            vec![FileEntry::from_path_str(r"C:\shots\err.png", false)],
        );
        let img_route = route_context_modality(&img_ctx);
        assert_eq!(img_route.category, MultimodalCategory::Image);
        assert!(img_route.supports_ocr && img_route.supports_vlm && img_route.supports_qr);
        assert!(img_route.supports_image_process);
    }
}
