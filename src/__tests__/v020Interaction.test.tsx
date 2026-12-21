import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { RadialMenu } from "../components/RadialMenu";
import type {
  ActionExecutionResult,
  PanelLayoutPayload,
  RadialMovePayload,
  RadialOpenPayload,
} from "../types/protocol";
import { makeMockApi } from "./mockApi";

describe("v0.2.0/v0.2.1 Scheme B: Zero-Distance Cursor-Anchored Compact Panel", () => {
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

    act(() => {
      emitLayout?.({ compact: true, reverseOrder: true, suppressWheelMs: 0 });
    });

    const compactPanel = await screen.findByTestId("compact-super-panel");
    expect(compactPanel).toHaveAttribute("data-reversed", "true");

    const rows = screen.getAllByRole("option");
    expect(rows.length).toBe(3);
    expect(rows[rows.length - 1]).toHaveTextContent("Google AI 搜索");
    expect(rows[rows.length - 1]).toHaveAttribute("aria-selected", "true");

    fireEvent.wheel(compactPanel, { deltaY: -120 });
    expect(screen.getByTestId("compact-row-1")).toHaveAttribute("aria-selected", "true");

    await act(async () => {
      fireEvent.keyDown(compactPanel, { key: " " });
    });
    expect(api.executePanelAction).toHaveBeenCalledWith({
      actionId: "obsidian-buerguo",
      overrideText: undefined,
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
    });

    await act(async () => {
      fireEvent.keyDown(compactPanel, { key: "3" });
    });
    expect(api.executePanelAction).toHaveBeenLastCalledWith({
      actionId: "obsidian-inbox",
      overrideText: undefined,
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
    });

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

    fireEvent.wheel(compactPanel, { deltaY: 120 });
    expect(screen.getByTestId("compact-row-0")).toHaveAttribute("aria-selected", "true");
  });

  it("names the bottom button '⚙ 设置', decouples Settings from ContextBanner/StatusBar, supports 4 categorized tabs, and configures short URL open mode + browser", async () => {
    const user = userEvent.setup();
    const api = makeMockApi();
    render(<App api={api} />);

    const settingsBtn = await screen.findByTestId("status-setup-btn");
    expect(settingsBtn).toHaveTextContent("⚙ 设置");
    expect(settingsBtn).not.toHaveTextContent("更新与插件");

    await user.click(settingsBtn);
    await waitFor(() => expect(screen.getByTestId("setup-interaction-card")).toBeInTheDocument());
    // Decoupled cleanly: Super Panel ContextBanner & StatusBar must NOT be glued onto Settings!
    expect(screen.queryByTestId("status-bar")).not.toBeInTheDocument();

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

    // Switch to Tab 2: Search & URL -> verify normal/short URL open mode + browser selector!
    await user.click(screen.getByTestId("settings-tab-search_url"));
    await waitFor(() => expect(screen.getByTestId("settings-search-url-page")).toBeInTheDocument());

    await user.selectOptions(screen.getByTestId("select-url-open-mode"), "ask_compose");
    expect(api.updateTriggerSettings).toHaveBeenLastCalledWith({ urlOpenMode: "ask_compose" });

    await user.selectOptions(screen.getByTestId("select-url-browser"), "chrome");
    expect(api.updateLocalSettings).toHaveBeenCalledWith(
      expect.objectContaining({ urlBrowser: "chrome" }),
    );
  });
});

