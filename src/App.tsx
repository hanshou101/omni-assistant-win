import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ActionRow } from "./components/ActionRow";
import { AskComposePanel } from "./components/AskComposePanel";
import { BuErGuoPanel } from "./components/BuErGuoPanel";
import { ContextBanner } from "./components/ContextBanner";
import { FileProcessPanel } from "./components/FileProcessPanel";
import { LongTextModal } from "./components/LongTextModal";
import { OcrPanel } from "./components/OcrPanel";
import { QrPanel } from "./components/QrPanel";
import { SetupUpdatePanel } from "./components/SetupUpdatePanel";
import type { SettingsTabId } from "./lib/settingsTabs";
import { StatusBar } from "./components/StatusBar";
import { VlmBubblePanel } from "./components/VlmBubblePanel";
import { DEFAULT_ASK_QUICK_PROMPTS } from "./lib/askPrompts";
import { buildActionFunnel, type PanelFilterTab } from "./lib/funnel";
import { createTauriBridgeApi, isTauriRuntime, type OmniBridgeApi } from "./lib/tauriBridge";
import type {
  ActionExecutionResult,
  ActionItem,
  ActionsConfig,
  BridgeStatusSummary,
  BuErGuoHit,
  ContextMenuStatus,
  ContextPayload,
  FileProcessPanelPayload,
  LocalSettings,
  OcrResultPayload,
  OpenVlmBubblePayload,
  QrScanResult,
  TopmostWindowInfo,
  UpdateAskPreferencesRequest,
  UpdateCheckResult,
  UpdateProgressEvent,
  UrlExpansionOutcome,
} from "./types/protocol";

const PREVIEW_ACTIONS_CONFIG: ActionsConfig = {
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
    panelLayout: "compact_cursor_anchor",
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
      id: "google-ai-search",
      name: "Google AI 搜索",
      description: "直开 Google AI 模式 (udm=50) 快速检索当前内容",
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
      id: "dual-ai-compare",
      name: "双引擎对比 (Google AI + Perplexity)",
      description: "并发打开 Google AI (udm=50) 与 Perplexity 交叉对照",
      prefix: "dual",
      aliases: ["vs"],
      icon: "columns",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["text", "url"],
      kind: "url_multi",
      templates: [
        "https://www.google.com/search?udm=50&q={{encoded_text}}",
        "https://www.perplexity.ai/search?q={{encoded_text}}",
      ],
    },
    {
      id: "obsidian-buerguo",
      name: "查《不贰过》",
      description: "在面板内即时检索个人避坑条目（拼音首字母 beg，兼容旧别名 bg），未命中可一键转 Google AI",
      prefix: "beg",
      aliases: ["bg"],
      icon: "book",
      layer: "L2",
      pinToSuperPanel: true,
      contexts: ["text", "url", "empty"],
      kind: "obsidian_buerguo",
    },
    {
      id: "obsidian-inbox",
      name: "收入 2A-META 资讯收件箱",
      description: "Obsidian 开启走本机桥接，离线时支持直接安全追加至本地 Vault",
      prefix: "in",
      icon: "inbox",
      layer: "L2",
      pinToSuperPanel: true,
      contexts: ["text", "url"],
      kind: "obsidian_inbox",
    },
    {
      id: "ocr-local-slot",
      name: "离线 OCR 提取文字",
      description: "Win10 原生 Windows.Media.Ocr 离线秒识，一键联动 udm=50 / 不贰过 / VLM",
      prefix: "ocr",
      icon: "scan",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["image", "files", "empty", "window"],
      kind: "ocr_local",
    },
    {
      id: "vlm-ask-slot",
      name: "AI 看图问答 / 公式转 Markdown",
      description: "多模态 VLM 流式气泡（优先继承 Obsidian AI 配置）",
      prefix: "vlm",
      icon: "eye",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["image", "files", "text"],
      kind: "vlm_ask",
    },
    {
      id: "snip-pin-slot",
      name: "智能吸框截图并贴图",
      description: "UIA ElementFromPoint 智能吸框 + 自由拖选截图与置顶贴图 Pin",
      prefix: "snip",
      icon: "scissors",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["empty", "window", "image", "text", "files"],
      kind: "snip_pin",
    },
    {
      id: "qr-decode-slot",
      name: "离线二维码识别",
      description: "纯 Rust rqrr 离线毫秒多码扫描",
      prefix: "qr",
      icon: "qrcode",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["image", "files", "empty", "window"],
      kind: "qr_decode",
    },
    {
      id: "color-pick-cursor",
      name: "屏幕放大镜取色器",
      description: "11×11 局部像素放大镜取色（HEX / RGB / HSL）",
      prefix: "col",
      icon: "palette",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["empty", "window", "image", "color"],
      kind: "color_pick",
    },
    {
      id: "file-process-slot",
      name: "多模态文件快处理 (图片压缩 / WebP / PDF)",
      description: "图片压缩、转 WebP、Base64、PDF 速览与音视频转写模板",
      prefix: "fp",
      icon: "sliders",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["files", "image"],
      kind: "file_process",
    },
    {
      id: "win-toggle-topmost",
      name: "置顶 / 取消置顶当前窗口",
      description: "切换触发前前景窗口的 HWND_TOPMOST 置顶状态",
      prefix: "top",
      icon: "pin",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["empty", "window"],
      kind: "win_system",
      systemAction: "toggle_topmost",
    },
  ],
};

const EMPTY_CONTEXT: ContextPayload = {
  version: "1.0",
  capturedAt: new Date().toISOString(),
  trigger: "cli",
  kind: "empty",
  cursor: { x: 0, y: 0 },
};

const INITIAL_BRIDGE: BridgeStatusSummary = {
  connected: false,
  hasLifeCockpit: false,
  hasBuErGuo: false,
  hasAiConfig: false,
  message: "独立 L1 模式运行中",
};

const INITIAL_CTX_MENU: ContextMenuStatus = {
  installed: false,
  installedRoots: [],
  missingRoots: [],
};

