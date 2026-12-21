import { useCallback, useEffect, useRef, useState } from "react";
import type { OmniBridgeApi } from "../lib/tauriBridge";
import type {
  OpenVlmBubblePayload,
  StandaloneVlmConfig,
  VlmChatTurn,
  VlmConfigStatus,
  VlmPreset,
} from "../types/protocol";
import { MarkdownRenderer } from "./MarkdownRenderer";

interface VlmBubblePanelProps {
  api: OmniBridgeApi;
  initialData: OpenVlmBubblePayload;
  onCopyText: (text: string, label?: string) => void;
  onSendToInbox: (text: string) => void;
  onOpenExternalUrl: (url: string) => void;
  onToast: (ok: boolean, message: string) => void;
  onBack: () => void;
}

export function VlmBubblePanel({
  api,
  initialData,
  onCopyText,
  onSendToInbox,
  onOpenExternalUrl,
  onToast,
  onBack,
}: VlmBubblePanelProps) {
  const [configStatus, setConfigStatus] = useState<VlmConfigStatus>(initialData.configStatus);
  const [turns, setTurns] = useState<VlmChatTurn[]>([]);
  const [streamingText, setStreamingText] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [activeRequestId, setActiveRequestId] = useState<string | null>(null);
  const [promptInput, setPromptInput] = useState(initialData.initialPrompt ?? "");
  const [showConfigForm, setShowConfigForm] = useState(!initialData.configStatus.configured);

  // Standalone fallback VLM form fields (stored ONLY locally in settings.json)
  const [provider, setProvider] = useState("auto");
  const [baseUrl, setBaseUrl] = useState("https://api.openai.com/v1");
  const [model, setModel] = useState("gpt-4o-mini");
  const [apiKey, setApiKey] = useState("");
  const [savingCfg, setSavingCfg] = useState(false);

  const activeReqRef = useRef<string | null>(null);
  const streamBufRef = useRef("");
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    activeReqRef.current = activeRequestId;
  }, [activeRequestId]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void api
      .onVlmStreamChunk((ev) => {
        if (ev.requestId !== activeReqRef.current) return;
        if (ev.delta) {
          streamBufRef.current += ev.delta;
          setStreamingText(streamBufRef.current);
          if (scrollRef.current) {
            scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
          }
        }
        if (ev.done) {
          const finalText = streamBufRef.current;
          streamBufRef.current = "";
          setStreaming(false);
          setActiveRequestId(null);
          activeReqRef.current = null;
          setStreamingText("");

          if (ev.error) {
            onToast(false, ev.error);
            if (finalText.trim()) {
              setTurns((prev) => [
                ...prev,
                { role: "assistant", content: `${finalText}\n\n> ⚠️ ${ev.error}` },
              ]);
            }
          } else if (finalText.trim()) {
            setTurns((prev) => [...prev, { role: "assistant", content: finalText }]);
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      unlisten?.();
    };
  }, [api, onToast]);

  const sendPrompt = useCallback(
    async (text: string) => {
      const cleaned = text.trim();
      if (!cleaned) return;
      if (!configStatus.configured) {
        setShowConfigForm(true);
        onToast(false, "请先配置 VLM 接口或启动 Obsidian 自动继承 AI 配置");
        return;
      }

      if (activeReqRef.current) {
        await api.cancelVlmStream(activeReqRef.current);
      }

      const historySnapshot = [...turns];
      const reqId = `vlm-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      activeReqRef.current = reqId;
      streamBufRef.current = "";
      setActiveRequestId(reqId);
      setStreaming(true);
      setStreamingText("");
      setPromptInput("");
      setTurns((prev) => [...prev, { role: "user", content: cleaned }]);

      try {
        const latestStatus = await api.startVlmStream({
          requestId: reqId,
          prompt: cleaned,
          history: historySnapshot,
          imageDataUrl: initialData.imageDataUrl,
          imageTempPath: initialData.imageTempPath,
          mediaMime: initialData.mediaMime,
        });
        setConfigStatus(latestStatus);
      } catch (err) {
        setStreaming(false);
        setActiveRequestId(null);
        activeReqRef.current = null;
        onToast(false, String(err));
      }
    },
    [
      api,
      configStatus.configured,
      initialData.imageDataUrl,
      initialData.imageTempPath,
      initialData.mediaMime,
      onToast,
      turns,
    ],
  );

  const handleStop = async () => {
    if (activeReqRef.current) {
      await api.cancelVlmStream(activeReqRef.current);
      const partial = streamBufRef.current;
      streamBufRef.current = "";
      setStreaming(false);
      setActiveRequestId(null);
      activeReqRef.current = null;
      setStreamingText("");
      if (partial.trim()) {
        setTurns((prev) => [...prev, { role: "assistant", content: `${partial}\n\n_(已手动停止生成)_` }]);
      }
    }
  };

  const handleSaveStandaloneConfig = async (e: React.FormEvent) => {
    e.preventDefault();
    setSavingCfg(true);
    try {
      const payload: StandaloneVlmConfig = {
        provider,
        baseUrl: baseUrl.trim(),
        model: model.trim(),
        apiKey: apiKey.trim(),
      };
      const updated = await api.saveStandaloneVlmConfig(payload);
      setConfigStatus(updated);
      setApiKey("");
      if (updated.configured) {
        setShowConfigForm(false);
        onToast(true, `独立 VLM 配置已保存 (${updated.model})`);
      }
    } catch (err) {
      onToast(false, String(err));
    } finally {
      setSavingCfg(false);
    }
  };

  const latestAssistantReply =
    streamingText ||
    [...turns].reverse().find((t) => t.role === "assistant")?.content ||
    "";

  return (
    <section className="subpanel multimodal-panel" data-testid="vlm-bubble-panel">
      <div className="subpanel-header">
        <div>
          <h3 className="subpanel-title">多模态 AI 流式气泡（VLM）</h3>
          <p className="subpanel-subtitle">
            {initialData.mediaLabel ?? "多模态问答"} ·{" "}
            {configStatus.configured
              ? `${configStatus.source === "obsidian_bridge" ? "继承 Obsidian" : "本机兜底"} · ${configStatus.model}`
              : "未检测到 VLM 配置"}
          </p>
        </div>
        <div className="header-actions-inline">
          <button
            type="button"
            className="btn-ghost"
            onClick={() => setShowConfigForm((v) => !v)}
          >
            {showConfigForm ? "收起配置" : "VLM 配置"}
          </button>
          <button type="button" className="btn-ghost" onClick={onBack}>
            返回 (Esc)
          </button>
        </div>
      </div>

      {initialData.imageDataUrl && (
        <div className="media-thumb-bar">
          <img
            src={initialData.imageDataUrl}
            alt="待分析图片"
            className="media-thumb-img"
          />
          <span className="media-thumb-meta">
            点击下方快捷指令秒问，或在底部输入自定义追问（保留图片上下文多轮对话）
          </span>
        </div>
      )}

      {initialData.pdfInfo && (
        <div className="notice-banner notice-info">
          📄 PDF 文档：{initialData.pdfInfo.fileName}（v{initialData.pdfInfo.pdfVersion} · 约{" "}
          {initialData.pdfInfo.pageCountEstimate} 页）
        </div>
      )}

      {showConfigForm && (
        <form
          className="inline-setup-card"
          data-testid="vlm-setup-card"
          onSubmit={(e) => void handleSaveStandaloneConfig(e)}
        >
          <div className="setup-guide-title">
            {configStatus.configured ? "本机独立 VLM 兜底配置" : "一步引导：配置 VLM 通道"}
          </div>
          <p className="setup-guide-desc">
            {configStatus.setupHint ??
              "优先自动从运行中的 Obsidian 兄弟插件继承 LifeCopilot AI 配置（零重复配 Key）；Obsidian 关闭时回退使用此本机配置（仅存本地 settings.json，严禁入云）。"}
          </p>
          <div className="setup-grid">
            <label className="setup-field">
              <span>接口协议【可选】</span>
              <select value={provider} onChange={(e) => setProvider(e.target.value)}>
                <option value="auto">自动识别 (OpenAI / Gemini)</option>
                <option value="openai">OpenAI Vision 兼容</option>
                <option value="gemini">Google Gemini 原生多模态</option>
              </select>
            </label>
            <label className="setup-field">
              <span>模型名称【必选】</span>
              <input
                type="text"
                value={model}
                onChange={(e) => setModel(e.target.value)}
                placeholder="如 gemini-2.5-flash 或 gpt-4o-mini"
              />
            </label>
            <label className="setup-field setup-field-wide">
              <span>Base URL【必选】</span>
              <input
                type="text"
                value={baseUrl}
                onChange={(e) => setBaseUrl(e.target.value)}
                placeholder="https://api.openai.com/v1 或 https://generativelanguage.googleapis.com/v1beta"
              />
            </label>
            <label className="setup-field setup-field-wide">
              <span>API Key【必选 · 仅存本机】</span>
              <input
                type="password"
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder="输入对应服务的 API Key"
              />
            </label>
          </div>
          <div className="setup-actions">
            <button type="submit" className="btn-primary" disabled={savingCfg}>
              {savingCfg ? "保存中…" : "保存到本机并启用"}
            </button>
          </div>
        </form>
      )}

      <div className="vlm-presets" data-testid="vlm-presets">
        {initialData.presets.map((preset: VlmPreset) => (
          <button
            key={preset.id}
            type="button"
            className="preset-chip"
            disabled={streaming}
            onClick={() => void sendPrompt(preset.prompt)}
          >
            {preset.label}
          </button>
        ))}
      </div>

      <div className="vlm-chat-scroll" ref={scrollRef} data-testid="vlm-chat-scroll">
        {turns.length === 0 && !streamingText ? (
          <div className="vlm-placeholder">
            选择一个上方多模态快捷指令，或在下方输入问题即可流式查看 Markdown / 代码 / LaTeX 公式回答。
          </div>
        ) : (
          <>
            {turns.map((turn, i) => (
              <div
                key={i}
                className={`vlm-turn ${turn.role === "user" ? "vlm-turn-user" : "vlm-turn-assistant"}`}
              >
                <div className="vlm-turn-role">{turn.role === "user" ? "你" : "VLM 助手"}</div>
                {turn.role === "assistant" ? (
                  <MarkdownRenderer
                    content={turn.content}
                    onCopyText={onCopyText}
                    onOpenExternalUrl={onOpenExternalUrl}
                  />
                ) : (
                  <div className="vlm-user-text">{turn.content}</div>
                )}
              </div>
            ))}
            {streaming && (
              <div className="vlm-turn vlm-turn-assistant" data-testid="vlm-streaming-turn">
                <div className="vlm-turn-role">VLM 助手（流式生成中…）</div>
                {streamingText ? (
                  <MarkdownRenderer
                    content={streamingText}
                    onCopyText={onCopyText}
                    onOpenExternalUrl={onOpenExternalUrl}
                  />
                ) : (
                  <div className="vlm-typing">正在连接多模态模型并解析图像…</div>
                )}
              </div>
            )}
          </>
        )}
      </div>

      <div className="vlm-footer">
        <div className="vlm-input-row">
          <textarea
            rows={2}
            className="vlm-prompt-input"
            data-testid="vlm-prompt-input"
            aria-label="输入多模态问题或追问"
            placeholder="输入问题或追问，Enter 发送，Shift+Enter 换行…"
            value={promptInput}
            onChange={(e) => setPromptInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                e.stopPropagation();
                void sendPrompt(promptInput);
              }
            }}
          />
          {streaming ? (
            <button type="button" className="btn-secondary" onClick={() => void handleStop()}>
              停止
            </button>
          ) : (
            <button
              type="button"
              className="btn-primary"
              data-testid="vlm-send-btn"
              disabled={!promptInput.trim()}
              onClick={() => void sendPrompt(promptInput)}
            >
              发送
            </button>
          )}
        </div>

        {latestAssistantReply && (
          <div className="multimodal-action-bar">
            <button
              type="button"
              className="btn-secondary"
              data-testid="vlm-copy-reply"
              onClick={() => onCopyText(latestAssistantReply, "AI 回答")}
            >
              一键复制回答
            </button>
            <button
              type="button"
              className="btn-secondary"
              data-testid="vlm-save-inbox"
              onClick={() => onSendToInbox(latestAssistantReply)}
            >
              一键存入 2A-META 收件箱
            </button>
          </div>
        )}
      </div>
    </section>
  );
}
