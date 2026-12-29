import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createTauriBridgeApi, type OmniBridgeApi } from "../lib/tauriBridge";
import type { AttentionAlertPayload } from "../types/protocol";

interface AttentionAlertWindowProps {
  api?: OmniBridgeApi;
  initialPayload?: AttentionAlertPayload | null;
}

function playCrispWebAudioChime() {
  try {
    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const now = ctx.currentTime;

    const notes = [
      { freq: 880, start: 0, dur: 0.14, gain: 0.14 },
      { freq: 1318.5, start: 0.12, dur: 0.22, gain: 0.16 },
    ];
    for (const n of notes) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(n.freq, now + n.start);
      gain.gain.setValueAtTime(0.001, now + n.start);
      gain.gain.exponentialRampToValueAtTime(n.gain, now + n.start + 0.015);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + n.start + n.dur);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + n.start);
      osc.stop(now + n.start + n.dur + 0.02);
    }
    window.setTimeout(() => {
      void ctx.close().catch(() => {});
    }, 600);
  } catch {
    // Ignore audio context restrictions in headless/JSDOM environments
  }
}

function formatCountdown(expiresAt: string | null | undefined, nowMs: number): {
  text: string;
  urgent: boolean;
} | null {
  if (!expiresAt) return null;
  const target = Date.parse(expiresAt);
  if (!Number.isFinite(target)) return null;
  const remainSec = Math.max(0, Math.floor((target - nowMs) / 1000));
  if (remainSec === 0) {
    return { text: "即将过期", urgent: true };
  }
  const mins = Math.floor(remainSec / 60);
  const secs = remainSec % 60;
  const mm = String(mins).padStart(2, "0");
  const ss = String(secs).padStart(2, "0");
  return {
    text: `剩余 ${mm}:${ss}`,
    urgent: remainSec <= 60,
  };
}

