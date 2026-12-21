import { describe, expect, it } from "vitest";
import { buildActionFunnel, detectPrefixDispatch } from "../lib/funnel";
import { fuzzyScore, toPinyinInitials } from "../lib/pinyin";
import type { ActionsConfig } from "../types/protocol";

const SAMPLE_CONFIG: ActionsConfig = {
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
      description: "直开 udm=50",
      prefix: "ai",
      icon: "sparkles",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["text", "url"],
      kind: "url",
      template: "https://www.google.com/search?udm=50&q={{encoded_text}}",
    },
    {
      id: "perplexity-search",
      name: "Perplexity 检索",
      prefix: "pp",
      icon: "search",
      layer: "L1",
      pinToSuperPanel: false,
      contexts: ["text", "url"],
      kind: "url",
      template: "https://www.perplexity.ai/search?q={{encoded_text}}",
    },
    {
      id: "obsidian-buerguo",
      name: "查《不贰过》",
      prefix: "beg",
      aliases: ["bg"],
      icon: "book",
      layer: "L2",
      pinToSuperPanel: true,
      contexts: ["text", "url", "empty"],
      kind: "obsidian_buerguo",
    },
    {
      id: "win-copy-path",
      name: "复制选中文件完整路径",
      prefix: "path",
      icon: "copy",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["files"],
      kind: "win_system",
      systemAction: "copy_file_paths",
    },
    {
      id: "ocr-local-slot",
      name: "离线 OCR 提取文字",
      prefix: "ocr",
      icon: "scan",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["image", "files", "empty"],
      kind: "ocr_local",
    },
    {
      id: "media-transcribe-slot",
      name: "音视频转写与多模态扩展槽",
      prefix: "tr",
      icon: "waveform",
      layer: "L1",
      pinToSuperPanel: false,
      contexts: ["files", "audio", "video"],
      kind: "file_process",
      extensionSlot: "multimodal.media_transcribe",
    },
  ],
};

describe("pinyin & fuzzy search", () => {
  it("extracts pinyin initials for Chinese action names", () => {
    expect(toPinyinInitials("复制选中文件完整路径")).toContain("fzxzw");
    expect(fuzzyScore("查《不贰过》", "beg")).toBeGreaterThan(0);
    expect(fuzzyScore("复制选中文件完整路径", "fzl")).toBeGreaterThan(0);
  });
});

describe("3-tier funnel & prefix dispatch", () => {
  it("routes prefix commands like `ai <query>`, `beg <query>`, and legacy alias `bg <query>` directly", () => {
    const ai = detectPrefixDispatch(SAMPLE_CONFIG.actions, "ai Rust Tauri v2");
    expect(ai?.action.id).toBe("google-ai-search");
    expect(ai?.argument).toBe("Rust Tauri v2");

    const beg = detectPrefixDispatch(SAMPLE_CONFIG.actions, "beg SIGINT 保护");
    expect(beg?.action.id).toBe("obsidian-buerguo");
    expect(beg?.argument).toBe("SIGINT 保护");

    const bg = detectPrefixDispatch(SAMPLE_CONFIG.actions, "BG SIGINT 保护");
    expect(bg?.action.id).toBe("obsidian-buerguo");
    expect(bg?.argument).toBe("SIGINT 保护");

    // Legacy v0.1.1 action item without aliases still matches `beg` automatically
    const legacyBeg = detectPrefixDispatch(
      [
        {
          id: "obsidian-buerguo",
          name: "查《不贰过》",
          prefix: "bg",
          icon: "book",
          layer: "L2",
          pinToSuperPanel: true,
          contexts: ["text", "empty"],
          kind: "obsidian_buerguo",
        },
      ],
      "beg 卡死排查",
    );
    expect(legacyBeg?.action.id).toBe("obsidian-buerguo");
    expect(legacyBeg?.argument).toBe("卡死排查");
  });

  it("organizes text context into pinned and recommended tiers while excluding files-only actions", () => {
    const funnel = buildActionFunnel(SAMPLE_CONFIG, "text", "");
    expect(funnel.groups.map((g) => g.id)).toEqual(["pinned", "recommended"]);
    expect(funnel.groups[0].items.map((a) => a.id)).toEqual([
      "google-ai-search",
      "obsidian-buerguo",
    ]);
    expect(funnel.groups[1].items.map((a) => a.id)).toEqual(["perplexity-search"]);
    expect(funnel.flatItems.some((a) => a.id === "win-copy-path")).toBe(false);
  });

  it("surfaces active multimodal actions alongside extension pipelines for files context", () => {
    const funnel = buildActionFunnel(SAMPLE_CONFIG, "files", "");
    expect(funnel.groups.map((g) => g.id)).toEqual(["pinned", "multimodal"]);
    expect(funnel.groups[0].items.map((a) => a.id)).toEqual(["win-copy-path", "ocr-local-slot"]);
    expect(funnel.groups[1].items[0].id).toBe("media-transcribe-slot");
  });

  it("supports multimodal filter tab and pinyin search across all actions", () => {
    const mm = buildActionFunnel(SAMPLE_CONFIG, "text", "", "multimodal");
    expect(mm.flatItems.map((a) => a.id)).toEqual(["ocr-local-slot", "media-transcribe-slot"]);

    const funnel = buildActionFunnel(SAMPLE_CONFIG, "empty", "beg");
    expect(funnel.flatItems.map((a) => a.id)).toContain("obsidian-buerguo");
  });

  it("excludes actions with enabled: false from both prefix dispatch and funnel tiers", () => {
    const withDisabled: ActionsConfig = {
      ...SAMPLE_CONFIG,
      actions: [
        ...SAMPLE_CONFIG.actions,
        {
          id: "disabled-item",
          name: "已停用测试动作",
          prefix: "off",
          icon: "zap",
          layer: "L1",
          pinToSuperPanel: true,
          enabled: false,
          contexts: ["text"],
          kind: "url",
          template: "https://example.com/?q={{encoded_text}}",
        },
      ],
    };

    expect(detectPrefixDispatch(withDisabled.actions, "off test")).toBeNull();
    const funnel = buildActionFunnel(withDisabled, "text", "");
    expect(funnel.flatItems.some((a) => a.id === "disabled-item")).toBe(false);
    const search = buildActionFunnel(withDisabled, "text", "已停用");
    expect(search.flatItems.some((a) => a.id === "disabled-item")).toBe(false);
  });

  it("ranks image-specialized actions ahead of broad catch-all legacy actions in image context", () => {
    const legacyWithTopmost: ActionsConfig = {
      ...SAMPLE_CONFIG,
      actions: [
        {
          id: "win-toggle-topmost",
          name: "置顶 / 取消置顶当前窗口",
          prefix: "top",
          icon: "pin",
          layer: "L1",
          pinToSuperPanel: true,
          contexts: ["empty", "window", "text", "url", "files", "image"],
          kind: "win_system",
          systemAction: "toggle_topmost",
        },
        ...SAMPLE_CONFIG.actions,
      ],
    };
    const funnel = buildActionFunnel(legacyWithTopmost, "image", "");
    expect(funnel.flatItems[0].id).toBe("ocr-local-slot");
    expect(funnel.flatItems[funnel.flatItems.length - 1].id).toBe("win-toggle-topmost");
  });
});
