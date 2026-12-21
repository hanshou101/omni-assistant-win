import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "../App";
import type { OmniBridgeApi } from "../lib/tauriBridge";
import type { ActionExecutionResult, BootstrapState } from "../types/protocol";

function makeMockApi(
  overrides?: Partial<OmniBridgeApi>,
  bootstrapOverrides?: Partial<BootstrapState>,
): OmniBridgeApi {
  const bootstrap: BootstrapState = {
    context: {
      version: "1.0",
      capturedAt: "2026-12-21T05:00:00Z",
      trigger: "long_right_click",
      kind: "text",
      text: "Tauri v2 WebView2 内存优化",
      cursor: { x: 640, y: 360 },
      pixelHex: "#2F81F7",
      targetRect: { x: 100, y: 100, width: 420, height: 180 },
      foregroundApp: {
        exe: "chrome.exe",
        title: "Docs",
        pid: 4242,
        isTerminal: false,
      },
    },
    actionsConfig: {
      version: 1,
      settings: {
        longRightClickMs: 260,
        longRightClickMoveTolerancePx: 8,
        middleClickEnabled: true,
        clipboardHotkey: "Alt+Q",
        clipboardAutoPasteWindowSec: 3,
        urlMaxEncodedChars: 1800,
      },
      actions: [
        {
          id: "google-ai-search",
          name: "Google AI 搜索",
          prefix: "ai",
          icon: "sparkles",
          layer: "L1",
          pinToSuperPanel: true,
          contexts: ["text", "url"],
          kind: "url",
          template: "https://www.google.com/search?udm=50&q={{encoded_text}}",
          longTextFallback: "vlm_or_ai_bubble",
        },
        {
          id: "obsidian-buerguo",
          name: "查《不贰过》",
          prefix: "bg",
          icon: "book",
          layer: "L2",
          pinToSuperPanel: true,
          contexts: ["text", "url", "empty"],
          kind: "obsidian_buerguo",
        },
      ],
    },
    bridgeStatus: {
      connected: true,
      port: 27129,
      vaultName: "DemoVault",
      hasLifeCockpit: true,
      hasBuErGuo: true,
      hasAiConfig: true,
    },
    contextMenuStatus: {
      installed: false,
      installedRoots: [],
      missingRoots: ["Software\\Classes\\*\\shell\\OmniAssistant"],
    },
    settings: {
      theme: "system",
      webviewLowMemoryDelaySecs: 60,
      extraTerminalBlacklist: [],
    },
    homeDir: "C:\\Users\\demo\\AppData\\Local\\OmniAssistant",
    actionsPath: "C:\\Users\\demo\\AppData\\Local\\OmniAssistant\\actions.yaml",
    ...bootstrapOverrides,
  };

  return {
    getBootstrapState: vi.fn().mockResolvedValue(bootstrap),
    executePanelAction: vi.fn().mockResolvedValue({
      kind: "opened_urls",
      urls: ["https://www.google.com/search?udm=50&q=test"],
      message: "已打开 Google AI 搜索",
    } satisfies ActionExecutionResult),
    hidePanelAndRestoreFocus: vi.fn().mockResolvedValue(undefined),
    openExternalUrl: vi.fn().mockResolvedValue(undefined),
    openActionsYaml: vi.fn().mockResolvedValue(undefined),
    probeBridgeHealth: vi.fn().mockResolvedValue(bootstrap.bridgeStatus),
    installContextMenu: vi.fn().mockResolvedValue({
      installed: true,
      installedRoots: ["Software\\Classes\\*\\shell\\OmniAssistant"],
      missingRoots: [],
    }),
    uninstallContextMenu: vi.fn().mockResolvedValue({
      installed: false,
      installedRoots: [],
      missingRoots: ["Software\\Classes\\*\\shell\\OmniAssistant"],
    }),
    updateLocalSettings: vi.fn().mockImplementation(async (s) => s),
    copyToClipboard: vi.fn().mockResolvedValue(undefined),
    onContextUpdated: vi.fn().mockResolvedValue(() => {}),
    onActionsUpdated: vi.fn().mockResolvedValue(() => {}),
    onActionsError: vi.fn().mockResolvedValue(() => {}),
    onBridgeUpdated: vi.fn().mockResolvedValue(() => {}),
    onActionToast: vi.fn().mockResolvedValue(() => {}),
    ...overrides,
  };
}