const INITIAL_SETTINGS: LocalSettings = {
  theme: "system",
  webviewLowMemoryDelaySecs: 60,
  extraTerminalBlacklist: [],
  askQuickPrompts: DEFAULT_ASK_QUICK_PROMPTS,
  askChipClickMode: "send",
  askDefaultTarget: "last_used",
};

const TABS: { id: PanelFilterTab; label: string }[] = [
  { id: "all", label: "智能推荐" },
  { id: "multimodal", label: "多模态工具" },
  { id: "L1", label: "L1 独立" },
  { id: "L2", label: "Obsidian" },
];

type ActiveSubpanel =
  | {
      kind: "buerguo";
      query: string;
      hits: BuErGuoHit[];
      offline: boolean;
      message?: string;
    }
  | {
      kind: "longtext";
      actionId: string;
      actionName: string;
      overrideText?: string;
      outcome: Extract<UrlExpansionOutcome, { status: "exceeds_limit" }>;
    }
  | {
      kind: "ocr";
      result: OcrResultPayload;
    }
  | {
      kind: "qr";
      result: QrScanResult;
    }
  | {
      kind: "vlm";
      data: OpenVlmBubblePayload;
    }
  | {
      kind: "file_process";
      data: FileProcessPanelPayload;
    }
  | {
      kind: "ask_compose";
      initialTargetActionId: string;
      quotedText: string;
    }
  | {
      kind: "setup_update";
      initialTab?: SettingsTabId;
    };

interface AppProps {
  api?: OmniBridgeApi;
}

