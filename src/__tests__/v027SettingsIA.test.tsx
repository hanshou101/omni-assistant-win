import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { SettingsWindow } from "../components/SettingsWindow";
import {
  DEFAULT_SETTINGS_TAB,
  parseSettingsTab,
  SETTINGS_TABS,
  VALID_SETTINGS_TABS,
} from "../lib/settingsTabs";
import { resolveRootView } from "../main";
import type { TopmostWindowInfo } from "../types/protocol";
import { makeMockApi } from "./mockApi";

describe("v0.2.7 Single Source of Truth Settings Tab Registry", () => {
  afterEach(() => {
    delete window.__OMNI_VIEW__;
    delete window.__OMNI_SETTINGS_TAB__;
    window.history.replaceState({}, "", "/");
  });

  it("defines exact MECE 8 tabs in order with zero duplicate IDs or labels and only one '轮盘' tab", () => {
    expect(VALID_SETTINGS_TABS).toEqual([
      "interaction",
      "radial_actions",
      "tools",
      "search_url",
      "ask_prompts",
      "obsidian",
      "plugins",
      "system",
    ]);
    expect(DEFAULT_SETTINGS_TAB).toBe("interaction");
    expect(SETTINGS_TABS.map((t) => t.label)).toEqual([
      "唤起与面板",
      "轮盘与功能",
      "桌面工具",
      "搜索与网页",
      "补充提问",
      "Obsidian 插件",
      "插件市场",
      "系统与更新",
    ]);

    // Zero duplicates across IDs and labels
    expect(new Set(SETTINGS_TABS.map((t) => t.id)).size).toBe(8);
    expect(new Set(SETTINGS_TABS.map((t) => t.label)).size).toBe(8);

    // "轮盘" must appear in only ONE tab label (`radial_actions`), never duplicated in `interaction`
    const wheelLabelTabs = SETTINGS_TABS.filter((t) => t.label.includes("轮盘"));
    expect(wheelLabelTabs.map((t) => t.id)).toEqual(["radial_actions"]);
  });

  it("parses all 7 tab IDs case-insensitively with trimming and rejects unknown values", () => {
    for (const id of VALID_SETTINGS_TABS) {
      expect(parseSettingsTab(id)).toBe(id);
      expect(parseSettingsTab(`  ${id.toUpperCase()}  `)).toBe(id);
    }
    expect(parseSettingsTab("unknown")).toBeUndefined();
    expect(parseSettingsTab("")).toBeUndefined();
    expect(parseSettingsTab("   ")).toBeUndefined();
    expect(parseSettingsTab(null)).toBeUndefined();
    expect(parseSettingsTab(undefined)).toBeUndefined();
  });

  it("main.tsx resolveRootView honors all 7 unified tab IDs via query param and __OMNI_SETTINGS_TAB__", () => {
    window.__OMNI_VIEW__ = "settings";
    window.__OMNI_SETTINGS_TAB__ = "tools";
    const toolsEl = resolveRootView();
    expect(toolsEl.type).toBe(SettingsWindow);
    expect((toolsEl.props as { initialTab?: string }).initialTab).toBe("tools");

    delete window.__OMNI_SETTINGS_TAB__;
    window.history.replaceState({}, "", "/?view=settings&tab=RADIAL_ACTIONS");
    const radialEl = resolveRootView();
    expect(radialEl.type).toBe(SettingsWindow);
    expect((radialEl.props as { initialTab?: string }).initialTab).toBe("radial_actions");

    window.history.replaceState({}, "", "/?view=settings&tab=nonexistent");
    const invalidEl = resolveRootView();
    expect(invalidEl.type).toBe(SettingsWindow);
    expect((invalidEl.props as { initialTab?: string }).initialTab).toBeUndefined();
  });
});

