import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createTauriBridgeApi, isTauriRuntime, type OmniBridgeApi } from "../lib/tauriBridge";
import type { LocalSettings, ToolResultPayload } from "../types/protocol";

interface ToolResultPopupProps {
  api?: OmniBridgeApi;
  initialPayload?: ToolResultPayload | null;
}

export function ToolResultPopup({ api: injectedApi, initialPayload }: ToolResultPopupProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [payload, setPayload] = useState<ToolResultPayload | null>(initialPayload ?? null);
  const [theme, setTheme] = useState<LocalSettings["theme"]>("system");
  const [pinned, setPinned] = useState(Boolean(initialPayload?.pinned));
  const [useRaw, setUseRaw] = useState(false);
  const [editedText, setEditedText] = useState(
    initialPayload?.kind === "ocr" ? initialPayload.result.text : "",
  );
  const [copiedFlash, setCopiedFlash] = useState(false);
  const [toast, setToast] = useState<{ ok: boolean; message: string } | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const copyTimerRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback((ok: boolean, message: string) => {
    setToast({ ok, message });
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 2400);
  }, []);

  const applyPayload = useCallback((next: ToolResultPayload | null) => {
    setPayload(next);
    setPinned(Boolean(next?.pinned));
    setUseRaw(false);
    setCopiedFlash(false);
    if (next?.kind === "ocr") {
      setEditedText(next.result.text);
      window.setTimeout(() => {
        textareaRef.current?.focus();
      }, 30);
    } else {
      setEditedText("");
    }
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    if (theme === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", theme);
    }
  }, [theme]);

  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    const init = async () => {
      if (injectedApi || isTauriRuntime()) {
        try {
          const [boot, current] = await Promise.all([
            api.getBootstrapState().catch(() => null),
            initialPayload === undefined ? api.getToolResultState().catch(() => null) : Promise.resolve(null),
          ]);
          if (!active) return;
          if (boot?.settings?.theme) setTheme(boot.settings.theme);
          if (current) applyPayload(current);
        } catch {
          // keep fallback
        }
      }

      const subs = await Promise.all([
        api.onToolResultOpen((next) => {
          if (active) applyPayload(next);
        }),
        api.onSettingsUpdated((s) => {
          if (active && s.theme) setTheme(s.theme);
        }),
      ]);
      unlisteners.push(...subs);
    };

    void init();
    return () => {
      active = false;
      for (const u of unlisteners) u();
      if (copyTimerRef.current) window.clearTimeout(copyTimerRef.current);
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    };
  }, [api, applyPayload, initialPayload, injectedApi]);

  const handleTogglePin = useCallback(async () => {
    const next = !pinned;
    setPinned(next);
    if (injectedApi || isTauriRuntime()) {
      try {
        const applied = await api.setToolResultPinned(next);
        setPinned(applied);
      } catch {
        setPinned(!next);
      }
    }
  }, [api, injectedApi, pinned]);

  const handleClose = useCallback(async () => {
    if (injectedApi || isTauriRuntime()) {
      await api.closeToolResultPopup().catch(() => {});
    }
  }, [api, injectedApi]);

  const handleCopyText = useCallback(
    async (text: string, label = "识别文本") => {
      if (!text.trim()) return;
      try {
        if (injectedApi || isTauriRuntime()) {
          await api.copyToClipboard(text);
        }
        setCopiedFlash(true);
        if (copyTimerRef.current) window.clearTimeout(copyTimerRef.current);
        copyTimerRef.current = window.setTimeout(() => setCopiedFlash(false), 1600);
        showToast(true, `已复制${label}`);
      } catch (err) {
        showToast(false, `复制失败: ${String(err)}`);
      }
    },
    [api, injectedApi, showToast],
  );

  const runHandoff = useCallback(
    async (
      action: "google_ai" | "buerguo" | "inbox" | "vlm" | "open_url" | "resnip_ocr" | "resnip_qr",
      text: string,
    ) => {
      if (busyAction) return;
      setBusyAction(action);
      try {
        const ocr = payload?.kind === "ocr" ? payload.result : undefined;
        const msg = await api.toolResultHandoffAction({
          action,
          text,
          imageDataUrl: ocr?.imageDataUrl,
          imageTempPath: ocr?.imageTempPath,
          sourceLabel: ocr?.sourceLabel,
        });
        if (msg) showToast(true, msg);
      } catch (err) {
        showToast(false, String(err));
      } finally {
        setBusyAction(null);
      }
    },
    [api, busyAction, payload, showToast],
  );

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p") {
        e.preventDefault();
        void handleTogglePin();
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        void handleClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleClose, handleTogglePin]);

  if (!payload) {
    return (
      <main className="tool-popup-root is-empty" data-testid="tool-result-popup">
        <div className="tool-popup-header" data-tauri-drag-region>
          <span className="tool-popup-badge" data-tauri-drag-region>
            🔤 OCR 浮窗
          </span>
          <button type="button" className="qpb-btn is-close" onClick={() => void handleClose()}>
            ✕
          </button>
        </div>
        <div className="tool-popup-empty">正在载入识别结果…</div>
      </main>
    );
  }

  if (payload.kind === "ocr") {
    const res = payload.result;
    const activeText = useRaw ? res.rawText : editedText;
    const charCount = Array.from(activeText.trim()).length;

    return (
      <main
        className={`tool-popup-root ${pinned ? "is-pinned" : ""}`}
        data-testid="tool-result-popup"
        data-tool-kind="ocr"
      >
        <header className="tool-popup-header" data-tauri-drag-region>
          <div className="tool-popup-head-left" data-tauri-drag-region>
            <span className="tool-popup-badge" data-tauri-drag-region>
              🔤 OCR
            </span>
            <span className="tool-popup-meta" data-tauri-drag-region>
              {charCount} 字 · {res.lines.length} 行 · {res.elapsedMs}ms
            </span>
            {payload.autoCopied && charCount > 0 && (
              <span className="tool-popup-autocopy-pill" data-testid="ocr-autocopy-badge">
                ✓ 已自动复制
              </span>
            )}
          </div>

          <div className="tool-popup-head-right">
            <button
              type="button"
              className={`qpb-btn ${useRaw ? "is-active-soft" : ""}`}
              data-testid="tool-ocr-raw-toggle"
              title="切换智能整理文本与 WinRT 原始输出"
              onClick={() => setUseRaw((v) => !v)}
            >
              {useRaw ? "整理" : "原始"}
            </button>
            <button
              type="button"
              className="qpb-btn"
              data-testid="tool-ocr-resnip-btn"
              title="重新框选屏幕区域 OCR"
              onClick={() => void runHandoff("resnip_ocr", "")}
            >
              重截
            </button>
            <button
              type="button"
              className={`qpb-btn ${pinned ? "is-pinned" : ""}`}
              data-testid="tool-popup-pin-btn"
              aria-pressed={pinned}
              title={
                pinned
                  ? "已钉住（可拖动对照原图，点外部不自动关闭；Ctrl+P 取消）"
                  : "钉住浮窗对照原图（Ctrl+P）"
              }
              onClick={() => void handleTogglePin()}
            >
              {pinned ? "📌 已钉住" : "📌 钉住"}
            </button>
            <button
              type="button"
              className="qpb-btn is-close"
              data-testid="tool-popup-close-btn"
              aria-label="关闭 OCR 小弹窗"
              title="关闭（点击外部或按 Esc 立即消失）"
              onClick={() => void handleClose()}
            >
              ✕
            </button>
          </div>
        </header>

        {toast && (
          <div
            className={`tool-popup-toast ${toast.ok ? "is-ok" : "is-err"}`}
            role="status"
            data-testid="tool-popup-toast"
          >
            {toast.ok ? "✓" : "!"} {toast.message}
          </div>
        )}

        <div className="tool-popup-body">
          {charCount === 0 && !useRaw ? (
            <div className="tool-popup-no-text" data-testid="tool-ocr-empty">
              <p>未在选区内识别到文字（手写体、低对比度或复杂数学公式建议交由 VLM 精修）。</p>
              <div className="tool-popup-empty-actions">
                <button
                  type="button"
                  className="btn-primary"
                  onClick={() => void runHandoff("vlm", "")}
                >
                  👁️ 转交 VLM 精修
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => void runHandoff("resnip_ocr", "")}
                >
                  重新框选
                </button>
              </div>
            </div>
          ) : (
            <textarea
              ref={textareaRef}
              className="tool-popup-textarea"
              data-testid="tool-ocr-textarea"
              aria-label="OCR 识别文本"
              spellCheck={false}
              value={activeText}
              readOnly={useRaw}
              onChange={(e) => setEditedText(e.target.value)}
              placeholder="识别文本可直接编辑…"
            />
          )}
        </div>

        <footer className="tool-popup-footer">
          <button
            type="button"
            className={`tool-act-btn is-primary ${copiedFlash ? "is-ok" : ""}`}
            data-testid="tool-ocr-copy-btn"
            disabled={!activeText.trim()}
            onClick={() => void handleCopyText(activeText, "OCR 文本")}
          >
            {copiedFlash ? "✓ 已复制" : "📋 复制"}
          </button>
          <button
            type="button"
            className="tool-act-btn"
            data-testid="tool-ocr-google-btn"
            disabled={!activeText.trim() || busyAction !== null}
            title="使用 Google AI (udm=50) 检索（遵循当前标签页/小弹窗偏好）"
            onClick={() => void runHandoff("google_ai", activeText)}
          >
            ✨ Google AI
          </button>
          <button
            type="button"
            className="tool-act-btn"
            data-testid="tool-ocr-buerguo-btn"
            disabled={!activeText.trim() || busyAction !== null}
            onClick={() => void runHandoff("buerguo", activeText)}
          >
            📖 不贰过
          </button>
          <button
            type="button"
            className="tool-act-btn"
            data-testid="tool-ocr-inbox-btn"
            disabled={!activeText.trim() || busyAction !== null}
            onClick={() => void runHandoff("inbox", activeText)}
          >
            📥 收件箱
          </button>
          <button
            type="button"
            className="tool-act-btn is-accent-soft"
            data-testid="tool-ocr-vlm-btn"
            disabled={busyAction !== null}
            onClick={() => void runHandoff("vlm", activeText)}
          >
            👁️ VLM 精修
          </button>
        </footer>
      </main>
    );
  }

  // QR Code compact side-popup reusing the exact same lightweight floating window
  const qr = payload.result;
  return (
    <main
      className={`tool-popup-root ${pinned ? "is-pinned" : ""}`}
      data-testid="tool-result-popup"
      data-tool-kind="qr"
    >
      <header className="tool-popup-header" data-tauri-drag-region>
        <div className="tool-popup-head-left" data-tauri-drag-region>
          <span className="tool-popup-badge" data-tauri-drag-region>
            📱 二维码
          </span>
          <span className="tool-popup-meta" data-tauri-drag-region>
            {qr.codes.length} 枚 · {qr.elapsedMs}ms
          </span>
        </div>

        <div className="tool-popup-head-right">
          <button
            type="button"
            className="qpb-btn"
            data-testid="tool-qr-resnip-btn"
            onClick={() => void runHandoff("resnip_qr", "")}
          >
            重扫
          </button>
          <button
            type="button"
            className={`qpb-btn ${pinned ? "is-pinned" : ""}`}
            data-testid="tool-popup-pin-btn"
            aria-pressed={pinned}
            onClick={() => void handleTogglePin()}
          >
            {pinned ? "📌 已钉住" : "📌 钉住"}
          </button>
          <button
            type="button"
            className="qpb-btn is-close"
            data-testid="tool-popup-close-btn"
            aria-label="关闭二维码小弹窗"
            onClick={() => void handleClose()}
          >
            ✕
          </button>
        </div>
      </header>

      {toast && (
        <div
          className={`tool-popup-toast ${toast.ok ? "is-ok" : "is-err"}`}
          role="status"
          data-testid="tool-popup-toast"
        >
          {toast.ok ? "✓" : "!"} {toast.message}
        </div>
      )}

      <div className="tool-popup-body is-scroll">
        {qr.codes.length === 0 ? (
          <div className="tool-popup-no-text" data-testid="tool-qr-empty">
            <p>未在选区内检测到有效二维码（已自动尝试深色反色识别）。</p>
            <button
              type="button"
              className="btn-primary"
              onClick={() => void runHandoff("resnip_qr", "")}
            >
              重新框选扫码
            </button>
          </div>
        ) : (
          <ul className="tool-qr-list">
            {qr.codes.map((code, idx) => (
              <li key={`${code.content}-${idx}`} className="tool-qr-card" data-testid={`tool-qr-card-${idx}`}>
                <div className="tool-qr-head">
                  <span className="tool-popup-badge">
                    #{idx + 1} {code.isUrl ? "链接" : "文本"}
                  </span>
                  <span className="tool-popup-meta">
                    v{code.version} · ECC {code.eccLevel}
                  </span>
                </div>
                <div className="tool-qr-content">{code.content}</div>
                <div className="tool-qr-actions">
                  {code.isUrl && (
                    <button
                      type="button"
                      className="tool-act-btn is-primary"
                      data-testid={`tool-qr-open-${idx}`}
                      onClick={() => void runHandoff("open_url", code.content)}
                    >
                      ↗ 打开链接
                    </button>
                  )}
                  <button
                    type="button"
                    className={`tool-act-btn ${code.isUrl ? "" : "is-primary"}`}
                    data-testid={`tool-qr-copy-${idx}`}
                    onClick={() => void handleCopyText(code.content, "二维码内容")}
                  >
                    📋 复制
                  </button>
                  {!code.isUrl && (
                    <button
                      type="button"
                      className="tool-act-btn"
                      onClick={() => void runHandoff("google_ai", code.content)}
                    >
                      ✨ Google AI
                    </button>
                  )}
                  <button
                    type="button"
                    className="tool-act-btn"
                    onClick={() => void runHandoff("inbox", code.content)}
                  >
                    📥 收件箱
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>
    </main>
  );
}
