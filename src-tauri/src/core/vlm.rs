use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::core::bridge_models::AiConfigResponse;
use crate::core::settings::StandaloneVlmConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VlmProvider {
    OpenAi,
    Gemini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VlmConfigSource {
    ObsidianBridge,
    LocalSettings,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedVlmConfig {
    pub provider: VlmProvider,
    pub source: VlmConfigSource,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

/// Never leak API keys into Debug or tracing logs.
impl fmt::Debug for ResolvedVlmConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedVlmConfig")
            .field("provider", &self.provider)
            .field("source", &self.source)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

/// Safe frontend-facing config status (NEVER contains plaintext `api_key`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VlmConfigStatus {
    pub configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<VlmConfigSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<VlmProvider>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VlmPreset {
    pub id: String,
    pub label: String,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VlmChatTurn {
    pub role: String, // "user" | "assistant"
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VlmMediaAttachment {
    pub mime: String,
    pub base64: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VlmStreamEvent {
    pub request_id: String,
    pub delta: String,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<VlmConfigSource>,
}

pub fn builtin_vlm_presets() -> Vec<VlmPreset> {
    vec![
        VlmPreset {
            id: "explain_error".into(),
            label: "解释报错截图".into(),
            prompt: "请分析这张报错截图：1) 用一句话指出核心报错根因；2) 列出最可能的 2-3 个排查原因；3) 给出可直接执行的修复命令或代码修改。请使用简洁中文 Markdown 输出。".into(),
        },
        VlmPreset {
            id: "to_markdown_table".into(),
            label: "转为 Markdown 表格".into(),
            prompt: "请准确识别图片中的表格或结构化数据，完整转换为标准 Markdown 表格（保留表头与数值精度，不要遗漏行列），如有多张表请分节输出。".into(),
        },
        VlmPreset {
            id: "extract_latex".into(),
            label: "提取 LaTeX 公式".into(),
            prompt: "请精确提取图片中的所有数学公式与推导步骤，使用标准 LaTeX 语法（行内公式用 `$...$`，独立公式块用 `$$...$$`），确保符号、上下标和矩阵完整无误。".into(),
        },
        VlmPreset {
            id: "translate_zh_en".into(),
            label: "中英翻译图片".into(),
            prompt: "请识别图片中的文字并进行高质量中英互译（原文为英文则译为自然流畅的简体中文，原文为中文则译为地道英文），保留关键术语和版式层级。".into(),
        },
    ]
}

/// Auto-detect OpenAI-compatible vs Gemini native multimodal API from explicit hint or base URL.
pub fn detect_vlm_provider(hint: Option<&str>, base_url: &str) -> VlmProvider {
    if let Some(h) = hint.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = h.to_ascii_lowercase();
        if lower == "gemini" || lower == "google" {
            return VlmProvider::Gemini;
        }
        if lower == "openai" || lower == "openai_compatible" {
            return VlmProvider::OpenAi;
        }
    }

    let url_lower = base_url.trim().to_ascii_lowercase();
    if url_lower.contains("generativelanguage.googleapis.com")
        || url_lower.contains(":streamgeneratecontent")
        || url_lower.contains(":generatecontent")
    {
        VlmProvider::Gemini
    } else {
        VlmProvider::OpenAi
    }
}

/// Resolve VLM runtime configuration strictly following the priority contract:
/// 1) Live Obsidian brother plugin `GET /api/ai-config` (inheriting `life-cockpit` + `omni-assistant` VLM override)
/// 2) Local `%LOCALAPPDATA%\OmniAssistant\settings.json` standalone VLM config
/// 3) Unconfigured error with clear one-step guidance
pub fn resolve_vlm_config(
    bridge_cfg: Option<&AiConfigResponse>,
    local_cfg: Option<&StandaloneVlmConfig>,
) -> Result<ResolvedVlmConfig, VlmConfigStatus> {
    // Priority 1: Obsidian brother plugin GET /api/ai-config
    if let Some(b) = bridge_cfg {
        let api_key = b.api_key.as_deref().map(str::trim).unwrap_or("");
        let model = b
            .vlm_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| b.model.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            .unwrap_or("");

        if b.ok && b.available && !api_key.is_empty() && !model.is_empty() {
            let base_url = b
                .base_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("https://api.openai.com/v1")
                .to_string();
            let provider = detect_vlm_provider(None, &base_url);
            return Ok(ResolvedVlmConfig {
                provider,
                source: VlmConfigSource::ObsidianBridge,
                base_url,
                model: model.to_string(),
                api_key: api_key.to_string(),
            });
        }
    }

    // Priority 2: Standalone local settings.json VLM fallback
    if let Some(local) = local_cfg {
        let api_key = local.api_key.trim();
        let model = local.model.trim();
        let base_url = local.base_url.trim();
        if !api_key.is_empty() && !model.is_empty() && !base_url.is_empty() {
            let provider = detect_vlm_provider(Some(&local.provider), base_url);
            return Ok(ResolvedVlmConfig {
                provider,
                source: VlmConfigSource::LocalSettings,
                base_url: base_url.to_string(),
                model: model.to_string(),
                api_key: api_key.to_string(),
            });
        }
    }

    Err(VlmConfigStatus {
        configured: false,
        source: None,
        provider: None,
        model: None,
        base_url: None,
        message: "尚未检测到可用的多模态 VLM 配置".into(),
        setup_hint: Some(
            "零重复配 Key 方案：启动 Obsidian 并确保 LifeCopilot / 万能助手插件已启用即可自动继承；或在下方填写独立 VLM 接口（仅存本机 settings.json，不入云）。".into(),
        ),
    })
}

pub fn status_from_resolved(cfg: &ResolvedVlmConfig) -> VlmConfigStatus {
    let source_label = match cfg.source {
        VlmConfigSource::ObsidianBridge => "已从 Obsidian 桥接实时继承 AI 配置（零重复配 Key）",
        VlmConfigSource::LocalSettings => {
            "使用本机 settings.json 独立 VLM 配置（Obsidian 离线兜底）"
        }
    };
    VlmConfigStatus {
        configured: true,
        source: Some(cfg.source),
        provider: Some(cfg.provider),
        model: Some(cfg.model.clone()),
        base_url: Some(cfg.base_url.clone()),
        message: source_label.into(),
        setup_hint: None,
    }
}

/// Normalize OpenAI-compatible `/chat/completions` endpoint URL.
pub fn build_openai_chat_endpoint(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/chat/completions")
    } else {
        format!("{trimmed}/v1/chat/completions")
    }
}

/// Normalize Gemini native streaming SSE endpoint (`?alt=sse`).
/// API key is ALWAYS passed via `x-goog-api-key` HTTP header, never embedded in the URL.
pub fn build_gemini_stream_endpoint(base_url: &str, model: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    let clean_model = model.trim().trim_start_matches("models/");
    if trimmed.contains(":streamGenerateContent") {
        if trimmed.contains("alt=sse") {
            trimmed.to_string()
        } else if trimmed.contains('?') {
            format!("{trimmed}&alt=sse")
        } else {
            format!("{trimmed}?alt=sse")
        }
    } else if trimmed.ends_with("/v1beta") || trimmed.ends_with("/v1") {
        format!("{trimmed}/models/{clean_model}:streamGenerateContent?alt=sse")
    } else {
        format!("{trimmed}/v1beta/models/{clean_model}:streamGenerateContent?alt=sse")
    }
}

/// Build an OpenAI Vision streaming request payload supporting initial image + multi-turn follow-ups.
pub fn build_openai_vision_body(
    model: &str,
    history: &[VlmChatTurn],
    user_prompt: &str,
    attachment: Option<&VlmMediaAttachment>,
) -> Value {
    let mut messages: Vec<Value> = vec![json!({
        "role": "system",
        "content": "你是万能助手 (OmniAssistant) 内置的多模态 AI 助手。请用清晰、结构化的简体中文 Markdown 回答，代码使用带语言标记的代码块，数学公式使用 LaTeX ($...$ / $$...$$)。"
    })];

    let mut attached_image = false;
    for turn in history {
        if turn.role == "user" && !attached_image {
            if let Some(media) = attachment {
                if media.mime.starts_with("image/") {
                    messages.push(json!({
                        "role": "user",
                        "content": [
                            { "type": "text", "text": turn.content },
                            {
                                "type": "image_url",
                                "image_url": {
                                    "url": format!("data:{};base64,{}", media.mime, media.base64)
                                }
                            }
                        ]
                    }));
                    attached_image = true;
                    continue;
                }
            }
        }
        messages.push(json!({
            "role": turn.role,
            "content": turn.content,
        }));
    }

    if !attached_image {
        if let Some(media) = attachment {
            if media.mime.starts_with("image/") {
                messages.push(json!({
                    "role": "user",
                    "content": [
                        { "type": "text", "text": user_prompt },
                        {
                            "type": "image_url",
                            "image_url": {
                                "url": format!("data:{};base64,{}", media.mime, media.base64)
                            }
                        }
                    ]
                }));
            } else {
                // Non-image attachment (e.g. PDF summary text already included in user_prompt)
                messages.push(json!({
                    "role": "user",
                    "content": user_prompt
                }));
            }
        } else {
            messages.push(json!({
                "role": "user",
                "content": user_prompt
            }));
        }
    } else {
        messages.push(json!({
            "role": "user",
            "content": user_prompt
        }));
    }

    json!({
        "model": model,
        "stream": true,
        "messages": messages
    })
}

/// Build a Gemini multimodal streaming request payload (supports image/*, application/pdf, audio/*, video/* via inlineData).
pub fn build_gemini_multimodal_body(
    history: &[VlmChatTurn],
    user_prompt: &str,
    attachment: Option<&VlmMediaAttachment>,
) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    let mut attached_media = false;

    for turn in history {
        let gemini_role = if turn.role == "assistant" {
            "model"
        } else {
            "user"
        };
        let mut parts = vec![json!({ "text": turn.content })];
        if gemini_role == "user" && !attached_media {
            if let Some(media) = attachment {
                parts.push(json!({
                    "inlineData": {
                        "mimeType": media.mime,
                        "data": media.base64,
                    }
                }));
                attached_media = true;
            }
        }
        contents.push(json!({
            "role": gemini_role,
            "parts": parts,
        }));
    }

    let mut current_parts = vec![json!({ "text": user_prompt })];
    if !attached_media {
        if let Some(media) = attachment {
            current_parts.push(json!({
                "inlineData": {
                    "mimeType": media.mime,
                    "data": media.base64,
                }
            }));
        }
    }
    contents.push(json!({
        "role": "user",
        "parts": current_parts,
    }));

    json!({
        "systemInstruction": {
            "parts": [{
                "text": "你是万能助手 (OmniAssistant) 内置的多模态 AI 助手。请用清晰、结构化的简体中文 Markdown 回答，代码使用带语言标记的代码块，数学公式使用 LaTeX ($...$ / $$...$$)。"
            }]
        },
        "contents": contents
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseParsedEvent {
    Delta(String),
    Done,
    Error(String),
}

/// Incremental SSE byte-stream parser resilient to arbitrary TCP chunk splits and CRLF/LF endings.
#[derive(Debug, Default)]
pub struct SseFrameParser {
    buffer: Vec<u8>,
    event_data_lines: Vec<String>,
}

impl SseFrameParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed raw bytes received from an HTTP stream and emit any completed SSE `data:` payloads.
    pub fn push_bytes(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(chunk);
        let mut completed_payloads = Vec::new();

        while let Some(nl_pos) = self.buffer.iter().position(|&b| b == b'\n') {
            let mut line_bytes = self.buffer.drain(..=nl_pos).collect::<Vec<u8>>();
            // Strip trailing '\n' and optional '\r'
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
            }
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes).into_owned();
            if line.is_empty() {
                if !self.event_data_lines.is_empty() {
                    completed_payloads.push(self.event_data_lines.join("\n"));
                    self.event_data_lines.clear();
                }
            } else if let Some(rest) = line.strip_prefix("data:") {
                let value = rest.strip_prefix(' ').unwrap_or(rest);
                self.event_data_lines.push(value.to_string());
            }
        }

        completed_payloads
    }

    /// Flush any remaining trailing data payload after EOF.
    pub fn finish(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.buffer.is_empty() {
            let tail = String::from_utf8_lossy(&self.buffer)
                .trim_end_matches('\r')
                .to_string();
            self.buffer.clear();
            if let Some(rest) = tail.strip_prefix("data:") {
                let value = rest.strip_prefix(' ').unwrap_or(rest);
                self.event_data_lines.push(value.to_string());
            }
        }
        if !self.event_data_lines.is_empty() {
            out.push(self.event_data_lines.join("\n"));
            self.event_data_lines.clear();
        }
        out
    }
}

/// Extract text delta / completion / error from a single SSE `data` payload for OpenAI or Gemini.
pub fn parse_vlm_sse_payload(provider: VlmProvider, raw_data: &str) -> Option<SseParsedEvent> {
    let trimmed = raw_data.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "[DONE]" {
        return Some(SseParsedEvent::Done);
    }

    let val: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => return None,
    };

    if let Some(err_msg) = val.get("error").and_then(|e| {
        e.get("message")
            .and_then(Value::as_str)
            .or_else(|| e.as_str())
    }) {
        return Some(SseParsedEvent::Error(err_msg.to_string()));
    }

    match provider {
        VlmProvider::OpenAi => {
            let choices = val.get("choices")?.as_array()?;
            let first = choices.first()?;
            if let Some(content) = first
                .get("delta")
                .and_then(|d| d.get("content"))
                .and_then(Value::as_str)
            {
                if !content.is_empty() {
                    return Some(SseParsedEvent::Delta(content.to_string()));
                }
            }
            // Fallback for non-streaming / message-style chunks
            if let Some(content) = first
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_str)
            {
                if !content.is_empty() {
                    return Some(SseParsedEvent::Delta(content.to_string()));
                }
            }
            if first.get("finish_reason").and_then(Value::as_str).is_some() {
                return Some(SseParsedEvent::Done);
            }
            None
        }
        VlmProvider::Gemini => {
            let candidates = val.get("candidates")?.as_array()?;
            let first = candidates.first()?;
            let mut combined = String::new();
            if let Some(parts) = first
                .get("content")
                .and_then(|c| c.get("parts"))
                .and_then(Value::as_array)
            {
                for part in parts {
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        combined.push_str(text);
                    }
                }
            }
            if !combined.is_empty() {
                return Some(SseParsedEvent::Delta(combined));
            }
            if first
                .get("finishReason")
                .and_then(Value::as_str)
                .map(|r| r == "STOP" || r == "MAX_TOKENS")
                .unwrap_or(false)
            {
                return Some(SseParsedEvent::Done);
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn config_resolution_prefers_obsidian_bridge_vlm_override_then_falls_back_to_local() {
        let bridge = AiConfigResponse {
            ok: true,
            available: true,
            base_url: Some("https://generativelanguage.googleapis.com/v1beta".into()),
            model: Some("gemini-text".into()),
            vlm_model: Some("gemini-2.5-flash".into()),
            api_key: Some("bridge-test-placeholder-key".into()),
        };
        let local = StandaloneVlmConfig {
            provider: "openai".into(),
            base_url: "https://api.example.com/v1".into(),
            api_key: "local-test-placeholder-key".into(),
            model: "gpt-vision-demo".into(),
        };

        let resolved = resolve_vlm_config(Some(&bridge), Some(&local)).unwrap();
        assert_eq!(resolved.source, VlmConfigSource::ObsidianBridge);
        assert_eq!(resolved.provider, VlmProvider::Gemini);
        assert_eq!(resolved.model, "gemini-2.5-flash");
        assert!(!format!("{resolved:?}").contains("bridge-test-placeholder-key"));

        // When Obsidian bridge is offline -> seamlessly falls back to local settings.json
        let fallback = resolve_vlm_config(None, Some(&local)).unwrap();
        assert_eq!(fallback.source, VlmConfigSource::LocalSettings);
        assert_eq!(fallback.provider, VlmProvider::OpenAi);
        assert_eq!(fallback.model, "gpt-vision-demo");

        // When neither configured -> returns clear one-step setup guide
        let unconfigured = resolve_vlm_config(None, None).unwrap_err();
        assert!(!unconfigured.configured);
        assert!(unconfigured.setup_hint.unwrap().contains("settings.json"));
    }

    #[test]
    fn endpoints_normalize_openai_and_gemini_without_embedding_key() {
        assert_eq!(
            build_openai_chat_endpoint("https://api.example.com/v1/"),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(
            build_openai_chat_endpoint("https://proxy.example.com"),
            "https://proxy.example.com/v1/chat/completions"
        );
        assert_eq!(
            build_gemini_stream_endpoint(
                "https://generativelanguage.googleapis.com/v1beta",
                "models/gemini-2.5-flash"
            ),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
        );
    }

    #[test]
    fn sse_parser_handles_arbitrary_chunk_boundaries_for_openai_and_gemini() {
        let stream_openai = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"，世界！\"}}]}\n\n",
            "data: [DONE]\n\n"
        );

        let mut parser = SseFrameParser::new();
        let mut events = Vec::new();
        // Feed 3 bytes at a time to stress-test multi-byte UTF-8 and line boundary splits
        for chunk in stream_openai.as_bytes().chunks(3) {
            for payload in parser.push_bytes(chunk) {
                if let Some(ev) = parse_vlm_sse_payload(VlmProvider::OpenAi, &payload) {
                    events.push(ev);
                }
            }
        }
        for payload in parser.finish() {
            if let Some(ev) = parse_vlm_sse_payload(VlmProvider::OpenAi, &payload) {
                events.push(ev);
            }
        }

        assert_eq!(
            events,
            vec![
                SseParsedEvent::Delta("你好".into()),
                SseParsedEvent::Delta("，世界！".into()),
                SseParsedEvent::Done,
            ]
        );

        let gemini_chunk = r#"{"candidates":[{"content":{"parts":[{"text":"$$E = mc^2$$"}]}}]}"#;
        assert_eq!(
            parse_vlm_sse_payload(VlmProvider::Gemini, gemini_chunk),
            Some(SseParsedEvent::Delta("$$E = mc^2$$".into()))
        );
    }

    #[test]
    fn openai_and_gemini_bodies_embed_multimodal_attachments_cleanly() {
        let img = VlmMediaAttachment {
            mime: "image/png".into(),
            base64: "QUJD".into(),
        };
        let openai_body = build_openai_vision_body("vision-model", &[], "解释图", Some(&img));
        assert_eq!(openai_body["stream"], true);
        assert_eq!(
            openai_body["messages"][1]["content"][1]["image_url"]["url"],
            "data:image/png;base64,QUJD"
        );

        let pdf = VlmMediaAttachment {
            mime: "application/pdf".into(),
            base64: "JVBERi0=".into(),
        };
        let gemini_body = build_gemini_multimodal_body(&[], "总结 PDF", Some(&pdf));
        assert_eq!(
            gemini_body["contents"][0]["parts"][1]["inlineData"]["mimeType"],
            "application/pdf"
        );
    }

    proptest! {
        #[test]
        fn sse_parser_reassembles_identical_text_regardless_of_chunk_size(
            pieces in prop::collection::vec("[a-zA-Z0-9\u{4e00}-\u{4e10}]{1,12}", 1..8),
            chunk_size in 1usize..37usize,
        ) {
            let mut raw = String::new();
            for p in &pieces {
                let payload = json!({"choices": [{"delta": {"content": p}}]}).to_string();
                raw.push_str("data: ");
                raw.push_str(&payload);
                raw.push_str("\n\n");
            }
            raw.push_str("data: [DONE]\n\n");

            let mut parser = SseFrameParser::new();
            let mut reconstructed = String::new();
            let mut saw_done = false;

            for chunk in raw.as_bytes().chunks(chunk_size) {
                for payload in parser.push_bytes(chunk) {
                    match parse_vlm_sse_payload(VlmProvider::OpenAi, &payload) {
                        Some(SseParsedEvent::Delta(t)) => reconstructed.push_str(&t),
                        Some(SseParsedEvent::Done) => saw_done = true,
                        _ => {}
                    }
                }
            }

            prop_assert_eq!(reconstructed, pieces.concat());
            prop_assert!(saw_done);
        }
    }
}
