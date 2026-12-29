import { useEffect, useMemo, useState } from "react";
import { createTauriBridgeApi, type OmniBridgeApi } from "../lib/tauriBridge";
import type {
  RadialInteractionMode,
  RadialMovePayload,
  RadialOpenPayload,
  RadialSlotItem,
} from "../types/protocol";

const ANGLES_DEG = [-90, -45, 0, 45, 90, 135, 180, -135];

const PREVIEW_SLOTS: RadialSlotItem[] = [
  { index: 0, dir: "↑", actionId: "google-ai-search", label: "Google AI", subtitle: "udm=50", icon: "sparkles", isOpenPanel: false },
  { index: 1, dir: "↗", actionId: "__ask_google_ai__", label: "补充提问", subtitle: "带选字问 AI", icon: "message", isOpenPanel: false },
  { index: 2, dir: "→", actionId: "obsidian-buerguo", label: "不贰过", subtitle: "beg 避坑", icon: "book", isOpenPanel: false },
  { index: 3, dir: "↘", actionId: "obsidian-inbox", label: "收件箱", subtitle: "2A-META", icon: "inbox", isOpenPanel: false },
  { index: 4, dir: "↓", actionId: "dual-ai-compare", label: "双引擎", subtitle: "AI + Px", icon: "columns", isOpenPanel: false },
  { index: 5, dir: "↙", actionId: "google-web-udm14", label: "纯网页", subtitle: "udm=14", icon: "globe", isOpenPanel: false },
  { index: 6, dir: "←", actionId: "snip-pin-slot", label: "吸框贴图", subtitle: "Pin", icon: "scissors", isOpenPanel: false },
  { index: 7, dir: "↖", actionId: "__open_full_panel__", label: "更多", subtitle: "详细操作", icon: "search", isOpenPanel: true },
];

const INITIAL_OPEN: RadialOpenPayload = {
  mode: "unified",
  slots: PREVIEW_SLOTS,
  contextLabel: "8 方向轮盘",
  deadzonePx: 26,
  hoverTriggerPx: 128,
  windowSize: 320,
  theme: "system",
};

interface RadialMenuProps {
  api?: OmniBridgeApi;
  initialOpen?: RadialOpenPayload;
  initialMove?: RadialMovePayload;
}