describe("v0.2.1 UX fixes: Window-level Esc, Remember URL Overflow, AskComposePanel & Outer-Ring Radial", () => {
  it("dismisses LongTextModal directly opened via multimodal result on window Esc even when focus is on body, and persists remembered overflow preference", async () => {
    const user = userEvent.setup();
    let emitResult: ((r: ActionExecutionResult) => void) | null = null;
    const api = makeMockApi({
      onMultimodalResult: vi.fn().mockImplementation(async (cb) => {
        emitResult = cb;
        return () => {};
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(emitResult).not.toBeNull());

    const overflowRes: ActionExecutionResult = {
      kind: "url_length_exceeded",
      actionId: "google-ai-search",
      actionName: "Google AI 搜索",
      outcome: {
        status: "exceeds_limit",
        encodedLen: 2400,
        limit: 1800,
        rawChars: 300,
        truncatedChars: 200,
        truncatedUrl: "https://www.google.com/search?udm=50&q=short",
        baseUrl: "https://www.google.com/search?udm=50",
      },
    };

    // 1. Open directly from radial wheel -> blur to document.body -> press window Esc -> hides panel!
    act(() => {
      emitResult?.(overflowRes);
    });
    expect(await screen.findByTestId("longtext-modal")).toBeInTheDocument();
    expect(screen.getByTestId("longtext-remember-checkbox")).toBeChecked();

    (document.activeElement as HTMLElement | null)?.blur?.();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(api.hidePanelAndRestoreFocus).toHaveBeenCalledTimes(1);

    // 2. Open again -> click "复制全文并打开空白页" with default-checked remember -> persists policy!
    act(() => {
      emitResult?.(overflowRes);
    });
    await screen.findByTestId("longtext-modal");
    await user.click(screen.getByTestId("confirm-copy-open-base"));
    expect(api.updateTriggerSettings).toHaveBeenCalledWith({
      urlOverflowPolicy: "copy_and_open_base",
    });
    expect(api.executePanelAction).toHaveBeenCalledWith({
      actionId: "google-ai-search",
      overrideText: undefined,
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: true,
    });
  });

  it("opens AskComposePanel around selected text, combines user question + quote on Enter, and supports quick chips & Esc", async () => {
    const user = userEvent.setup();
    let emitResult: ((r: ActionExecutionResult) => void) | null = null;
    const api = makeMockApi({
      onMultimodalResult: vi.fn().mockImplementation(async (cb) => {
        emitResult = cb;
        return () => {};
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(emitResult).not.toBeNull());

    act(() => {
      emitResult?.({
        kind: "open_ask_compose",
        initialTargetActionId: "google-ai-search",
        quotedText: "Rust Ownership & Borrowing",
      });
    });

    const input = await screen.findByTestId("ask-question-input");
    expect(input).toHaveFocus();
    await user.type(input, "用大白话举例解释这个概念{Enter}");

    expect(api.executePanelAction).toHaveBeenCalledWith({
      actionId: "google-ai-search",
      overrideText: "用大白话举例解释这个概念\n\n「Rust Ownership & Borrowing」",
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
      skipAskCompose: true,
    });

    // Re-open and verify window Escape cleanly closes back to caller
    act(() => {
      emitResult?.({
        kind: "open_ask_compose",
        initialTargetActionId: "google-ai-search",
        quotedText: "Sample text",
      });
    });
    await screen.findByTestId("ask-compose-panel");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(api.hidePanelAndRestoreFocus).toHaveBeenCalled();
  });

  it("renders unified v0.2.2 radial wheel identically across all modes with outer auto-fire ring, initialMove support, and unified center copy", async () => {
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

    const slots = [
      { index: 0, dir: "↑", actionId: "google-ai-search", label: "Google AI", subtitle: "udm=50", icon: "sparkles", isOpenPanel: false },
      { index: 1, dir: "↗", actionId: "__ask_google_ai__", label: "补充提问", subtitle: "带选字问 AI", icon: "message", isOpenPanel: false },
      { index: 2, dir: "→", actionId: "obsidian-buerguo", label: "不贰过", subtitle: "beg", icon: "book", isOpenPanel: false },
      { index: 3, dir: "↘", actionId: "obsidian-inbox", label: "收件箱", subtitle: "2A-META", icon: "inbox", isOpenPanel: false },
      { index: 4, dir: "↓", actionId: "dual-ai-compare", label: "双引擎", subtitle: "AI + Px", icon: "columns", isOpenPanel: false },
      { index: 5, dir: "↙", actionId: "google-web-udm14", label: "纯网页", subtitle: "udm=14", icon: "globe", isOpenPanel: false },
      { index: 6, dir: "←", actionId: "snip-pin-slot", label: "吸框贴图", subtitle: "Pin", icon: "scissors", isOpenPanel: false },
      { index: 7, dir: "↖", actionId: "__open_full_panel__", label: "全量面板", subtitle: "搜索全部", icon: "search", isOpenPanel: true },
    ];

    act(() => {
      emitOpen?.({
        mode: "unified",
        slots,
        contextLabel: "选中文本 · 18 字",
        deadzonePx: 26,
        hoverTriggerPx: 128,
        windowSize: 320,
        theme: "light",
      });
    });

    expect(screen.getByTestId("radial-context-label")).toHaveTextContent("选中文本 · 18 字");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("取消");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("松手取消");
    expect(screen.getByTestId("radial-outer-ring")).toBeInTheDocument();
    expect(screen.getByTestId("radial-sector-1")).toHaveTextContent("补充提问");

    act(() => {
      emitMove?.({ dx: 55, dy: -55, sector: 1 });
    });
    expect(screen.getByTestId("radial-sector-1")).toHaveAttribute("data-active", "true");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("松手/出圈发");

    // Verify opening with initialMove (e.g. Middle/Side drag crossing deadzone) immediately highlights sector & shows outer ring
    act(() => {
      emitOpen?.({
        mode: "hold_flick_release",
        slots,
        contextLabel: "选中文本 · 18 字",
        deadzonePx: 26,
        hoverTriggerPx: 128,
        windowSize: 320,
        theme: "light",
        initialMove: { dx: 0, dy: -45, sector: 0 },
      });
    });
    expect(screen.getByTestId("radial-outer-ring")).toBeInTheDocument();
    expect(screen.getByTestId("radial-sector-0")).toHaveAttribute("data-active", "true");
    expect(screen.getByTestId("radial-hub")).toHaveTextContent("松手/出圈发");

    fireEvent.click(screen.getByTestId("radial-sector-1"));
    expect(api.commitRadialSector).toHaveBeenCalledWith(1);

    fireEvent.keyDown(window, { key: "Escape" });
    expect(api.cancelRadialMenu).toHaveBeenCalledTimes(1);
  });
});
