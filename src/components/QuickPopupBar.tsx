import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createTauriBridgeApi, isTauriRuntime, type OmniBridgeApi } from "../lib/tauriBridge";
import type { LocalSettings, QuickPopupStatePayload } from "../types/protocol";

const DEFAULT_POPUP_STATE: QuickPopupStatePayload = {
  visible: true,
  engine: "browser_app",
  actionId: "google-ai-search",
  actionName: "Google AI 搜索",
  tabs: [{ title: "Google AI", url: "https://www.google.com/search?udm=50&q=OmniAssistant" }],
  activeIndex: 0,
  pinned: false,
  tiled: false,
  currentUrl: "https://www.google.com/search?udm=50&q=OmniAssistant",
};

interface QuickPopupBarProps {
  api?: OmniBridgeApi;
  initialState?: QuickPopupStatePayload;
}

function formatHostBadge(rawUrl: string): string {
  try {
    const u = new URL(rawUrl);
    return u.hostname.replace(/^www\./, "");
  } catch {
    return "";
  }
}

export function QuickPopupBar({ api: injectedApi, initialState }: QuickPopupBarProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [popup, setPopup] = useState<QuickPopupStatePayload>(initialState ?? DEFAULT_POPUP_STATE);
  const [theme, setTheme] = useState<LocalSettings["theme"]>("system");
  const [copiedFlash, setCopiedFlash] = useState(false);
  const [busyPromote, setBusyPromote] = useState(false);
  const copyTimerRef = useRef<number | null>(null);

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
          const [boot, st] = await Promise.all([
            api.getBootstrapState().catch(() => null),
            initialState === undefined ? api.getQuickPopupState().catch(() => null) : Promise.resolve(null),
          ]);
          if (!active) return;
          if (boot?.settings?.theme) setTheme(boot.settings.theme);
          if (st) setPopup(st);
        } catch {
          // keep preview fallback
        }
      }

      const subs = await Promise.all([
        api.onQuickPopupState((next) => {
          if (active) setPopup(next);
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
    };
  }, [api, injectedApi]);

  const handleTogglePin = useCallback(async () => {
    const next = !popup.pinned;
    setPopup((prev) => ({ ...prev, pinned: next }));
    if (injectedApi || isTauriRuntime()) {
      try {
        const applied = await api.quickPopupSetPinned(next);
        setPopup((prev) => ({ ...prev, pinned: applied }));
      } catch {
        setPopup((prev) => ({ ...prev, pinned: !next }));
      }
    }
  }, [api, injectedApi, popup.pinned]);

  const handleClose = useCallback(async () => {
    if (injectedApi || isTauriRuntime()) {
      await api.quickPopupClose().catch(() => {});
    }
  }, [api, injectedApi]);

  const handlePromote = useCallback(
    async (all = false) => {
      if (busyPromote) return;
      setBusyPromote(true);
      try {
        if (injectedApi || isTauriRuntime()) {
          await api.quickPopupPromoteToBrowser(all ? undefined : popup.activeIndex, all);
        }
      } finally {
        setBusyPromote(false);
      }
    },
    [api, busyPromote, injectedApi, popup.activeIndex],
  );

  const handleCopyUrl = useCallback(async () => {
    if (injectedApi || isTauriRuntime()) {
      await api.quickPopupCopyUrl().catch(() => {});
    }
    setCopiedFlash(true);
    if (copyTimerRef.current) window.clearTimeout(copyTimerRef.current);
    copyTimerRef.current = window.setTimeout(() => setCopiedFlash(false), 1500);
  }, [api, injectedApi]);

  const handleSelectTab = useCallback(
    async (idx: number) => {
      setPopup((prev) => ({
        ...prev,
        activeIndex: idx,
        currentUrl: prev.tabs[idx]?.url ?? prev.currentUrl,
      }));
      if (injectedApi || isTauriRuntime()) {
        await api.quickPopupSelectTab(idx).catch(() => {});
      }
    },
    [api, injectedApi],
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

  const isWebview = popup.engine === "webview";
  const hasMultiTabs = popup.tabs.length > 1;
  const hostBadge = formatHostBadge(popup.currentUrl);

  return (
    <div
      className={`quick-popup-bar ${popup.pinned ? "is-pinned" : ""}`}
      data-testid="quick-popup-bar"
      data-engine={popup.engine}
    >
      <div className="qpb-left" data-tauri-drag-region>
        {isWebview && (
          <div className="qpb-nav-group">
            <button
              type="button"
              className="qpb-icon-btn"
              data-testid="qpb-nav-back"
              title="后退"
              aria-label="后退"
              onClick={() => void api.quickPopupNavigate("back")}
            >
              ←
            </button>
            <button
              type="button"
              className="qpb-icon-btn"
              data-testid="qpb-nav-forward"
              title="前进"
              aria-label="前进"
              onClick={() => void api.quickPopupNavigate("forward")}
            >
              →
            </button>
            <button
              type="button"
              className="qpb-icon-btn"
              data-testid="qpb-nav-reload"
              title="刷新"
              aria-label="刷新"
              onClick={() => void api.quickPopupNavigate("reload")}
            >
              ↻
            </button>
          </div>
        )}

        <span className="qpb-brand" data-tauri-drag-region title={popup.actionName}>
          <span className="qpb-brand-dot" aria-hidden="true" />
          <span className="qpb-title" data-tauri-drag-region>
            {popup.actionName}
          </span>
        </span>

        {hasMultiTabs ? (
          <div className="qpb-tabs" role="tablist" aria-label="多引擎切换">
            {popup.tabs.map((tab, idx) => (
              <button
                key={`${tab.title}-${idx}`}
                type="button"
                role="tab"
                aria-selected={popup.activeIndex === idx}
                data-testid={`qpb-tab-${idx}`}
                className={`qpb-tab-btn ${popup.activeIndex === idx ? "is-active" : ""}`}
                onClick={() => void handleSelectTab(idx)}
                title={tab.url}
              >
                {idx + 1}. {tab.title}
              </button>
            ))}
          </div>
        ) : (
          hostBadge && (
            <span className="qpb-host" data-tauri-drag-region title={popup.currentUrl}>
              {hostBadge}
            </span>
          )
        )}
      </div>

      <div className="qpb-drag-spacer" data-tauri-drag-region />

      <div className="qpb-actions">
        <button
          type="button"
          className={`qpb-btn ${copiedFlash ? "is-ok" : ""}`}
          data-testid="qpb-copy-url-btn"
          title="复制当前链接"
          onClick={() => void handleCopyUrl()}
        >
          {copiedFlash ? "✓ 已复制" : "📋"}
        </button>
        <button
          type="button"
          className={`qpb-btn ${popup.pinned ? "is-pinned" : ""}`}
          data-testid="qpb-pin-btn"
          aria-pressed={popup.pinned}
          title={
            popup.pinned
              ? "已钉住（点击外部不自动关闭；再次点击取消钉住或按 Ctrl+P）"
              : "钉住小弹窗（置顶且点击外部不自动关闭，Ctrl+P）"
          }
          onClick={() => void handleTogglePin()}
        >
          {popup.pinned ? "📌 已钉住" : "📌 钉住"}
        </button>
        <button
          type="button"
          className="qpb-btn is-promote"
          data-testid="qpb-promote-btn"
          disabled={busyPromote}
          title={
            hasMultiTabs
              ? "将全部引擎页面转到主浏览器标签页中打开"
              : "在主浏览器标签页中打开此页面并关闭小弹窗"
          }
          onClick={() => void handlePromote(hasMultiTabs)}
        >
          {hasMultiTabs ? "↗ 全开标签页" : "↗ 浏览器打开"}
        </button>
        <button
          type="button"
          className="qpb-btn is-close"
          data-testid="qpb-close-btn"
          aria-label="关闭小弹窗"
          title="关闭（也可点击窗口外部或按 Esc）"
          onClick={() => void handleClose()}
        >
          ✕
        </button>
      </div>
    </div>
  );
}