export function AttentionAlertWindow({
  api: injectedApi,
  initialPayload,
}: AttentionAlertWindowProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [payload, setPayload] = useState<AttentionAlertPayload | null>(initialPayload ?? null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [dndEnabled, setDndEnabled] = useState(Boolean(initialPayload?.dndEnabled));
  const [nowMs, setNowMs] = useState(() => Date.now());
  const confirmBtnRef = useRef<HTMLButtonElement | null>(null);
  const lastSoundSeqRef = useRef<number>(0);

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
    if (!payload) return;
    setDndEnabled(Boolean(payload.dndEnabled));
    setBusyAction(null);
    confirmBtnRef.current?.focus();
    if (payload.enableSound && payload.sequence !== lastSoundSeqRef.current) {
      lastSoundSeqRef.current = payload.sequence;
      playCrispWebAudioChime();
    }
  }, [payload]);

  useEffect(() => {
    if (!payload?.item.expires_at) return;
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [payload?.item.expires_at]);

  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    const bind = async () => {
      const un = await api.onAttentionAlert((next) => {
        if (!active) return;
        setPayload(next);
      });
      unlisteners.push(un);

      if (initialPayload === undefined) {
        try {
          const existing = await api.getAttentionAlertState();
          if (active && existing) {
            setPayload(existing);
          }
        } catch {
          // ignore
        }
      }
    };

    void bind();
    return () => {
      active = false;
      for (const fn of unlisteners) fn();
    };
  }, [api, initialPayload]);

  const handleRespond = useCallback(
    async (action: "opened" | "snooze" | "dismiss" | "hide_only") => {
      if (busyAction) return;
      setBusyAction(action);
      try {
        await api.respondAttentionAlert(
          action,
          action === "snooze" ? payload?.snoozeMinutes : undefined,
        );
      } finally {
        setBusyAction(null);
      }
    },
    [api, busyAction, payload?.snoozeMinutes],
  );

  // Mandatory: mount Esc shortcut on global `window.addEventListener` (never container onKeyDown)
  useEffect(() => {
    const onWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void handleRespond("hide_only");
      }
    };
    window.addEventListener("keydown", onWindowKeyDown);
    return () => window.removeEventListener("keydown", onWindowKeyDown);
  }, [handleRespond]);

  const handleToggleDnd = async () => {
    const next = !dndEnabled;
    setDndEnabled(next);
    try {
      await api.setHandoffDnd(next);
    } catch {
      setDndEnabled(!next);
    }
  };

  if (!payload) {
    return <div className="attention-alert-root" data-testid="attention-alert-empty" />;
  }

  const { item } = payload;
  const priorityNorm = (item.priority || "P1").toUpperCase();
  const priorityClass =
    priorityNorm === "P0" ? "is-p0" : priorityNorm === "P1" ? "is-p1" : "is-p2";
  const countdown = formatCountdown(item.expires_at, nowMs);
  const steps = item.steps && item.steps.length > 0 ? item.steps : ["点击下方按钮直达目标页面继续操作"];

  return (
    <div
      className="attention-alert-root"
      data-testid="attention-alert-window"
      onContextMenu={(e) => e.preventDefault()}
    >
      <div
        className={`attention-alert-card ${priorityClass}`}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="attention-alert-title"
        aria-describedby="attention-alert-summary"
      >
        {/* ZONE 1: High-Contrast Header Strip (Source + Priority/Value Badge + Countdown) */}
        <header className="attention-alert-header" data-tauri-drag-region>
          <div className="attention-alert-header-left" data-tauri-drag-region>
            <span className="attention-pulse-dot" aria-hidden="true" />
            <span className="attention-source-pill" data-testid="attention-source-name">
              {payload.sourceName || "远程人工接力"}
            </span>
            <span
              className={`attention-value-badge ${priorityClass}`}
              data-testid="attention-value-badge"
            >
              {item.value_badge || priorityNorm}
            </span>
          </div>

          <div className="attention-alert-header-right">
            {countdown ? (
              <span
                className={`attention-countdown-pill ${countdown.urgent ? "is-urgent" : ""}`}
                data-testid="attention-countdown"
              >
                ⏳ {countdown.text}
              </span>
            ) : (
              <span className="attention-mode-pill">
                {item.mode === "live_session" ? "⚡ 限时活页" : "♻️ 按需现拉"}
              </span>
            )}
            {payload.queueTotal > 1 && (
              <span className="attention-queue-pill" title="待处理接力总数">
                1 / {payload.queueTotal}
              </span>
            )}
            <button
              type="button"
              className="attention-close-btn"
              data-testid="attention-btn-close"
              aria-label="暂收弹窗 (Esc)"
              title="暂收弹窗 (Esc)"
              onClick={() => void handleRespond("hide_only")}
            >
              ✕
            </button>
          </div>
        </header>

        {/* ZONE 2: Prominent Title & Concise Summary */}
        <section className="attention-alert-hero">
          <h1 id="attention-alert-title" className="attention-alert-title" data-testid="attention-title">
            {item.title}
          </h1>
          {item.summary && (
            <p
              id="attention-alert-summary"
              className="attention-alert-summary"
              data-testid="attention-summary"
            >
              {item.summary}
            </p>
          )}
        </section>

        {/* ZONE 3: High-Visibility Action Steps Box */}
        <section className="attention-steps-box" aria-label="操作步骤" data-testid="attention-steps-box">
          <div className="attention-steps-heading">点进去后这样操作：</div>
          <ol className="attention-steps-list">
            {steps.slice(0, 4).map((step, idx) => (
              <li key={idx} className="attention-step-item">
                <span className="attention-step-num" aria-hidden="true">
                  {idx + 1}
                </span>
                <span className="attention-step-text">{step}</span>
              </li>
            ))}
          </ol>
        </section>

        {/* ZONE 4: Primary Action Footer + Quick DND Toggle */}
        <footer className="attention-alert-footer">
          <div className="attention-btn-row">
            <button
              ref={confirmBtnRef}
              type="button"
              className="attention-btn-primary"
              data-testid="attention-btn-confirm"
              disabled={busyAction !== null}
              onClick={() => void handleRespond("opened")}
            >
              🟢 确定，马上操作
            </button>
            <button
              type="button"
              className="attention-btn-secondary"
              data-testid="attention-btn-snooze"
              disabled={busyAction !== null}
              onClick={() => void handleRespond("snooze")}
            >
              ⏰ {payload.snoozeMinutes} 分钟后再提醒
            </button>
            <button
              type="button"
              className="attention-btn-ghost"
              data-testid="attention-btn-dismiss"
              disabled={busyAction !== null}
              onClick={() => void handleRespond("dismiss")}
            >
              ⏭️ 先跳过
            </button>
          </div>

          <div className="attention-footer-meta">
            <span className="attention-esc-hint">
              {payload.isLocalTest
                ? "本地测试演练模式 · 不会向远端发送回执"
                : "Enter 马上操作 · Esc 暂收弹窗"}
            </span>
            <label className="attention-dnd-toggle">
              <input
                type="checkbox"
                data-testid="attention-toggle-dnd"
                checked={dndEnabled}
                onChange={() => void handleToggleDnd()}
              />
              <span>🔕 免打扰</span>
            </label>
          </div>
        </footer>
      </div>
    </div>
  );
}
