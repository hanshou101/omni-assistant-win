import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { SettingsWindow } from "../components/SettingsWindow";
import {
  composeAskPayload,
  createQuickPrompt,
  DEFAULT_ASK_QUICK_PROMPTS,
  deleteQuickPrompt,
  moveQuickPrompt,
  resolveInitialAskTarget,
  updateQuickPrompt,
} from "../lib/askPrompts";
import type { ActionExecutionResult, LocalSettings } from "../types/protocol";
import { makeMockApi } from "./mockApi";

describe("v0.2.3 askPrompts pure utilities", () => {
  it("composes payload with default suffix or custom {{text}} placeholder", () => {
    expect(composeAskPayload("通俗解释：", "Borrow Checker")).toBe(
      "通俗解释：\n\n「Borrow Checker」",
    );
    expect(composeAskPayload("请把《{{text}}》翻译成地道英文并给 2 个例句", "终身成长")).toBe(
      "请把《终身成长》翻译成地道英文并给 2 个例句",
    );
    expect(composeAskPayload("", "仅选字")).toBe("仅选字");
  });

  it("supports create, edit, reorder, and delete on any prompt including built-ins", () => {
    let list = [...DEFAULT_ASK_QUICK_PROMPTS];
    list = updateQuickPrompt(list, "explain-plain", "大白话解释", "像给小学生一样解释：");
    expect(list[0].label).toBe("大白话解释");
    expect(list[0].prompt).toBe("像给小学生一样解释：");

    list = createQuickPrompt(list, "架构评审", "指出 3 个最大架构风险：\n{{text}}");
    expect(list.length).toBe(7);
    const addedId = list[6].id;

    list = moveQuickPrompt(list, addedId, "up");
    expect(list[5].id).toBe(addedId);

    list = deleteQuickPrompt(list, "explain-plain");
    expect(list.some((x) => x.id === "explain-plain")).toBe(false);
    expect(list.length).toBe(6);
  });

  it("resolves target engine respecting explicit non-default action, default setting, and last-used memory", () => {
    const opts = [
      { id: "google-ai-search", name: "Google AI", icon: "s", layer: "L1" as const, pinToSuperPanel: true, contexts: ["text" as const], kind: "url" as const },
      { id: "dual-ai-compare", name: "双引擎", icon: "c", layer: "L1" as const, pinToSuperPanel: true, contexts: ["text" as const], kind: "url_multi" as const },
      { id: "perplexity-search", name: "Perplexity", icon: "p", layer: "L1" as const, pinToSuperPanel: true, contexts: ["text" as const], kind: "url" as const },
    ];
    // Remembers last used when opened via generic google-ai-search default
    expect(resolveInitialAskTarget(opts, "google-ai-search", "last_used", "dual-ai-compare")).toBe(
      "dual-ai-compare",
    );
    // Respects explicit user click on Perplexity when urlOpenMode = ask_compose
    expect(resolveInitialAskTarget(opts, "perplexity-search", "last_used", "dual-ai-compare")).toBe(
      "perplexity-search",
    );
    // Respects fixed default target preference
    expect(resolveInitialAskTarget(opts, "google-ai-search", "perplexity-search", "dual-ai-compare")).toBe(
      "perplexity-search",
    );
  });
});

