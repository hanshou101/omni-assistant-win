import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ActionRow } from "./components/ActionRow";
import { BuErGuoPanel } from "./components/BuErGuoPanel";
import { ContextBanner } from "./components/ContextBanner";
import { LongTextModal } from "./components/LongTextModal";
import { StatusBar } from "./components/StatusBar";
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
  LocalSettings,
  UrlExpansionOutcome,
} from "./types/protocol";

const PREVIEW_ACTIONS_CONFIG: ActionsConfig = {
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
      prefix: "vs",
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
      description: "在面板内即时检索个人避坑条目，未命中可一键转 Google AI",
      prefix: "bg",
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
      id: "win-toggle-topmost",
      name: "置顶 / 取消置顶当前窗口",
      description: "切换触发前前景窗口的 HWND_TOPMOST 置顶状态",
      prefix: "top",
      icon: "pin",
      layer: "L1",
      pinToSuperPanel: true,
      contexts: ["empty", "window", "text", "url", "files", "image"],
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
};

const TABS: { id: PanelFilterTab; label: string }[] = [
  { id: "all", label: "智能推荐" },
  { id: "L1", label: "L1 独立" },
  { id: "L2", label: "Obsidian" },
  { id: "wave2", label: "Wave 2 槽位" },
];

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
  const [buerguoState, setBuerguoState] = useState<{
    query: string;
    hits: BuErGuoHit[];
    offline: boolean;
    message?: string;
  } | null>(null);
  const [longTextPrompt, setLongTextPrompt] = useState<{
    actionId: string;
    actionName: string;
    overrideText?: string;
    outcome: Extract<UrlExpansionOutcome, { status: "exceeds_limit" }>;
  } | null>(null);

  const showToast = useCallback((ok: boolean, message: string) => {
    setToast({ ok, message });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 3200);
    return () => window.clearTimeout(timer);
  }, [toast]);

  // Apply theme attribute to document root
  useEffect(() => {
    const root = document.documentElement;
    if (settings.theme === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", settings.theme);
    }
  }, [settings.theme]);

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
        } catch (err) {
          if (active) showToast(false, `初始化状态加载失败: ${String(err)}`);
        }
      }

      const subs = await Promise.all([
        api.onContextUpdated((payload) => {
          setContext(payload);
          setQuery("");
          setActiveTab("all");
          setSelectedIndex(0);
          setBuerguoState(null);
          setLongTextPrompt(null);
          window.setTimeout(() => inputRef.current?.focus(), 0);
        }),
        api.onActionsUpdated((cfg) => {
          setActionsConfig(cfg);
          showToast(true, "actions.yaml 已热重载生效");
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
      ]);
      unlisteners.push(...subs);
    };

    void load();
    inputRef.current?.focus();

    return () => {
      active = false;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [api, injectedApi, showToast]);

  const funnel = useMemo(
    () => buildActionFunnel(actionsConfig, context.kind, query, activeTab),
    [actionsConfig, context.kind, query, activeTab],
  );

  // Keep selectedIndex clamped whenever filtered list changes
  useEffect(() => {
    setSelectedIndex((prev) => {
      if (funnel.flatItems.length === 0) return 0;
      return Math.min(prev, funnel.flatItems.length - 1);
    });
  }, [funnel.flatItems.length]);

  const handleActionResult = useCallback(
    (
      action: ActionItem,
      res: ActionExecutionResult,
      overrideText?: string,
    ) => {
      switch (res.kind) {
        case "opened_urls":
          showToast(true, res.message);
          if (isTauriRuntime()) {
            void api.hidePanelAndRestoreFocus();
          }
          break;
        case "url_length_exceeded":
          setLongTextPrompt({
            actionId: res.actionId,
            actionName: res.actionName,
            overrideText,
            outcome: res.outcome,
          });
          break;
        case "bu_er_guo_results":
          setBuerguoState({
            query: res.query,
            hits: res.hits,
            offline: res.offline,
            message: res.message,
          });
          break;
        case "wave2_extension_slot":
          showToast(true, res.message);
          break;
        case "message":
          showToast(res.ok, res.message);
          if (res.ok && action.kind === "win_system" && isTauriRuntime()) {
            void api.hidePanelAndRestoreFocus();
          }
          break;
      }
    },
    [api, showToast],
  );

  const runAction = useCallback(
    async (
      action: ActionItem,
      options?: {
        overrideText?: string;
        forceTruncateUrl?: boolean;
        copyAndOpenBaseUrl?: boolean;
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
        });
        handleActionResult(action, result, options?.overrideText);
      } catch (err) {
        showToast(false, `执行失败: ${String(err)}`);
      } finally {
        setExecuting(false);
      }
    },
    [api, executing, handleActionResult, showToast],
  );

  const executeSelected = useCallback(() => {
    const target = funnel.flatItems[selectedIndex];
    if (!target) return;
    const overrideText = funnel.prefixDispatch?.argument || undefined;
    void runAction(target, { overrideText });
  }, [funnel.flatItems, funnel.prefixDispatch, runAction, selectedIndex]);

  const handleFallbackGoogleAi = useCallback(
    (fallbackQuery: string) => {
      const googleAction = actionsConfig.actions.find((a) => a.id === "google-ai-search");
      if (!googleAction) {
        showToast(false, "未在 actions.yaml 中找到 google-ai-search 动作");
        return;
      }
      setBuerguoState(null);
      void runAction(googleAction, { overrideText: fallbackQuery });
    },
    [actionsConfig.actions, runAction, showToast],
  );

  // Global keyboard handling inside Super Panel
  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        if (longTextPrompt) {
          setLongTextPrompt(null);
          inputRef.current?.focus();
          return;
        }
        if (buerguoState) {
          setBuerguoState(null);
          inputRef.current?.focus();
          return;
        }
        void api.hidePanelAndRestoreFocus();
        return;
      }

      if (longTextPrompt || buerguoState) {
        if (e.key === "Enter" && buerguoState && buerguoState.hits.length === 0) {
          e.preventDefault();
          handleFallbackGoogleAi(buerguoState.query);
        }
        return;
      }

      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((prev) =>
          funnel.flatItems.length === 0 ? 0 : (prev + 1) % funnel.flatItems.length,
        );
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((prev) =>
          funnel.flatItems.length === 0
            ? 0
            : (prev - 1 + funnel.flatItems.length) % funnel.flatItems.length,
        );
      } else if (e.key === "Enter") {
        e.preventDefault();
        executeSelected();
      } else if (e.key === "Tab") {
        e.preventDefault();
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
      buerguoState,
      executeSelected,
      funnel.flatItems.length,
      handleFallbackGoogleAi,
      longTextPrompt,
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

  const handleCopyPixel = async (hex: string) => {
    try {
      await api.copyToClipboard(hex);
      showToast(true, `已复制色值 ${hex}`);
    } catch (err) {
      showToast(false, `复制色值失败: ${String(err)}`);
    }
  };

  let runningFlatIdx = 0;

  return (
    <main className="super-panel" onKeyDown={handleKeyDown}>
      <ContextBanner context={context} onCopyPixel={handleCopyPixel} />

      <div className="search-bar-wrap">
        <span className="search-glyph" aria-hidden="true">
          ⌘
        </span>
        <input
          ref={inputRef}
          className="search-input"
          type="text"
          aria-label="搜索动作或输入前缀指令"
          placeholder="搜索动作、拼音首字母，或输入 ai <词> / bg <词> 直达…"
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

      {!buerguoState && !longTextPrompt && (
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
        {longTextPrompt ? (
          <LongTextModal
            actionName={longTextPrompt.actionName}
            outcome={longTextPrompt.outcome}
            onConfirmTruncate={() => {
              const target = actionsConfig.actions.find((a) => a.id === longTextPrompt.actionId);
              const overrideText = longTextPrompt.overrideText;
              setLongTextPrompt(null);
              if (target) {
                void runAction(target, { overrideText, forceTruncateUrl: true });
              }
            }}
            onCopyAndOpenBase={() => {
              const target = actionsConfig.actions.find((a) => a.id === longTextPrompt.actionId);
              const overrideText = longTextPrompt.overrideText;
              setLongTextPrompt(null);
              if (target) {
                void runAction(target, { overrideText, copyAndOpenBaseUrl: true });
              }
            }}
            onCancel={() => {
              setLongTextPrompt(null);
              inputRef.current?.focus();
            }}
          />
        ) : buerguoState ? (
          <BuErGuoPanel
            query={buerguoState.query}
            hits={buerguoState.hits}
            offline={buerguoState.offline}
            message={buerguoState.message}
            onOpenUri={(uri) => {
              void api.openExternalUrl(uri).then(() => {
                if (isTauriRuntime()) void api.hidePanelAndRestoreFocus();
              });
            }}
            onFallbackGoogleAi={handleFallbackGoogleAi}
            onBack={() => {
              setBuerguoState(null);
              inputRef.current?.focus();
            }}
          />
        ) : funnel.groups.length === 0 ? (
          <div className="empty-state" data-testid="empty-actions">
            <p>没有匹配的动作</p>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => handleFallbackGoogleAi(query || context.text || "")}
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
        onProbeBridge={handleProbeBridge}
        onOpenActionsYaml={() => void api.openActionsYaml()}
        onToggleContextMenu={handleToggleContextMenu}
        onCycleTheme={handleCycleTheme}
      />
    </main>
  );
}

export default App;
