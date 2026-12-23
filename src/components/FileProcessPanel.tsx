import { useState } from "react";
import type { OmniBridgeApi } from "../lib/tauriBridge";
import type {
  ActionExecutionResult,
  FileProcessPanelPayload,
  ImageProcessOp,
  ImageProcessResult,
  MediaTranscribeConfig,
} from "../types/protocol";

interface FileProcessPanelProps {
  api: OmniBridgeApi;
  data: FileProcessPanelPayload;
  onCopyText: (text: string) => void;
  onSendToInbox: (text: string) => void;
  onOpenVlmFromPdf: (res: ActionExecutionResult) => void;
  onRunOcrForPath: (path: string) => void;
  onRunQrForPath: (path: string) => void;
  onToast: (ok: boolean, message: string) => void;
  onBack: () => void;
}

function formatBytesUi(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function FileProcessPanel({
  api,
  data,
  onCopyText,
  onSendToInbox,
  onOpenVlmFromPdf,
  onRunOcrForPath,
  onRunQrForPath,
  onToast,
  onBack,
}: FileProcessPanelProps) {
  const { inspect, routeHint } = data;
  const [busy, setBusy] = useState(false);
  const [quality, setQuality] = useState(82);
  const [lastImageRes, setLastImageRes] = useState<ImageProcessResult | null>(null);

  // Audio/Video transcription extensible template config
  const [hasTranscribe, setHasTranscribe] = useState(data.hasMediaTranscribe);
  const [showTranscribeForm, setShowTranscribeForm] = useState(!data.hasMediaTranscribe);
  const [tProvider, setTProvider] = useState<MediaTranscribeConfig["provider"]>(
    (data.mediaTranscribeProvider as MediaTranscribeConfig["provider"]) || "openai_whisper",
  );
  const [tEndpoint, setTEndpoint] = useState(
    data.mediaTranscribeEndpoint || "http://127.0.0.1:8000/v1/audio/transcriptions",
  );
  const [tModel, setTModel] = useState(data.mediaTranscribeModel || "whisper-1");
  const [tLanguage, setTLanguage] = useState("zh");
  const [tApiKey, setTApiKey] = useState("");
  const [transcript, setTranscript] = useState<string | null>(null);

  const runImageOp = async (path: string, op: ImageProcessOp) => {
    setBusy(true);
    try {
      const res = await api.processImageFile(path, op, op === "compress_lossy" ? quality : undefined);
      setLastImageRes(res);
      onToast(true, res.message);
    } catch (err) {
      onToast(false, String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleArchive = async (path: string) => {
    setBusy(true);
    try {
      const msg = await api.archivePathToVault(path);
      onToast(true, msg);
    } catch (err) {
      onToast(false, String(err));
    } finally {
      setBusy(false);
    }
  };

  const handlePdfToVlm = async (path: string) => {
    setBusy(true);
    try {
      const res = await api.openPdfInVlm(path);
      onOpenVlmFromPdf(res);
    } catch (err) {
      onToast(false, String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveTranscribe = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await api.saveMediaTranscribeConfig({
        provider: tProvider,
        endpointUrl: tEndpoint.trim(),
        model: tModel.trim() || "whisper-1",
        language: tLanguage.trim() || undefined,
        apiKey: tApiKey.trim() || undefined,
      });
      setHasTranscribe(true);
      setShowTranscribeForm(false);
      setTApiKey("");
      onToast(true, "已保存音视频转写扩展端点配置");
    } catch (err) {
      onToast(false, String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleRunTranscribe = async (path: string) => {
    setBusy(true);
    try {
      const text = await api.runMediaTranscribe(path);
      setTranscript(text);
      onToast(true, "音视频转写完成");
    } catch (err) {
      onToast(false, String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="subpanel multimodal-panel" data-testid="file-process-panel">
      <div className="subpanel-header">
        <div>
          <h3 className="subpanel-title">多模态文件快处理 · {routeHint.badgeLabel}</h3>
          <p className="subpanel-subtitle">
            {inspect.fileName} · {formatBytesUi(inspect.sizeBytes)}
          </p>
        </div>
        <button type="button" className="btn-ghost" onClick={onBack}>
          返回 (Esc)
        </button>
      </div>

      {inspect.kind === "image" && (
        <>
          <div className="media-thumb-bar">
            <img src={inspect.previewDataUrl} alt={inspect.fileName} className="media-thumb-img" />
            <div className="media-thumb-meta">
              <div>
                <strong>{inspect.fileName}</strong>
              </div>
              <div>
                分辨率 {inspect.width}×{inspect.height} · {inspect.mime} ·{" "}
                {formatBytesUi(inspect.sizeBytes)}
              </div>
              <div>非破坏性处理：新文件生成在原文件同目录，绝不覆盖原图</div>
            </div>
          </div>

          <div className="quality-row">
            <span>有损 JPEG 压缩质量：</span>
            {[60, 75, 82, 90].map((q) => (
              <button
                key={q}
                type="button"
                className={`preset-chip ${quality === q ? "is-active-chip" : ""}`}
                onClick={() => setQuality(q)}
              >
                Q={q}
              </button>
            ))}
          </div>

          <div className="multimodal-action-bar">
            <button
              type="button"
              className="btn-primary"
              data-testid="img-op-lossless"
              disabled={busy}
              onClick={() => void runImageOp(inspect.path, "compress_lossless")}
            >
              无损压缩 PNG
            </button>
            <button
              type="button"
              className="btn-secondary"
              data-testid="img-op-lossy"
              disabled={busy}
              onClick={() => void runImageOp(inspect.path, "compress_lossy")}
            >
              有损压缩 JPEG (Q={quality})
            </button>
            <button
              type="button"
              className="btn-secondary"
              data-testid="img-op-webp"
              disabled={busy}
              onClick={() => void runImageOp(inspect.path, "convert_webp")}
            >
              转为 WebP
            </button>
            <button
              type="button"
              className="btn-secondary"
              data-testid="img-op-base64"
              disabled={busy}
              onClick={() => void runImageOp(inspect.path, "to_data_uri_base64")}
            >
              复制 Data URI Base64
            </button>
            <button
              type="button"
              className="btn-accent-soft"
              data-testid="img-op-archive"
              disabled={busy}
              onClick={() => void handleArchive(inspect.path)}
            >
              归档到 Vault 并复制 ![[双链]]
            </button>
          </div>

          <div className="multimodal-action-bar">
            <button
              type="button"
              className="btn-ghost"
              onClick={() => onRunOcrForPath(inspect.path)}
            >
              → 离线 OCR
            </button>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => onRunQrForPath(inspect.path)}
            >
              → 识别二维码
            </button>
          </div>

          {lastImageRes && (
            <div className="notice-banner notice-ok" data-testid="file-process-result">
              ✓ {lastImageRes.message}
              {lastImageRes.outputPath && (
                <div className="result-path-line">输出：{lastImageRes.outputPath}</div>
              )}
            </div>
          )}
        </>
      )}

      {inspect.kind === "pdf" && (
        <>
          <div className="info-card" data-testid="pdf-inspect-card">
            <div className="info-grid">
              <div>
                <span className="stat-label">PDF 版本</span>
                <strong>v{inspect.pdfVersion}</strong>
              </div>
              <div>
                <span className="stat-label">估算页数</span>
                <strong>{inspect.pageCountEstimate} 页</strong>
              </div>
              <div>
                <span className="stat-label">文件体积</span>
                <strong>{formatBytesUi(inspect.sizeBytes)}</strong>
              </div>
            </div>
            {(inspect.title || inspect.author) && (
              <div className="info-meta-line">
                {inspect.title && <span>标题：{inspect.title}</span>}
                {inspect.author && <span> · 作者：{inspect.author}</span>}
              </div>
            )}
            <div className="pdf-preview-box">{inspect.textPreview}</div>
          </div>

          <div className="multimodal-action-bar">
            <button
              type="button"
              className="btn-primary"
              data-testid="pdf-send-vlm-btn"
              disabled={busy || !inspect.canSendToVlm}
              onClick={() => void handlePdfToVlm(inspect.path)}
            >
              送交 VLM 阅读总结 PDF
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={() => void handleArchive(inspect.path)}
            >
              归档到 Obsidian Vault
            </button>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => onCopyText(inspect.path)}
            >
              复制路径
            </button>
          </div>
        </>
      )}

      {inspect.kind === "media" && (
        <>
          <div className="info-card" data-testid="media-inspect-card">
            <div className="info-grid">
              <div>
                <span className="stat-label">模态类型</span>
                <strong>{inspect.mediaKind === "video" ? "视频" : "音频"}</strong>
              </div>
              <div>
                <span className="stat-label">容器速览</span>
                <strong>{inspect.containerSummary}</strong>
              </div>
              <div>
                <span className="stat-label">MIME</span>
                <strong>{inspect.mime}</strong>
              </div>
            </div>
          </div>

          <div className="multimodal-action-bar">
            <button
              type="button"
              className="btn-primary"
              data-testid="media-transcribe-run-btn"
              disabled={busy || !hasTranscribe}
              onClick={() => void handleRunTranscribe(inspect.path)}
            >
              {busy ? "转写中…" : "一键语音 / 视频转写"}
            </button>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => setShowTranscribeForm((v) => !v)}
            >
              {showTranscribeForm ? "收起转写端点配置" : "配置本地/云端转写接口"}
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={() => void handleArchive(inspect.path)}
            >
              归档到 Vault
            </button>
          </div>

          {showTranscribeForm && (
            <form
              className="inline-setup-card"
              data-testid="media-transcribe-form"
              onSubmit={(e) => void handleSaveTranscribe(e)}
            >
              <div className="setup-guide-title">音视频转写扩展动作模板（零重构新模态接入）</div>
              <p className="setup-guide-desc">
                一键对接本机 faster-whisper / whisper.cpp、OpenAI Whisper 或 Gemini 原生音视频接口；配置仅存本机 settings.json。
              </p>
              <div className="setup-grid">
                <label className="setup-field">
                  <span>接口协议【必选】</span>
                  <select
                    value={tProvider}
                    onChange={(e) =>
                      setTProvider(e.target.value as MediaTranscribeConfig["provider"])
                    }
                  >
                    <option value="openai_whisper">OpenAI / 本地 Whisper (multipart)</option>
                    <option value="gemini_multimodal">Gemini 原生音视频多模态</option>
                    <option value="custom_http">自定义 HTTP 转写服务</option>
                  </select>
                </label>
                <label className="setup-field">
                  <span>模型名【必选】</span>
                  <input
                    type="text"
                    value={tModel}
                    onChange={(e) => setTModel(e.target.value)}
                    placeholder="whisper-1 或 gemini-2.5-flash"
                  />
                </label>
                <label className="setup-field setup-field-wide">
                  <span>接口 Endpoint URL【必选】</span>
                  <input
                    type="text"
                    value={tEndpoint}
                    onChange={(e) => setTEndpoint(e.target.value)}
                    placeholder="http://127.0.0.1:8000/v1/audio/transcriptions"
                  />
                </label>
                <label className="setup-field">
                  <span>主要语言【可选】</span>
                  <input
                    type="text"
                    value={tLanguage}
                    onChange={(e) => setTLanguage(e.target.value)}
                    placeholder="zh / en"
                  />
                </label>
                <label className="setup-field">
                  <span>API Key【本地可留空】</span>
                  <input
                    type="password"
                    value={tApiKey}
                    onChange={(e) => setTApiKey(e.target.value)}
                    placeholder="本地 Whisper 可留空"
                  />
                </label>
              </div>
              <div className="setup-actions">
                <button type="submit" className="btn-primary" disabled={busy}>
                  保存转写模板配置
                </button>
              </div>
            </form>
          )}

          {transcript && (
            <div className="transcript-box" data-testid="media-transcript-result">
              <div className="setup-guide-title">转写结果</div>
              <textarea className="ocr-textarea" spellCheck={false} value={transcript} readOnly />
              <div className="multimodal-action-bar">
                <button
                  type="button"
                  className="btn-primary"
                  onClick={() => onCopyText(transcript)}
                >
                  复制转写文本
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => onSendToInbox(transcript)}
                >
                  存入 2A-META 收件箱
                </button>
              </div>
            </div>
          )}
        </>
      )}

      {inspect.kind === "unsupported" && (
        <div className="empty-fallback-box">
          <p>{inspect.message}</p>
          <div className="multimodal-action-bar">
            <button
              type="button"
              className="btn-primary"
              onClick={() => void handleArchive(inspect.path)}
            >
              归档到 Obsidian Vault
            </button>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => onCopyText(inspect.path)}
            >
              复制完整路径
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
