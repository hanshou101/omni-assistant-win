import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AskComposePanel } from "../components/AskComposePanel";
import { QuickPopupBar } from "../components/QuickPopupBar";
import { SettingsWindow } from "../components/SettingsWindow";
import { ToolResultPopup } from "../components/ToolResultPopup";
import { DEFAULT_ASK_QUICK_PROMPTS } from "../lib/askPrompts";
import type { QuickPopupStatePayload, ToolResultPayload } from "../types/protocol";
import { makeMockApi } from "./mockApi";

describe("v0.2.5 Quick Search Popup & OCR/QR Side Tool Popup", () => {
  it("SettingsWindow defaults to browser tab container and toggles quick popup + OCR side popup cleanly", async () => {
    const api = makeMockApi();
    render(<SettingsWindow api={api} initialTab="search_url" />);

    const tabChoice = await screen.findByTestId("container-choice-tab");
    const popupChoice = screen.getByTestId("container-choice-popup");
    expect(tabChoice).toHaveAttribute("aria-checked", "true");
    expect(popupChoice).toHaveAttribute("aria-checked", "false");
    expect(screen.queryByTestId("select-quick-popup-engine")).not.toBeInTheDocument();

    // Switch to Quick Popup mode -> reveals engine selector and size presets
    fireEvent.click(popupChoice);
    await waitFor(() => {
      expect(api.updateLocalSettings).toHaveBeenCalledWith(
        expect.objectContaining({ urlOpenContainer: "popup" }),
      );
    });

    const engineSel = await screen.findByTestId("select-quick-popup-engine");
    expect(engineSel).toHaveValue("browser_app");
    fireEvent.change(engineSel, { target: { value: "webview" } });
    await waitFor(() => {
      expect(api.updateLocalSettings).toHaveBeenCalledWith(
        expect.objectContaining({ quickPopupEngine: "webview" }),
      );
    });

    // Resize preset persists
    fireEvent.click(screen.getByTestId("btn-popup-size-680x720"));
    await waitFor(() => {
      expect(api.updateLocalSettings).toHaveBeenCalledWith(
        expect.objectContaining({ quickPopupWidth: 680, quickPopupHeight: 720 }),
      );
    });

    // OCR settings moved cleanly out of search_url into the Desktop Tools tab
    expect(screen.queryByTestId("select-ocr-popup-mode")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("settings-tab-tools"));
    await screen.findByTestId("settings-tools-page");

    // OCR side popup mode & auto-copy toggle
    const ocrModeSel = screen.getByTestId("select-ocr-popup-mode");
    expect(ocrModeSel).toHaveValue("side_popup");
    fireEvent.click(screen.getByTestId("toggle-ocr-auto-copy"));
    await waitFor(() => {
      expect(api.updateLocalSettings).toHaveBeenCalledWith(
        expect.objectContaining({ ocrAutoCopy: true }),
      );
    });
  });

  it("QuickPopupBar supports Pin, Copy URL, Promote to Browser, Multi-Engine Tabs, WebView nav, and Esc close", async () => {
    const api = makeMockApi();
    const dualState: QuickPopupStatePayload = {
      visible: true,
      engine: "webview",
      actionId: "dual-ai-compare",
      actionName: "双引擎对比",
      tabs: [
        { title: "Google AI", url: "https://www.google.com/search?udm=50&q=tauri" },
        { title: "Perplexity", url: "https://www.perplexity.ai/search?q=tauri" },
      ],
      activeIndex: 0,
      pinned: false,
      tiled: false,
      currentUrl: "https://www.google.com/search?udm=50&q=tauri",
    };

    render(<QuickPopupBar api={api} initialState={dualState} />);

    // Webview nav buttons visible
    fireEvent.click(screen.getByTestId("qpb-nav-back"));
    expect(api.quickPopupNavigate).toHaveBeenCalledWith("back");

    // Multi-engine tab switch
    fireEvent.click(screen.getByTestId("qpb-tab-1"));
    expect(api.quickPopupSelectTab).toHaveBeenCalledWith(1);

    // Pin toggle
    fireEvent.click(screen.getByTestId("qpb-pin-btn"));
    await waitFor(() => expect(api.quickPopupSetPinned).toHaveBeenCalledWith(true));

    // Copy URL flash
    fireEvent.click(screen.getByTestId("qpb-copy-url-btn"));
    await waitFor(() => expect(api.quickPopupCopyUrl).toHaveBeenCalled());

    // Promote all tabs to main browser
    fireEvent.click(screen.getByTestId("qpb-promote-btn"));
    await waitFor(() => expect(api.quickPopupPromoteToBrowser).toHaveBeenCalledWith(undefined, true));

    // Esc closes popup
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(api.quickPopupClose).toHaveBeenCalled());
  });

  it("ToolResultPopup renders compact OCR result beside selection with auto-copy badge, editing, handoffs, pin, and Esc", async () => {
    const api = makeMockApi();
    const ocrPayload: ToolResultPayload = {
      kind: "ocr",
      autoCopied: true,
      anchorRect: { x: 200, y: 200, width: 320, height: 120 },
      pinned: false,
      result: {
        text: "离线 OCR 选区旁秒出",
        rawText: "离 线 OCR 选 区 旁 秒 出",
        language: "zh-Hans-CN",
        lines: [{ text: "离线 OCR 选区旁秒出", rawText: "离 线 OCR 选 区 旁 秒 出", words: [] }],
        elapsedMs: 24,
        sourceLabel: "屏幕框选截图",
        imageWidth: 320,
        imageHeight: 120,
      },
    };

    render(<ToolResultPopup api={api} initialPayload={ocrPayload} />);

    expect(screen.getByTestId("ocr-autocopy-badge")).toHaveTextContent("已自动复制");
    const textarea = screen.getByTestId("tool-ocr-textarea") as HTMLTextAreaElement;
    expect(textarea.value).toBe("离线 OCR 选区旁秒出");

    // Toggle raw output
    fireEvent.click(screen.getByTestId("tool-ocr-raw-toggle"));
    expect(textarea.value).toBe("离 线 OCR 选 区 旁 秒 出");
    fireEvent.click(screen.getByTestId("tool-ocr-raw-toggle"));

    // Edit text and trigger Google AI handoff
    fireEvent.change(textarea, { target: { value: "编辑后的 OCR 关键词" } });
    fireEvent.click(screen.getByTestId("tool-ocr-google-btn"));
    await waitFor(() => {
      expect(api.toolResultHandoffAction).toHaveBeenCalledWith(
        expect.objectContaining({
          action: "google_ai",
          text: "编辑后的 OCR 关键词",
        }),
      );
    });

    // Copy button & Pin toggle
    fireEvent.click(screen.getByTestId("tool-ocr-copy-btn"));
    await waitFor(() => expect(api.copyToClipboard).toHaveBeenCalledWith("编辑后的 OCR 关键词"));

    fireEvent.click(screen.getByTestId("tool-popup-pin-btn"));
    await waitFor(() => expect(api.setToolResultPinned).toHaveBeenCalledWith(true));

    // Esc dismisses
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(api.closeToolResultPopup).toHaveBeenCalled());
  });

  it("ToolResultPopup reuses the same compact side popup cleanly for QR scan results", async () => {
    const api = makeMockApi();
    const qrPayload: ToolResultPayload = {
      kind: "qr",
      anchorRect: { x: 400, y: 300, width: 180, height: 180 },
      pinned: false,
      result: {
        codes: [
          {
            content: "https://example.com/omni-demo",
            isUrl: true,
            version: 2,
            eccLevel: 1,
            bounds: [
              { x: 0, y: 0 },
              { x: 100, y: 0 },
              { x: 100, y: 100 },
              { x: 0, y: 100 },
            ],
          },
        ],
        elapsedMs: 6,
        sourceLabel: "屏幕框选截图",
        imageWidth: 180,
        imageHeight: 180,
      },
    };

    render(<ToolResultPopup api={api} initialPayload={qrPayload} />);
    expect(screen.getByTestId("tool-qr-card-0")).toHaveTextContent("https://example.com/omni-demo");
    fireEvent.click(screen.getByTestId("tool-qr-open-0"));
    await waitFor(() => {
      expect(api.toolResultHandoffAction).toHaveBeenCalledWith(
        expect.objectContaining({
          action: "open_url",
          text: "https://example.com/omni-demo",
        }),
      );
    });
  });

  it("AskComposePanel supports one-shot container toggle between tab and quick popup", () => {
    const onSubmit = vi.fn();
    render(
      <AskComposePanel
        quotedText="Rust async runtime"
        actions={[
          {
            id: "google-ai-search",
            name: "Google AI 搜索",
            icon: "sparkles",
            layer: "L1",
            pinToSuperPanel: true,
            contexts: ["text"],
            kind: "url",
            template: "https://www.google.com/search?udm=50&q={{encoded_text}}",
          },
        ]}
        urlMaxEncodedChars={1800}
        urlOverflowPolicy="ask"
        quickPrompts={DEFAULT_ASK_QUICK_PROMPTS}
        chipClickMode="send"
        defaultTarget="last_used"
        defaultOpenContainer="tab"
        onUpdateAskPreferences={vi.fn()}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />,
    );

    const toggle = screen.getByTestId("ask-container-toggle");
    expect(toggle).toHaveTextContent("标签页打开");
    fireEvent.click(toggle);
    expect(toggle).toHaveTextContent("小弹窗打开");

    fireEvent.click(screen.getByTestId("ask-submit-btn"));
    expect(onSubmit).toHaveBeenCalledWith(
      "google-ai-search",
      "Rust async runtime",
      "popup",
    );
  });

  it("Settings Radial & Actions tab edits per-scene 8-direction slots and action catalog", async () => {
    const api = makeMockApi();
    render(<SettingsWindow api={api} initialTab="radial_actions" />);

    await screen.findByTestId("catalog-row-obsidian-inbox");
    // Unselected (empty) default puts Google AI at slot 0 (↑) and 更多 at slot 7 (↖)
    expect(screen.getByTestId("compass-cell-0")).toHaveTextContent("Google AI");
    expect(screen.getByTestId("compass-cell-7")).toHaveTextContent("更多");

    // Reassign slot 1 (↗) in empty profile
    fireEvent.change(screen.getByTestId("radial-slot-select-1"), {
      target: { value: "obsidian-inbox" },
    });
    await waitFor(() => {
      expect(api.updateRadialSlots).toHaveBeenCalledWith(
        expect.objectContaining({
          profile: "empty",
          slots: expect.arrayContaining([
            "google-ai-search",
            "obsidian-inbox",
            "__open_full_panel__",
          ]),
        }),
      );
    });

    // Reset profile back to defaults
    fireEvent.click(screen.getByTestId("radial-reset-profile-btn"));
    await waitFor(() => {
      expect(api.updateRadialSlots).toHaveBeenCalledWith({
        profile: "empty",
        slots: null,
      });
    });

    // Toggle scene membership of an action in catalog
    fireEvent.click(screen.getByTestId("catalog-scene-google-ai-search-empty"));
    await waitFor(() => {
      expect(api.updateActionsCatalog).toHaveBeenCalled();
    });
  });
});