export function RadialMenu({ api: injectedApi, initialOpen, initialMove }: RadialMenuProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [openData, setOpenData] = useState<RadialOpenPayload>(initialOpen ?? INITIAL_OPEN);
  const [mode, setMode] = useState<RadialInteractionMode>(
    (initialOpen ?? INITIAL_OPEN).mode,
  );
  const [move, setMove] = useState<RadialMovePayload>(
    initialMove ?? { dx: 0, dy: 0, sector: null },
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
    if (openData.theme === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", openData.theme);
    }
  }, [openData.theme]);

  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    const bind = async () => {
      const subs = await Promise.all([
        api.onRadialOpen((payload) => {
          if (!active) return;
          setOpenData(payload);
          setMode(payload.mode);
          setMove(payload.initialMove ?? { dx: 0, dy: 0, sector: null });
        }),
        api.onRadialMove((m) => {
          if (!active) return;
          setMove(m);
        }),
        api.onRadialMode((m) => {
          if (!active) return;
          setMode(m.mode);
        }),
        api.onRadialClose(() => {
          if (!active) return;
          setMove({ dx: 0, dy: 0, sector: null });
        }),
      ]);
      unlisteners.push(...subs);
    };

    void bind();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void api.cancelRadialMenu();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      active = false;
      window.removeEventListener("keydown", onKeyDown);
      for (const fn of unlisteners) fn();
    };
  }, [api]);

  const size = openData.windowSize || 320;
  const cx = size / 2;
  const cy = size / 2;
  const outerR = Math.round(size * 0.42); // ~134px on 320x320, leaving crisp top clearance for context pill
  const deadR = Math.max(22, Math.min(44, openData.deadzonePx || 26));
  const outerTriggerR = Math.max(
    deadR + 24,
    Math.min(outerR + 2, openData.hoverTriggerPx || 128),
  );

  // WYSIWYG 1:1 pointer mapping relative to visual center (cx, cy).
  // Clamping X and Y independently inside the SVG box keeps the pointer dot pixel-aligned with
  // the OS mouse cursor even when the wheel is clamped to screen edges or corners!
  const rawDist = Math.hypot(move.dx, move.dy);
  const px = Math.max(5, Math.min(size - 5, cx + move.dx));
  const py = Math.max(5, Math.min(size - 5, cy + move.dy));

  // Unified wheel: Right-button, Middle-button, and Side-button ALL share the exact same
  // visual outer auto-trigger boundary, edge-clamp arming guard, and center copy.
  const isArmed = move.armed !== false;
  const isOuterUnlocked = move.outerUnlocked !== false;
  const activeSector = isArmed ? move.sector : null;
  void mode;

  const centerText =
    activeSector !== null && openData.slots[activeSector]
      ? openData.slots[activeSector].dir
      : "取消";

  const centerSubText =
    activeSector !== null
      ? isOuterUnlocked
        ? "松手/出圈发"
        : "松手发"
      : "松手取消";

  const contextPillText =
    openData.isClamped && !isArmed
      ? `${openData.contextLabel} · 贴边防误触`
      : openData.contextLabel;

  return (
    <div
      className="radial-overlay-root"
      data-testid="radial-menu-root"
      data-clamped={openData.isClamped ? "true" : "false"}
      data-armed={isArmed ? "true" : "false"}
      onContextMenu={(e) => e.preventDefault()}
      onWheel={(e) => {
        // Absorb any stray elevated-AHK wheel tick while wheel sits over cursor!
        e.preventDefault();
        e.stopPropagation();
      }}
    >
      <div className="radial-ctx-pill" data-testid="radial-context-label">
        {contextPillText}
      </div>

      <svg
        className="radial-svg"
        width={size}
        height={size}
        viewBox={`0 0 ${size} ${size}`}
        role="menu"
        aria-label="8 方向快捷轮盘"
      >
        <defs>
          <filter id="radial-shadow" x="-15%" y="-15%" width="130%" height="130%">
            <feDropShadow dx="0" dy="4" stdDeviation="6" floodColor="#0f172a" floodOpacity="0.22" />
          </filter>
        </defs>

        <g filter="url(#radial-shadow)">
          {openData.slots.slice(0, 8).map((slot, i) => {
            const angle = ANGLES_DEG[i];
            const a0 = ((angle - 22.5) * Math.PI) / 180;
            const a1 = ((angle + 22.5) * Math.PI) / 180;
            const x1 = cx + deadR * Math.cos(a0);
            const y1 = cy + deadR * Math.sin(a0);
            const x2 = cx + outerR * Math.cos(a0);
            const y2 = cy + outerR * Math.sin(a0);
            const x3 = cx + outerR * Math.cos(a1);
            const y3 = cy + outerR * Math.sin(a1);
            const x4 = cx + deadR * Math.cos(a1);
            const y4 = cy + deadR * Math.sin(a1);
            const d = `M ${x1} ${y1} L ${x2} ${y2} A ${outerR} ${outerR} 0 0 1 ${x3} ${y3} L ${x4} ${y4} A ${deadR} ${deadR} 0 0 0 ${x1} ${y1} Z`;

            const isActive = activeSector === i;
            const midR = deadR + (outerR - deadR) * 0.59;
            const rad = (angle * Math.PI) / 180;
            const lx = cx + midR * Math.cos(rad);
            const ly = cy + midR * Math.sin(rad);

            return (
              <g
                key={`${slot.actionId}-${i}`}
                className={`radial-wedge ${isActive ? "is-active" : ""} ${slot.isOpenPanel ? "is-panel-slot" : ""} ${slot.isActiveState ? "is-pinned-state" : ""}`}
                data-testid={`radial-sector-${i}`}
                data-active={isActive ? "true" : "false"}
                data-pinned-state={slot.isActiveState ? "true" : "false"}
                onClick={() => void api.commitRadialSector(i)}
              >
                <path d={d} className="radial-wedge-path" />
                <text x={lx} y={ly - 2} textAnchor="middle" className="radial-wedge-title">
                  {slot.dir} {slot.label}
                </text>
                <text x={lx} y={ly + 10} textAnchor="middle" className="radial-wedge-sub">
                  {slot.subtitle}
                </text>
              </g>
            );
          })}
        </g>

        <circle
          cx={cx}
          cy={cy}
          r={outerTriggerR}
          className={`radial-hover-ring ${isOuterUnlocked ? "is-armed" : "is-locked"}`}
          data-testid="radial-outer-ring"
          data-outer-unlocked={isOuterUnlocked ? "true" : "false"}
        />

        <g
          className="radial-hub"
          data-testid="radial-hub"
          onClick={() => void api.cancelRadialMenu()}
        >
          <circle
            cx={cx}
            cy={cy}
            r={deadR}
            className={`radial-hub-circle ${!isArmed ? "is-waiting" : ""}`}
          />
          <text
            x={cx}
            y={centerSubText ? cy - 2 : cy + 4}
            textAnchor="middle"
            className="radial-hub-text"
          >
            {centerText}
          </text>
          {centerSubText && (
            <text x={cx} y={cy + 10} textAnchor="middle" className="radial-hub-sub">
              {centerSubText}
            </text>
          )}
        </g>

        {rawDist >= 6 && (
          <g
            className={`radial-pointer-vec ${!isArmed ? "is-unarmed" : ""}`}
            data-testid="radial-pointer-vec"
            pointerEvents="none"
          >
            <line x1={cx} y1={cy} x2={px} y2={py} className="radial-vec-line" />
            <circle
              cx={px}
              cy={py}
              r={4.5}
              className="radial-vec-dot"
              data-testid="radial-pointer-dot"
            />
          </g>
        )}
      </svg>
    </div>
  );
}
