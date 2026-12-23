use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use image::ImageFormat;
use serde::{Deserialize, Serialize};

use crate::core::actions::{ActionItem, ActionKind, ActionsConfig};
use crate::core::bridge_models::{BuErGuoHit, InboxRequest};
use crate::core::file_processor::{
    inspect_multimodal_file, inspect_pdf_file, mime_from_extension, MultimodalFileInspect,
    PdfQuickInfo,
};
use crate::core::multimodal_router::{route_context_modality, MultimodalRouteHint};
use crate::core::ocr::OcrResultPayload;
use crate::core::protocol::{encode_rgba_to_png, ContextPayload, FileCategory};
use crate::core::qr::{decode_qr_from_rgba, QrScanResult};
use crate::core::settings::LocalSettings;
use crate::core::url_template::{
    base_url_for_template, expand_url_template, template_uses_text, UrlExpansionOutcome,
};
use crate::core::vlm::{
    builtin_vlm_presets, resolve_vlm_config, status_from_resolved, VlmConfigStatus, VlmPreset,
};
use crate::platform;
use crate::services::bridge_client::BridgeClient;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteActionRequest {
    pub action_id: String,
    #[serde(default)]
    pub override_text: Option<String>,
    #[serde(default)]
    pub force_truncate_url: bool,
    #[serde(default)]
    pub copy_and_open_base_url: bool,
    #[serde(default)]
    pub skip_ask_compose: bool,
    /// Optional one-shot container override: `"tab"` | `"popup"` (defaults to `LocalSettings.url_open_container`).
    #[serde(default)]
    pub open_container_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionExecutionResult {
    OpenedUrls {
        urls: Vec<String>,
        message: String,
    },
    OpenQuickPopup {
        #[serde(rename = "actionId")]
        action_id: String,
        #[serde(rename = "actionName")]
        action_name: String,
        urls: Vec<String>,
        message: String,
    },
    UrlLengthExceeded {
        #[serde(rename = "actionId")]
        action_id: String,
        #[serde(rename = "actionName")]
        action_name: String,
        outcome: UrlExpansionOutcome,
    },
    Message {
        ok: bool,
        message: String,
        #[serde(rename = "copiedText", skip_serializing_if = "Option::is_none")]
        copied_text: Option<String>,
    },
    BuErGuoResults {
        query: String,
        hits: Vec<BuErGuoHit>,
        offline: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    OcrResult {
        result: OcrResultPayload,
    },
    QrResult {
        result: QrScanResult,
    },
    OpenAskCompose {
        #[serde(rename = "initialTargetActionId")]
        initial_target_action_id: String,
        #[serde(rename = "quotedText")]
        quoted_text: String,
    },
    OpenVlmBubble {
        #[serde(rename = "configStatus")]
        config_status: VlmConfigStatus,
        presets: Vec<VlmPreset>,
        #[serde(rename = "initialPrompt", skip_serializing_if = "Option::is_none")]
        initial_prompt: Option<String>,
        #[serde(rename = "imageDataUrl", skip_serializing_if = "Option::is_none")]
        image_data_url: Option<String>,
        #[serde(rename = "imageTempPath", skip_serializing_if = "Option::is_none")]
        image_temp_path: Option<String>,
        #[serde(rename = "mediaMime", skip_serializing_if = "Option::is_none")]
        media_mime: Option<String>,
        #[serde(rename = "mediaLabel", skip_serializing_if = "Option::is_none")]
        media_label: Option<String>,
        #[serde(rename = "pdfInfo", skip_serializing_if = "Option::is_none")]
        pdf_info: Option<PdfQuickInfo>,
    },
    FileProcessPanel {
        inspect: MultimodalFileInspect,
        #[serde(rename = "routeHint")]
        route_hint: MultimodalRouteHint,
        #[serde(rename = "hasMediaTranscribe")]
        has_media_transcribe: bool,
        #[serde(
            rename = "mediaTranscribeProvider",
            skip_serializing_if = "Option::is_none"
        )]
        media_transcribe_provider: Option<String>,
        #[serde(
            rename = "mediaTranscribeEndpoint",
            skip_serializing_if = "Option::is_none"
        )]
        media_transcribe_endpoint: Option<String>,
        #[serde(
            rename = "mediaTranscribeModel",
            skip_serializing_if = "Option::is_none"
        )]
        media_transcribe_model: Option<String>,
    },
    LaunchOverlay {
        /// `"snip"` or `"eyedropper"`
        overlay: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        message: String,
    },
}

/// Loaded RGBA image resolved from context (`image` -> selected image file -> live clipboard).
pub struct ResolvedImageInput {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub data_url: String,
    pub temp_path: Option<String>,
    pub source_label: String,
}

