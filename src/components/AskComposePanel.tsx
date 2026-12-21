import { useEffect, useMemo, useRef, useState } from "react";
import type { ActionItem } from "../types/protocol";

const QUICK_PROMPT_CHIPS: { label: string; prompt: string }[] = [
  { label: "通俗解释", prompt: "请用通俗易懂的大白话解释下面这段内容的核心意思与背景：" },
  { label: "总结要点", prompt: "请提炼下面这段内容最核心的 3-5 条关键要点：" },
  { label: "翻译成中文", prompt: "请将下面这段内容准确、自然地翻译为中文，并解释关键专业术语：" },
  { label: "排查报错", prompt: "请直接定位下面这段报错或现象的根因，并给出最快的排查与修复步骤：" },
  { label: "举具体例子", prompt: "请结合实际场景，举 2 个具体例子帮我直观理解下面这段话：" },
  { label: "批判性审视", prompt: "请客观看待下面这段观点：它的前提假设、潜在漏洞与反例是什么？" },
];

const PREFERRED_TARGET_IDS = [
  "google-ai-search",
  "dual-ai-compare",
  "perplexity-search",
  "chatgpt-search",
  "claude-search",
  "grok-search",
];

interface AskComposePanelProps {
  quotedText: string;
  initialTargetActionId?: string;
  actions: ActionItem[];
  urlMaxEncodedChars: number;
  urlOverflowPolicy: string;
  onSubmit: (targetActionId: string, combinedText: string) => void;
  onCancel: () => void;
}

