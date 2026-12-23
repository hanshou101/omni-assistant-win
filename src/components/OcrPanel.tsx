import { useState } from "react";
import type { OcrResultPayload } from "../types/protocol";

interface OcrPanelProps {
  result: OcrResultPayload;
  onCopyText: (text: string) => void;
  onSearchGoogleAi: (text: string) => void;
  onSearchBuErGuo: (text: string) => void;
  onSendToInbox: (text: string) => void;
  onHandoffToVlm: (ocrResult: OcrResultPayload, editedText: string) => void;
  onResnipOcr: () => void;
  onBack: () => void;
}

export function OcrPanel({
  result,
  onCopyText,
  onSearchGoogleAi,
  onSearchBuErGuo,
  onSendToInbox,
  onHandoffToVlm,
  onResnipOcr,
  onBack,
}: OcrPanelProps) {
  const [useRaw, setUseRaw] = useState(false);
  const [editedText, setEditedText] = useState(result.text);

  const activeText = useRaw ? result.rawText : editedText;

  return (
    <section className="subpanel multimodal-panel" data-testid="ocr-panel">
      <div className="subpanel-header">
        <div>
          <h3 className="subpanel-title">离线 OCR 识字结果（Windows.Media.Ocr）</h3>
          <p className="subpanel-subtitle">
            {result.sourceLabel} · 语言 {result.language} · {result.imageWidth}×{result.imageHeight} ·{" "}
            {result.elapsedMs}ms · {result.lines.length} 行
          </p>
        </div>
        <div className="header-actions-inline">
          <button
            type="button"
            className="btn-ghost"
            onClick={() => setUseRaw((v) => !v)}
            title="切换智能去中文空格结果与 WinRT 原始输出"
          >
            {useRaw ? "看整理文本" : "看原始输出"}
          </button>
          <button type="button" className="btn-ghost" onClick={onResnipOcr}>
            重截
          </button>
          <button type="button" className="btn-ghost" onClick={onBack}>
            返回 (Esc)
          </button>
        </div>
      </div>

      {result.imageDataUrl && (
        <div className="media-thumb-bar">
          <img
            src={result.imageDataUrl}
            alt="OCR 识别源图"
            className="media-thumb-img"
          />
          <span className="media-thumb-meta">
            离线零上传 · 可直接编辑下方文本后一键联动检索或转交 VLM 精修公式/表格
          </span>
        </div>
      )}

      <textarea
        className="ocr-textarea"
        data-testid="ocr-textarea"
        aria-label="OCR 识别文本"
        spellCheck={false}
        value={activeText}
        readOnly={useRaw}
        onChange={(e) => setEditedText(e.target.value)}
        placeholder="未识别到文字，可点击下方「转交 VLM 精修公式/表格」交由多模态模型识别手写或复杂公式…"
      />

      <div className="multimodal-action-bar">
        <button
          type="button"
          className="btn-primary"
          data-testid="ocr-copy-btn"
          disabled={!activeText.trim()}
          onClick={() => onCopyText(activeText)}
        >
          复制文本
        </button>
        <button
          type="button"
          className="btn-secondary"
          data-testid="ocr-udm50-btn"
          disabled={!activeText.trim()}
          onClick={() => onSearchGoogleAi(activeText)}
        >
          Google AI (udm=50) 搜索
        </button>
        <button
          type="button"
          className="btn-secondary"
          data-testid="ocr-buerguo-btn"
          disabled={!activeText.trim()}
          onClick={() => onSearchBuErGuo(activeText)}
        >
          查《不贰过》
        </button>
        <button
          type="button"
          className="btn-secondary"
          data-testid="ocr-inbox-btn"
          disabled={!activeText.trim()}
          onClick={() => onSendToInbox(activeText)}
        >
          丢进 2A-META 收件箱
        </button>
        <button
          type="button"
          className="btn-accent-soft"
          data-testid="ocr-vlm-refine-btn"
          onClick={() => onHandoffToVlm(result, activeText)}
        >
          转交 VLM 精修公式/表格
        </button>
      </div>
    </section>
  );
}
