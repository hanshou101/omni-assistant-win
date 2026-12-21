import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { formatRgbHex, sampleFromRgb, type UiColorSample } from "../lib/colorUtils";
import { createTauriBridgeApi, type OmniBridgeApi } from "../lib/tauriBridge";
import type { SnipSessionSnapshot } from "../types/protocol";

type ColorCopyFormat = "hex" | "rgb" | "hsl";

interface EyedropperOverlayProps {
  api?: OmniBridgeApi;
  initialSnapshot?: SnipSessionSnapshot;
}

const GRID_RADIUS = 5; // 11x11 magnified pixel grid
const GRID_SIZE = GRID_RADIUS * 2 + 1;

export function EyedropperOverlay({
  api: injectedApi,
  initialSnapshot,
}: EyedropperOverlayProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [snapshot, setSnapshot] = useState<SnipSessionSnapshot | null>(initialSnapshot ?? null);
  const [copyFormat, setCopyFormat] = useState<ColorCopyFormat>("hex");
  const [cursorView, setCursorView] = useState<{ x: number; y: number }>({ x: 240, y: 200 });
  const [virtualPos, setVirtualPos] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [color, setColor] = useState<UiColorSample>(() => sampleFromRgb(47, 129, 247));
  const [gridPixels, setGridPixels] = useState<string[]>(() =>
    Array.from({ length: GRID_SIZE * GRID_SIZE }, () => "#2F81F7"),
  );

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const imageDataRef = useRef<ImageData | null>(null);

  useEffect(() => {
    if (initialSnapshot) return;
    void api
      .getSnipSessionSnapshot()
      .then((snap) => setSnapshot(snap))
      .catch(() => {});
  }, [api, initialSnapshot]);

  // Decode frozen virtual desktop onto an offscreen 2D canvas for 120fps zero-IPC pixel sampling
  useEffect(() => {
    if (!snapshot?.backgroundDataUrl) return;
    const img = new Image();
    img.onload = () => {
      const canvas = canvasRef.current ?? document.createElement("canvas");
      canvas.width = img.naturalWidth || snapshot.bounds.width;
      canvas.height = img.naturalHeight || snapshot.bounds.height;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (ctx) {
        ctx.drawImage(img, 0, 0);
        try {
          imageDataRef.current = ctx.getImageData(0, 0, canvas.width, canvas.height);
        } catch {
          imageDataRef.current = null;
        }
      }
    };
    img.src = snapshot.backgroundDataUrl;
  }, [snapshot]);

  const sampleAtClientPos = useCallback(
    (clientX: number, clientY: number) => {
      setCursorView({ x: clientX, y: clientY });
      if (!snapshot) return;

      const scaleX = snapshot.bounds.width / Math.max(1, window.innerWidth);
      const scaleY = snapshot.bounds.height / Math.max(1, window.innerHeight);
      const relX = Math.max(
        0,
        Math.min(snapshot.bounds.width - 1, Math.round(clientX * scaleX)),
      );
      const relY = Math.max(
        0,
        Math.min(snapshot.bounds.height - 1, Math.round(clientY * scaleY)),
      );
      const vx = snapshot.bounds.x + relX;
      const vy = snapshot.bounds.y + relY;
      setVirtualPos({ x: vx, y: vy });

      const data = imageDataRef.current;
      if (data) {
        const w = data.width;
        const h = data.height;
        const buf = data.data;
        const nextGrid: string[] = [];
        for (let dy = -GRID_RADIUS; dy <= GRID_RADIUS; dy++) {
          for (let dx = -GRID_RADIUS; dx <= GRID_RADIUS; dx++) {
            const px = Math.max(0, Math.min(w - 1, relX + dx));
            const py = Math.max(0, Math.min(h - 1, relY + dy));
            const idx = (py * w + px) * 4;
            nextGrid.push(formatRgbHex(buf[idx], buf[idx + 1], buf[idx + 2]));
          }
        }
        const cIdx = (Math.max(0, Math.min(h - 1, relY)) * w + Math.max(0, Math.min(w - 1, relX))) * 4;
        setGridPixels(nextGrid);
        setColor(sampleFromRgb(buf[cIdx], buf[cIdx + 1], buf[cIdx + 2]));
      } else {
        void api
          .sampleEyedropperPatch(vx, vy)
          .then((patch) => {
            setGridPixels(patch.pixelsHex);
            setColor(patch.centerColor);
          })
          .catch(() => {});
      }
    },
    [api, snapshot],
  );

  const activeCopyValue =
    copyFormat === "hex" ? color.hex : copyFormat === "rgb" ? color.rgbCss : color.hslCss;

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void api.cancelEyedropperSession();
      } else if (e.key === "Tab" || e.key === "Shift") {
        e.preventDefault();
        setCopyFormat((prev) => (prev === "hex" ? "rgb" : prev === "rgb" ? "hsl" : "hex"));
      } else if (e.key === "Enter") {
        e.preventDefault();
        void api.pickEyedropperColor(activeCopyValue);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeCopyValue, api]);

  const loupeLeft =
    cursorView.x + 210 < window.innerWidth ? cursorView.x + 20 : Math.max(12, cursorView.x - 196);
  const loupeTop =
    cursorView.y + 230 < window.innerHeight ? cursorView.y + 20 : Math.max(12, cursorView.y - 216);

  return (
    <div
      className="eyedropper-root"
      data-testid="eyedropper-overlay"
      onMouseMove={(e) => sampleAtClientPos(e.clientX, e.clientY)}
      onClick={() => void api.pickEyedropperColor(activeCopyValue)}
      onContextMenu={(e) => {
        e.preventDefault();
        void api.cancelEyedropperSession();
      }}
    >
      <canvas ref={canvasRef} style={{ display: "none" }} />
      {snapshot?.backgroundDataUrl && (
        <img
          src={snapshot.backgroundDataUrl}
          alt="取色画面"
          className="snip-bg-img"
          draggable={false}
        />
      )}

      <div className="snip-hint-pill">
        单击复制 {copyFormat.toUpperCase()} ({activeCopyValue}) · 按 Tab 切换 HEX/RGB/HSL · 右键/Esc 取消
      </div>

      <div
        className="eyedropper-loupe"
        data-testid="eyedropper-loupe"
        style={{ left: `${loupeLeft}px`, top: `${loupeTop}px` }}
      >
        <div
          className="loupe-grid"
          style={{ gridTemplateColumns: `repeat(${GRID_SIZE}, 1fr)` }}
        >
          {gridPixels.map((hex, i) => {
            const isCenter = i === Math.floor((GRID_SIZE * GRID_SIZE) / 2);
            return (
              <span
                key={i}
                className={`loupe-cell ${isCenter ? "is-center" : ""}`}
                style={{ backgroundColor: hex }}
              />
            );
          })}
        </div>
        <div className="loupe-readout">
          <span className="loupe-swatch" style={{ backgroundColor: color.hex }} />
          <div className="loupe-values">
            <strong data-testid="eyedropper-hex">{color.hex}</strong>
            <span data-testid="eyedropper-rgb">{color.rgbCss}</span>
            <span>
              ({virtualPos.x}, {virtualPos.y}) · 复制: {copyFormat.toUpperCase()}
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}
