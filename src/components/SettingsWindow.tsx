import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { DEFAULT_ASK_QUICK_PROMPTS } from "../lib/askPrompts";
import { parseSettingsTab, type SettingsTabId } from "../lib/settingsTabs";
import { createTauriBridgeApi, isTauriRuntime, type OmniBridgeApi } from "../lib/tauriBridge";
import type {
  ActionsConfig,
  ContextMenuStatus,
  LocalSettings,
  TopmostWindowInfo,
  UpdateCheckResult,
  UpdateProgressEvent,
} from "../types/protocol";
import { SetupUpdatePanel } from "./SetupUpdatePanel";

const DEFAULT_PREVIEW_ACTIONS: ActionsConfig = {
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
    urlOpenMode: "direct_url",
    urlOverflowPolicy: "ask",
  },
  actions: [],
};

const DEFAULT_PREVIEW_SETTINGS: LocalSettings = {
  theme: "system",
  autoCheckUpdate: true,
  autoInstallUpdate: false,
  enableWebviewLowMemory: false,
  webviewLowMemoryDelaySecs: 60,
  extraTerminalBlacklist: [],
  urlBrowser: "system",
  urlBrowserPath: "",
  askQuickPrompts: DEFAULT_ASK_QUICK_PROMPTS,
  askChipClickMode: "send",
  askDefaultTarget: "last_used",
  urlOpenContainer: "tab",
  quickPopupEngine: "browser_app",
  quickPopupWidth: 540,
  quickPopupHeight: 640,
  ocrPopupMode: "side_popup",
  ocrAutoCopy: false,
  ocrPopupWidth: 468,
  ocrPopupHeight: 340,
  topmostHudEnabled: true,
  topmostBorderEnabled: true,
  topmostBadgeEnabled: true,
  topmostBorderColor: "#2F81F7",
  pluginMarketSources: [],
};

interface SettingsWindowProps {
  api?: OmniBridgeApi;
  initialTab?: SettingsTabId;
}

export function SettingsWindow({ api: injectedApi, initialTab }: SettingsWindowProps) {
  const api = useMemo(() => injectedApi ?? createTauriBridgeApi(), [injectedApi]);
  const [appVersion, setAppVersion] = useState("0.2.8");
  const [topmostWindows, setTopmostWindows] = useState<TopmostWindowInfo[]>([]);
  const [activeTabOverride, setActiveTabOverride] = useState<SettingsTabId | undefined>(initialTab);
  const [actionsConfig, setActionsConfig] = useState<ActionsConfig>(DEFAULT_PREVIEW_ACTIONS);
  const [settings, setSettings] = useState<LocalSettings>(DEFAULT_PREVIEW_SETTINGS);
  const [contextMenuStatus, setContextMenuStatus] = useState<ContextMenuStatus>({
    installed: false,
    installedRoots: [],
    missingRoots: [],
  });
  const [ahkDetected, setAhkDetected] = useState(false);
  const [ahkElevatedAboveSelf, setAhkElevatedAboveSelf] = useState(false);
  const [isElevated, setIsElevated] = useState(false);
  const [rawInputActive, setRawInputActive] = useState(false);
  const [autostartEnabled, setAutostartEnabled] = useState(false);
  const [latestUpdate, setLatestUpdate] = useState<UpdateCheckResult | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressEvent | null>(null);
  const [toast, setToast] = useState<{ ok: boolean; message: string } | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback((ok: boolean, message: string) => {
    setToast({ ok, message });
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 3600);
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    if (settings.theme === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", settings.theme);
    }
  }, [settings.theme]);

  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    const init = async () => {
      if (injectedApi || isTauriRuntime()) {
        try {
          const boot = await api.getBootstrapState();
          if (!active) return;
          if (boot.appVersion) setAppVersion(boot.appVersion);
          setActionsConfig(boot.actionsConfig);
          setSettings(boot.settings);
          setContextMenuStatus(boot.contextMenuStatus);
          setAhkDetected(Boolean(boot.ahkDetected));
          setAhkElevatedAboveSelf(Boolean(boot.ahkElevatedAboveSelf));
          setIsElevated(Boolean(boot.isElevated));
          setRawInputActive(Boolean(boot.rawInputActive));
          setAutostartEnabled(Boolean(boot.autostartEnabled));
          setLatestUpdate(boot.latestUpdate ?? null);
          setTopmostWindows(boot.topmostWindows ?? []);
        } catch (err) {
          showToast(false, `加载设置失败: ${String(err)}`);
        }
      }

      const subs = await Promise.all([
        api.onActionsUpdated((cfg) => {
          if (active) setActionsConfig(cfg);
        }),
        api.onSettingsUpdated((s) => {
          if (active) setSettings(s);
        }),
        api.onSettingsNavigate((rawTab) => {
          if (!active) return;
          const parsed = parseSettingsTab(rawTab);
          if (parsed) {
            setActiveTabOverride(parsed);
          }
        }),
        api.onUpdateAvailable((info) => {
          if (active) setLatestUpdate(info);
        }),
        api.onUpdateProgress((prog) => {
          if (active) setUpdateProgress(prog);
        }),
        api.onTopmostUpdated((snap) => {
          if (active) setTopmostWindows(snap.windows ?? []);
        }),
      ]);
      unlisteners.push(...subs);
    };

    void init();
    return () => {
      active = false;
      for (const u of unlisteners) u();
    };
  }, [api, injectedApi, showToast]);

  const handleToggleContextMenu = useCallback(async () => {
    try {
      const next = contextMenuStatus.installed
        ? await api.uninstallContextMenu()
        : await api.installContextMenu();
      setContextMenuStatus(next);
      showToast(true, next.installed ? "已安装 Win10 原生右键菜单" : "已卸载 Win10 原生右键菜单");
    } catch (err) {
      showToast(false, String(err));
    }
  }, [api, contextMenuStatus.installed, showToast]);

  const handleUnpinTopmostWindow = useCallback(
    async (hwnd: number) => {
      try {
        const snap = await api.setWindowTopmost(hwnd, false, true);
        setTopmostWindows(snap.windows ?? []);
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
      showToast(true, count > 0 ? `已一键取消全部 ${count} 个窗口置顶` : "当前无已置顶窗口");
    } catch (err) {
      showToast(false, `取消置顶失败: ${String(err)}`);
    }
  }, [api, showToast]);

  return (
    <div className="settings-standalone-root" data-testid="settings-standalone-window">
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
        standalone
        initialTab={activeTabOverride ?? initialTab}
        toast={toast}
        onActionsConfigChanged={setActionsConfig}
        onSettingsChanged={setSettings}
        onAutostartChanged={setAutostartEnabled}
        onToggleContextMenu={() => void handleToggleContextMenu()}
        onUpdateChecked={setLatestUpdate}
        onToast={showToast}
      />
    </div>
  );
}