pub fn load_image_from_path(path: &Path) -> Result<ResolvedImageInput, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("读取图片文件失败 ({}): {e}", path.display()))?;
    let dyn_img = image::load_from_memory(&bytes)
        .map_err(|e| format!("解码图片失败 ({}): {e}", path.display()))?;
    let rgba_img = dyn_img.to_rgba8();
    let (width, height) = rgba_img.dimensions();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png");
    let mime = mime_from_extension(ext);
    let data_url = if matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    ) {
        format!("data:{mime};base64,{}", BASE64_STANDARD.encode(&bytes))
    } else {
        let mut png_buf = Vec::new();
        dyn_img
            .write_to(&mut Cursor::new(&mut png_buf), ImageFormat::Png)
            .map_err(|e| format!("转码 PNG 预览失败: {e}"))?;
        format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&png_buf))
    };
    let label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("图片文件")
        .to_string();

    Ok(ResolvedImageInput {
        width,
        height,
        rgba: rgba_img.into_raw(),
        data_url,
        temp_path: Some(path.to_string_lossy().into_owned()),
        source_label: format!("文件 · {label}"),
    })
}

pub fn resolve_image_from_context_or_clipboard(
    context: &ContextPayload,
) -> Result<Option<ResolvedImageInput>, String> {
    // 1) Explicit ContextPayload.image
    if let Some(ref img_ctx) = context.image {
        if let Some(ref tp) = img_ctx.temp_path {
            let p = Path::new(tp);
            if p.exists() {
                let mut loaded = load_image_from_path(p)?;
                loaded.source_label = format!("上下文图像 ({:?})", img_ctx.source);
                return Ok(Some(loaded));
            }
        }
        if let Some(ref b64) = img_ctx.base64 {
            let raw_b64 = b64
                .split_once(",")
                .map(|(_, right)| right)
                .unwrap_or(b64.as_str());
            let decoded = BASE64_STANDARD
                .decode(raw_b64)
                .map_err(|e| format!("解码上下文 base64 图像失败: {e}"))?;
            let dyn_img = image::load_from_memory(&decoded)
                .map_err(|e| format!("解析上下文图像失败: {e}"))?;
            let rgba_img = dyn_img.to_rgba8();
            let (width, height) = rgba_img.dimensions();
            let data_url = format!("data:{};base64,{raw_b64}", img_ctx.mime);
            return Ok(Some(ResolvedImageInput {
                width,
                height,
                rgba: rgba_img.into_raw(),
                data_url,
                temp_path: None,
                source_label: format!("上下文图像 ({:?})", img_ctx.source),
            }));
        }
    }

    // 2) Selected image file in ContextPayload.files
    if let Some(files) = context.files.as_ref() {
        if let Some(img_file) = files.iter().find(|f| f.category == FileCategory::Image) {
            return Ok(Some(load_image_from_path(Path::new(&img_file.path))?));
        }
    }

    // 3) Live OS clipboard bitmap
    if let Some((w, h, rgba)) = platform::read_clipboard_image_rgba() {
        let png = encode_rgba_to_png(w, h, &rgba)?;
        let temp_path = std::env::temp_dir().join("omni-assistant-live-clipboard.png");
        let _ = fs::write(&temp_path, &png);
        let data_url = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&png));
        return Ok(Some(ResolvedImageInput {
            width: w,
            height: h,
            rgba,
            data_url,
            temp_path: Some(temp_path.to_string_lossy().into_owned()),
            source_label: "剪贴板图像".into(),
        }));
    }

    Ok(None)
}

