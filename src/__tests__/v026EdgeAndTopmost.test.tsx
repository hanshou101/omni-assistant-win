import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { RadialMenu } from "../components/RadialMenu";
import { SettingsWindow } from "../components/SettingsWindow";
import { TopmostHud } from "../components/TopmostHud";
import type {
  RadialMovePayload,
  RadialOpenPayload,
  RadialSlotItem,
  TopmostHudPayload,
  TopmostStateSnapshot,
} from "../types/protocol";
import { makeMockApi } from "./mockApi";

const EMPTY_SCENE_SLOTS: RadialSlotItem[] = [
  { index: 0, dir: "↑", actionId: "google-ai-search", label: "Google AI", subtitle: "udm=50", icon: "sparkles", isOpenPanel: false },
  { index: 1, dir: "↗", actionId: "ocr-local-slot", label: "离线 OCR", subtitle: "WinRT", icon: "scan", isOpenPanel: false },
  { index: 2, dir: "→", actionId: "snip-pin-slot", label: "吸框贴图", subtitle: "Pin", icon: "scissors", isOpenPanel: false },
  { index: 3, dir: "↘", actionId: "obsidian-buerguo", label: "不贰过", subtitle: "beg 避坑", icon: "book", isOpenPanel: false },
  { index: 4, dir: "↓", actionId: "win-toggle-topmost", label: "取消置顶", subtitle: "📌 已置顶", icon: "pin", isOpenPanel: false, isActiveState: true },
  { index: 5, dir: "↙", actionId: "color-pick-cursor", label: "取色器", subtitle: "HEX/RGB", icon: "palette", isOpenPanel: false },
  { index: 6, dir: "←", actionId: "qr-decode-slot", label: "二维码", subtitle: "离线扫", icon: "qrcode", isOpenPanel: false },
  { index: 7, dir: "↖", actionId: "__open_full_panel__", label: "更多", subtitle: "详细操作", icon: "search", isOpenPanel: true },
];

describe("v0.2.6 Edge/Corner Clamped Radial Alignment & Dynamic TopMost State", () => {
  it("renders clamped top-edge and corner wheel with exact 1:1 pointer coordinates, unarmed frame-0 guard, and dynamic pinned sector state", async () => {
    let emitOpen: ((p: RadialOpenPayload) => void) | null = null;
    let emitMove: ((p: RadialMovePayload) => void) | null = null;

    const api = makeMockApi({
      onRadialOpen: vi.fn().mockImplementation(async (cb) => {
        emitOpen = cb;
        return () => {};
      }),
      onRadialMove: vi.fn().mockImplementation(async (cb) => {
        emitMove = cb;
        return () => {};
      }),
    });

    render(<RadialMenu api={api} />);
    await waitFor(() => expect(emitOpen).not.toBeNull());

    // 1. Frame 0 at top screen edge (dx=0, dy=-148, armed=false, outerUnlocked=false)
    act(() => {
      emitOpen?.({
        mode: "unified",
        slots: EMPTY_SCENE_SLOTS,
        contextLabel: "快捷轮盘",
        deadzonePx: 26,
        hoverTriggerPx: 128,
        windowSize: 320,
        theme: "light",
        isClamped: true,
        initialMove: {
          dx: 0,
          dy: -148,
          sector: null,
          armed: false,
          outerUnlocked: false,
        },
      });
    });

    const root = screen.getByTestId("radial-menu-root");
    expect(root).toHaveAttribute("data-clamped", "true");
    expect(root).toHaveAttribute("data-armed", "false");
    expect(screen.getByTestId("radial-context-label")).toHaveTextContent("快捷轮盘 · 贴边防误触");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("取消");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("松手取消");
    expect(screen.getByTestId("radial-outer-ring")).toHaveAttribute("data-outer-unlocked", "false");
    // Pointer dot sits 1:1 at exact SVG coordinates (160, 12)
    const dot = screen.getByTestId("radial-pointer-dot");
    expect(dot).toHaveAttribute("cx", "160");
    expect(dot).toHaveAttribute("cy", "12");
    // Dynamic pinned state visible on ↓ slot
    expect(screen.getByTestId("radial-sector-4")).toHaveAttribute("data-pinned-state", "true");
    expect(screen.getByTestId("radial-sector-4")).toHaveTextContent("取消置顶");

    // 2. Armed near top edge while outer ring is still locked -> highlights ↑, hub says "松手发"
    act(() => {
      emitMove?.({ dx: 12, dy: -140, sector: 0, armed: true, outerUnlocked: false });
    });
    expect(screen.getByTestId("radial-sector-0")).toHaveAttribute("data-active", "true");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("松手发");
    expect(screen.getByTestId("radial-hub")).not.toHaveTextContent("松手/出圈发");

    // 3. Moves inward and unlocks outer ring -> hub upgrades to "松手/出圈发"
    act(() => {
      emitMove?.({ dx: 0, dy: -96, sector: 0, armed: true, outerUnlocked: true });
    });
    expect(screen.getByTestId("radial-outer-ring")).toHaveAttribute("data-outer-unlocked", "true");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("松手/出圈发");

    // 4. Top-left corner Cartesian 1:1 check (dx=-150, dy=-150 -> SVG (10, 10), not pulled radially to (68, 68)!)
    act(() => {
      emitMove?.({ dx: -150, dy: -150, sector: 7, armed: true, outerUnlocked: false });
    });
    const cornerDot = screen.getByTestId("radial-pointer-dot");
    expect(cornerDot).toHaveAttribute("cx", "10");
    expect(cornerDot).toHaveAttribute("cy", "10");
    expect(screen.getByTestId("radial-sector-7")).toHaveAttribute("data-active", "true");
  });
});