describe("v0.2.7 MECE 7-Tab Settings IA, Zero Duplication & Interactive Desktop Tools", () => {
  it("renders all 7 sidebar tabs, enforces strict MECE placement, and supports arrow-key tab navigation", async () => {
    const user = userEvent.setup();
    let emitNav: ((tab: string) => void) | null = null;
    const api = makeMockApi({
      onSettingsNavigate: vi.fn().mockImplementation(async (cb) => {
        emitNav = cb;
        return () => {};
      }),
    });

    render(<SettingsWindow api={api} />);
    await waitFor(() => expect(emitNav).not.toBeNull());

    // Verify all 8 tabs render in the sidebar in exact order
    const tabs = screen.getAllByRole("tab");
    expect(tabs).toHaveLength(8);
    expect(tabs.map((el) => el.getAttribute("data-testid"))).toEqual([
      "settings-tab-interaction",
      "settings-tab-radial_actions",
      "settings-tab-tools",
      "settings-tab-search_url",
      "settings-tab-ask_prompts",
      "settings-tab-obsidian",
      "settings-tab-plugins",
      "settings-tab-system",
    ]);

    // TAB 1: interaction ("唤起与面板")
    // Must host mouse triggers + double-tap Ctrl + auto-hide-on-blur + panel layout + presets
    // Must NOT host duplicate radialContextMode selector or misplaced TopMost / OCR controls
    expect(screen.getByTestId("setup-interaction-card")).toBeInTheDocument();
    expect(screen.getByTestId("select-long-right-mode")).toBeInTheDocument();
    expect(screen.getByTestId("select-middle-mode")).toBeInTheDocument();
    expect(screen.getByTestId("select-side-button")).toBeInTheDocument();
    expect(screen.getByTestId("toggle-double-tap-ctrl")).toBeInTheDocument();
    expect(screen.getByTestId("select-panel-layout")).toBeInTheDocument();
    expect(screen.getByTestId("toggle-auto-hide-blur")).toBeInTheDocument();
    expect(screen.queryByTestId("select-radial-context-mode")).not.toBeInTheDocument();
    expect(screen.queryByTestId("settings-topmost-group")).not.toBeInTheDocument();
    expect(screen.queryByTestId("settings-ocr-tools-group")).not.toBeInTheDocument();

    // Toggling moved controls in Tab 1 persists immediately
    await user.click(screen.getByTestId("toggle-double-tap-ctrl"));
    expect(api.updateTriggerSettings).toHaveBeenCalledWith({ doubleTapCtrlEnabled: true });

    await user.click(screen.getByTestId("toggle-auto-hide-blur"));
    expect(api.updateTriggerSettings).toHaveBeenCalledWith({ autoHideOnBlur: false });

    // Keyboard ArrowDown moves from Tab 1 -> Tab 2 ("轮盘与功能")
    const tab1 = screen.getByTestId("settings-tab-interaction");
    tab1.focus();
    fireEvent.keyDown(tab1, { key: "ArrowDown" });
    await screen.findByTestId("settings-radial-actions-page");
    // Unique home of radialContextMode selector
    expect(screen.getByTestId("radial-cfg-context-mode")).toBeInTheDocument();

    // Backend navigation event reaches new `tools` tab
    act(() => {
      emitNav?.("  TOOLS ");
    });
    await screen.findByTestId("settings-tools-page");
    expect(screen.getByTestId("settings-topmost-group")).toBeInTheDocument();
    expect(screen.getByTestId("settings-ocr-tools-group")).toBeInTheDocument();

    // TAB 4: search_url ("搜索与网页") — strictly search/browser/overflow, ZERO OCR controls
    await user.click(screen.getByTestId("settings-tab-search_url"));
    await screen.findByTestId("settings-search-url-page");
    expect(screen.getByTestId("container-choice-tab")).toBeInTheDocument();
    expect(screen.getByTestId("select-url-open-mode")).toBeInTheDocument();
    expect(screen.getByTestId("select-url-browser")).toBeInTheDocument();
    expect(screen.getByTestId("select-url-overflow-policy")).toBeInTheDocument();
    expect(screen.queryByTestId("select-ocr-popup-mode")).not.toBeInTheDocument();
    expect(screen.queryByTestId("toggle-ocr-auto-copy")).not.toBeInTheDocument();
    expect(screen.queryByTestId("settings-topmost-group")).not.toBeInTheDocument();

    // TAB 7: system ("系统与更新") — strictly theme, updates, Windows integration; ZERO trigger/panel blur toggles
    await user.click(screen.getByTestId("settings-tab-system"));
    await screen.findByTestId("settings-system-page");
    expect(screen.getByTestId("theme-btn-dark")).toBeInTheDocument();
    expect(screen.getByTestId("btn-check-update")).toBeInTheDocument();
    expect(screen.getByTestId("toggle-autostart")).toBeInTheDocument();
    expect(screen.queryByTestId("toggle-double-tap-ctrl")).not.toBeInTheDocument();
    expect(screen.queryByTestId("toggle-auto-hide-blur")).not.toBeInTheDocument();
  });

  it("Desktop Tools tab manages TopMost visual settings, lists pinned windows with per-item unpin & unpin-all, and updates OCR settings", async () => {
    const user = userEvent.setup();
    const initialWindows: TopmostWindowInfo[] = [
      {
        hwnd: 101,
        title: "架构笔记 - 记事本",
        exe: "notepad.exe",
        pid: 1001,
        managedByUs: true,
        isMinimized: false,
      },
      {
        hwnd: 202,
        title: "Docs - Google Chrome",
        exe: "chrome.exe",
        pid: 1002,
        managedByUs: true,
        isMinimized: true,
      },
    ];

    const api = makeMockApi(
      {
        setWindowTopmost: vi.fn().mockResolvedValue({
          windows: [initialWindows[1]],
          foregroundIsTopmost: false,
        }),
        unpinAllTopmostWindows: vi.fn().mockResolvedValue(1),
      },
      {
        topmostWindows: initialWindows,
      },
    );

    render(<SettingsWindow api={api} initialTab="tools" />);
    await screen.findByTestId("settings-tools-page");

    // Both pinned windows are rendered in the interactive list
    expect(screen.getByTestId("settings-topmost-list")).toBeInTheDocument();
    expect(screen.getByTestId("settings-topmost-item-101")).toHaveTextContent("[notepad]");
    expect(screen.getByTestId("settings-topmost-item-101")).toHaveTextContent("架构笔记 - 记事本");
    expect(screen.getByTestId("settings-topmost-item-202")).toHaveTextContent("[chrome]");
    expect(screen.getByTestId("settings-topmost-item-202")).toHaveTextContent("已最小化");

    // Single-window unpin updates the list cleanly
    await user.click(screen.getByTestId("settings-topmost-unpin-101"));
    expect(api.setWindowTopmost).toHaveBeenCalledWith(101, false, true);
    await waitFor(() => {
      expect(screen.queryByTestId("settings-topmost-item-101")).not.toBeInTheDocument();
    });
    expect(screen.getByTestId("settings-topmost-item-202")).toBeInTheDocument();

    // Unpin all clears remaining windows and disables bulk button
    await user.click(screen.getByTestId("settings-unpin-all-btn"));
    expect(api.unpinAllTopmostWindows).toHaveBeenCalledWith(true);
    await waitFor(() => {
      expect(screen.queryByTestId("settings-topmost-list")).not.toBeInTheDocument();
    });
    expect(screen.getByTestId("settings-unpin-all-btn")).toBeDisabled();

    // Toggle TopMost HUD/badge and OCR popup mode/auto-copy/reset-size
    await user.click(screen.getByTestId("toggle-topmost-hud"));
    expect(api.updateLocalSettings).toHaveBeenCalledWith(
      expect.objectContaining({ topmostHudEnabled: false }),
    );
    await user.click(screen.getByTestId("toggle-topmost-badge"));
    expect(api.updateLocalSettings).toHaveBeenCalledWith(
      expect.objectContaining({ topmostBadgeEnabled: false }),
    );

    await user.selectOptions(screen.getByTestId("select-ocr-popup-mode"), "classic_panel");
    expect(api.updateLocalSettings).toHaveBeenCalledWith(
      expect.objectContaining({ ocrPopupMode: "classic_panel" }),
    );
    expect(screen.queryByTestId("btn-reset-ocr-popup-size")).not.toBeInTheDocument();

    await user.selectOptions(screen.getByTestId("select-ocr-popup-mode"), "side_popup");
    await user.click(screen.getByTestId("btn-reset-ocr-popup-size"));
    expect(api.updateLocalSettings).toHaveBeenCalledWith(
      expect.objectContaining({ ocrPopupWidth: 468, ocrPopupHeight: 340 }),
    );
  });

  it("Super Panel pinned-windows drawer jumps straight to the Desktop Tools settings tab", async () => {
    const user = userEvent.setup();
    const api = makeMockApi(undefined, {
      topmostWindows: [
        {
          hwnd: 505,
          title: "测试窗口",
          exe: "notepad.exe",
          pid: 55,
          managedByUs: true,
        },
      ],
    });

    render(<App api={api} />);
    const badge = await screen.findByTestId("panel-topmost-badge");
    await user.click(badge);
    await user.click(screen.getByTestId("panel-topmost-settings-btn"));

    // In browser/test preview mode, opens Settings directly on the `tools` tab
    await screen.findByTestId("settings-tools-page");
    expect(screen.getByTestId("settings-tab-tools")).toHaveAttribute("aria-selected", "true");
  });
});