pub async fn execute_action(
    config: &ActionsConfig,
    context: &ContextPayload,
    req: &ExecuteActionRequest,
    bridge: &BridgeClient,
    local_settings: &LocalSettings,
    target_window_hwnd: Option<isize>,
) -> ActionExecutionResult {
    let Some(action) = config.actions.iter().find(|a| a.id == req.action_id) else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("未找到动作: {}", req.action_id),
            copied_text: None,
        };
    };

    if !action.enabled {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!(
                "动作「{}」已被停用，可在 actions.yaml 中重新启用",
                action.name
            ),
            copied_text: None,
        };
    }

    let fallback_vault_path = local_settings.vault_path.as_ref().map(PathBuf::from);

    let effective_text = req
        .override_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            context
                .text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or(context.url.as_deref())
        .unwrap_or("");

    let use_quick_popup = match req
        .open_container_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(ov) => ov.eq_ignore_ascii_case("popup"),
        None => local_settings
            .url_open_container
            .trim()
            .eq_ignore_ascii_case("popup"),
    };

    match action.kind {
        ActionKind::Url => execute_single_url(
            action,
            effective_text,
            context.url.as_deref(),
            config.settings.url_max_encoded_chars,
            config.settings.url_open_mode.as_str(),
            config.settings.url_overflow_policy.as_str(),
            local_settings.url_browser.as_str(),
            local_settings.url_browser_path.as_deref(),
            use_quick_popup,
            req.force_truncate_url,
            req.copy_and_open_base_url,
            req.skip_ask_compose,
        ),
        ActionKind::UrlMulti => execute_multi_url(
            action,
            effective_text,
            context.url.as_deref(),
            config.settings.url_max_encoded_chars,
            config.settings.url_open_mode.as_str(),
            config.settings.url_overflow_policy.as_str(),
            local_settings.url_browser.as_str(),
            local_settings.url_browser_path.as_deref(),
            use_quick_popup,
            req.force_truncate_url,
            req.copy_and_open_base_url,
            req.skip_ask_compose,
        ),
        ActionKind::WinSystem => execute_win_system(action, context, target_window_hwnd),
        ActionKind::ObsidianInbox => {
            execute_obsidian_inbox(
                effective_text,
                context,
                bridge,
                fallback_vault_path.as_ref(),
            )
            .await
        }
        ActionKind::ObsidianBuerguo => execute_obsidian_buerguo(effective_text, bridge).await,
        ActionKind::ObsidianArchive => execute_obsidian_archive(context, bridge).await,
        ActionKind::ObsidianCockpit => execute_obsidian_cockpit(action, bridge).await,
        ActionKind::OcrLocal => execute_ocr_local(context),
        ActionKind::VlmAsk => {
            execute_vlm_ask(
                context,
                effective_text,
                action.prompt.as_deref(),
                bridge,
                local_settings,
            )
            .await
        }
        ActionKind::SnipPin => ActionExecutionResult::LaunchOverlay {
            overlay: "snip".into(),
            mode: Some("toolbar".into()),
            message: "正在启动 UIA 智能吸框截图遮罩…".into(),
        },
        ActionKind::QrDecode => execute_qr_decode(context),
        ActionKind::ColorPick => ActionExecutionResult::LaunchOverlay {
            overlay: "eyedropper".into(),
            mode: None,
            message: "正在启动屏幕放大镜取色器…".into(),
        },
        ActionKind::FileProcess => execute_file_process(context, local_settings),
    }
}