describe("v0.2.6 TopMost Floating Undo HUD, Panel Inventory & Settings Controls", () => {
  it("renders floating TopmostHud with 1-click Undo button and dismiss", async () => {
    const user = userEvent.setup();
    let emitHud: ((p: TopmostHudPayload) => void) | null = null;
    const api = makeMockApi({
      onTopmostHud: vi.fn().mockImplementation(async (cb) => {
        emitHud = cb;
        return () => {};
      }),
    });

    render(<TopmostHud api={api} />);
    await waitFor(() => expect(emitHud).not.toBeNull());

    act(() => {
      emitHud?.({
        hwnd: 123456,
        isTopmost: true,
        appName: "记事本",
        windowTitle: "无标题 - 记事本",
        theme: "light",
        sequence: 1,
      });
    });

    const hud = await screen.findByTestId("topmost-hud");
    expect(hud).toHaveAttribute("data-topmost", "true");
    expect(hud).toHaveTextContent("已置顶");
    expect(hud).toHaveTextContent("[记事本] 无标题 - 记事本");

    await user.click(screen.getByTestId("topmost-hud-undo-btn"));
    expect(api.setWindowTopmost).toHaveBeenCalledWith(123456, false, true);

    act(() => {
      emitHud?.({
        hwnd: 123456,
        isTopmost: false,
        appName: "记事本",
        windowTitle: "无标题 - 记事本",
        theme: "light",
        sequence: 2,
      });
    });
    expect(screen.getByTestId("topmost-hud")).toHaveTextContent("已取消置顶");
    expect(screen.getByTestId("topmost-hud-repin-btn")).toBeInTheDocument();

    await user.click(screen.getByTestId("topmost-hud-close-btn"));
    expect(api.hideTopmostHud).toHaveBeenCalled();
  });

  it("shows global pinned window badge & drawer in Super Panel, relabels win-toggle-topmost when foreground is pinned, and updates TopMost settings", async () => {
    const user = userEvent.setup();
    let emitTopmost: ((s: TopmostStateSnapshot) => void) | null = null;

    const api = makeMockApi(
      {
        onTopmostUpdated: vi.fn().mockImplementation(async (cb) => {
          emitTopmost = cb;
          return () => {};
        }),
        setWindowTopmost: vi.fn().mockResolvedValue({
          windows: [
            {
              hwnd: 202,
              title: "Docs - Google Chrome",
              exe: "chrome.exe",
              pid: 88,
              managedByUs: true,
            },
          ],
          foregroundIsTopmost: false,
        }),
        unpinAllTopmostWindows: vi.fn().mockResolvedValue(1),
      },
      {
        context: {
          version: "1.0",
          capturedAt: "2026-12-29T08:00:00Z",
          trigger: "cli",
          kind: "window",
          cursor: { x: 500, y: 500 },
          foregroundApp: {
            exe: "notepad.exe",
            title: "记事本",
            pid: 77,
            isTerminal: false,
          },
        },
        actionsConfig: {
          version: 1,
          settings: {
            longRightClickEnabled: true,
            longRightClickMs: 260,
            longRightClickMoveTolerancePx: 8,
            longRightClickMode: "radial_hover_exit",
            middleClickEnabled: true,
            middleButtonMode: "radial_or_panel",
            doubleTapCtrlEnabled: false,
            sideButtonTrigger: "none",
            sideButtonMode: "radial",
            panelLayout: "classic_full",
            radialDeadzonePx: 26,
            radialHoverTriggerPx: 128,
            radialContextMode: "hybrid_anchored",
            autoHideOnBlur: true,
            clipboardHotkey: "Alt+Q",
            clipboardAutoPasteWindowSec: 3,
            urlMaxEncodedChars: 1800,
          },
          actions: [
            {
              id: "win-toggle-topmost",
              name: "置顶 / 取消置顶当前窗口",
              prefix: "top",
              icon: "pin",
              layer: "L1",
              pinToSuperPanel: true,
              contexts: ["empty", "window"],
              kind: "win_system",
              systemAction: "toggle_topmost",
            },
          ],
        },
        topmostWindows: [
          {
            hwnd: 101,
            title: "无标题 - 记事本",
            exe: "notepad.exe",
            pid: 77,
            managedByUs: true,
          },
          {
            hwnd: 202,
            title: "Docs - Google Chrome",
            exe: "chrome.exe",
            pid: 88,
            managedByUs: true,
          },
        ],
        foregroundIsTopmost: true,
      },
    );

    const { unmount } = render(<App api={api} />);
    await waitFor(() => expect(emitTopmost).not.toBeNull());

    // Action row dynamically reflects that foreground window is already TopMost
    expect(await screen.findByText("📌 取消当前窗口置顶")).toBeInTheDocument();

    // Banner badge shows count & expands drawer for single / bulk unpin
    const badge = screen.getByTestId("panel-topmost-badge");
    expect(badge).toHaveTextContent("📌 已置顶 2");
    await user.click(badge);

    expect(screen.getByTestId("panel-topmost-drawer")).toBeInTheDocument();
    await user.click(screen.getByTestId("panel-topmost-unpin-101"));
    expect(api.setWindowTopmost).toHaveBeenCalledWith(101, false, true);

    await user.click(screen.getByTestId("panel-topmost-clear-all-btn"));
    expect(api.unpinAllTopmostWindows).toHaveBeenCalledWith(true);

    // Live event push restores count
    act(() => {
      emitTopmost?.({
        windows: [{ hwnd: 303, title: "VS Code", exe: "Code.exe", pid: 99, managedByUs: false }],
        foregroundIsTopmost: false,
      });
    });
    expect(await screen.findByTestId("panel-topmost-badge")).toHaveTextContent("📌 已置顶 1");
    unmount();

    // Standalone Settings window TopMost visual preferences (hosted in Desktop Tools tab since v0.2.7)
    render(<SettingsWindow api={api} initialTab="tools" />);
    await screen.findByTestId("settings-topmost-group");

    await user.click(screen.getByTestId("toggle-topmost-border"));
    expect(api.updateLocalSettings).toHaveBeenCalledWith(
      expect.objectContaining({ topmostBorderEnabled: false }),
    );

    await user.click(screen.getByTestId("topmost-color-F59E0B"));
    expect(api.updateLocalSettings).toHaveBeenCalledWith(
      expect.objectContaining({ topmostBorderColor: "#F59E0B" }),
    );
  });
});
