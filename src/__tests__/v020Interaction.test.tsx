import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { RadialMenu } from "../components/RadialMenu";
import type {
  PanelLayoutPayload,
  RadialModePayload,
  RadialMovePayload,
  RadialOpenPayload,
} from "../types/protocol";
import { makeMockApi } from "./mockApi";

describe("v0.2.0 Scheme B: Zero-Distance Cursor-Anchored Compact Panel", () => {
  it("renders compact mode, reverses order near bottom edge, cycles on wheel, supports Space/1-6, and expands on typing", async () => {
    let emitLayout: ((p: PanelLayoutPayload) => void) | null = null;
    const api = makeMockApi({
      onPanelLayout: vi.fn().mockImplementation(async (cb) => {
        emitLayout = cb;
        return () => {};
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(emitLayout).not.toBeNull());
    await screen.findByText("Google AI 搜索");

    // Enter bottom-flipped compact cursor-anchored mode (Row #1 placed at bottom!)
    act(() => {
      emitLayout?.({ compact: true, reverseOrder: true, suppressWheelMs: 0 });
    });

    const compactPanel = await screen.findByTestId("compact-super-panel");
    expect(compactPanel).toHaveAttribute("data-reversed", "true");

    // Verify Row #1 (Google AI 搜索) sits LAST in DOM so it lands at the bottom right under cursor!
    const rows = screen.getAllByRole("option");
    expect(rows.length).toBe(3);
    expect(rows[rows.length - 1]).toHaveTextContent("Google AI 搜索");
    expect(rows[rows.length - 1]).toHaveAttribute("aria-selected", "true");

    // Wheel UP (deltaY < 0) in reversed mode moves selection logically to Row #2 (index 1, visually above)
    fireEvent.wheel(compactPanel, { deltaY: -120 });
    expect(screen.getByTestId("compact-row-1")).toHaveAttribute("aria-selected", "true");

    // Left-hand Space executes highlighted Row #2 (查《不贰过》)
    await act(async () => {
      fireEvent.keyDown(compactPanel, { key: " " });
    });
    expect(api.executePanelAction).toHaveBeenCalledWith({
      actionId: "obsidian-buerguo",
      overrideText: undefined,
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
    });

    // Left-hand digit `3` executes Row #3 (收入 2A-META 资讯收件箱) directly
    await act(async () => {
      fireEvent.keyDown(compactPanel, { key: "3" });
    });
    expect(api.executePanelAction).toHaveBeenLastCalledWith({
      actionId: "obsidian-inbox",
      overrideText: undefined,
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
    });

    // Typing any letter seamlessly expands to full search mode and resizes window
    await act(async () => {
      fireEvent.keyDown(compactPanel, { key: "a" });
    });
    expect(api.resizeSuperPanelMode).toHaveBeenCalledWith(true);
    await waitFor(() => {
      expect(screen.getByLabelText("搜索动作或输入前缀指令")).toHaveValue("a");
    });
  });

  it("suppresses stray AHK wheel ticks right after LongRightClick trigger", async () => {
    let emitLayout: ((p: PanelLayoutPayload) => void) | null = null;
    const api = makeMockApi({
      onPanelLayout: vi.fn().mockImplementation(async (cb) => {
        emitLayout = cb;
        return () => {};
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(emitLayout).not.toBeNull());
    await screen.findByText("Google AI 搜索");

    act(() => {
      emitLayout?.({ compact: true, reverseOrder: false, suppressWheelMs: 500 });
    });

    const compactPanel = await screen.findByTestId("compact-super-panel");
    expect(screen.getByTestId("compact-row-0")).toHaveAttribute("aria-selected", "true");

    // Immediate stray AHK wheel tick must be absorbed without shifting highlight!
    fireEvent.wheel(compactPanel, { deltaY: 120 });
    expect(screen.getByTestId("compact-row-0")).toHaveAttribute("aria-selected", "true");
  });

  it("allows 1-click switching between v0.2.0 A+B preset and classic v0.1.4 mode in SetupUpdatePanel", async () => {
    const user = userEvent.setup();
    const api = makeMockApi();
    render(<App api={api} />);

    await waitFor(() => expect(screen.getByTestId("status-setup-btn")).toBeInTheDocument());
    await user.click(screen.getByTestId("status-setup-btn"));
    await waitFor(() => expect(screen.getByTestId("setup-interaction-card")).toBeInTheDocument());

    await user.click(screen.getByTestId("btn-preset-classic"));
    expect(api.updateTriggerSettings).toHaveBeenCalledWith({
      middleButtonMode: "panel_only",
      longRightClickMode: "panel",
      panelLayout: "classic_full",
    });

    await user.click(screen.getByTestId("btn-preset-v020"));
    expect(api.updateTriggerSettings).toHaveBeenLastCalledWith({
      middleButtonMode: "radial_or_panel",
      longRightClickMode: "radial_hover_exit",
      panelLayout: "compact_cursor_anchor",
      radialContextMode: "hybrid_anchored",
    });
  });
});

describe("v0.2.0 Scheme A: 8-Direction Radial Pie Menu", () => {
  it("locks sectors while waiting for RButton release, arms on release, highlights on move, and commits/cancels cleanly", async () => {
    let emitOpen: ((p: RadialOpenPayload) => void) | null = null;
    let emitMove: ((p: RadialMovePayload) => void) | null = null;
    let emitMode: ((p: RadialModePayload) => void) | null = null;

    const api = makeMockApi({
      onRadialOpen: vi.fn().mockImplementation(async (cb) => {
        emitOpen = cb;
        return () => {};
      }),
      onRadialMove: vi.fn().mockImplementation(async (cb) => {
        emitMove = cb;
        return () => {};
      }),
      onRadialMode: vi.fn().mockImplementation(async (cb) => {
        emitMode = cb;
        return () => {};
      }),
    });

    render(<RadialMenu api={api} />);
    await waitFor(() => expect(emitOpen).not.toBeNull());

    const slots = [
      { index: 0, dir: "↑", actionId: "google-ai-search", label: "Google AI", subtitle: "udm=50", icon: "sparkles", isOpenPanel: false },
      { index: 1, dir: "↗", actionId: "dual-ai-compare", label: "双引擎", subtitle: "AI + Px", icon: "columns", isOpenPanel: false },
      { index: 2, dir: "→", actionId: "obsidian-buerguo", label: "不贰过", subtitle: "beg", icon: "book", isOpenPanel: false },
      { index: 3, dir: "↘", actionId: "obsidian-inbox", label: "收件箱", subtitle: "2A-META", icon: "inbox", isOpenPanel: false },
      { index: 4, dir: "↓", actionId: "vlm-ask-slot", label: "AI 看图", subtitle: "VLM", icon: "eye", isOpenPanel: false },
      { index: 5, dir: "↙", actionId: "google-web-udm14", label: "纯网页", subtitle: "udm=14", icon: "globe", isOpenPanel: false },
      { index: 6, dir: "←", actionId: "snip-pin-slot", label: "吸框贴图", subtitle: "Pin", icon: "scissors", isOpenPanel: false },
      { index: 7, dir: "↖", actionId: "__open_full_panel__", label: "全量面板", subtitle: "搜索全部", icon: "search", isOpenPanel: true },
    ];

    // 1. Open in hover_exit_waiting_release (AHK zero-scroll lock state)
    act(() => {
      emitOpen?.({
        mode: "hover_exit_waiting_release",
        slots,
        contextLabel: "选中文本 · 12 字",
        deadzonePx: 26,
        hoverTriggerPx: 58,
        windowSize: 320,
        theme: "light",
      });
    });

    expect(screen.getByTestId("radial-context-label")).toHaveTextContent("选中文本 · 12 字");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("松开右键");

    // Clicking a sector while RButton is still locked must NOT fire
    fireEvent.click(screen.getByTestId("radial-sector-0"));
    expect(api.commitRadialSector).not.toHaveBeenCalled();

    // 2. Physical RButton released -> transitions to hover_exit_active
    act(() => {
      emitMode?.({ mode: "hover_exit_active" });
      emitMove?.({ dx: 0, dy: -45, sector: 0 });
    });

    expect(screen.getByTestId("radial-sector-0")).toHaveAttribute("data-active", "true");
    fireEvent.click(screen.getByTestId("radial-sector-0"));
    expect(api.commitRadialSector).toHaveBeenCalledWith(0);

    // 3. Escape cancels cleanly
    fireEvent.keyDown(window, { key: "Escape" });
    expect(api.cancelRadialMenu).toHaveBeenCalledTimes(1);
  });
});