describe("Super Panel App", () => {
  it("supports keyboard navigation, Enter execution, and Esc focus restore", async () => {
    const user = userEvent.setup();
    const api = makeMockApi();
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("Google AI 搜索")).toBeInTheDocument();
    });
    expect(screen.getByText("#2F81F7")).toBeInTheDocument();

    const input = screen.getByLabelText("搜索动作或输入前缀指令");
    await user.type(input, "{Enter}");
    expect(api.executePanelAction).toHaveBeenCalledWith({
      actionId: "google-ai-search",
      overrideText: undefined,
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
    });

    await user.type(input, "{Escape}");
    expect(api.hidePanelAndRestoreFocus).toHaveBeenCalledTimes(1);
  });

  it("supports prefix instant command `ai <term>`", async () => {
    const user = userEvent.setup();
    const api = makeMockApi();
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("Google AI 搜索")).toBeInTheDocument();
    });

    const input = screen.getByLabelText("搜索动作或输入前缀指令");
    await user.type(input, "ai Rust WH_MOUSE_LL{Enter}");
    expect(api.executePanelAction).toHaveBeenCalledWith({
      actionId: "google-ai-search",
      overrideText: "Rust WH_MOUSE_LL",
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
    });
  });

  it("renders inline BuErGuo empty state with 1-click Google AI udm=50 fallback", async () => {
    const user = userEvent.setup();
    const executePanelAction = vi
      .fn()
      .mockResolvedValueOnce({
        kind: "bu_er_guo_results",
        query: "Windows 权限问题",
        hits: [],
        offline: false,
      } satisfies ActionExecutionResult)
      .mockResolvedValueOnce({
        kind: "opened_urls",
        urls: ["https://www.google.com/search?udm=50&q=Windows"],
        message: "已打开 Google AI 搜索",
      } satisfies ActionExecutionResult);

    const api = makeMockApi({ executePanelAction });
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("查《不贰过》")).toBeInTheDocument();
    });

    await user.click(screen.getByText("查《不贰过》"));
    await waitFor(() => {
      expect(screen.getByTestId("buerguo-panel")).toBeInTheDocument();
    });

    await user.click(screen.getByTestId("buerguo-fallback-udm50"));
    expect(executePanelAction).toHaveBeenLastCalledWith({
      actionId: "google-ai-search",
      overrideText: "Windows 权限问题",
      forceTruncateUrl: undefined,
      copyAndOpenBaseUrl: undefined,
    });
  });

  it("displays explicit LongTextModal instead of silently truncating oversized URLs", async () => {
    const user = userEvent.setup();
    const executePanelAction = vi
      .fn()
      .mockResolvedValueOnce({
        kind: "url_length_exceeded",
        actionId: "google-ai-search",
        actionName: "Google AI 搜索",
        outcome: {
          status: "exceeds_limit",
          encodedLen: 2600,
          limit: 1800,
          rawChars: 400,
          truncatedChars: 200,
          truncatedUrl: "https://www.google.com/search?udm=50&q=short",
          baseUrl: "https://www.google.com/search?udm=50&q=",
          fallback: "vlm_or_ai_bubble",
        },
      } satisfies ActionExecutionResult)
      .mockResolvedValueOnce({
        kind: "opened_urls",
        urls: ["https://www.google.com/search?udm=50&q=short"],
        message: "已按确认截断打开 Google AI 搜索",
      } satisfies ActionExecutionResult);

    const api = makeMockApi({ executePanelAction });
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByText("Google AI 搜索")).toBeInTheDocument();
    });

    await user.click(screen.getByText("Google AI 搜索"));
    await waitFor(() => {
      expect(screen.getByTestId("longtext-modal")).toBeInTheDocument();
    });

    await user.click(screen.getByTestId("confirm-truncate-open"));
    expect(executePanelAction).toHaveBeenLastCalledWith({
      actionId: "google-ai-search",
      overrideText: undefined,
      forceTruncateUrl: true,
      copyAndOpenBaseUrl: undefined,
    });
  });

  it("shows terminal SIGINT guard banner when triggered from a terminal process", async () => {
    const api = makeMockApi(undefined, {
      context: {
        version: "1.0",
        capturedAt: "2026-12-21T05:00:00Z",
        trigger: "long_right_click",
        kind: "empty",
        cursor: { x: 300, y: 200 },
        foregroundApp: {
          exe: "wt.exe",
          title: "Windows Terminal",
          pid: 999,
          isTerminal: true,
        },
        terminalGuarded: true,
        guardReason: "检测到终端窗口 (wt.exe)，已禁用模拟 Ctrl+C 防止发送 SIGINT",
      },
    });
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByTestId("terminal-guard-notice")).toBeInTheDocument();
    });
    expect(screen.getByText(/SIGINT/)).toBeInTheDocument();
  });
});