export function App({ api: injectedApi }: AppProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const [context, setContext] = useState<ContextPayload>(EMPTY_CONTEXT);
  const [actionsConfig, setActionsConfig] = useState<ActionsConfig>(PREVIEW_ACTIONS_CONFIG);
  const [bridgeStatus, setBridgeStatus] = useState<BridgeStatusSummary>(INITIAL_BRIDGE);
  const [contextMenuStatus, setContextMenuStatus] =
    useState<ContextMenuStatus>(INITIAL_CTX_MENU);
  const [settings, setSettings] = useState<LocalSettings>(INITIAL_SETTINGS);

  const [query, setQuery] = useState("");
  const [activeTab, setActiveTab] = useState<PanelFilterTab>("all");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [executing, setExecuting] = useState(false);

  const [toast, setToast] = useState<{ ok: boolean; message: string } | null>(null);
  const [subpanel, setSubpanel] = useState<ActiveSubpanel | null>(null);
  const directResultModalRef = useRef<boolean>(false);
  const [appVersion, setAppVersion] = useState("0.2.7");
  const [topmostWindows, setTopmostWindows] = useState<TopmostWindowInfo[]>([]);
  const [foregroundIsTopmost, setForegroundIsTopmost] = useState(false);
  const [topmostDrawerOpen, setTopmostDrawerOpen] = useState(false);
  const [compactMode, setCompactMode] = useState(false);
  const [reverseOrder, setReverseOrder] = useState(false);
  const suppressWheelUntilRef = useRef<number>(0);
  const compactRootRef = useRef<HTMLDivElement>(null);
  const [panelPinned, setPanelPinned] = useState(false);
  const [ahkDetected, setAhkDetected] = useState(false);
  const [ahkElevatedAboveSelf, setAhkElevatedAboveSelf] = useState(false);
  const [isElevated, setIsElevated] = useState(false);
  const [rawInputActive, setRawInputActive] = useState(false);
  const [autostartEnabled, setAutostartEnabled] = useState(false);
  const [latestUpdate, setLatestUpdate] = useState<UpdateCheckResult | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressEvent | null>(null);
  const [ahkTipDismissed, setAhkTipDismissed] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("omni.dismissElevatedAhkBanner.v1") === "1";
    } catch {
      return false;
    }
  });

  const showToast = useCallback((ok: boolean, message: string) => {
    setToast({ ok, message });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 3400);
    return () => window.clearTimeout(timer);
  }, [toast]);

  useEffect(() => {
    const root = document.documentElement;
    if (settings.theme === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", settings.theme);
    }
  }, [settings.theme]);

  const openSubpanelExpanded = useCallback(
    (next: ActiveSubpanel | null, openedDirectly = false) => {
      directResultModalRef.current = Boolean(next && openedDirectly);
      if (next && compactMode) {
        setCompactMode(false);
        setReverseOrder(false);
        void api.resizeSuperPanelMode(true).catch(() => {});
      }
      setSubpanel(next);
    },
    [api, compactMode],
  );

  const dismissSubpanelOrClose = useCallback(() => {
    const wasDirect = directResultModalRef.current;
    directResultModalRef.current = false;
    setSubpanel(null);
    if (wasDirect) {
      void api.hidePanelAndRestoreFocus();
      return;
    }
    window.setTimeout(() => {
      if (inputRef.current) {
        inputRef.current.focus();
      } else {
        compactRootRef.current?.focus();
      }
    }, 0);
  }, [api]);

  const expandToFullPanel = useCallback(
    (initialChar?: string) => {
      if (compactMode) {
        setCompactMode(false);
        setReverseOrder(false);
        void api.resizeSuperPanelMode(true).catch(() => {});
      }
      if (initialChar) {
        setQuery(initialChar);
        setSelectedIndex(0);
      }
      window.setTimeout(() => inputRef.current?.focus(), 0);
    },
    [api, compactMode],
  );

  const applyExecutionResult = useCallback(
    (
      action: ActionItem | null,
      res: ActionExecutionResult,
      overrideText?: string,
      openedDirectly = false,
    ) => {
      switch (res.kind) {
        case "opened_urls":
          showToast(true, res.message);
          if (isTauriRuntime()) {
            void api.hidePanelAndRestoreFocus();
          }
          break;
        case "open_quick_popup":
          // Backend already hid Super Panel without restoring old focus so the quick popup takes
          // foreground cleanly without blur-closing itself.
          showToast(true, res.message);
          break;
        case "url_length_exceeded":
          openSubpanelExpanded(
            {
              kind: "longtext",
              actionId: res.actionId,
              actionName: res.actionName,
              overrideText,
              outcome: res.outcome,
            },
            openedDirectly,
          );
          break;
        case "open_ask_compose":
          openSubpanelExpanded(
            {
              kind: "ask_compose",
              initialTargetActionId: res.initialTargetActionId,
              quotedText: res.quotedText,
            },
            openedDirectly,
          );
          break;
        case "bu_er_guo_results":
          openSubpanelExpanded(
            {
              kind: "buerguo",
              query: res.query,
              hits: res.hits,
              offline: res.offline,
              message: res.message,
            },
            openedDirectly,
          );
          break;
        case "ocr_result":
          openSubpanelExpanded({ kind: "ocr", result: res.result }, openedDirectly);
          break;
        case "qr_result":
          openSubpanelExpanded({ kind: "qr", result: res.result }, openedDirectly);
          break;
        case "open_vlm_bubble":
          openSubpanelExpanded({ kind: "vlm", data: res }, openedDirectly);
          break;
        case "file_process_panel":
          openSubpanelExpanded({ kind: "file_process", data: res }, openedDirectly);
          break;
        case "launch_overlay":
          showToast(true, res.message);
          if (res.overlay === "snip") {
            void api.startSnipSession(res.mode).catch((err) => showToast(false, String(err)));
          } else if (res.overlay === "eyedropper") {
            void api.startEyedropperSession().catch((err) => showToast(false, String(err)));
          }
          break;
        case "message":
          showToast(res.ok, res.message);
          if (res.ok && action?.kind === "win_system" && isTauriRuntime()) {
            void api.hidePanelAndRestoreFocus();
          }
          break;
      }
    },
    [api, openSubpanelExpanded, showToast],
  );

  // Bootstrap + subscribe to Tauri backend push events
  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    const load = async () => {
      if (injectedApi || isTauriRuntime()) {
        try {
          const boot = await api.getBootstrapState();
          if (!active) return;
          setContext(boot.context);
          setActionsConfig(boot.actionsConfig);
          setBridgeStatus(boot.bridgeStatus);
          setContextMenuStatus(boot.contextMenuStatus);
          setSettings(boot.settings);
          setAppVersion(boot.appVersion ?? "0.2.7");
          setAhkDetected(Boolean(boot.ahkDetected));
          setAhkElevatedAboveSelf(Boolean(boot.ahkElevatedAboveSelf));
          setIsElevated(Boolean(boot.isElevated));
          setRawInputActive(Boolean(boot.rawInputActive));
          setAutostartEnabled(Boolean(boot.autostartEnabled));
          setPanelPinned(Boolean(boot.panelPinned));
          setLatestUpdate(boot.latestUpdate ?? null);
          setTopmostWindows(boot.topmostWindows ?? []);
          setForegroundIsTopmost(Boolean(boot.foregroundIsTopmost));
        } catch (err) {
          if (active) showToast(false, `初始化状态加载失败: ${String(err)}`);
        }
      }

      const subs = await Promise.all([
        api.onPanelLayout((layout) => {
          setCompactMode(Boolean(layout.compact));
          setReverseOrder(Boolean(layout.reverseOrder));
          if (layout.suppressWheelMs > 0) {
            suppressWheelUntilRef.current = performance.now() + layout.suppressWheelMs;
          }
        }),
        api.onContextUpdated((payload) => {
          setContext(payload);
          setQuery("");
          setActiveTab("all");
          setSelectedIndex(0);
          directResultModalRef.current = false;
          setSubpanel(null);
          window.setTimeout(() => {
            if (inputRef.current) {
              inputRef.current.focus();
            } else {
              compactRootRef.current?.focus();
            }
          }, 0);
        }),
        api.onActionsUpdated((cfg) => {
          setActionsConfig(cfg);
          showToast(true, "actions.yaml 已热重载生效");
        }),
        api.onSettingsUpdated((nextSettings) => {
          setSettings(nextSettings);
        }),
        api.onActionsError((msg) => {
          showToast(false, `actions.yaml 语法错误（已保留旧配置）: ${msg}`);
        }),
        api.onBridgeUpdated((status) => {
          setBridgeStatus(status);
        }),
        api.onActionToast((t) => {
          showToast(t.ok, t.message);
        }),
        api.onMultimodalResult((res) => {
          applyExecutionResult(null, res, undefined, true);
        }),
        api.onPanelPinned((pinned) => {
          setPanelPinned(pinned);
        }),
        api.onUpdateAvailable((info) => {
          setLatestUpdate(info);
        }),
        api.onUpdateProgress((prog) => {
          setUpdateProgress(prog);
        }),
        api.onTopmostUpdated((snap) => {
          setTopmostWindows(snap.windows ?? []);
          setForegroundIsTopmost(Boolean(snap.foregroundIsTopmost));
          if (!snap.windows || snap.windows.length === 0) {
            setTopmostDrawerOpen(false);
          }
        }),
      ]);
      unlisteners.push(...subs);
    };

    void load();
    inputRef.current?.focus();

    return () => {
      active = false;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [api, applyExecutionResult, injectedApi, showToast]);

  // Dynamically reflect live TopMost state on the `win-toggle-topmost` action label
  const effectiveActionsConfig = useMemo<ActionsConfig>(() => {
    if (!foregroundIsTopmost) return actionsConfig;
    return {
      ...actionsConfig,
      actions: actionsConfig.actions.map((act) =>
        act.id === "win-toggle-topmost"
          ? {
              ...act,
              name: "📌 取消当前窗口置顶",
              description: "当前前景窗口已处于置顶状态，点击或回车立即取消置顶",
            }
          : act,
      ),
    };
  }, [actionsConfig, foregroundIsTopmost]);

  const funnel = useMemo(
    () => buildActionFunnel(effectiveActionsConfig, context.kind, query, activeTab),
    [effectiveActionsConfig, context.kind, query, activeTab],
  );

  useEffect(() => {
    setSelectedIndex((prev) => {
      if (funnel.flatItems.length === 0) return 0;
      return Math.min(prev, funnel.flatItems.length - 1);
    });
  }, [funnel.flatItems.length]);

  const runAction = useCallback(
    async (
      action: ActionItem,
      options?: {
        overrideText?: string;
        forceTruncateUrl?: boolean;
        copyAndOpenBaseUrl?: boolean;
        skipAskCompose?: boolean;
        openContainerOverride?: "tab" | "popup";
      },
    ) => {
      if (executing) return;
      setExecuting(true);
      try {
        const result = await api.executePanelAction({
          actionId: action.id,
          overrideText: options?.overrideText,
          forceTruncateUrl: options?.forceTruncateUrl,
          copyAndOpenBaseUrl: options?.copyAndOpenBaseUrl,
          ...(options?.skipAskCompose ? { skipAskCompose: true } : {}),
          ...(options?.openContainerOverride
            ? { openContainerOverride: options.openContainerOverride }
            : {}),
        });
        applyExecutionResult(action, result, options?.overrideText);
      } catch (err) {
        showToast(false, `执行失败: ${String(err)}`);
      } finally {
        setExecuting(false);
      }
    },
    [api, applyExecutionResult, executing, showToast],
  );

  const runActionById = useCallback(
    (actionId: string, overrideText?: string) => {
      const target = actionsConfig.actions.find((a) => a.id === actionId);
      if (!target) {
        showToast(false, `未在 actions.yaml 中找到动作 ${actionId}`);
        return;
      }
      setSubpanel(null);
      void runAction(target, { overrideText });
    },
    [actionsConfig.actions, runAction, showToast],
  );

  const executeSelected = useCallback(() => {
    // Support `ask <你的疑问>` prefix in full search bar: combines user's question with selected text!
    const trimmed = query.trim();
    if (/^(ask|问)(\s+.*)?$/i.test(trimmed)) {
      const arg = trimmed.replace(/^(ask|问)\s*/i, "").trim();
      const quoted = (context.text ?? context.url ?? "").trim();
      if (!arg) {
        openSubpanelExpanded({
          kind: "ask_compose",
          initialTargetActionId: "google-ai-search",
          quotedText: quoted,
        });
        return;
      }
      const combined = quoted ? `${arg}\n\n「${quoted}」` : arg;
      runActionById("google-ai-search", combined);
      return;
    }

    const target = funnel.flatItems[selectedIndex];
    if (!target) return;
    const overrideText = funnel.prefixDispatch?.argument || undefined;
    void runAction(target, { overrideText });
  }, [
    context.text,
    context.url,
    funnel.flatItems,
    funnel.prefixDispatch,
    openSubpanelExpanded,
    query,
    runAction,
    runActionById,
    selectedIndex,
  ]);

  const handleCopyText = useCallback(
    async (text: string, label?: string) => {
      try {
        await api.copyToClipboard(text);
        showToast(true, label ? `已复制${label}` : "已复制到剪贴板");
      } catch (err) {
        showToast(false, `复制失败: ${String(err)}`);
      }
    },
    [api, showToast],
  );

  const handleHandoffOcrToVlm = useCallback(
    async (ocrResult: OcrResultPayload, editedText: string) => {
      try {
        const configStatus = await api.getVlmConfigStatus();
        const refinePrompt = editedText.trim()
          ? `以下是本地离线 OCR 初步提取的文本，请对照原图进行精修，准确还原其中的数学公式（LaTeX）、Markdown 表格和排版细节：\n\n${editedText}`
          : "请识别这张图片中的文字、数学公式（LaTeX）和表格，输出清晰的 Markdown。";

        setSubpanel({
          kind: "vlm",
          data: {
            kind: "open_vlm_bubble",
            configStatus,
            presets: [
              { id: "explain_error", label: "解释报错截图", prompt: "请分析这张报错截图并给出排查和修复方案。" },
              { id: "to_markdown_table", label: "转为 Markdown 表格", prompt: "请准确识别图片中的表格并转为标准 Markdown 表格。" },
              { id: "extract_latex", label: "提取 LaTeX 公式", prompt: "请提取图片中的所有数学公式为标准 LaTeX。" },
              { id: "translate_zh_en", label: "中英翻译图片", prompt: "请将图片文字进行高质量中英互译。" },
            ],
            initialPrompt: refinePrompt,
            imageDataUrl: ocrResult.imageDataUrl,
            imageTempPath: ocrResult.imageTempPath,
            mediaMime: "image/png",
            mediaLabel: `OCR 转交精修 · ${ocrResult.sourceLabel}`,
          },
        });
      } catch (err) {
        showToast(false, `转交 VLM 失败: ${String(err)}`);
      }
    },
    [api, showToast],
  );

  const handleTogglePin = useCallback(async () => {
    const next = !panelPinned;
    setPanelPinned(next);
    if (injectedApi || isTauriRuntime()) {
      try {
        const applied = await api.setPanelPinned(next);
        setPanelPinned(applied);
      } catch (err) {
        showToast(false, `切换固定状态失败: ${String(err)}`);
      }
    }
  }, [api, injectedApi, panelPinned, showToast]);

  const handleRelaunchAsAdmin = useCallback(async () => {
    try {
      await api.relaunchAsAdmin();
      showToast(true, "正在以管理员权限重启以匹配管理员 AHK...");
    } catch (err) {
      showToast(false, `管理员权限重启失败: ${String(err)}`);
    }
  }, [api, showToast]);

  const handleApplyUpdateQuick = useCallback(async () => {
    setSubpanel({ kind: "setup_update" });
    try {
      const res = await api.applyUpdate();
      showToast(true, res.message);
    } catch (err) {
      showToast(false, `自动更新失败: ${String(err)}`);
    }
  }, [api, showToast]);

  // Window-level Escape & Ctrl+P handler: ALWAYS works even when focus is on document.body
  // (e.g. when a radial action directly opened LongTextModal / AskComposePanel / OCR / VLM)!
  useEffect(() => {
    const onWindowKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p") {
        e.preventDefault();
        void handleTogglePin();
        return;
      }
      if (e.key === "Escape") {
        if (e.defaultPrevented) return;
        e.preventDefault();
        if (subpanel) {
          dismissSubpanelOrClose();
          return;
        }
        void api.hidePanelAndRestoreFocus();
      }
    };
    window.addEventListener("keydown", onWindowKeyDown);
    return () => window.removeEventListener("keydown", onWindowKeyDown);
  }, [api, dismissSubpanelOrClose, handleTogglePin, subpanel]);

  // Local keyboard handling inside Super Panel
  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.key === "Escape" || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p")) {
        // Handled globally on window so it never double-fires or drops on un-focused modals
        return;
      }

      if (subpanel) {
        if (e.key === "Enter" && subpanel.kind === "buerguo" && subpanel.hits.length === 0) {
          e.preventDefault();
          runActionById("google-ai-search", subpanel.query);
        }
        return;
      }

      const compactItems = compactMode ? funnel.flatItems.slice(0, 6) : funnel.flatItems;

      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          if (compactItems.length === 0) return 0;
          const step = compactMode && reverseOrder ? -1 : 1;
          return (prev + step + compactItems.length) % compactItems.length;
        });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          if (compactItems.length === 0) return 0;
          const step = compactMode && reverseOrder ? 1 : -1;
          return (prev + step + compactItems.length) % compactItems.length;
        });
      } else if (e.key === "Enter") {
        e.preventDefault();
        executeSelected();
      } else if (
        query.trim() === "" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        e.key === " "
      ) {
        // Left-hand instant confirm when search box is empty!
        e.preventDefault();
        executeSelected();
      } else if (
        query.trim() === "" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        /^[1-6]$/.test(e.key)
      ) {
        // Left-hand 1..6 instant execute top recommended actions!
        const idx = Number(e.key) - 1;
        const target = compactItems[idx];
        if (target) {
          e.preventDefault();
          void runAction(target);
        }
      } else if (
        compactMode &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        e.key.length === 1 &&
        e.key !== " "
      ) {
        // Typing any character in compact mode seamlessly expands into full search!
        e.preventDefault();
        expandToFullPanel(e.key);
      } else if (e.key === "Tab") {
        e.preventDefault();
        if (compactMode) {
          expandToFullPanel();
          return;
        }
        const curIdx = TABS.findIndex((t) => t.id === activeTab);
        const nextIdx = e.shiftKey
          ? (curIdx - 1 + TABS.length) % TABS.length
          : (curIdx + 1) % TABS.length;
        setActiveTab(TABS[nextIdx].id);
        setSelectedIndex(0);
      }
    },
    [
      activeTab,
      api,
      compactMode,
      executeSelected,
      expandToFullPanel,
      funnel.flatItems,
      handleTogglePin,
      query,
      reverseOrder,
      runAction,
      runActionById,
      subpanel,
    ],
  );

  const handleProbeBridge = async () => {
    try {
      const next = await api.probeBridgeHealth();
      setBridgeStatus(next);
      showToast(next.connected, next.message ?? (next.connected ? "桥接已连接" : "Obsidian 离线"));
    } catch (err) {
      showToast(false, `探测桥接失败: ${String(err)}`);
    }
  };

  const handleToggleContextMenu = async () => {
    try {
      const next = contextMenuStatus.installed
        ? await api.uninstallContextMenu()
        : await api.installContextMenu();
      setContextMenuStatus(next);
      showToast(
        true,
        next.installed ? "已安装 Win10 原生 HKCU 级联右键菜单" : "已卸载 Win10 原生右键菜单",
      );
    } catch (err) {
      showToast(false, String(err));
    }
  };

  const handleUpdateAskPreferences = useCallback(
    async (request: UpdateAskPreferencesRequest) => {
      // Optimistically reflect edits in preview mode and persist via Tauri IPC when available
      setSettings((prev) => ({
        ...prev,
        ...(request.resetDefaults
          ? { askQuickPrompts: DEFAULT_ASK_QUICK_PROMPTS }
          : request.quickPrompts !== undefined
            ? { askQuickPrompts: request.quickPrompts }
            : {}),
        ...(request.chipClickMode !== undefined
          ? { askChipClickMode: request.chipClickMode }
          : {}),
        ...(request.defaultTarget !== undefined
          ? { askDefaultTarget: request.defaultTarget }
          : {}),
        ...(request.lastTargetActionId !== undefined
          ? { askLastTargetActionId: request.lastTargetActionId }
          : {}),
      }));
      if (injectedApi || isTauriRuntime()) {
        try {
          const saved = await api.updateAskPreferences(request);
          setSettings(saved);
        } catch (err) {
          showToast(false, `保存补充提问设置失败: ${String(err)}`);
        }
      }
    },
    [api, injectedApi, showToast],
  );

  const handleOpenSettingsTab = useCallback(
    (tab?: SettingsTabId) => {
      if (isTauriRuntime()) {
        void api.openSettingsWindow(tab).catch((err) => {
          showToast(false, `打开设置窗口失败: ${String(err)}`);
        });
      } else {
        openSubpanelExpanded({ kind: "setup_update", initialTab: tab });
      }
    },
    [api, openSubpanelExpanded, showToast],
  );

  const handleUnpinTopmostWindow = useCallback(
    async (hwnd: number) => {
      try {
        const snap = await api.setWindowTopmost(hwnd, false, true);
        setTopmostWindows(snap.windows ?? []);
        setForegroundIsTopmost(Boolean(snap.foregroundIsTopmost));
        if (!snap.windows || snap.windows.length === 0) {
          setTopmostDrawerOpen(false);
        }
        showToast(true, "已取消该窗口置顶");
      } catch (err) {
        showToast(false, `取消置顶失败: ${String(err)}`);
      }
    },
    [api, showToast],
  );

  const handleUnpinAllTopmost = useCallback(async () => {
    try {
      const count = await api.unpinAllTopmostWindows(true);
      setTopmostWindows([]);
      setForegroundIsTopmost(false);
      setTopmostDrawerOpen(false);
      showToast(true, count > 0 ? `已一键取消全部 ${count} 个窗口置顶` : "当前无已置顶窗口");
    } catch (err) {
      showToast(false, `一键取消置顶失败: ${String(err)}`);
    }
  }, [api, showToast]);

  const handleCycleTheme = async () => {
    const order: LocalSettings["theme"][] = ["system", "light", "dark"];
    const nextTheme = order[(order.indexOf(settings.theme) + 1) % order.length];
    const updated: LocalSettings = { ...settings, theme: nextTheme };
    setSettings(updated);
    if (injectedApi || isTauriRuntime()) {
      try {
        await api.updateLocalSettings(updated);
      } catch {
        // Keep local UI theme even if disk write fails in preview
      }
    }
  };

  let runningFlatIdx = 0;

  const autoHideOnBlur = actionsConfig.settings.autoHideOnBlur !== false;
  const showElevatedAhkHint =
    ahkElevatedAboveSelf && !isElevated && !ahkTipDismissed;

  const isCompactView = compactMode && !subpanel && query.trim() === "";
  const compactItems = useMemo(() => funnel.flatItems.slice(0, 6), [funnel.flatItems]);

  const handleCompactWheel = useCallback(
    (e: React.WheelEvent) => {
      e.preventDefault();
      e.stopPropagation();
      // Suppress stray AHK right-drag-scroll wheel ticks right after LongRightClick!
      if (performance.now() < suppressWheelUntilRef.current) {
        return;
      }
      if (compactItems.length === 0) return;
      const visualStep = e.deltaY > 0 ? 1 : -1;
      const logicalStep = reverseOrder ? -visualStep : visualStep;
      setSelectedIndex(
        (prev) => (prev + logicalStep + compactItems.length) % compactItems.length,
      );
    },
    [compactItems.length, reverseOrder],
  );

  const compactContextLabel = useMemo(() => {
    if (context.kind === "url") return "链接 URL";
    if (context.kind === "text" && context.text) {
      const len = Array.from(context.text).length;
      return `选中 ${len} 字`;
    }
    if (context.kind === "files" && context.files?.length) {
      return `${context.files.length} 个文件`;
    }
    if (context.kind === "image") return "图像";
    return "快捷动作";
  }, [context]);

  if (isCompactView) {
    const orderedIndices = compactItems.map((_, i) => i);
    if (reverseOrder) orderedIndices.reverse();

    const utilityBar = (
      <div
        className={`compact-utility-bar ${reverseOrder ? "is-top" : "is-bottom"}`}
        data-testid="compact-utility-bar"
      >
        <span className="compact-ctx-chip" title="滚轮切换 · 原地左键/Space/1-6 秒发 · 打字展开全量">
          {compactContextLabel}
        </span>
        <span className="compact-hint-text">
          {context.kind === "text" || context.kind === "url" ? "滚轮 / Space" : "滚轮切项 · Space/1-6"}
        </span>
        <div className="compact-util-btns">
          {topmostWindows.length > 0 && (
            <button
              type="button"
              className="compact-util-btn is-topmost-btn"
              data-testid="compact-topmost-btn"
              onClick={() => {
                setTopmostDrawerOpen(true);
                expandToFullPanel();
              }}
              title={`当前有 ${topmostWindows.length} 个已置顶窗口，点击展开管理`}
            >
              📌 {topmostWindows.length}
            </button>
          )}
          {(context.kind === "text" || context.kind === "url") && (
            <button
              type="button"
              className="compact-util-btn is-ask-btn"
              data-testid="compact-ask-btn"
              onClick={() =>
                openSubpanelExpanded({
                  kind: "ask_compose",
                  initialTargetActionId: "google-ai-search",
                  quotedText: (context.text ?? context.url ?? "").trim(),
                })
              }
              title="围绕选中文字添加你的疑问并直发 Google AI (udm=50)"
            >
              💬 提问
            </button>
          )}
          <button
            type="button"
            className="compact-util-btn"
            data-testid="compact-expand-btn"
            onClick={() => expandToFullPanel()}
          >
            🔍 全量
          </button>
          <button
            type="button"
            className="compact-util-btn"
            data-testid="compact-setup-btn"
            onClick={() => handleOpenSettingsTab()}
          >
            ⚙ 设置
          </button>
        </div>
      </div>
    );

    return (
      <main
        ref={compactRootRef}
        tabIndex={0}
        className={`super-panel compact-super-panel ${reverseOrder ? "is-reversed" : ""}`}
        data-testid="compact-super-panel"
        data-reversed={reverseOrder ? "true" : "false"}
        onKeyDown={handleKeyDown}
        onWheel={handleCompactWheel}
      >
        {reverseOrder && utilityBar}
        <div className="compact-action-list" role="listbox" aria-label="零距离快捷动作">
          {orderedIndices.map((idx) => {
            const action = compactItems[idx];
            const isSel = idx === selectedIndex;
            return (
              <button
                key={action.id}
                type="button"
                role="option"
                aria-selected={isSel}
                data-testid={`compact-row-${idx}`}
                className={`compact-action-row ${isSel ? "is-selected" : ""}`}
                onMouseEnter={() => setSelectedIndex(idx)}
                onClick={() => void runAction(action)}
              >
                <span className="compact-num-badge">{idx + 1}</span>
                <span className="compact-action-name">{action.name}</span>
                <span className="compact-action-right">
                  {action.prefix && <span className="compact-prefix">{action.prefix}</span>}
                  {isSel && <span className="compact-fire-hint">Space / 点击</span>}
                </span>
              </button>
            );
          })}
        </div>
        {!reverseOrder && utilityBar}
      </main>
    );
  }

  // Browser/preview fallback for Settings: renders cleanly as a standalone full-viewport view
  // WITHOUT gluing Super Panel ContextBanner, SearchBar, or StatusBar around it!
  // (In native Tauri runtime, clicking ⚙ 设置 opens a real independent OS Settings window.)
  if (subpanel?.kind === "setup_update") {
    return (
      <main className="super-panel is-settings-preview" onKeyDown={handleKeyDown}>
        <SetupUpdatePanel
          api={api}
          appVersion={appVersion}
          actionsConfig={actionsConfig}
          settings={settings}
          contextMenuStatus={contextMenuStatus}
          ahkDetected={ahkDetected}
          ahkElevatedAboveSelf={ahkElevatedAboveSelf}
          isElevated={isElevated}
          rawInputActive={rawInputActive}
          autostartEnabled={autostartEnabled}
          latestUpdate={latestUpdate}
          updateProgress={updateProgress}
          topmostWindows={topmostWindows}
          onUnpinTopmostWindow={(hwnd) => void handleUnpinTopmostWindow(hwnd)}
          onUnpinAllTopmost={() => void handleUnpinAllTopmost()}
          initialTab={subpanel.initialTab}
          toast={toast}
          onActionsConfigChanged={setActionsConfig}
          onSettingsChanged={setSettings}
          onAutostartChanged={setAutostartEnabled}
          onToggleContextMenu={handleToggleContextMenu}
          onUpdateChecked={setLatestUpdate}
          onToast={showToast}
          onBack={() => {
            setSubpanel(null);
            inputRef.current?.focus();
          }}
        />
      </main>
    );
  }

  return (
    <main
      className="super-panel"
      onKeyDown={handleKeyDown}
      onWheel={(e) => {
        if (performance.now() < suppressWheelUntilRef.current) {
          e.preventDefault();
          e.stopPropagation();
        }
      }}
    >
      <ContextBanner
        context={context}
        pinned={panelPinned}
        autoHideOnBlur={autoHideOnBlur}
        showElevatedAhkHint={showElevatedAhkHint}
        availableUpdate={latestUpdate}
        topmostWindows={topmostWindows}
        topmostDrawerOpen={topmostDrawerOpen}
        onToggleTopmostDrawer={() => setTopmostDrawerOpen((v) => !v)}
        onUnpinTopmostWindow={(hwnd) => void handleUnpinTopmostWindow(hwnd)}
        onUnpinAllTopmost={() => void handleUnpinAllTopmost()}
        onOpenToolsSettings={() => handleOpenSettingsTab("tools")}
        onCopyPixel={(hex) => void handleCopyText(hex, `色值 ${hex}`)}
        onTogglePin={() => void handleTogglePin()}
        onClose={() => void api.hidePanelAndRestoreFocus()}
        onRelaunchAsAdmin={() => void handleRelaunchAsAdmin()}
        onDismissElevatedAhkHint={() => {
          setAhkTipDismissed(true);
          try {
            window.localStorage.setItem("omni.dismissElevatedAhkBanner.v1", "1");
          } catch {
            // ignore storage errors
          }
        }}
        onApplyUpdate={() => void handleApplyUpdateQuick()}
      />

      {!subpanel && (
        <>
          <div className="search-bar-wrap">
            <span className="search-glyph" aria-hidden="true">
              ⌘
            </span>
            <input
              ref={inputRef}
              className="search-input"
              type="text"
              aria-label="搜索动作或输入前缀指令"
              placeholder="搜索动作、拼音首字母，或输入 ai <词> / beg <词> / ocr / snip 直达…"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setSelectedIndex(0);
              }}
            />
            {query && (
              <button
                type="button"
                className="clear-btn"
                aria-label="清空搜索"
                onClick={() => {
                  setQuery("");
                  inputRef.current?.focus();
                }}
              >
                ✕
              </button>
            )}
          </div>

          <div className="filter-tabs" role="tablist" aria-label="动作分类筛选">
            {TABS.map((t) => (
              <button
                key={t.id}
                type="button"
                role="tab"
                aria-selected={activeTab === t.id}
                className={`filter-tab ${activeTab === t.id ? "is-active" : ""}`}
                onClick={() => {
                  setActiveTab(t.id);
                  setSelectedIndex(0);
                  inputRef.current?.focus();
                }}
              >
                {t.label}
              </button>
            ))}
          </div>
        </>
      )}

      {toast && (
        <div
          className={`toast-bar ${toast.ok ? "toast-ok" : "toast-err"}`}
          role="status"
          data-testid="toast-bar"
        >
          {toast.ok ? "✓" : "!"} {toast.message}
        </div>
      )}

      <div className="panel-body" ref={listRef}>
        {subpanel?.kind === "ask_compose" ? (
          <AskComposePanel
            quotedText={subpanel.quotedText}
            initialTargetActionId={subpanel.initialTargetActionId}
            actions={actionsConfig.actions}
            urlMaxEncodedChars={actionsConfig.settings.urlMaxEncodedChars ?? 1800}
            urlOverflowPolicy={actionsConfig.settings.urlOverflowPolicy ?? "ask"}
            quickPrompts={
              settings.askQuickPrompts !== undefined
                ? settings.askQuickPrompts
                : DEFAULT_ASK_QUICK_PROMPTS
            }
            chipClickMode={settings.askChipClickMode === "fill" ? "fill" : "send"}
            defaultTarget={settings.askDefaultTarget ?? "last_used"}
            lastTargetActionId={settings.askLastTargetActionId}
            defaultOpenContainer={settings.urlOpenContainer === "popup" ? "popup" : "tab"}
            onUpdateAskPreferences={handleUpdateAskPreferences}
            onOpenAskSettings={() => handleOpenSettingsTab("ask_prompts")}
            onSubmit={(targetActionId, combinedText, openContainerOverride) => {
              const target = actionsConfig.actions.find((a) => a.id === targetActionId);
              directResultModalRef.current = false;
              setSubpanel(null);
              if (target) {
                void runAction(target, {
                  overrideText: combinedText,
                  skipAskCompose: true,
                  openContainerOverride,
                });
              }
            }}
            onCancel={dismissSubpanelOrClose}
          />
        ) : subpanel?.kind === "longtext" ? (
          <LongTextModal
            actionName={subpanel.actionName}
            outcome={subpanel.outcome}
            onConfirmTruncate={(remember) => {
              const target = actionsConfig.actions.find((a) => a.id === subpanel.actionId);
              const overrideText = subpanel.overrideText;
              directResultModalRef.current = false;
              setSubpanel(null);
              if (remember) {
                void api
                  .updateTriggerSettings({ urlOverflowPolicy: "truncate" })
                  .then((updated) => setActionsConfig(updated))
                  .catch(() => {});
              }
              if (target) {
                void runAction(target, { overrideText, forceTruncateUrl: true });
              }
            }}
            onCopyAndOpenBase={(remember) => {
              const target = actionsConfig.actions.find((a) => a.id === subpanel.actionId);
              const overrideText = subpanel.overrideText;
              directResultModalRef.current = false;
              setSubpanel(null);
              if (remember) {
                void api
                  .updateTriggerSettings({ urlOverflowPolicy: "copy_and_open_base" })
                  .then((updated) => setActionsConfig(updated))
                  .catch(() => {});
              }
              if (target) {
                void runAction(target, { overrideText, copyAndOpenBaseUrl: true });
              }
            }}
            onCancel={dismissSubpanelOrClose}
          />
        ) : subpanel?.kind === "buerguo" ? (
          <BuErGuoPanel
            query={subpanel.query}
            hits={subpanel.hits}
            offline={subpanel.offline}
            message={subpanel.message}
            onOpenUri={(uri) => {
              void api.openExternalUrl(uri).then(() => {
                if (isTauriRuntime()) void api.hidePanelAndRestoreFocus();
              });
            }}
            onFallbackGoogleAi={(q) => runActionById("google-ai-search", q)}
            onBack={() => {
              setSubpanel(null);
              inputRef.current?.focus();
            }}
          />
        ) : subpanel?.kind === "ocr" ? (
          <OcrPanel
            result={subpanel.result}
            onCopyText={(txt) => void handleCopyText(txt, "OCR 识别文本")}
            onSearchGoogleAi={(txt) => runActionById("google-ai-search", txt)}
            onSearchBuErGuo={(txt) => runActionById("obsidian-buerguo", txt)}
            onSendToInbox={(txt) => runActionById("obsidian-inbox", txt)}
            onHandoffToVlm={(ocr, txt) => void handleHandoffOcrToVlm(ocr, txt)}
            onResnipOcr={() =>
              void api.startSnipSession("ocr").catch((err) => showToast(false, String(err)))
            }
            onBack={() => {
              setSubpanel(null);
              inputRef.current?.focus();
            }}
          />
        ) : subpanel?.kind === "qr" ? (
          <QrPanel
            result={subpanel.result}
            onOpenUrl={(url) => {
              void api.openExternalUrl(url).then(() => {
                if (isTauriRuntime()) void api.hidePanelAndRestoreFocus();
              });
            }}
            onCopyText={(txt) => void handleCopyText(txt, "二维码内容")}
            onSearchGoogleAi={(txt) => runActionById("google-ai-search", txt)}
            onSendToInbox={(txt) => runActionById("obsidian-inbox", txt)}
            onResnipQr={() =>
              void api.startSnipSession("qr").catch((err) => showToast(false, String(err)))
            }
            onBack={() => {
              setSubpanel(null);
              inputRef.current?.focus();
            }}
          />
        ) : subpanel?.kind === "vlm" ? (
          <VlmBubblePanel
            api={api}
            initialData={subpanel.data}
            onCopyText={(txt, label) => void handleCopyText(txt, label)}
            onSendToInbox={(txt) => runActionById("obsidian-inbox", txt)}
            onOpenExternalUrl={(url) => void api.openExternalUrl(url)}
            onToast={showToast}
            onBack={() => {
              setSubpanel(null);
              inputRef.current?.focus();
            }}
          />
        ) : subpanel?.kind === "file_process" ? (
          <FileProcessPanel
            api={api}
            data={subpanel.data}
            onCopyText={(txt) => void handleCopyText(txt)}
            onSendToInbox={(txt) => runActionById("obsidian-inbox", txt)}
            onOpenVlmFromPdf={(res) => applyExecutionResult(null, res)}
            onRunOcrForPath={(p) =>
              void api
                .runOcrOnContext(undefined, p)
                .then((ocr) => setSubpanel({ kind: "ocr", result: ocr }))
                .catch((err) => showToast(false, String(err)))
            }
            onRunQrForPath={(p) =>
              void api
                .decodeQrCurrentContext(p)
                .then((qr) => setSubpanel({ kind: "qr", result: qr }))
                .catch((err) => showToast(false, String(err)))
            }
            onToast={showToast}
            onBack={() => {
              setSubpanel(null);
              inputRef.current?.focus();
            }}
          />
        ) : funnel.groups.length === 0 ? (
          <div className="empty-state" data-testid="empty-actions">
            <p>没有匹配的动作</p>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => runActionById("google-ai-search", query || context.text || "")}
            >
              直接用 Google AI 搜索 (udm=50)
            </button>
          </div>
        ) : (
          <div className="action-groups" role="listbox" aria-label="可用动作列表">
            {funnel.groups.map((group) => (
              <section key={group.id} className="action-group">
                <div className="group-heading">{group.label}</div>
                {group.items.map((action) => {
                  const idx = runningFlatIdx++;
                  return (
                    <ActionRow
                      key={action.id}
                      action={action}
                      selected={idx === selectedIndex}
                      prefixArg={
                        funnel.prefixDispatch?.action.id === action.id
                          ? funnel.prefixDispatch.argument
                          : undefined
                      }
                      onSelect={() => setSelectedIndex(idx)}
                      onExecute={() =>
                        void runAction(action, {
                          overrideText: funnel.prefixDispatch?.argument || undefined,
                        })
                      }
                    />
                  );
                })}
              </section>
            ))}
          </div>
        )}
      </div>

      <StatusBar
        bridgeStatus={bridgeStatus}
        contextMenuStatus={contextMenuStatus}
        theme={settings.theme}
        hasUpdate={Boolean(latestUpdate?.hasUpdate)}
        onProbeBridge={handleProbeBridge}
        onOpenSetupUpdate={() => handleOpenSettingsTab()}
        onOpenActionsYaml={() => void api.openActionsYaml()}
        onToggleContextMenu={handleToggleContextMenu}
        onCycleTheme={handleCycleTheme}
      />
    </main>
  );
}

export default App;
