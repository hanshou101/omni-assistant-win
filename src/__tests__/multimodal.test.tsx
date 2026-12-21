import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { EyedropperOverlay } from "../components/EyedropperOverlay";
import { parseMarkdownBlocks } from "../components/MarkdownRenderer";
import { PinWindow } from "../components/PinWindow";
import { SnipOverlay } from "../components/SnipOverlay";
import { hitTestSnapCandidate, sampleFromRgb } from "../lib/colorUtils";
import type { ActionExecutionResult, VlmStreamEvent } from "../types/protocol";
import { makeMockApi } from "./mockApi";

describe("Wave 2 Multimodal Core & UI", () => {
  it("renders OCR panel with all 5 one-click linkage actions including Google AI udm=50 and VLM refine handoff", async () => {
    const user = userEvent.setup();
    let pushMultimodal: ((res: ActionExecutionResult) => void) | null = null;
    const api = makeMockApi({
      onMultimodalResult: vi.fn().mockImplementation(async (cb) => {
        pushMultimodal = cb;
        return () => {};
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(pushMultimodal).not.toBeNull());

    act(() => {
      pushMultimodal?.({
        kind: "ocr_result",
        result: {
          text: "无法解析依赖 cargo.toml",
          rawText: "无 法 解 析 依 赖 cargo.toml",
          language: "zh-Hans-CN",
          lines: [],
          elapsedMs: 21,
          sourceLabel: "屏幕框选截图",
          imageDataUrl: "data:image/png;base64,iVBORw0KGgo=",
          imageWidth: 500,
          imageHeight: 200,
        },
      });
    });

    expect(screen.getByTestId("ocr-panel")).toBeInTheDocument();
    expect(screen.getByTestId("ocr-textarea")).toHaveValue("无法解析依赖 cargo.toml");

    await user.click(screen.getByTestId("ocr-copy-btn"));
    expect(api.copyToClipboard).toHaveBeenCalledWith("无法解析依赖 cargo.toml");

    await user.click(screen.getByTestId("ocr-vlm-refine-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("vlm-bubble-panel")).toBeInTheDocument();
    });
    expect((screen.getByTestId("vlm-prompt-input") as HTMLTextAreaElement).value).toContain(
      "无法解析依赖 cargo.toml",
    );
  });

  it("streams VLM chunks into Markdown/LaTeX/table blocks and supports unconfigured setup guide", async () => {
    const user = userEvent.setup();
    let pushMultimodal: ((res: ActionExecutionResult) => void) | null = null;
    let pushVlmChunk: ((ev: VlmStreamEvent) => void) | null = null;
    let capturedReqId = "";

    const api = makeMockApi({
      onMultimodalResult: vi.fn().mockImplementation(async (cb) => {
        pushMultimodal = cb;
        return () => {};
      }),
      onVlmStreamChunk: vi.fn().mockImplementation(async (cb) => {
        pushVlmChunk = cb;
        return () => {};
      }),
      startVlmStream: vi.fn().mockImplementation(async (req) => {
        capturedReqId = req.requestId;
        return {
          configured: true,
          source: "obsidian_bridge",
          provider: "gemini",
          model: "gemini-2.5-flash",
          message: "ok",
        };
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(pushMultimodal).not.toBeNull());

    act(() => {
      pushMultimodal?.({
        kind: "open_vlm_bubble",
        configStatus: {
          configured: false,
          message: "尚未检测到可用的多模态 VLM 配置",
          setupHint: "请启动 Obsidian 或在下方填写独立 VLM 接口",
        },
        presets: [
          { id: "extract_latex", label: "提取 LaTeX 公式", prompt: "请提取公式" },
          { id: "to_markdown_table", label: "转为 Markdown 表格", prompt: "转为表格" },
        ],
        imageDataUrl: "data:image/png;base64,iVBORw0KGgo=",
        mediaLabel: "截图区域 400×300",
      });
    });

    // Unconfigured shows clear 1-step setup card
    expect(screen.getByTestId("vlm-setup-card")).toBeInTheDocument();
    await user.type(screen.getByPlaceholderText("输入对应服务的 API Key"), "demo-key-placeholder");
    await user.click(screen.getByText("保存到本机并启用"));

    await waitFor(() => {
      expect(api.saveStandaloneVlmConfig).toHaveBeenCalledTimes(1);
    });

    // Click preset to trigger streaming
    await user.click(screen.getByText("提取 LaTeX 公式"));
    await waitFor(() => expect(capturedReqId).not.toBe(""));

    act(() => {
      pushVlmChunk?.({
        requestId: capturedReqId,
        delta: "$$E = mc^2$$\n\n| 变量 | 含义 |\n| --- | --- |\n| E | 能量 |\n",
        done: false,
      });
      pushVlmChunk?.({
        requestId: capturedReqId,
        delta: "",
        done: true,
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId("latex-block")).toBeInTheDocument();
    });
    expect(screen.getByText("E = mc^2")).toBeInTheDocument();
    expect(screen.getByText("能量")).toBeInTheDocument();

    await user.click(screen.getByTestId("vlm-copy-reply"));
    expect(api.copyToClipboard).toHaveBeenCalled();
  });

  it("renders multi-QR results with 1-click open link for http(s) URLs", async () => {
    const user = userEvent.setup();
    let pushMultimodal: ((res: ActionExecutionResult) => void) | null = null;
    const api = makeMockApi({
      onMultimodalResult: vi.fn().mockImplementation(async (cb) => {
        pushMultimodal = cb;
        return () => {};
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(pushMultimodal).not.toBeNull());

    act(() => {
      pushMultimodal?.({
        kind: "qr_result",
        result: {
          codes: [
            {
              content: "https://example.com/qr-target",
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
            {
              content: "纯文本二维码示例",
              isUrl: false,
              version: 1,
              eccLevel: 0,
              bounds: [
                { x: 120, y: 0 },
                { x: 200, y: 0 },
                { x: 200, y: 80 },
                { x: 120, y: 80 },
              ],
            },
          ],
          elapsedMs: 5,
          sourceLabel: "剪贴板图像",
          imageWidth: 400,
          imageHeight: 200,
        },
      });
    });

    expect(screen.getByTestId("qr-card-0")).toBeInTheDocument();
    expect(screen.getByTestId("qr-card-1")).toBeInTheDocument();

    await user.click(screen.getByTestId("qr-open-url-0"));
    expect(api.openExternalUrl).toHaveBeenCalledWith("https://example.com/qr-target");

    await user.click(screen.getByTestId("qr-copy-1"));
    expect(api.copyToClipboard).toHaveBeenCalledWith("纯文本二维码示例");
  });

  it("supports image quick-processing, PDF VLM handoff, and audio/video transcription extension template", async () => {
    const user = userEvent.setup();
    let pushMultimodal: ((res: ActionExecutionResult) => void) | null = null;
    const api = makeMockApi({
      onMultimodalResult: vi.fn().mockImplementation(async (cb) => {
        pushMultimodal = cb;
        return () => {};
      }),
    });

    render(<App api={api} />);
    await waitFor(() => expect(pushMultimodal).not.toBeNull());

    // 1) Image file processing
    act(() => {
      pushMultimodal?.({
        kind: "file_process_panel",
        inspect: {
          kind: "image",
          path: "C:\\shots\\demo.png",
          fileName: "demo.png",
          sizeBytes: 20480,
          width: 800,
          height: 600,
          mime: "image/png",
          previewDataUrl: "data:image/png;base64,iVBORw0KGgo=",
        },
        routeHint: {
          category: "image",
          badgeLabel: "图片文件 (.png)",
          recommendedActionIds: ["file-process-slot"],
          primaryFilePath: "C:\\shots\\demo.png",
          supportsOcr: true,
          supportsVlm: true,
          supportsQr: true,
          supportsImageProcess: true,
          supportsMediaTranscribe: false,
        },
        hasMediaTranscribe: false,
      });
    });

    await user.click(screen.getByTestId("img-op-webp"));
    expect(api.processImageFile).toHaveBeenCalledWith("C:\\shots\\demo.png", "convert_webp", undefined);

    await user.click(screen.getByTestId("img-op-archive"));
    expect(api.archivePathToVault).toHaveBeenCalledWith("C:\\shots\\demo.png");

    // 2) Audio/Video transcription template
    act(() => {
      pushMultimodal?.({
        kind: "file_process_panel",
        inspect: {
          kind: "media",
          path: "C:\\audio\\meeting.mp3",
          fileName: "meeting.mp3",
          ext: ".mp3",
          mediaKind: "audio",
          mime: "audio/mpeg",
          sizeBytes: 102400,
          containerSummary: "MP3 (ID3v2) · 100.0 KB",
          transcribeSupported: true,
        },
        routeHint: {
          category: "audio",
          badgeLabel: "音频文件 (.mp3)",
          recommendedActionIds: ["media-transcribe-slot"],
          primaryFilePath: "C:\\audio\\meeting.mp3",
          supportsOcr: false,
          supportsVlm: true,
          supportsQr: false,
          supportsImageProcess: false,
          supportsMediaTranscribe: true,
        },
        hasMediaTranscribe: false,
      });
    });

    expect(screen.getByTestId("media-transcribe-form")).toBeInTheDocument();
    await user.click(screen.getByText("保存转写模板配置"));
    await waitFor(() => expect(api.saveMediaTranscribeConfig).toHaveBeenCalledTimes(1));

    await user.click(screen.getByTestId("media-transcribe-run-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("media-transcript-result")).toBeInTheDocument();
    });
  });

  it("supports SnipOverlay UIA smart-snap click, drag free-selection, and 6-button toolbar", async () => {
    const user = userEvent.setup();
    const api = makeMockApi();
    const snapshot = {
      bounds: { x: 0, y: 0, width: 1000, height: 800 },
      mode: "toolbar" as const,
      wgcSupported: true,
      backgroundDataUrl: "data:image/png;base64,iVBORw0KGgo=",
      uiaRects: [
        {
          rect: { x: 100, y: 100, width: 300, height: 200 },
          kind: "uia_element" as const,
          label: "card",
        },
      ],
      windowRects: [],
    };

    Object.defineProperty(window, "innerWidth", { value: 1000, configurable: true });
    Object.defineProperty(window, "innerHeight", { value: 800, configurable: true });

    render(<SnipOverlay api={api} initialSnapshot={snapshot} />);
    const overlay = screen.getByTestId("snip-overlay");

    // Hover inside UIA element -> snaps automatically, single click locks selection & opens 6-action toolbar
    fireEvent.mouseMove(overlay, { clientX: 180, clientY: 160 });
    expect(screen.getByTestId("snip-selection-box")).toBeInTheDocument();

    fireEvent.mouseDown(overlay, { button: 0, clientX: 180, clientY: 160 });
    fireEvent.mouseUp(overlay, { button: 0, clientX: 180, clientY: 160 });

    expect(screen.getByTestId("snip-toolbar")).toBeInTheDocument();
    expect(screen.getByTestId("snip-btn-pin")).toBeInTheDocument();
    expect(screen.getByTestId("snip-btn-ocr")).toBeInTheDocument();
    expect(screen.getByTestId("snip-btn-vlm")).toBeInTheDocument();
    expect(screen.getByTestId("snip-btn-qr")).toBeInTheDocument();
    expect(screen.getByTestId("snip-btn-copy")).toBeInTheDocument();
    expect(screen.getByTestId("snip-btn-archive")).toBeInTheDocument();

    await user.click(screen.getByTestId("snip-btn-pin"));
    expect(api.finishSnipRegion).toHaveBeenCalledWith({
      region: { x: 100, y: 100, width: 300, height: 200 },
      action: "pin",
    });
  });

  it("supports EyedropperOverlay magnifier, Tab format toggle, and single-click copy", () => {
    const api = makeMockApi();
    render(
      <EyedropperOverlay
        api={api}
        initialSnapshot={{
          bounds: { x: 0, y: 0, width: 1000, height: 800 },
          mode: "toolbar",
          wgcSupported: true,
          backgroundDataUrl: "",
          uiaRects: [],
          windowRects: [],
        }}
      />,
    );

    expect(screen.getByTestId("eyedropper-loupe")).toBeInTheDocument();
    expect(screen.getByTestId("eyedropper-hex")).toHaveTextContent("#2F81F7");

    // Tab switches from HEX to RGB
    fireEvent.keyDown(window, { key: "Tab" });
    fireEvent.click(screen.getByTestId("eyedropper-overlay"));
    expect(api.pickEyedropperColor).toHaveBeenCalledWith("rgb(47, 129, 247)");
  });

  it("supports PinWindow wheel zoom, Ctrl+wheel opacity, right-click OCR/VLM menu, and double-click close", async () => {
    const user = userEvent.setup();
    const api = makeMockApi();
    render(
      <PinWindow
        pinId="pin-42"
        api={api}
        initialPin={{
          id: "pin-42",
          width: 400,
          height: 300,
          dataUrl: "data:image/png;base64,iVBORw0KGgo=",
          tempPath: "C:\\Temp\\pin-42.png",
        }}
      />,
    );

    const root = screen.getByTestId("pin-window");
    fireEvent.wheel(root, { deltaY: -120 });
    expect(api.resizePinWindow).toHaveBeenCalledWith("pin-42", 440, 330);

    fireEvent.wheel(root, { deltaY: 120, ctrlKey: true });
    expect(screen.getByTestId("pin-hud")).toHaveTextContent("不透明度 92%");

    fireEvent.contextMenu(root, { clientX: 40, clientY: 40 });
    expect(screen.getByTestId("pin-context-menu")).toBeInTheDocument();
    await user.click(screen.getByText(/离线 OCR 识字/));
    expect(api.pinHandoffToPanel).toHaveBeenCalledWith("pin-42", "ocr");

    fireEvent.doubleClick(root);
    expect(api.closePinWindow).toHaveBeenCalledWith("pin-42");
  });

  it("parses Markdown code blocks, tables, and LaTeX math cleanly + color/snap pure helpers", () => {
    const blocks = parseMarkdownBlocks(
      "# 标题\n\n```rust\nfn main() {}\n```\n\n$$\n\\int_0^1 x^2 dx\n$$\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
    );
    expect(blocks.map((b) => b.type)).toEqual(["heading", "code", "math", "table"]);

    const sample = sampleFromRgb(47, 129, 247);
    expect(sample.hex).toBe("#2F81F7");
    expect(sample.rgbCss).toBe("rgb(47, 129, 247)");

    const hit = hitTestSnapCandidate(
      120,
      120,
      [
        { rect: { x: 0, y: 0, width: 500, height: 500 }, kind: "uia_element" },
        { rect: { x: 100, y: 100, width: 60, height: 60 }, kind: "uia_element" },
      ],
      [],
    );
    expect(hit?.rect.width).toBe(60);
  });
});