fn execute_ocr_local(context: &ContextPayload) -> ActionExecutionResult {
    match resolve_image_from_context_or_clipboard(context) {
        Ok(Some(input)) => {
            match platform::run_native_ocr_rgba(
                input.width,
                input.height,
                &input.rgba,
                None,
                &input.source_label,
            ) {
                Ok(mut payload) => {
                    payload.image_data_url = Some(input.data_url);
                    payload.image_temp_path = input.temp_path;
                    ActionExecutionResult::OcrResult { result: payload }
                }
                Err(err) => ActionExecutionResult::Message {
                    ok: false,
                    message: err,
                    copied_text: None,
                },
            }
        }
        Ok(None) => ActionExecutionResult::LaunchOverlay {
            overlay: "snip".into(),
            mode: Some("ocr".into()),
            message: "未检测到剪贴板或选中图片，已切入屏幕框选 OCR 模式".into(),
        },
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

async fn execute_vlm_ask(
    context: &ContextPayload,
    effective_text: &str,
    action_prompt: Option<&str>,
    bridge: &BridgeClient,
    local_settings: &LocalSettings,
) -> ActionExecutionResult {
    let bridge_ai = bridge.fetch_ai_config().await.ok();
    let config_status = match resolve_vlm_config(bridge_ai.as_ref(), local_settings.vlm.as_ref()) {
        Ok(resolved) => status_from_resolved(&resolved),
        Err(unconfigured) => unconfigured,
    };

    let default_action_prompt = action_prompt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    // Check if user selected a PDF file first
    if let Some(pdf_file) = context
        .files
        .as_ref()
        .and_then(|files| files.iter().find(|f| f.category == FileCategory::Pdf))
    {
        let pdf_info = inspect_pdf_file(Path::new(&pdf_file.path)).ok();
        return ActionExecutionResult::OpenVlmBubble {
            config_status,
            presets: builtin_vlm_presets(),
            initial_prompt: if effective_text.is_empty() {
                default_action_prompt
                    .or_else(|| Some("请提炼这份 PDF 文档的核心观点、关键结论和行动要点。".into()))
            } else {
                Some(effective_text.to_string())
            },
            image_data_url: None,
            image_temp_path: Some(pdf_file.path.clone()),
            media_mime: Some("application/pdf".into()),
            media_label: Some(format!("PDF · {}", pdf_file.name)),
            pdf_info,
        };
    }

    // Check image from context / selected file / clipboard
    if let Ok(Some(img)) = resolve_image_from_context_or_clipboard(context) {
        return ActionExecutionResult::OpenVlmBubble {
            config_status,
            presets: builtin_vlm_presets(),
            initial_prompt: if effective_text.is_empty() {
                default_action_prompt
            } else {
                Some(effective_text.to_string())
            },
            image_data_url: Some(img.data_url),
            image_temp_path: img.temp_path,
            media_mime: Some("image/png".into()),
            media_label: Some(img.source_label),
            pdf_info: None,
        };
    }

    // Fallback: text-only AI bubble (e.g., longTextFallback = "vlm_or_ai_bubble")
    ActionExecutionResult::OpenVlmBubble {
        config_status,
        presets: builtin_vlm_presets(),
        initial_prompt: if effective_text.is_empty() {
            default_action_prompt
        } else {
            Some(effective_text.to_string())
        },
        image_data_url: None,
        image_temp_path: None,
        media_mime: None,
        media_label: Some("文本 AI 气泡".into()),
        pdf_info: None,
    }
}

fn execute_qr_decode(context: &ContextPayload) -> ActionExecutionResult {
    match resolve_image_from_context_or_clipboard(context) {
        Ok(Some(input)) => {
            match decode_qr_from_rgba(input.width, input.height, &input.rgba, &input.source_label) {
                Ok(result) => ActionExecutionResult::QrResult { result },
                Err(err) => ActionExecutionResult::Message {
                    ok: false,
                    message: err,
                    copied_text: None,
                },
            }
        }
        Ok(None) => ActionExecutionResult::LaunchOverlay {
            overlay: "snip".into(),
            mode: Some("qr".into()),
            message: "未检测到图片，已切入屏幕框选识别二维码模式".into(),
        },
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

fn execute_file_process(
    context: &ContextPayload,
    local_settings: &LocalSettings,
) -> ActionExecutionResult {
    let route_hint = route_context_modality(context);
    let target_path = route_hint
        .primary_file_path
        .clone()
        .or_else(|| {
            context
                .files
                .as_ref()
                .and_then(|f| f.first())
                .map(|f| f.path.clone())
        })
        .or_else(|| context.image.as_ref().and_then(|i| i.temp_path.clone()));

    let Some(path_str) = target_path else {
        return ActionExecutionResult::Message {
            ok: false,
            message: "请先在桌面/资源管理器选中图片、PDF 或音视频文件，或先截图再处理".into(),
            copied_text: None,
        };
    };

    match inspect_multimodal_file(Path::new(&path_str)) {
        Ok(inspect) => {
            let safe = local_settings.to_safe_view();
            ActionExecutionResult::FileProcessPanel {
                inspect,
                route_hint,
                has_media_transcribe: safe.has_media_transcribe,
                media_transcribe_provider: safe.media_transcribe_provider,
                media_transcribe_endpoint: safe.media_transcribe_endpoint,
                media_transcribe_model: safe.media_transcribe_model,
            }
        }
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_single_url(
    action: &ActionItem,
    text: &str,
    url_opt: Option<&str>,
    max_encoded_chars: usize,
    url_open_mode: &str,
    overflow_policy: &str,
    url_browser: &str,
    url_browser_path: Option<&str>,
    use_quick_popup: bool,
    force_truncate: bool,
    copy_and_open_base: bool,
    skip_ask_compose: bool,
) -> ActionExecutionResult {
    let Some(template) = action.template.as_deref() else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("动作 {} 缺少 template 配置", action.id),
            copied_text: None,
        };
    };

    let deliver_single = |target_url: String, msg: String| -> ActionExecutionResult {
        if use_quick_popup {
            ActionExecutionResult::OpenQuickPopup {
                action_id: action.id.clone(),
                action_name: action.name.clone(),
                urls: vec![target_url],
                message: msg,
            }
        } else {
            match platform::open_external_url_with_browser(
                &target_url,
                url_browser,
                url_browser_path,
            ) {
                Ok(()) => ActionExecutionResult::OpenedUrls {
                    urls: vec![target_url],
                    message: msg,
                },
                Err(e) => ActionExecutionResult::Message {
                    ok: false,
                    message: format!("打开浏览器失败: {e}"),
                    copied_text: None,
                },
            }
        }
    };

    let is_text_search = template_uses_text(template);
    if is_text_search && !force_truncate && !copy_and_open_base {
        if !skip_ask_compose && url_open_mode.eq_ignore_ascii_case("ask_compose") {
            return ActionExecutionResult::OpenAskCompose {
                initial_target_action_id: action.id.clone(),
                quoted_text: text.to_string(),
            };
        }
        if !skip_ask_compose && url_open_mode.eq_ignore_ascii_case("copy_and_open_base") {
            let base_url = base_url_for_template(template);
            if !text.trim().is_empty() {
                let _ = platform::write_clipboard_text(text);
            }
            return deliver_single(
                base_url,
                format!("已复制内容并打开 {} 空白页，直接 Ctrl+V 粘贴", action.name),
            );
        }
        if text.trim().is_empty() {
            let base_url = base_url_for_template(template);
            return deliver_single(
                base_url,
                if use_quick_popup {
                    format!("已在旁边小弹窗打开 {} 首页", action.name)
                } else {
                    format!("已打开 {} 首页", action.name)
                },
            );
        }
    }

    let outcome = expand_url_template(
        template,
        text,
        url_opt,
        max_encoded_chars,
        action.long_text_fallback.as_deref(),
    );

    let effective_truncate =
        force_truncate || (!copy_and_open_base && overflow_policy.eq_ignore_ascii_case("truncate"));
    let effective_copy_open = copy_and_open_base
        || (!force_truncate && overflow_policy.eq_ignore_ascii_case("copy_and_open_base"));

    match outcome {
        UrlExpansionOutcome::Ready { url, .. } => deliver_single(
            url,
            if use_quick_popup {
                format!("已在旁边小弹窗打开 {}", action.name)
            } else {
                format!("已打开 {}", action.name)
            },
        ),
        UrlExpansionOutcome::ExceedsLimit {
            ref truncated_url,
            ref base_url,
            truncated_chars,
            ..
        } => {
            if effective_truncate {
                deliver_single(
                    truncated_url.clone(),
                    format!(
                        "文本超长已按偏好截断至前 {truncated_chars} 字打开 {}（可在设置修改）",
                        action.name
                    ),
                )
            } else if effective_copy_open {
                let _ = platform::write_clipboard_text(text);
                deliver_single(
                    base_url.clone(),
                    format!(
                        "已按偏好复制全文并打开 {}，直接 Ctrl+V 粘贴（可在设置修改）",
                        action.name
                    ),
                )
            } else {
                ActionExecutionResult::UrlLengthExceeded {
                    action_id: action.id.clone(),
                    action_name: action.name.clone(),
                    outcome,
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_multi_url(
    action: &ActionItem,
    text: &str,
    url_opt: Option<&str>,
    max_encoded_chars: usize,
    url_open_mode: &str,
    overflow_policy: &str,
    url_browser: &str,
    url_browser_path: Option<&str>,
    use_quick_popup: bool,
    force_truncate: bool,
    copy_and_open_base: bool,
    skip_ask_compose: bool,
) -> ActionExecutionResult {
    let Some(templates) = action.templates.as_ref() else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("动作 {} 缺少 templates 配置", action.id),
            copied_text: None,
        };
    };

    let deliver_multi = |urls: Vec<String>, msg: String| -> ActionExecutionResult {
        if use_quick_popup {
            ActionExecutionResult::OpenQuickPopup {
                action_id: action.id.clone(),
                action_name: action.name.clone(),
                urls,
                message: msg,
            }
        } else {
            for url in &urls {
                if let Err(e) =
                    platform::open_external_url_with_browser(url, url_browser, url_browser_path)
                {
                    return ActionExecutionResult::Message {
                        ok: false,
                        message: format!("并发打开 URL 失败: {e}"),
                        copied_text: None,
                    };
                }
            }
            ActionExecutionResult::OpenedUrls { message: msg, urls }
        }
    };

    let any_text_search = templates.iter().any(|t| template_uses_text(t));
    if any_text_search && !force_truncate && !copy_and_open_base && !skip_ask_compose {
        if url_open_mode.eq_ignore_ascii_case("ask_compose") {
            return ActionExecutionResult::OpenAskCompose {
                initial_target_action_id: action.id.clone(),
                quoted_text: text.to_string(),
            };
        }
        if url_open_mode.eq_ignore_ascii_case("copy_and_open_base") {
            if !text.trim().is_empty() {
                let _ = platform::write_clipboard_text(text);
            }
            let base_urls: Vec<String> = templates
                .iter()
                .map(|tpl| base_url_for_template(tpl))
                .collect();
            let count = base_urls.len();
            return deliver_multi(
                base_urls,
                format!(
                    "已复制内容并打开 {count} 个空白页 ({})，直接 Ctrl+V 粘贴",
                    action.name
                ),
            );
        }
        if text.trim().is_empty() {
            let base_urls: Vec<String> = templates
                .iter()
                .map(|tpl| base_url_for_template(tpl))
                .collect();
            return deliver_multi(
                base_urls,
                if use_quick_popup {
                    format!("已在旁边小弹窗并排打开 {} 首页", action.name)
                } else {
                    format!("已打开 {} 首页", action.name)
                },
            );
        }
    }

    let effective_truncate =
        force_truncate || (!copy_and_open_base && overflow_policy.eq_ignore_ascii_case("truncate"));
    let effective_copy_open = copy_and_open_base
        || (!force_truncate && overflow_policy.eq_ignore_ascii_case("copy_and_open_base"));

    let mut urls_to_open = Vec::with_capacity(templates.len());
    for tpl in templates {
        let outcome = expand_url_template(
            tpl,
            text,
            url_opt,
            max_encoded_chars,
            action.long_text_fallback.as_deref(),
        );
        match outcome {
            UrlExpansionOutcome::Ready { url, .. } => urls_to_open.push(url),
            UrlExpansionOutcome::ExceedsLimit {
                ref truncated_url,
                ref base_url,
                ..
            } => {
                if effective_truncate {
                    urls_to_open.push(truncated_url.clone());
                } else if effective_copy_open {
                    let _ = platform::write_clipboard_text(text);
                    urls_to_open.push(base_url.clone());
                } else {
                    return ActionExecutionResult::UrlLengthExceeded {
                        action_id: action.id.clone(),
                        action_name: action.name.clone(),
                        outcome,
                    };
                }
            }
        }
    }

    let count = urls_to_open.len();
    deliver_multi(
        urls_to_open,
        if use_quick_popup {
            format!("已在旁边小弹窗并发打开 {count} 个引擎 ({})", action.name)
        } else {
            format!("已并发打开 {count} 个页面 ({})", action.name)
        },
    )
}

fn execute_win_system(
    action: &ActionItem,
    context: &ContextPayload,
    target_window_hwnd: Option<isize>,
) -> ActionExecutionResult {
    match action.system_action.as_deref() {
        Some("toggle_topmost") => match target_window_hwnd {
            Some(hwnd) => match platform::toggle_window_topmost(hwnd) {
                Ok(true) => ActionExecutionResult::Message {
                    ok: true,
                    message: "已置顶当前窗口 (HWND_TOPMOST)".into(),
                    copied_text: None,
                },
                Ok(false) => ActionExecutionResult::Message {
                    ok: true,
                    message: "已取消窗口置顶".into(),
                    copied_text: None,
                },
                Err(e) => ActionExecutionResult::Message {
                    ok: false,
                    message: format!("切换窗口置顶失败: {e}"),
                    copied_text: None,
                },
            },
            None => ActionExecutionResult::Message {
                ok: false,
                message: "未捕获到触发前前景窗口句柄".into(),
                copied_text: None,
            },
        },
        Some("clean_clipboard_text") => match platform::clean_clipboard_to_plain_text() {
            Ok(cleaned) => ActionExecutionResult::Message {
                ok: true,
                message: format!("已洗净剪贴板纯文本（{} 字符）", cleaned.chars().count()),
                copied_text: Some(cleaned),
            },
            Err(e) => ActionExecutionResult::Message {
                ok: false,
                message: format!("洗净剪贴板失败: {e}"),
                copied_text: None,
            },
        },
        Some("copy_file_paths") => {
            let paths: Vec<String> = context
                .files
                .as_ref()
                .map(|list| list.iter().map(|f| f.path.clone()).collect())
                .unwrap_or_default();
            if paths.is_empty() {
                return ActionExecutionResult::Message {
                    ok: false,
                    message: "当前未选中文件或文件夹".into(),
                    copied_text: None,
                };
            }
            let joined = paths.join("\r\n");
            match platform::write_clipboard_text(&joined) {
                Ok(()) => ActionExecutionResult::Message {
                    ok: true,
                    message: format!("已复制 {} 条完整路径到剪贴板", paths.len()),
                    copied_text: Some(joined),
                },
                Err(e) => ActionExecutionResult::Message {
                    ok: false,
                    message: format!("写入剪贴板失败: {e}"),
                    copied_text: None,
                },
            }
        }
        Some("open_terminal") => {
            let dir = resolve_terminal_dir(context);
            match platform::open_terminal_in_dir(&dir) {
                Ok(()) => ActionExecutionResult::Message {
                    ok: true,
                    message: format!("已在目录打开终端: {}", dir.display()),
                    copied_text: None,
                },
                Err(e) => ActionExecutionResult::Message {
                    ok: false,
                    message: format!("打开终端失败: {e}"),
                    copied_text: None,
                },
            }
        }
        other => ActionExecutionResult::Message {
            ok: false,
            message: format!("未知的系统动作类型: {other:?}"),
            copied_text: None,
        },
    }
}

fn resolve_terminal_dir(context: &ContextPayload) -> PathBuf {
    if let Some(first) = context.files.as_ref().and_then(|f| f.first()) {
        let p = PathBuf::from(&first.path);
        if first.is_dir || p.is_dir() {
            return p;
        }
        if let Some(parent) = p.parent() {
            return parent.to_path_buf();
        }
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

async fn execute_obsidian_inbox(
    text: &str,
    context: &ContextPayload,
    bridge: &BridgeClient,
    fallback_vault_path: Option<&PathBuf>,
) -> ActionExecutionResult {
    if text.trim().is_empty() {
        return ActionExecutionResult::Message {
            ok: false,
            message: "没有可收入收件箱的文本或链接".into(),
            copied_text: None,
        };
    }
    let req = InboxRequest {
        text: text.to_string(),
        url: context.url.clone(),
        source_title: context.foreground_app.as_ref().map(|a| a.title.clone()),
        source_app: context.foreground_app.as_ref().map(|a| a.exe.clone()),
        tags: None,
    };
    match bridge
        .send_inbox(&req, fallback_vault_path.map(PathBuf::as_path))
        .await
    {
        Ok(resp) => {
            let path_info = resp.path.unwrap_or_default();
            let mode_label = match resp.mode.as_deref() {
                Some("offline_appended") => "离线直写本地 Vault",
                _ => "Obsidian 桥接写入",
            };
            ActionExecutionResult::Message {
                ok: true,
                message: format!("{mode_label}成功: {path_info}"),
                copied_text: None,
            }
        }
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

async fn execute_obsidian_buerguo(text: &str, bridge: &BridgeClient) -> ActionExecutionResult {
    let query = text.trim().to_string();
    match bridge.search_buerguo(&query, Some(10)).await {
        Ok(resp) if resp.ok => ActionExecutionResult::BuErGuoResults {
            query,
            hits: resp.hits,
            offline: false,
            message: None,
        },
        Ok(resp) => ActionExecutionResult::BuErGuoResults {
            query,
            hits: Vec::new(),
            offline: false,
            message: resp.message.or(Some("检索未返回结果".into())),
        },
        Err(err) => ActionExecutionResult::BuErGuoResults {
            query,
            hits: Vec::new(),
            offline: true,
            message: Some(err),
        },
    }
}

async fn execute_obsidian_archive(
    context: &ContextPayload,
    bridge: &BridgeClient,
) -> ActionExecutionResult {
    let source_path = context
        .files
        .as_ref()
        .and_then(|list| list.first())
        .map(|f| f.path.clone())
        .or_else(|| context.image.as_ref().and_then(|i| i.temp_path.clone()));

    let Some(path) = source_path else {
        return ActionExecutionResult::Message {
            ok: false,
            message: "请先在桌面或资源管理器选中要归档的文件，或先截图".into(),
            copied_text: None,
        };
    };
    match bridge.archive_file(&path, None).await {
        Ok(resp) if resp.ok => {
            let wiki_link = resp.wiki_link.clone();
            if let Some(ref link) = wiki_link {
                let _ = platform::write_clipboard_text(link);
            }
            ActionExecutionResult::Message {
                ok: true,
                message: format!(
                    "已归档至 {} 并复制双链",
                    resp.vault_path.as_deref().unwrap_or("Vault")
                ),
                copied_text: wiki_link,
            }
        }
        Ok(resp) => ActionExecutionResult::Message {
            ok: false,
            message: resp.message.unwrap_or_else(|| "归档失败".into()),
            copied_text: None,
        },
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

async fn execute_obsidian_cockpit(
    action: &ActionItem,
    bridge: &BridgeClient,
) -> ActionExecutionResult {
    let Some(cmd_id) = action.command_id.as_deref() else {
        return ActionExecutionResult::Message {
            ok: false,
            message: format!("动作 {} 缺少 commandId", action.id),
            copied_text: None,
        };
    };
    match bridge.cockpit_action(cmd_id).await {
        Ok(resp) if resp.ok && resp.executed => ActionExecutionResult::Message {
            ok: true,
            message: format!("已执行驾驶舱命令: {cmd_id}"),
            copied_text: None,
        },
        Ok(resp) => ActionExecutionResult::Message {
            ok: false,
            message: resp
                .message
                .or(resp.error)
                .unwrap_or_else(|| format!("驾驶舱命令执行失败: {cmd_id}")),
            copied_text: None,
        },
        Err(err) => ActionExecutionResult::Message {
            ok: false,
            message: err,
            copied_text: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::actions::default_actions_config;
    use crate::core::protocol::{CursorPos, TriggerSource};

    #[tokio::test]
    async fn short_url_respects_url_open_mode_ask_compose_copy_base_and_direct() {
        let mut cfg = default_actions_config();
        let ctx = ContextPayload::from_text(
            TriggerSource::LongRightClick,
            CursorPos { x: 100, y: 100 },
            "Rust ownership".into(),
        );
        let bridge = BridgeClient::new(std::env::temp_dir());
        let local = LocalSettings::default();

        // 1. urlOpenMode = "ask_compose" opens Quick Ask even for short text
        cfg.settings.url_open_mode = "ask_compose".into();
        let res_ask = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "google-ai-search".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: None,
            },
            &bridge,
            &local,
            None,
        )
        .await;
        match res_ask {
            ActionExecutionResult::OpenAskCompose {
                initial_target_action_id,
                quoted_text,
            } => {
                assert_eq!(initial_target_action_id, "google-ai-search");
                assert_eq!(quoted_text, "Rust ownership");
            }
            other => panic!("expected OpenAskCompose, got {other:?}"),
        }

        // 2. Submitting from AskComposePanel with skip_ask_compose = true actually opens the URL (no loop!)
        let res_submitted = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "google-ai-search".into(),
                override_text: Some("解释一下\n\n「Rust ownership」".into()),
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: true,
                open_container_override: None,
            },
            &bridge,
            &local,
            None,
        )
        .await;
        match res_submitted {
            ActionExecutionResult::OpenedUrls { urls, .. } => {
                assert_eq!(urls.len(), 1);
                assert!(urls[0].starts_with("https://www.google.com/search?udm=50&q="));
            }
            other => panic!("expected OpenedUrls, got {other:?}"),
        }

        // 3. urlOpenMode = "copy_and_open_base" opens clean base URL even for short text
        cfg.settings.url_open_mode = "copy_and_open_base".into();
        let res_base = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "google-ai-search".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: None,
            },
            &bridge,
            &local,
            None,
        )
        .await;
        match res_base {
            ActionExecutionResult::OpenedUrls { urls, .. } => {
                assert_eq!(urls, vec!["https://www.google.com/search?udm=50"]);
            }
            other => panic!("expected OpenedUrls(base_url), got {other:?}"),
        }
    }

    #[tokio::test]
    async fn url_open_container_defaults_to_tab_and_switches_to_quick_popup_for_single_and_multi() {
        let cfg = default_actions_config();
        let ctx = ContextPayload::from_text(
            TriggerSource::LongRightClick,
            CursorPos { x: 400, y: 300 },
            "Tauri WebView2".into(),
        );
        let bridge = BridgeClient::new(std::env::temp_dir());

        // 1. Default settings stay on "tab" (zero regression!)
        let default_local = LocalSettings::default();
        assert_eq!(default_local.url_open_container, "tab");
        let res_tab = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "google-ai-search".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: None,
            },
            &bridge,
            &default_local,
            None,
        )
        .await;
        assert!(matches!(res_tab, ActionExecutionResult::OpenedUrls { .. }));

        // 2. Switching to "popup" returns OpenQuickPopup for both single URL and dual-ai-compare
        let popup_local = LocalSettings {
            url_open_container: "popup".into(),
            ..Default::default()
        };

        let res_popup_single = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "google-ai-search".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: None,
            },
            &bridge,
            &popup_local,
            None,
        )
        .await;
        match res_popup_single {
            ActionExecutionResult::OpenQuickPopup {
                action_id, urls, ..
            } => {
                assert_eq!(action_id, "google-ai-search");
                assert_eq!(urls.len(), 1);
                assert!(urls[0].contains("udm=50"));
            }
            other => panic!("expected OpenQuickPopup, got {other:?}"),
        }

        let res_popup_multi = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "dual-ai-compare".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: None,
            },
            &bridge,
            &popup_local,
            None,
        )
        .await;
        match res_popup_multi {
            ActionExecutionResult::OpenQuickPopup {
                action_id, urls, ..
            } => {
                assert_eq!(action_id, "dual-ai-compare");
                assert_eq!(urls.len(), 2);
                assert!(urls[0].contains("google.com"));
                assert!(urls[1].contains("perplexity.ai"));
            }
            other => panic!("expected OpenQuickPopup for UrlMulti, got {other:?}"),
        }

        // 3. Per-request override can force "tab" even when global is "popup", and vice versa
        let res_override_tab = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "google-ai-search".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: Some("tab".into()),
            },
            &bridge,
            &popup_local,
            None,
        )
        .await;
        assert!(matches!(
            res_override_tab,
            ActionExecutionResult::OpenedUrls { .. }
        ));

        let res_override_popup = execute_action(
            &cfg,
            &ctx,
            &ExecuteActionRequest {
                action_id: "perplexity-search".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: Some("popup".into()),
            },
            &bridge,
            &default_local,
            None,
        )
        .await;
        assert!(matches!(
            res_override_popup,
            ActionExecutionResult::OpenQuickPopup { .. }
        ));

        // 4. Empty/unselected context opens clean base landing URL without trailing empty `&q=`
        let empty_ctx =
            ContextPayload::empty(TriggerSource::LongRightClick, CursorPos { x: 100, y: 100 });
        let res_empty_google = execute_action(
            &cfg,
            &empty_ctx,
            &ExecuteActionRequest {
                action_id: "google-ai-search".into(),
                override_text: None,
                force_truncate_url: false,
                copy_and_open_base_url: false,
                skip_ask_compose: false,
                open_container_override: None,
            },
            &bridge,
            &popup_local,
            None,
        )
        .await;
        match res_empty_google {
            ActionExecutionResult::OpenQuickPopup { urls, .. } => {
                assert_eq!(urls, vec!["https://www.google.com/search?udm=50"]);
            }
            other => panic!("expected clean base OpenQuickPopup for empty context, got {other:?}"),
        }
    }
}
