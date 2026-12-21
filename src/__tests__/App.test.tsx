import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "../App";
import type { ActionExecutionResult } from "../types/protocol";
import { makeMockApi } from "./mockApi";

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

  it("supports pinning, close button, elevated-AHK 1-click elevation, and SetupUpdatePanel auto-update + plugin sync", async () => {
    const user = userEvent.setup();
    const api = makeMockApi(undefined, {
      ahkDetected: true,
      ahkElevatedAboveSelf: true,
      latestUpdate: {
        currentVersion: "0.1.3",
        latestVersion: "0.1.4",
        hasUpdate: true,
        releaseUrl: "https://github.com/hanshou101/omni-assistant-win/releases/tag/v0.1.4",
        releaseNotes: "notes",
        checkedAt: "2026-12-21T10:00:00Z",
      },
    });
    render(<App api={api} />);

    await waitFor(() => {
      expect(screen.getByTestId("elevated-ahk-notice")).toBeInTheDocument();
      expect(screen.getByTestId("update-banner-notice")).toBeInTheDocument();
    });

    await user.click(screen.getByTestId("panel-pin-btn"));
    expect(api.setPanelPinned).toHaveBeenCalledWith(true);

    // Open categorized Settings view and test Obsidian tab + System/Update tab
    await user.click(screen.getByTestId("status-setup-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("setup-update-panel")).toBeInTheDocument();
    });

    await user.click(screen.getByTestId("settings-tab-obsidian"));
    await waitFor(() => {
      expect(screen.getByDisplayValue("D:\\DemoVault")).toBeInTheDocument();
    });

    await user.type(screen.getByTestId("input-plugin-source"), "D:\\dist\\omni-assistant");
    await user.click(screen.getByTestId("btn-sync-plugin"));
    expect(api.syncObsidianPlugin).toHaveBeenCalledWith({
      vaultPath: "D:\\DemoVault",
      kind: "local_dir",
      location: "D:\\dist\\omni-assistant",
      authToken: undefined,
      autoSyncOnStartup: false,
    });

    await user.click(screen.getByTestId("settings-tab-system"));
    await user.click(screen.getByTestId("btn-check-update"));
    expect(api.checkForUpdate).toHaveBeenCalledTimes(1);

    await user.click(screen.getByTestId("btn-relaunch-admin"));
    expect(api.relaunchAsAdmin).toHaveBeenCalledTimes(1);

    await user.click(screen.getByTestId("settings-back-btn"));
    await user.click(screen.getByTestId("panel-close-btn"));
    expect(api.hidePanelAndRestoreFocus).toHaveBeenCalled();
  });
});