describe("v0.2.3 AskComposePanel in-place quick prompt CRUD & efficiency workflow", () => {
  it("edits a built-in chip, saves current draft as a new chip, layers Esc, supports fill/send modes, Alt+1, manage reorder/delete & reset", async () => {
    const user = userEvent.setup();
    let emitResult: ((r: ActionExecutionResult) => void) | null = null;

    let currentSettings: LocalSettings = {
      theme: "system",
      autoCheckUpdate: true,
      autoInstallUpdate: false,
      enableWebviewLowMemory: false,
      webviewLowMemoryDelaySecs: 60,
      extraTerminalBlacklist: [],
      urlBrowser: "system",
      askQuickPrompts: [...DEFAULT_ASK_QUICK_PROMPTS],
      askChipClickMode: "send",
      askDefaultTarget: "last_used",
    };

    const api = makeMockApi(
      {
        onMultimodalResult: vi.fn().mockImplementation(async (cb) => {
          emitResult = cb;
          return () => {};
        }),
        updateAskPreferences: vi.fn().mockImplementation(async (req) => {
          currentSettings = {
            ...currentSettings,
            ...(req.resetDefaults
              ? { askQuickPrompts: [...DEFAULT_ASK_QUICK_PROMPTS] }
              : req.quickPrompts !== undefined
                ? { askQuickPrompts: req.quickPrompts }
                : {}),
            ...(req.chipClickMode !== undefined ? { askChipClickMode: req.chipClickMode } : {}),
            ...(req.defaultTarget !== undefined ? { askDefaultTarget: req.defaultTarget } : {}),
            ...(req.lastTargetActionId !== undefined
              ? { askLastTargetActionId: req.lastTargetActionId }
              : {}),
          };
          return currentSettings;
        }),
      },
      { settings: currentSettings },
    );

    render(<App api={api} />);
    await waitFor(() => expect(emitResult).not.toBeNull());

    act(() => {
      emitResult?.({
        kind: "open_ask_compose",
        initialTargetActionId: "google-ai-search",
        quotedText: "WebView2 COM STA Deadlock",
      });
    });

    await screen.findByTestId("ask-compose-panel");

    // 1. Directly edit built-in chip "通俗解释" via its inline ✎ button
    await user.click(screen.getByTestId("ask-chip-edit-explain-plain"));
    const labelInput = await screen.findByTestId("ask-editor-label");
    const promptInput = screen.getByTestId("ask-editor-prompt");
    await user.clear(labelInput);
    await user.type(labelInput, "秒懂大白话");
    await user.clear(promptInput);
    await user.type(promptInput, "一句话用大白话讲透：{{{{text}}");
    await user.click(screen.getByTestId("ask-editor-save"));

    expect(await screen.findByTestId("ask-chip-秒懂大白话")).toBeInTheDocument();
    expect(api.updateAskPreferences).toHaveBeenCalledWith(
      expect.objectContaining({
        quickPrompts: expect.arrayContaining([
          expect.objectContaining({
            id: "explain-plain",
            label: "秒懂大白话",
            prompt: "一句话用大白话讲透：{{text}}",
          }),
        ]),
      }),
    );

    // 2. Layered Esc: open editor -> press Esc -> closes ONLY editor, does NOT hide panel!
    const questionInput = screen.getByTestId("ask-question-input");
    await user.type(questionInput, "列出3个关键排查命令");
    expect(screen.getByTestId("ask-add-prompt-btn")).toHaveTextContent("+ 存当前输入");
    await user.click(screen.getByTestId("ask-add-prompt-btn"));
    expect(screen.getByTestId("ask-inline-editor")).toBeInTheDocument();
    expect(screen.getByTestId("ask-editor-prompt")).toHaveValue("列出3个关键排查命令");

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByTestId("ask-inline-editor")).not.toBeInTheDocument(),
    );
    expect(screen.getByTestId("ask-compose-panel")).toBeInTheDocument();
    expect(api.hidePanelAndRestoreFocus).not.toHaveBeenCalled();

    // 3. Save current input as new custom quick prompt
    await user.click(screen.getByTestId("ask-add-prompt-btn"));
    await user.click(screen.getByTestId("ask-editor-save"));
    await waitFor(() => expect(currentSettings.askQuickPrompts?.length).toBe(7));

    // 4. Switch to "点即填入" mode -> clicking 1st chip fills textarea without sending!
    await user.click(screen.getByTestId("ask-mode-fill"));
    await user.click(screen.getByTestId("ask-chip-秒懂大白话"));
    expect(screen.getByTestId("ask-question-input")).toHaveValue("一句话用大白话讲透：{{text}}");
    expect(api.executePanelAction).not.toHaveBeenCalled();

    // 5. Alt+Shift+1 in "fill" mode inverts -> instant-sends 1st chip with {{text}} interpolation!
    fireEvent.keyDown(window, { key: "1", altKey: true, shiftKey: true });
    await waitFor(() =>
      expect(api.executePanelAction).toHaveBeenCalledWith(
        expect.objectContaining({
          actionId: "google-ai-search",
          overrideText: "一句话用大白话讲透：WebView2 COM STA Deadlock",
          skipAskCompose: true,
        }),
      ),
    );

    // 6. Re-open and verify inline Manage mode: reorder, delete built-in, and 2-step Reset Defaults
    act(() => {
      emitResult?.({
        kind: "open_ask_compose",
        initialTargetActionId: "google-ai-search",
        quotedText: "Sample",
      });
    });
    await screen.findByTestId("ask-compose-panel");
    await user.click(screen.getByTestId("ask-manage-toggle"));
    await screen.findByTestId("ask-manage-panel");

    await user.click(screen.getByTestId("ask-move-down-explain-plain"));
    expect(currentSettings.askQuickPrompts?.[1]?.id).toBe("explain-plain");

    await user.click(screen.getByTestId("ask-manage-del-explain-plain"));
    expect(currentSettings.askQuickPrompts?.some((x) => x.id === "explain-plain")).toBe(false);

    // 2-step reset confirm
    await user.click(screen.getByTestId("ask-reset-defaults-btn"));
    expect(screen.getByTestId("ask-reset-defaults-btn")).toHaveTextContent("再次点击确认恢复默认 6 项");
    await user.click(screen.getByTestId("ask-reset-defaults-btn"));
    expect(api.updateAskPreferences).toHaveBeenLastCalledWith({ resetDefaults: true });
  });
});

