use std::path::Path;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use futures_util::StreamExt;
use reqwest::{multipart, Client};
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::core::file_processor::mime_from_extension;
use crate::core::settings::MediaTranscribeConfig;
use crate::core::vlm::{
    build_gemini_multimodal_body, build_gemini_stream_endpoint, build_openai_chat_endpoint,
    build_openai_vision_body, parse_vlm_sse_payload, ResolvedVlmConfig, SseFrameParser,
    SseParsedEvent, VlmChatTurn, VlmMediaAttachment, VlmProvider,
};

#[derive(Clone)]
pub struct VlmClient {
    http: Client,
}

impl Default for VlmClient {
    fn default() -> Self {
        Self::new()
    }
}

impl VlmClient {
    pub fn new() -> Self {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(12))
            .timeout(Duration::from_secs(180))
            .build()
            .expect("failed to build VLM reqwest client");
        Self { http }
    }

    /// Stream multimodal VLM response over HTTP SSE (supports both OpenAI Vision and Gemini multimodal).
    /// Invokes `on_delta` for each incoming text chunk; exits promptly if `cancel_rx` turns true.
    pub async fn stream_completion<F>(
        &self,
        cfg: &ResolvedVlmConfig,
        history: &[VlmChatTurn],
        user_prompt: &str,
        attachment: Option<&VlmMediaAttachment>,
        mut cancel_rx: watch::Receiver<bool>,
        mut on_delta: F,
    ) -> Result<String, String>
    where
        F: FnMut(String),
    {
        let (endpoint, body, auth_mode) = match cfg.provider {
            VlmProvider::OpenAi => (
                build_openai_chat_endpoint(&cfg.base_url),
                build_openai_vision_body(&cfg.model, history, user_prompt, attachment),
                VlmProvider::OpenAi,
            ),
            VlmProvider::Gemini => (
                build_gemini_stream_endpoint(&cfg.base_url, &cfg.model),
                build_gemini_multimodal_body(history, user_prompt, attachment),
                VlmProvider::Gemini,
            ),
        };

        let mut req = self
            .http
            .post(&endpoint)
            .header("Accept", "text/event-stream")
            .json(&body);

        req = match auth_mode {
            VlmProvider::OpenAi => req.bearer_auth(&cfg.api_key),
            VlmProvider::Gemini => req.header("x-goog-api-key", &cfg.api_key),
        };

        let resp = req
            .send()
            .await
            .map_err(|e| format!("VLM 请求连接失败: {e}"))?;

        let status = resp.status();
        if !status.is_success() {
            let err_text = resp.text().await.unwrap_or_default();
            let concise = err_text.chars().take(360).collect::<String>();
            return Err(format!(
                "VLM 接口返回 HTTP {}: {}",
                status.as_u16(),
                concise
            ));
        }

        let mut parser = SseFrameParser::new();
        let mut full_text = String::new();
        let mut stream = resp.bytes_stream();

        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        break;
                    }
                }
                next_item = stream.next() => {
                    let Some(chunk_res) = next_item else {
                        break;
                    };
                    let bytes = chunk_res.map_err(|e| format!("读取 VLM 流式响应失败: {e}"))?;
                    for payload in parser.push_bytes(&bytes) {
                        match parse_vlm_sse_payload(cfg.provider, &payload) {
                            Some(SseParsedEvent::Delta(piece)) => {
                                full_text.push_str(&piece);
                                on_delta(piece);
                            }
                            Some(SseParsedEvent::Done) => {
                                return Ok(full_text);
                            }
                            Some(SseParsedEvent::Error(msg)) => {
                                return Err(format!("VLM 流式错误: {msg}"));
                            }
                            None => {}
                        }
                    }
                }
            }
        }

        // Flush any trailing SSE frame
        for payload in parser.finish() {
            if let Some(SseParsedEvent::Delta(piece)) =
                parse_vlm_sse_payload(cfg.provider, &payload)
            {
                full_text.push_str(&piece);
                on_delta(piece);
            }
        }

        Ok(full_text)
    }

    /// Execute extensible audio/video transcription against a configured local Whisper,
    /// OpenAI-compatible `/v1/audio/transcriptions`, or Gemini multimodal endpoint.
    pub async fn transcribe_media_file(
        &self,
        cfg: &MediaTranscribeConfig,
        file_path: &Path,
    ) -> Result<String, String> {
        let bytes = tokio::fs::read(file_path)
            .await
            .map_err(|e| format!("读取音视频文件失败: {e}"))?;
        let file_name = file_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("audio.wav")
            .to_string();
        let ext = file_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("wav");
        let mime = mime_from_extension(ext);

        match cfg.provider.as_str() {
            "gemini_multimodal" => {
                let endpoint = cfg.endpoint_url.trim().trim_end_matches('/');
                let clean_model = cfg.model.trim().trim_start_matches("models/");
                let url = if endpoint.contains(":generateContent") {
                    endpoint.to_string()
                } else if endpoint.ends_with("/v1beta") || endpoint.ends_with("/v1") {
                    format!("{endpoint}/models/{clean_model}:generateContent")
                } else {
                    format!("{endpoint}/v1beta/models/{clean_model}:generateContent")
                };

                let prompt = match cfg.language.as_deref().filter(|s| !s.trim().is_empty()) {
                    Some(lang) => format!("请将这段音视频内容完整转写为带标点的文字（主要语言：{lang}），并附上 3 条要点摘要。"),
                    None => "请将这段音视频内容完整转写为带标点的文字，并附上 3 条要点摘要。".to_string(),
                };
                let body = json!({
                    "contents": [{
                        "role": "user",
                        "parts": [
                            { "text": prompt },
                            {
                                "inlineData": {
                                    "mimeType": mime,
                                    "data": BASE64_STANDARD.encode(&bytes)
                                }
                            }
                        ]
                    }]
                });

                let mut req = self.http.post(&url).json(&body);
                if let Some(key) = cfg.api_key.as_deref().filter(|k| !k.trim().is_empty()) {
                    req = req.header("x-goog-api-key", key);
                }
                let resp = req
                    .send()
                    .await
                    .map_err(|e| format!("调用转写接口失败: {e}"))?;
                if !resp.status().is_success() {
                    let body_txt = resp.text().await.unwrap_or_default();
                    return Err(format!(
                        "转写接口报错: {}",
                        body_txt.chars().take(280).collect::<String>()
                    ));
                }
                let val: Value = resp
                    .json()
                    .await
                    .map_err(|e| format!("解析 Gemini 转写响应失败: {e}"))?;
                let mut text = String::new();
                if let Some(parts) = val
                    .get("candidates")
                    .and_then(Value::as_array)
                    .and_then(|c| c.first())
                    .and_then(|c| c.get("content"))
                    .and_then(|c| c.get("parts"))
                    .and_then(Value::as_array)
                {
                    for part in parts {
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            text.push_str(t);
                        }
                    }
                }
                if text.trim().is_empty() {
                    return Err("转写接口未返回文本内容".into());
                }
                Ok(text)
            }
            _ => {
                // Default: OpenAI / local faster-whisper / whisper.cpp compatible multipart/form-data
                let part = multipart::Part::bytes(bytes)
                    .file_name(file_name)
                    .mime_str(mime)
                    .map_err(|e| format!("构造上传表单失败: {e}"))?;
                let mut form = multipart::Form::new()
                    .part("file", part)
                    .text("model", cfg.model.clone());
                if let Some(lang) = cfg.language.as_deref().filter(|s| !s.trim().is_empty()) {
                    form = form.text("language", lang.to_string());
                }

                let mut req = self.http.post(cfg.endpoint_url.trim()).multipart(form);
                if let Some(key) = cfg.api_key.as_deref().filter(|k| !k.trim().is_empty()) {
                    req = req.bearer_auth(key);
                }

                let resp = req
                    .send()
                    .await
                    .map_err(|e| format!("连接转写服务失败 ({}): {e}", cfg.endpoint_url))?;
                if !resp.status().is_success() {
                    let status = resp.status().as_u16();
                    let err_txt = resp.text().await.unwrap_or_default();
                    return Err(format!(
                        "转写服务返回 HTTP {status}: {}",
                        err_txt.chars().take(280).collect::<String>()
                    ));
                }
                let raw = resp
                    .text()
                    .await
                    .map_err(|e| format!("读取转写响应失败: {e}"))?;
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(t) = val.get("text").and_then(Value::as_str) {
                        return Ok(t.to_string());
                    }
                }
                Ok(raw)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::vlm::VlmConfigSource;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn streams_openai_sse_chunks_over_real_loopback_http() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.contains("POST /v1/chat/completions"));
            assert!(req
                .to_ascii_lowercase()
                .contains("authorization: bearer test-openai-token"));

            let sse_body = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"第一段 \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"$$x^2 + y^2 = z^2$$\"}}]}\n\n",
                "data: [DONE]\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse_body}",
                sse_body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        });

        let client = VlmClient::new();
        let cfg = ResolvedVlmConfig {
            provider: VlmProvider::OpenAi,
            source: VlmConfigSource::LocalSettings,
            base_url: format!("http://127.0.0.1:{port}/v1"),
            model: "demo-vision".into(),
            api_key: "test-openai-token".into(),
        };
        let (_tx, rx) = watch::channel(false);
        let mut received = Vec::new();
        let full = client
            .stream_completion(&cfg, &[], "提取公式", None, rx, |d| received.push(d))
            .await
            .unwrap();

        assert_eq!(received, vec!["第一段 ", "$$x^2 + y^2 = z^2$$"]);
        assert_eq!(full, "第一段 $$x^2 + y^2 = z^2$$");
    }

    #[tokio::test]
    async fn streams_gemini_sse_chunks_using_x_goog_api_key_header() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(
                req.contains("POST /v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse")
            );
            assert!(req
                .to_ascii_lowercase()
                .contains("x-goog-api-key: test-gemini-token"));

            let sse_body = concat!(
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Gemini 看图结果\"}]}}]}\n\n",
                "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse_body}",
                sse_body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        });

        let client = VlmClient::new();
        let cfg = ResolvedVlmConfig {
            provider: VlmProvider::Gemini,
            source: VlmConfigSource::ObsidianBridge,
            base_url: format!("http://127.0.0.1:{port}/v1beta"),
            model: "gemini-2.5-flash".into(),
            api_key: "test-gemini-token".into(),
        };
        let (_tx, rx) = watch::channel(false);
        let full = client
            .stream_completion(&cfg, &[], "描述图片", None, rx, |_| {})
            .await
            .unwrap();

        assert_eq!(full, "Gemini 看图结果");
    }
}
