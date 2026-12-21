import { useCallback, useEffect, useMemo, useState } from "react";
import { hitTestSnapCandidate, normalizeRectFromPoints } from "../lib/colorUtils";
import { createTauriBridgeApi, type OmniBridgeApi } from "../lib/tauriBridge";
import type {
  FinishSnipRequest,
  ScreenRect,
  SnapCandidateRect,
  SnipSessionSnapshot,
} from "../types/protocol";

interface SnipOverlayProps {
  api?: OmniBridgeApi;
  initialSnapshot?: SnipSessionSnapshot;
}

export function SnipOverlay({ api: injectedApi, initialSnapshot }: SnipOverlayProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [snapshot, setSnapshot] = useState<SnipSessionSnapshot | null>(initialSnapshot ?? null);
  const [hoveredSnap, setHoveredSnap] = useState<SnapCandidateRect | null>(null);
  const [dragStart, setDragStart] = useState<{ x: number; y: number } | null>(null);
  const [dragCurrent, setDragCurrent] = useState<{ x: number; y: number } | null>(null);
  const [isDraggingFree, setIsDraggingFree] = useState(false);
  const [selectedRect, setSelectedRect] = useState<ScreenRect | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (initialSnapshot) return;
    void api
      .getSnipSessionSnapshot()
      .then((snap) => setSnapshot(snap))
      .catch((err) => setErrorMsg(`加载截图会话失败: ${String(err)}`));
  }, [api, initialSnapshot]);

  const toVirtualPoint = useCallback(
    (clientX: number, clientY: number) => {
      if (!snapshot) return { x: Math.round(clientX), y: Math.round(clientY) };
      const scaleX = snapshot.bounds.width / Math.max(1, window.innerWidth);
      const scaleY = snapshot.bounds.height / Math.max(1, window.innerHeight);
      return {
        x: Math.round(snapshot.bounds.x + clientX * scaleX),
        y: Math.round(snapshot.bounds.y + clientY * scaleY),
      };
    },
    [snapshot],
  );

  const toViewportRect = useCallback(
    (r: ScreenRect) => {
      if (!snapshot) return r;
      const scaleX = window.innerWidth / Math.max(1, snapshot.bounds.width);
      const scaleY = window.innerHeight / Math.max(1, snapshot.bounds.height);
      return {
        x: (r.x - snapshot.bounds.x) * scaleX,
        y: (r.y - snapshot.bounds.y) * scaleY,
        width: r.width * scaleX,
        height: r.height * scaleY,
      };
    },
    [snapshot],
  );

  const commitRegion = useCallback(
    async (region: ScreenRect, action: FinishSnipRequest["action"]) => {
      if (submitting) return;
      setSubmitting(true);
      try {
        await api.finishSnipRegion({ region, action });
      } catch (err) {
        setErrorMsg(String(err));
        setSubmitting(false);
      }
    },
    [api, submitting],
  );

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        if (selectedRect) {
          setSelectedRect(null);
        } else {
          void api.cancelSnipSession();
        }
      } else if (e.key === "Enter" && selectedRect) {
        e.preventDefault();
        void commitRegion(selectedRect, "copy");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [api, commitRegion, selectedRect]);

  const handleMouseMove = (e: React.MouseEvent) => {
    if (!snapshot || selectedRect || submitting) return;
    const pt = toVirtualPoint(e.clientX, e.clientY);

    if (dragStart) {
      setDragCurrent(pt);
      const dist = Math.max(Math.abs(pt.x - dragStart.x), Math.abs(pt.y - dragStart.y));
      if (dist >= 5) {
        setIsDraggingFree(true);
      }
      return;
    }

    const hit = hitTestSnapCandidate(pt.x, pt.y, snapshot.uiaRects, snapshot.windowRects);
    setHoveredSnap(hit);
  };

  const handleMouseDown = (e: React.MouseEvent) => {
    if (e.button === 2) {
      e.preventDefault();
      if (selectedRect) {
        setSelectedRect(null);
      } else {
        void api.cancelSnipSession();
      }
      return;
    }
    if (e.button !== 0 || selectedRect || submitting) return;
    const pt = toVirtualPoint(e.clientX, e.clientY);
    setDragStart(pt);
    setDragCurrent(pt);
    setIsDraggingFree(false);
  };

  const handleMouseUp = (e: React.MouseEvent) => {
    if (e.button !== 0 || !dragStart || !snapshot || submitting) return;
    const pt = toVirtualPoint(e.clientX, e.clientY);

    let chosen: ScreenRect | null = null;
    if (isDraggingFree) {
      chosen = normalizeRectFromPoints(dragStart.x, dragStart.y, pt.x, pt.y);
    } else {
      const hit =
        hoveredSnap ?? hitTestSnapCandidate(pt.x, pt.y, snapshot.uiaRects, snapshot.windowRects);
      chosen = hit ? hit.rect : null;
    }

    setDragStart(null);
    setDragCurrent(null);
    setIsDraggingFree(false);

    if (!chosen || chosen.width < 4 || chosen.height < 4) {
      return;
    }

    if (snapshot.mode === "ocr" || snapshot.mode === "qr" || snapshot.mode === "vlm" || snapshot.mode === "pin") {
      void commitRegion(chosen, snapshot.mode);
    } else {
      setSelectedRect(chosen);
    }
  };

  const activeVirtualRect: ScreenRect | null =
    selectedRect ??
    (isDraggingFree && dragStart && dragCurrent
      ? normalizeRectFromPoints(dragStart.x, dragStart.y, dragCurrent.x, dragCurrent.y)
      : hoveredSnap?.rect ?? null);

  const activeViewRect = activeVirtualRect ? toViewportRect(activeVirtualRect) : null;

  const toolbarTop = activeViewRect
    ? activeViewRect.y + activeViewRect.height + 54 < window.innerHeight
      ? activeViewRect.y + activeViewRect.height + 10
      : Math.max(12, activeViewRect.y - 46)
    : 12;
  const toolbarLeft = activeViewRect
    ? Math.max(12, Math.min(window.innerWidth - 520, activeViewRect.x))
    : 12;

  return (
    <div
      className="snip-overlay-root"
      data-testid="snip-overlay"
      onMouseMove={handleMouseMove}
      onMouseDown={handleMouseDown}
      onMouseUp={handleMouseUp}
      onContextMenu={(e) => e.preventDefault()}
    >
      {snapshot?.backgroundDataUrl && (
        <img
          src={snapshot.backgroundDataUrl}
          alt="桌面冻结画面"
          className="snip-bg-img"
          draggable={false}
        />
      )}

      <div className="snip-scrim" />

      <div className="snip-hint-pill">
        {selectedRect
          ? `已选区 ${selectedRect.width}×${selectedRect.height} · 选择下方工具动作（Enter 复制 / Esc 重选）`
          : "移动鼠标自动 UIA 智能吸框（单击即截），按住拖动无缝切自由框选 · 右键/Esc 取消"}
      </div>

      {errorMsg && (
        <div className="snip-error-pill" role="alert">
          ⚠️ {errorMsg}
        </div>
      )}

      {activeViewRect && activeVirtualRect && (
        <div
          className={`snip-selection-box ${selectedRect ? "is-locked" : isDraggingFree ? "is-dragging" : "is-snapped"}`}
          data-testid="snip-selection-box"
          style={{
            left: `${activeViewRect.x}px`,
            top: `${activeViewRect.y}px`,
            width: `${activeViewRect.width}px`,
            height: `${activeViewRect.height}px`,
          }}
        >
          <div className="snip-dim-badge">
            {activeVirtualRect.width} × {activeVirtualRect.height}
            {!selectedRect && !isDraggingFree && hoveredSnap
              ? hoveredSnap.kind === "uia_element"
                ? " · UIA 吸框"
                : " · 窗口吸框"
              : " · 自由框选"}
          </div>
        </div>
      )}

      {selectedRect && (
        <div
          className="snip-toolbar"
          data-testid="snip-toolbar"
          style={{ left: `${toolbarLeft}px`, top: `${toolbarTop}px` }}
          onMouseDown={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            className="snip-tool-btn is-primary"
            data-testid="snip-btn-pin"
            disabled={submitting}
            onClick={() => void commitRegion(selectedRect, "pin")}
          >
            📌 贴图 Pin
          </button>
          <button
            type="button"
            className="snip-tool-btn"
            data-testid="snip-btn-ocr"
            disabled={submitting}
            onClick={() => void commitRegion(selectedRect, "ocr")}
          >
            🔤 离线 OCR
          </button>
          <button
            type="button"
            className="snip-tool-btn"
            data-testid="snip-btn-vlm"
            disabled={submitting}
            onClick={() => void commitRegion(selectedRect, "vlm")}
          >
            👁️ AI 看图
          </button>
          <button
            type="button"
            className="snip-tool-btn"
            data-testid="snip-btn-qr"
            disabled={submitting}
            onClick={() => void commitRegion(selectedRect, "qr")}
          >
            📱 识别二维码
          </button>
          <button
            type="button"
            className="snip-tool-btn"
            data-testid="snip-btn-copy"
            disabled={submitting}
            onClick={() => void commitRegion(selectedRect, "copy")}
          >
            📋 复制图片
          </button>
          <button
            type="button"
            className="snip-tool-btn"
            data-testid="snip-btn-archive"
            disabled={submitting}
            onClick={() => void commitRegion(selectedRect, "archive")}
          >
            🗂️ 归档 Vault ![[双链]]
          </button>
          <button
            type="button"
            className="snip-tool-btn is-cancel"
            onClick={() => void api.cancelSnipSession()}
          >
            ✕
          </button>
        </div>
      )}
    </div>
  );
}
