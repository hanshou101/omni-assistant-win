import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useMemo, useState } from "react";
import { createTauriBridgeApi, isTauriRuntime, type OmniBridgeApi } from "../lib/tauriBridge";
import type { PinImagePayload } from "../types/protocol";

interface PinWindowProps {
  pinId: string;
  api?: OmniBridgeApi;
  initialPin?: PinImagePayload;
}

export function PinWindow({ pinId, api: injectedApi, initialPin }: PinWindowProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [pin, setPin] = useState<PinImagePayload | null>(initialPin ?? null);
  const [scale, setScale] = useState(1.0);
  const [opacity, setOpacity] = useState(1.0);
  const [hudText, setHudText] = useState<string | null>(null);
  const [menuPos, setMenuPos] = useState<{ x: number; y: number } | null>(null);

  useEffect(() => {
    document.documentElement.classList.add("is-transparent-window");
    document.body.classList.add("is-transparent-window");
    return () => {
      document.documentElement.classList.remove("is-transparent-window");
      document.body.classList.remove("is-transparent-window");
    };
  }, []);

  useEffect(() => {
    if (initialPin) return;
    void api
      .getPinImage(pinId)
      .then((data) => setPin(data))
      .catch((err) => setHudText(`加载贴图失败: ${String(err)}`));
  }, [api, initialPin, pinId]);

  const flashHud = (msg: string) => {
    setHudText(msg);
  };

  useEffect(() => {
    if (!hudText) return;
    const t = window.setTimeout(() => setHudText(null), 1600);
    return () => window.clearTimeout(t);
  }, [hudText]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        if (menuPos) {
          setMenuPos(null);
        } else {
          void api.closePinWindow(pinId);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [api, menuPos, pinId]);

  const handleWheel = (e: React.WheelEvent) => {
    e.preventDefault();
    setMenuPos(null);
    if (e.ctrlKey) {
      const next = Math.max(0.2, Math.min(1.0, opacity + (e.deltaY < 0 ? 0.08 : -0.08)));
      setOpacity(next);
      flashHud(`不透明度 ${Math.round(next * 100)}%`);
    } else if (pin) {
      const factor = e.deltaY < 0 ? 1.1 : 1 / 1.1;
      const nextScale = Math.max(0.25, Math.min(4.0, scale * factor));
      setScale(nextScale);
      const nextW = Math.max(48, Math.round(pin.width * nextScale));
      const nextH = Math.max(48, Math.round(pin.height * nextScale));
      void api.resizePinWindow(pinId, nextW, nextH);
      flashHud(`缩放 ${Math.round(nextScale * 100)}%`);
    }
  };

  const handleMouseDown = (e: React.MouseEvent) => {
    if (menuPos) {
      setMenuPos(null);
      return;
    }
    if (e.button === 0 && isTauriRuntime()) {
      void getCurrentWindow().startDragging();
    }
  };

  const handleContextMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    setMenuPos({
      x: Math.max(4, Math.min(window.innerWidth - 172, e.clientX)),
      y: Math.max(4, Math.min(window.innerHeight - 230, e.clientY)),
    });
  };

  const runMenuAction = async (fn: () => Promise<string | void>) => {
    setMenuPos(null);
    try {
      const msg = await fn();
      if (typeof msg === "string" && msg) {
        flashHud(msg);
      }
    } catch (err) {
      flashHud(`失败: ${String(err)}`);
    }
  };

  return (
    <div
      className="pin-window-root"
      data-testid="pin-window"
      style={{ opacity }}
      onMouseDown={handleMouseDown}
      onDoubleClick={() => void api.closePinWindow(pinId)}
      onWheel={handleWheel}
      onContextMenu={handleContextMenu}
    >
      {pin ? (
        <img
          src={pin.dataUrl}
          alt="置顶贴图"
          className="pin-window-img"
          draggable={false}
        />
      ) : (
        <div className="pin-loading">正在载入贴图…</div>
      )}

      {hudText && (
        <div className="pin-hud-pill" data-testid="pin-hud">
          {hudText}
        </div>
      )}

      {menuPos && (
        <div
          className="pin-context-menu"
          data-testid="pin-context-menu"
          style={{ left: `${menuPos.x}px`, top: `${menuPos.y}px` }}
          onMouseDown={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            className="pin-menu-item"
            onClick={() => void runMenuAction(() => api.pinHandoffToPanel(pinId, "ocr"))}
          >
            🔤 离线 OCR 识字
          </button>
          <button
            type="button"
            className="pin-menu-item"
            onClick={() => void runMenuAction(() => api.pinHandoffToPanel(pinId, "vlm"))}
          >
            👁️ 送交 AI 看图 (VLM)
          </button>
          <button
            type="button"
            className="pin-menu-item"
            onClick={() => void runMenuAction(() => api.pinHandoffToPanel(pinId, "qr"))}
          >
            📱 识别二维码
          </button>
          <div className="pin-menu-sep" />
          <button
            type="button"
            className="pin-menu-item"
            onClick={() => void runMenuAction(() => api.pinCopyImage(pinId))}
          >
            📋 复制图片到剪贴板
          </button>
          <button
            type="button"
            className="pin-menu-item"
            onClick={() => void runMenuAction(() => api.pinArchiveToVault(pinId))}
          >
            🗂️ 归档到 Vault 并复制双链
          </button>
          <button
            type="button"
            className="pin-menu-item"
            onClick={() => void runMenuAction(() => api.pinSaveImage(pinId))}
          >
            💾 另存为 PNG 截图
          </button>
          <button
            type="button"
            className="pin-menu-item"
            onClick={() => {
              setMenuPos(null);
              setScale(1.0);
              setOpacity(1.0);
              if (pin) void api.resizePinWindow(pinId, pin.width, pin.height);
              flashHud("已重置为 100%");
            }}
          >
            ↺ 重置缩放与透明度
          </button>
          <div className="pin-menu-sep" />
          <button
            type="button"
            className="pin-menu-item is-danger"
            onClick={() => void api.closePinWindow(pinId)}
          >
            ✕ 关闭贴图 (双击 / Esc)
          </button>
        </div>
      )}
    </div>
  );
}