describe("v0.2.3 Standalone SettingsWindow 💬 补充提问 tab & cross-window navigation", () => {
  it("navigates to ask_prompts tab via event, adds/edits/deletes prompts, and updates click mode", async () => {
    const user = userEvent.setup();
    let emitNav: ((tab: string) => void) | null = null;
    let currentSettings: LocalSettings = {
      theme: "light",
      autoCheckUpdate: true,
      autoInstallUpdate: false,
      enableWebviewLowMemory: false,
      webviewLowMemoryDelaySecs: 60,
      extraTerminalBlacklist: [],
      urlBrowser: "system",
      askQuickPrompts: [...DEFAULT_ASK_QUICK_PROMPTS],
      askChipClickMode: "send",
      askDefaultTarget: "last_used",
    };

    const api = makeMockApi(
      {
        onSettingsNavigate: vi.fn().mockImplementation(async (cb) => {
          emitNav = cb;
          return () => {};
        }),
        updateAskPreferences: vi.fn().mockImplementation(async (req) => {
          currentSettings = {
            ...currentSettings,
            ...(req.resetDefaults
              ? { askQuickPrompts: [...DEFAULT_ASK_QUICK_PROMPTS] }
              : req.quickPrompts !== undefined
                ? { askQuickPrompts: req.quickPrompts }
                : {}),
            ...(req.chipClickMode !== undefined ? { askChipClickMode: req.chipClickMode } : {}),
            ...(req.defaultTarget !== undefined ? { askDefaultTarget: req.defaultTarget } : {}),
          };
          return currentSettings;
        }),
      },
      { settings: currentSettings },
    );

    render(<SettingsWindow api={api} />);
    await waitFor(() => expect(emitNav).not.toBeNull());

    act(() => {
      emitNav?.("ask_prompts");
    });

    await screen.findByTestId("settings-ask-prompts-page");
    expect(screen.getByTestId("settings-ask-row-explain-plain")).toBeInTheDocument();

    await user.click(screen.getByTestId("settings-ask-mode-fill"));
    expect(api.updateAskPreferences).toHaveBeenCalledWith({ chipClickMode: "fill" });

    // Add a new template in Settings
    await user.click(screen.getByTestId("settings-ask-add-btn"));
    await user.type(screen.getByTestId("settings-ask-editor-label"), "代码找 Bug");
    await user.type(
      screen.getByTestId("settings-ask-editor-prompt"),
      "请逐行审查潜在并发与空指针隐患：\n{{{{text}}",
    );
    await user.click(screen.getByTestId("settings-ask-editor-save"));

    await waitFor(() => expect(currentSettings.askQuickPrompts?.length).toBe(7));
    expect(screen.getByText("代码找 Bug")).toBeInTheDocument();

    // Delete built-in "critical-review"
    await user.click(screen.getByTestId("settings-ask-del-critical-review"));
    await waitFor(() =>
      expect(screen.queryByTestId("settings-ask-row-critical-review")).not.toBeInTheDocument(),
    );
  });
});