export function AskComposePanel({
  quotedText,
  initialTargetActionId,
  actions,
  urlMaxEncodedChars,
  urlOverflowPolicy,
  onSubmit,
  onCancel,
}: AskComposePanelProps) {
  const targetOptions = useMemo(() => {
    const enabledUrlActions = actions.filter(
      (a) => a.enabled !== false && (a.kind === "url" || a.kind === "url_multi"),
    );
    const ordered: ActionItem[] = [];
    for (const id of PREFERRED_TARGET_IDS) {
      const hit = enabledUrlActions.find((a) => a.id === id);
      if (hit) ordered.push(hit);
    }
    for (const a of enabledUrlActions) {
      if (!ordered.some((x) => x.id === a.id)) ordered.push(a);
    }
    return ordered.slice(0, 5);
  }, [actions]);

  const defaultTarget =
    targetOptions.find((a) => a.id === initialTargetActionId)?.id ??
    targetOptions[0]?.id ??
    "google-ai-search";

  const [targetId, setTargetId] = useState(defaultTarget);
  const [question, setQuestion] = useState("");
  const [quote, setQuote] = useState(quotedText);
  const [showQuoteEditor, setShowQuoteEditor] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    setQuote(quotedText);
    setQuestion("");
    const focusNow = () => inputRef.current?.focus();
    focusNow();
    const timer = window.setTimeout(focusNow, 60);
    window.addEventListener("focus", focusNow);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", focusNow);
    };
  }, [quotedText]);

  const combinedText = useMemo(() => {
    const q = question.trim();
    const ctx = quote.trim();
    if (q && ctx) return `${q}\n\n「${ctx}」`;
    return q || ctx;
  }, [question, quote]);

  const encodedLen = useMemo(
    () => encodeURIComponent(combinedText).length,
    [combinedText],
  );
  const willOverflow = encodedLen > urlMaxEncodedChars;

  const handleSend = (overrideQuestion?: string) => {
    const q = (overrideQuestion ?? question).trim();
    const ctx = quote.trim();
    const finalPayload = q && ctx ? `${q}\n\n「${ctx}」` : q || ctx;
    if (!finalPayload) return;
    onSubmit(targetId, finalPayload);
  };

  const quoteCharCount = Array.from(quote.trim()).length;

  return (
    <section
      className="subpanel ask-compose-panel"
      role="dialog"
      aria-label="围绕选中内容补充提问"
      data-testid="ask-compose-panel"
    >
      <div className="subpanel-header">
        <div>
          <h2 className="subpanel-title">💬 围绕选中内容补充提问</h2>
          <p className="subpanel-subtitle">
            输入你的疑问后按 Enter 直发；留空直接按 Enter 则原样搜索选中内容
          </p>
        </div>
        <button type="button" className="btn-ghost" onClick={onCancel}>
          关闭 (Esc)
        </button>
      </div>

      {/* Quoted selected text summary / optional inline edit */}
      <div className="ask-quote-box">
        <div className="ask-quote-head">
          <span className="pill">已引用选中内容 · {quoteCharCount} 字</span>
          <button
            type="button"
            className="btn-link"
            onClick={() => setShowQuoteEditor((v) => !v)}
          >
            {showQuoteEditor ? "收起原文编辑" : "编辑引用内容"}
          </button>
        </div>
        {showQuoteEditor ? (
          <textarea
            className="ask-quote-textarea"
            rows={4}
            value={quote}
            onChange={(e) => setQuote(e.target.value)}
            aria-label="编辑引用内容"
          />
        ) : (
          <div className="ask-quote-preview" title={quote}>
            {quote.trim() || "（当前无选中文本，可直接输入完整问题）"}
          </div>
        )}
      </div>

      {/* Target engine chips */}
      <div className="ask-target-row" role="radiogroup" aria-label="目标 AI 引擎">
        {targetOptions.map((opt) => (
          <button
            key={opt.id}
            type="button"
            className={`ask-target-chip ${targetId === opt.id ? "is-selected" : ""}`}
            data-testid={`ask-target-${opt.id}`}
            onClick={() => {
              setTargetId(opt.id);
              inputRef.current?.focus();
            }}
          >
            {opt.id === "google-ai-search"
              ? "Google AI (udm=50)"
              : opt.id === "dual-ai-compare"
                ? "双引擎对比"
                : opt.name}
          </button>
        ))}
      </div>

      {/* Main auto-focused question input */}
      <textarea
        ref={inputRef}
        autoFocus
        className="ask-question-input"
        data-testid="ask-question-input"
        rows={3}
        placeholder="输入你的疑问或指令（Enter 立即发送，Shift+Enter 换行，Esc 关闭）..."
        value={question}
        onChange={(e) => setQuestion(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            handleSend();
          }
        }}
      />

      {/* One-click frequent prompt chips */}
      <div className="ask-chip-row">
        {QUICK_PROMPT_CHIPS.map((chip) => (
          <button
            key={chip.label}
            type="button"
            className="ask-prompt-chip"
            data-testid={`ask-chip-${chip.label}`}
            onClick={() => handleSend(chip.prompt)}
            title={`点击直接拼合「${chip.prompt}」并发送`}
          >
            ⚡ {chip.label}
          </button>
        ))}
      </div>

      <div className="ask-footer-row">
        <span className="ask-len-hint">
          {willOverflow
            ? urlOverflowPolicy === "copy_and_open_base"
              ? `合并后 ${encodedLen} 字节 > ${urlMaxEncodedChars}：将按偏好复制全文并直开空白页`
              : urlOverflowPolicy === "truncate"
                ? `合并后 ${encodedLen} 字节 > ${urlMaxEncodedChars}：将按偏好自动截断直搜`
                : `合并后 ${encodedLen} 字节 > ${urlMaxEncodedChars}（超出 URL 上限）`
            : `合并长度 ${encodedLen} / ${urlMaxEncodedChars} 字节 · 可直发 URL`}
        </span>
        <div className="ask-footer-btns">
          <button type="button" className="btn-ghost" onClick={onCancel}>
            取消 (Esc)
          </button>
          <button
            type="button"
            className="btn-primary"
            data-testid="ask-submit-btn"
            disabled={!combinedText}
            onClick={() => handleSend()}
          >
            发送提问 (Enter)
          </button>
        </div>
      </div>
    </section>
  );
}
