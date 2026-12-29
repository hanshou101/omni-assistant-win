import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createTauriBridgeApi, type OmniBridgeApi } from "../lib/tauriBridge";
import type { TopmostHudPayload } from "../types/protocol";

interface TopmostHudProps {
  api?: OmniBridgeApi;
  initialPayload?: TopmostHudPayload | null;
}

const PINNED_STAY_MS = 3200;
const UNPINNED_STAY_MS = 2000;
const HOVER_RESUME_MS = 1200;

export function TopmostHud({ api: injectedApi, initialPayload }: TopmostHudProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [payload, setPayload] = useState<TopmostHudPayload | null>(initialPayload ?? null);
  const [busy, setBusy] = useState(false);
  const hoveredRef = useRef(false);
  const timerRef = useRef<number | null>(null);

  const clearAutoHide = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const scheduleAutoHide = useCallback(
    (delayMs: number) => {
      clearAutoHide();
      if (hoveredRef.current) return;
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        void api.hideTopmostHud();
      }, delayMs);
    },
    [api, clearAutoHide],
  );

  useEffect(() => {
    document.documentElement.classList.add("is-transparent-window");
    document.body.classList.add("is-transparent-window");
    return () => {
      document.documentElement.classList.remove("is-transparent-window");
      document.body.classList.remove("is-transparent-window");
    };
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    const theme = payload?.theme ?? "system";
    if (theme === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", theme);
    }
  }, [payload?.theme]);

  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    const bind = async () => {
      const unlisten = await api.onTopmostHud((next) => {
        if (!active) return;
        setBusy(false);
        setPayload(next);
        scheduleAutoHide(next.isTopmost ? PINNED_STAY_MS : UNPINNED_STAY_MS);
      });
      unlisteners.push(unlisten);

      if (initialPayload === undefined) {
        try {
          const initial = await api.getTopmostHudState();
          if (active && initial) {
            setPayload(initial);
            scheduleAutoHide(initial.isTopmost ? PINNED_STAY_MS : UNPINNED_STAY_MS);
          }
        } catch {
          // ignore
        }
      } else if (initialPayload) {
        scheduleAutoHide(initialPayload.isTopmost ? PINNED_STAY_MS : UNPINNED_STAY_MS);
      }
    };

    void bind();
    return () => {
      active = false;
      clearAutoHide();
      for (const fn of unlisteners) fn();
    };
  }, [api, clearAutoHide, initialPayload, scheduleAutoHide]);

  const handleToggleBack = async () => {
    if (!payload || payload.hwnd === 0 || busy) return;
    setBusy(true);
    clearAutoHide();
    const desired = !payload.isTopmost;
    try {
      await api.setWindowTopmost(payload.hwnd, desired, true);
    } catch {
      setBusy(false);
      scheduleAutoHide(UNPINNED_STAY_MS);
    }
  };

  if (!payload) {
    return <div className="topmost-hud-root" data-testid="topmost-hud-empty" />;
  }

  const isBulk = Boolean(payload.summaryMessage);
  const statusLabel = isBulk
    ? payload.summaryMessage
    : payload.isTopmost
      ? "已置顶"
      : "已取消置顶";
  const detailText = isBulk
    ? ""
    : `[${payload.appName}] ${payload.windowTitle}`;

  return (
    <div
      className="topmost-hud-root"
      data-testid="topmost-hud"
      data-topmost={payload.isTopmost ? "true" : "false"}
      onContextMenu={(e) => e.preventDefault()}
    >
      <div
        className={`topmost-hud-card ${payload.isTopmost ? "is-pinned" : "is-unpinned"}`}
        onMouseEnter={() => {
          hoveredRef.current = true;
          clearAutoHide();
        }}
        onMouseLeave={() => {
          hoveredRef.current = false;
          scheduleAutoHide(HOVER_RESUME_MS);
        }}
      >
        <span className="topmost-hud-icon" aria-hidden="true">
          {isBulk ? "🧹" : payload.isTopmost ? "📌" : "✓"}
        </span>

        <div className="topmost-hud-copy">
          <span className="topmost-hud-status">{statusLabel}</span>
          {detailText && (
            <span className="topmost-hud-target" title={detailText}>
              {detailText}
            </span>
          )}
        </div>

        <div className="topmost-hud-actions">
          {!isBulk && payload.hwnd !== 0 && payload.isTopmost && (
            <button
              type="button"
              className="topmost-hud-undo-btn"
              data-testid="topmost-hud-undo-btn"
              disabled={busy}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => void handleToggleBack()}
            >
              撤销
            </button>
          )}
          {!isBulk && payload.hwnd !== 0 && !payload.isTopmost && (
            <button
              type="button"
              className="topmost-hud-repin-btn"
              data-testid="topmost-hud-repin-btn"
              disabled={busy}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => void handleToggleBack()}
            >
              重新置顶
            </button>
          )}
          <button
            type="button"
            className="topmost-hud-close-btn"
            data-testid="topmost-hud-close-btn"
            aria-label="关闭提示"
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => {
              clearAutoHide();
              void api.hideTopmostHud();
            }}
          >
            ✕
          </button>
        </div>
      </div>
    </div>
  );
}
