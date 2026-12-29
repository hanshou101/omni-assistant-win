import { useEffect, useMemo, useRef, useState } from "react";
import {
  composeAskPayload,
  createQuickPrompt,
  DEFAULT_ASK_QUICK_PROMPTS,
  deleteQuickPrompt,
  moveQuickPrompt,
  updateQuickPrompt,
} from "../lib/askPrompts";
import {
  DEFAULT_SETTINGS_TAB,
  SETTINGS_TABS,
  type SettingsTabId,
} from "../lib/settingsTabs";
import type { OmniBridgeApi } from "../lib/tauriBridge";
import type {
  ActionsConfig,
  AskQuickPrompt,
  ContextMenuStatus,
  LocalSettings,
  ObsidianVaultInfo,
  TopmostWindowInfo,
  UpdateAskPreferencesRequest,
  UpdateCheckResult,
  UpdateProgressEvent,
} from "../types/protocol";

import { PluginMarketplaceTab } from "./PluginMarketplaceTab";
import { RadialActionsConfigTab } from "./RadialActionsConfigTab";

export type { SettingsTabId };

interface SetupUpdatePanelProps {
  api: OmniBridgeApi;
  appVersion: string;
  actionsConfig: ActionsConfig;
  settings: LocalSettings;
  contextMenuStatus?: ContextMenuStatus;
  ahkDetected: boolean;
  ahkElevatedAboveSelf: boolean;
  isElevated: boolean;
  rawInputActive: boolean;
  autostartEnabled: boolean;
  latestUpdate: UpdateCheckResult | null;
  updateProgress: UpdateProgressEvent | null;
  topmostWindows?: TopmostWindowInfo[];
  onUnpinTopmostWindow?: (hwnd: number) => void;
  onUnpinAllTopmost?: () => void;
  standalone?: boolean;
  initialTab?: SettingsTabId;
  toast?: { ok: boolean; message: string } | null;
  onActionsConfigChanged: (cfg: ActionsConfig) => void;
  onSettingsChanged: (next: LocalSettings) => void;
  onAutostartChanged: (enabled: boolean) => void;
  onToggleContextMenu?: () => void;
  onUpdateChecked: (info: UpdateCheckResult) => void;
  onToast: (ok: boolean, message: string) => void;
  onBack?: () => void;
}

export function SetupUpdatePanel({
  api,
  appVersion,
  actionsConfig,
  settings,
  contextMenuStatus,
  ahkDetected,
  ahkElevatedAboveSelf,
  isElevated,
  rawInputActive,
  autostartEnabled,
  latestUpdate,
  updateProgress,
  topmostWindows = [],
  onUnpinTopmostWindow,
  onUnpinAllTopmost,
  standalone = false,
  initialTab = DEFAULT_SETTINGS_TAB,
  toast = null,
  onActionsConfigChanged,
  onSettingsChanged,
  onAutostartChanged,
  onToggleContextMenu,
  onUpdateChecked,
  onToast,
  onBack,
}: SetupUpdatePanelProps) {
  const [activeTab, setActiveTab] = useState<SettingsTabId>(initialTab);
  const contentRef = useRef<HTMLElement>(null);
  const tabButtonRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [applyingUpdate, setApplyingUpdate] = useState(false);

  const [vaults, setVaults] = useState<ObsidianVaultInfo[]>([]);
  const [loadingVaults, setLoadingVaults] = useState(false);
  const [vaultPathInput, setVaultPathInput] = useState(settings.vaultPath ?? "");
  const [sourceKind, setSourceKind] = useState<"local_dir" | "remote_base_url">(
    settings.pluginSourceKind === "remote_base_url" ? "remote_base_url" : "local_dir",
  );
  const [sourceLocation, setSourceLocation] = useState(settings.pluginSourceLocation ?? "");
  const [sourceToken, setSourceToken] = useState("");
  const [autoSyncPlugin, setAutoSyncPlugin] = useState(Boolean(settings.pluginSourceAutoSync));
  const [syncingPlugin, setSyncingPlugin] = useState(false);

  const [customBrowserInput, setCustomBrowserInput] = useState(settings.urlBrowserPath ?? "");

  // Ask Quick Prompts inline editor state
  const [promptEditor, setPromptEditor] = useState<
    { mode: "add"; label: string; prompt: string } | { mode: "edit"; id: string; label: string; prompt: string } | null
  >(null);
  const [confirmResetPrompts, setConfirmResetPrompts] = useState(false);

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    if (contentRef.current) {
      contentRef.current.scrollTop = 0;
    }
  }, [activeTab]);

  useEffect(() => {
    setCustomBrowserInput(settings.urlBrowserPath ?? "");
  }, [settings.urlBrowserPath]);

  useEffect(() => {
    if (!confirmResetPrompts) return;
    const t = window.setTimeout(() => setConfirmResetPrompts(false), 4000);
    return () => window.clearTimeout(t);
  }, [confirmResetPrompts]);

  const askQuickPrompts: AskQuickPrompt[] =
    settings.askQuickPrompts !== undefined ? settings.askQuickPrompts : DEFAULT_ASK_QUICK_PROMPTS;
  const askChipClickMode: "send" | "fill" =
    settings.askChipClickMode === "fill" ? "fill" : "send";
  const askDefaultTarget = settings.askDefaultTarget ?? "last_used";

  const askTargetOptions = useMemo(
    () =>
      actionsConfig.actions.filter(
        (a) => a.enabled !== false && (a.kind === "url" || a.kind === "url_multi"),
      ),
    [actionsConfig.actions],
  );

  const handleSaveAskPrefs = async (
    req: UpdateAskPreferencesRequest,
    okMsg = "补充提问设置已保存",
  ) => {
    try {
      const saved = await api.updateAskPreferences(req);
      onSettingsChanged(saved);
      onToast(true, okMsg);
    } catch (err) {
      onToast(false, `保存补充提问设置失败: ${String(err)}`);
    }
  };

  const handleSavePromptEditor = async () => {
    if (!promptEditor) return;
    if (!promptEditor.label.trim() && !promptEditor.prompt.trim()) return;
    const next =
      promptEditor.mode === "add"
        ? createQuickPrompt(askQuickPrompts, promptEditor.label, promptEditor.prompt)
        : updateQuickPrompt(
            askQuickPrompts,
            promptEditor.id,
            promptEditor.label,
            promptEditor.prompt,
          );
    await handleSaveAskPrefs(
      { quickPrompts: next },
      promptEditor.mode === "add" ? "已新增快捷提问项" : "已保存快捷提问修改",
    );
    setPromptEditor(null);
  };

  useEffect(() => {
    if (activeTab !== "obsidian") return;
    let active = true;
    setLoadingVaults(true);
    void api
      .discoverObsidianVaults()
      .then((list) => {
        if (!active) return;
        const safeList = Array.isArray(list) ? list : [];
        setVaults(safeList);
        if (!vaultPathInput && safeList.length > 0) {
          setVaultPathInput(safeList[0].path);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (active) setLoadingVaults(false);
      });
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api, activeTab]);

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    try {
      const info = await api.checkForUpdate();
      onUpdateChecked(info);
      onToast(
        true,
        info.hasUpdate
          ? `发现新版本 v${info.latestVersion}，可一键下载校验并重启更新`
          : `当前 v${info.currentVersion} 已是最新正式版`,
      );
    } catch (err) {
      onToast(false, `检查更新失败: ${String(err)}`);
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleApplyUpdate = async () => {
    setApplyingUpdate(true);
    try {
      const res = await api.applyUpdate();
      onToast(true, res.message);
    } catch (err) {
      onToast(false, `自动更新失败: ${String(err)}`);
    } finally {
      setApplyingUpdate(false);
    }
  };

  const handleSaveLocalSettings = async (patch: Partial<LocalSettings>, okMsg = "设置已保存") => {
    const next: LocalSettings = { ...settings, ...patch };
    try {
      const saved = await api.updateLocalSettings(next);
      onSettingsChanged(saved);
      onToast(true, okMsg);
    } catch (err) {
      onToast(false, `保存设置失败: ${String(err)}`);
    }
  };

  const handleSyncPlugin = async () => {
    if (!vaultPathInput.trim()) {
      onToast(false, "请先选择或填写 Obsidian 仓库目录");
      return;
    }
    if (!sourceLocation.trim()) {
      onToast(false, "请先填写插件来源目录（如 dist/omni-assistant）或远程 URL");
      return;
    }
    setSyncingPlugin(true);
    try {
      const res = await api.syncObsidianPlugin({
        vaultPath: vaultPathInput.trim(),
        kind: sourceKind,
        location: sourceLocation.trim(),
        authToken: sourceToken.trim() || undefined,
        autoSyncOnStartup: autoSyncPlugin,
      });
      onToast(true, res.message);
      setSourceToken("");
      const refreshed = await api.discoverObsidianVaults();
      setVaults(refreshed);
    } catch (err) {
      onToast(false, `同步 Obsidian 插件失败: ${String(err)}`);
    } finally {
      setSyncingPlugin(false);
    }
  };

  const handleTriggerToggle = async (
    patch: Parameters<OmniBridgeApi["updateTriggerSettings"]>[0],
    okMessage: string,
  ) => {
    try {
      const cfg = await api.updateTriggerSettings(patch);
      onActionsConfigChanged(cfg);
      onToast(true, okMessage);
    } catch (err) {
      onToast(false, `保存触发设置失败: ${String(err)}`);
    }
  };

  const handleToggleAutostart = async () => {
    try {
      const next = await api.setAutostartEnabled(!autostartEnabled);
      onAutostartChanged(next);
      onToast(true, next ? "已开启开机自启动" : "已关闭开机自启动");
    } catch (err) {
      onToast(false, String(err));
    }
  };

  const handleCreateStartMenu = async () => {
    try {
      const p = await api.createStartMenuShortcut();
      onToast(true, `已更新开始菜单快捷方式：${p}`);
    } catch (err) {
      onToast(false, String(err));
    }
  };

  const handleRelaunchAdmin = async () => {
    try {
      await api.relaunchAsAdmin();
      onToast(true, "正在以管理员权限重启...");
    } catch (err) {
      onToast(false, String(err));
    }
  };

  const handleUnpinSingleWindow = async (hwnd: number) => {
    if (onUnpinTopmostWindow) {
      onUnpinTopmostWindow(hwnd);
      return;
    }
    try {
      await api.setWindowTopmost(hwnd, false, true);
      onToast(true, "已取消该窗口置顶");
    } catch (err) {
      onToast(false, `取消置顶失败: ${String(err)}`);
    }
  };

  const handleTabListKeyDown = (e: React.KeyboardEvent, idx: number) => {
    let nextIdx: number | null = null;
    if (e.key === "ArrowDown") {
      nextIdx = (idx + 1) % SETTINGS_TABS.length;
    } else if (e.key === "ArrowUp") {
      nextIdx = (idx - 1 + SETTINGS_TABS.length) % SETTINGS_TABS.length;
    } else if (e.key === "Home") {
      nextIdx = 0;
    } else if (e.key === "End") {
      nextIdx = SETTINGS_TABS.length - 1;
    }
    if (nextIdx !== null) {
      e.preventDefault();
      const target = SETTINGS_TABS[nextIdx];
      setActiveTab(target.id);
      tabButtonRefs.current[target.id]?.focus();
    }
  };

  const s = actionsConfig.settings;
  const activeBrowser = settings.urlBrowser ?? "system";
  const activeContainer = settings.urlOpenContainer === "popup" ? "popup" : "tab";
  const activePopupEngine = settings.quickPopupEngine === "webview" ? "webview" : "browser_app";
  const activePopupW = settings.quickPopupWidth ?? 540;
  const activePopupH = settings.quickPopupHeight ?? 640;
  const activeOcrMode = settings.ocrPopupMode === "classic_panel" ? "classic_panel" : "side_popup";
  const activeOcrW = settings.ocrPopupWidth ?? 468;
  const activeOcrH = settings.ocrPopupHeight ?? 340;
  const sideEnabled = (s.sideButtonTrigger ?? "none") !== "none";

  return (
    <div
      className={`settings-shell ${standalone ? "is-standalone" : ""}`}
      data-testid="setup-update-panel"
    >
      {/* Left Navigation Sidebar */}
      <aside className="settings-sidebar" aria-label="设置分类">
        <div className="settings-brand">
          <div className="settings-brand-title">万能助手 · 设置</div>
          <div className="settings-brand-ver">
            <span>v{appVersion}</span>
            {rawInputActive && <span className="settings-mini-tag">Raw Input</span>}
            {ahkDetected && <span className="settings-mini-tag">AHK 共存</span>}
          </div>
        </div>

        <nav className="settings-nav" role="tablist" aria-orientation="vertical" aria-label="设置分类">
          {SETTINGS_TABS.map((item, idx) => {
            const isActive = activeTab === item.id;
            const showDot = item.id === "system" && Boolean(latestUpdate?.hasUpdate);
            return (
              <button
                key={item.id}
                ref={(el) => {
                  tabButtonRefs.current[item.id] = el;
                }}
                id={`settings-tab-${item.id}`}
                type="button"
                role="tab"
                aria-selected={isActive}
                tabIndex={isActive ? 0 : -1}
                data-testid={`settings-tab-${item.id}`}
                className={`settings-nav-item ${isActive ? "is-active" : ""}`}
                onClick={() => setActiveTab(item.id)}
                onKeyDown={(e) => handleTabListKeyDown(e, idx)}
              >
                <span className="settings-nav-icon" aria-hidden="true">
                  {item.icon}
                </span>
                <span className="settings-nav-text">
                  <span className="settings-nav-label">
                    {item.label}
                    {showDot && <span className="status-update-dot" aria-label="有新版本" />}
                  </span>
                  <span className="settings-nav-desc">{item.desc}</span>
                </span>
              </button>
            );
          })}
        </nav>

        <div className="settings-sidebar-footer">
          <button
            type="button"
            className="settings-footer-btn"
            onClick={() => void api.openActionsYaml()}
          >
            📄 编辑 actions.yaml
          </button>
          {!standalone && onBack && (
            <button
              type="button"
              className="settings-footer-btn is-primary-outline"
              data-testid="settings-back-btn"
              onClick={onBack}
            >
              ← 返回面板 (Esc)
            </button>
          )}
        </div>
      </aside>

      {/* Right Content Pane */}
      <section
        ref={contentRef}
        className="settings-content"
        role="tabpanel"
        aria-labelledby={`settings-tab-${activeTab}`}
      >
        {toast && (
          <div
            className={`toast-bar settings-toast ${toast.ok ? "toast-ok" : "toast-err"}`}
            role="status"
            aria-live="polite"
            data-testid="toast-bar"
          >
            {toast.ok ? "✓" : "!"} {toast.message}
          </div>
        )}

        {/* TAB 1: Trigger & Panel Behavior */}
        {activeTab === "interaction" && (
          <div className="settings-page" data-testid="setup-interaction-card">
            <header className="settings-page-header">
              <h2>唤起与面板</h2>
              <p>管理鼠标与键盘唤起方式及面板弹出行为；右键长按、中键与侧键共用同一套 8 方向轮盘规则。</p>
            </header>

            <div className="settings-callout">
              <div className="settings-callout-title">统一 8 方向轮盘触发规则（三键一致）</div>
              <div className="settings-callout-steps">
                <span>① 拖出外圈虚线 → 直接自动触发</span>
                <span>② 落在扇区内松手 → 触发该扇区</span>
                <span>③ 停在中心圆松手 → 纯取消，无副作用</span>
              </div>
            </div>

            <div className="settings-section-label">鼠标触发</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">长按右键</div>
                  <div className="setting-row-desc">
                    原地按住达设定时长唤起；短点保留系统菜单，短时拖动让给 AHK 滚屏
                  </div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="开启长按右键"
                      checked={s.longRightClickEnabled !== false}
                      onChange={(e) =>
                        void handleTriggerToggle(
                          { longRightClickEnabled: e.target.checked },
                          e.target.checked ? "已开启长按右键" : "已关闭长按右键",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                  <select
                    className="settings-select"
                    data-testid="select-long-right-mode"
                    disabled={s.longRightClickEnabled === false}
                    value={s.longRightClickMode ?? "radial_hover_exit"}
                    onChange={(e) =>
                      void handleTriggerToggle(
                        { longRightClickMode: e.target.value },
                        "已更新长按右键方式",
                      )
                    }
                  >
                    <option value="radial_hover_exit">8 方向轮盘（推荐）</option>
                    <option value="panel">直接弹出面板（老方式）</option>
                  </select>
                </div>
              </div>

              {s.longRightClickEnabled !== false && (
                <div className="setting-row is-subrow">
                  <div className="setting-row-info">
                    <div className="setting-row-title">长按右键触发时长</div>
                    <div className="setting-row-desc">越短越快，默认 260ms 兼顾速度与防误触</div>
                  </div>
                  <div className="setting-row-control">
                    <div className="seg-group" role="group" aria-label="长按判定时长">
                      {[220, 260, 340, 450].map((ms) => (
                        <button
                          key={ms}
                          type="button"
                          className={`seg-btn ${s.longRightClickMs === ms ? "is-active" : ""}`}
                          onClick={() =>
                            void handleTriggerToggle(
                              { longRightClickMs: ms },
                              `长按右键判定时长已设为 ${ms}ms`,
                            )
                          }
                        >
                          {ms}ms
                        </button>
                      ))}
                    </div>
                  </div>
                </div>
              )}

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">鼠标中键</div>
                  <div className="setting-row-desc">
                    按住或拖出中心圆启用统一 8 方向轮盘，原地轻点一下打开「指针即首项」面板
                  </div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="开启鼠标中键"
                      checked={s.middleClickEnabled}
                      onChange={(e) =>
                        void handleTriggerToggle(
                          { middleClickEnabled: e.target.checked },
                          e.target.checked ? "已开启鼠标中键" : "已关闭鼠标中键",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                  <select
                    className="settings-select"
                    data-testid="select-middle-mode"
                    disabled={!s.middleClickEnabled}
                    value={s.middleButtonMode ?? "radial_or_panel"}
                    onChange={(e) =>
                      void handleTriggerToggle(
                        { middleButtonMode: e.target.value },
                        "已更新鼠标中键方式",
                      )
                    }
                  >
                    <option value="radial_or_panel">按住轮盘 / 轻点开面板（推荐）</option>
                    <option value="radial_only">仅 8 方向轮盘</option>
                    <option value="panel_only">仅单击面板（老方式）</option>
                  </select>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">鼠标侧键（可选）</div>
                  <div className="setting-row-desc">绑定返回/前进侧键，与中键、右键共享同一套轮盘</div>
                </div>
                <div className="setting-row-control">
                  <select
                    className="settings-select is-compact"
                    data-testid="select-side-button"
                    value={s.sideButtonTrigger ?? "none"}
                    onChange={(e) =>
                      void handleTriggerToggle(
                        { sideButtonTrigger: e.target.value },
                        "已更新鼠标侧键绑定",
                      )
                    }
                  >
                    <option value="none">关闭</option>
                    <option value="xbutton1">侧键 1 (返回)</option>
                    <option value="xbutton2">侧键 2 (前进)</option>
                  </select>
                  {sideEnabled && (
                    <select
                      className="settings-select is-compact"
                      data-testid="select-side-button-mode"
                      value={s.sideButtonMode ?? "radial"}
                      onChange={(e) =>
                        void handleTriggerToggle(
                          { sideButtonMode: e.target.value },
                          "已更新侧键交互方式",
                        )
                      }
                    >
                      <option value="radial">8 方向轮盘</option>
                      <option value="panel">单击面板</option>
                    </select>
                  )}
                </div>
              </div>
            </div>

            <div className="settings-section-label">键盘触发</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">双击 Ctrl 唤起面板</div>
                  <div className="setting-row-desc">
                    默认关闭：微信输入法默认使用单按 Ctrl 切换中英文，易产生误触
                  </div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="双击 Ctrl 唤起面板"
                      data-testid="toggle-double-tap-ctrl"
                      checked={Boolean(s.doubleTapCtrlEnabled)}
                      onChange={(e) =>
                        void handleTriggerToggle(
                          { doubleTapCtrlEnabled: e.target.checked },
                          e.target.checked ? "已开启双击 Ctrl 唤起" : "已关闭双击 Ctrl 唤起",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>
            </div>

            <div className="settings-section-label">面板行为</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">面板弹出样式</div>
                  <div className="setting-row-desc">
                    紧凑面板将第 1 推荐项直接落在鼠标指针正下方，实现 0px 位移直点
                  </div>
                </div>
                <div className="setting-row-control">
                  <select
                    className="settings-select"
                    data-testid="select-panel-layout"
                    value={s.panelLayout ?? "compact_cursor_anchor"}
                    onChange={(e) =>
                      void handleTriggerToggle(
                        { panelLayout: e.target.value },
                        "已更新面板弹出样式",
                      )
                    }
                  >
                    <option value="compact_cursor_anchor">指针即首项 · 紧凑面板（推荐）</option>
                    <option value="classic_full">经典完整大面板（老样式）</option>
                  </select>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">点击外部自动关闭超级面板</div>
                  <div className="setting-row-desc">需要临时停留时可点面板右上角 📌 固定</div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="点击外部自动关闭超级面板"
                      data-testid="toggle-auto-hide-blur"
                      checked={s.autoHideOnBlur !== false}
                      onChange={(e) =>
                        void handleTriggerToggle(
                          { autoHideOnBlur: e.target.checked },
                          e.target.checked ? "已开启失焦自动关闭" : "已关闭失焦自动关闭",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">一键切换预设</div>
                  <div className="setting-row-desc">可随时在推荐方案与 v0.1.4 老方式之间切换</div>
                </div>
                <div className="setting-row-control">
                  <button
                    type="button"
                    className="btn-secondary"
                    data-testid="btn-preset-v020"
                    onClick={() =>
                      void handleTriggerToggle(
                        {
                          middleButtonMode: "radial_or_panel",
                          longRightClickMode: "radial_hover_exit",
                          panelLayout: "compact_cursor_anchor",
                          radialContextMode: "hybrid_anchored",
                        },
                        "已恢复推荐交互（统一轮盘 + 紧凑面板）",
                      )
                    }
                  >
                    ✨ 恢复推荐方案
                  </button>
                  <button
                    type="button"
                    className="btn-secondary"
                    data-testid="btn-preset-classic"
                    onClick={() =>
                      void handleTriggerToggle(
                        {
                          middleButtonMode: "panel_only",
                          longRightClickMode: "panel",
                          panelLayout: "classic_full",
                        },
                        "已切回 v0.1.4 经典老方式",
                      )
                    }
                  >
                    ↩ 切回老方式
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}

        {/* TAB 2: Per-Scene Radial Wheel & Action Catalog */}
        {activeTab === "radial_actions" && (
          <RadialActionsConfigTab
            api={api}
            actionsConfig={actionsConfig}
            onActionsConfigChanged={onActionsConfigChanged}
            onToast={onToast}
          />
        )}

        {/* TAB 3: Desktop Tools (TopMost Window Pinning + Region OCR / QR) */}
        {activeTab === "tools" && (
          <div className="settings-page" data-testid="settings-tools-page">
            <header className="settings-page-header">
              <h2>桌面工具</h2>
              <p>
                集中管理窗口置顶感知与已置顶清单，以及框选 OCR / 二维码等桌面小工具的展示与自动复制行为。
              </p>
            </header>

            <div className="settings-section-label">窗口置顶</div>
            <div className="settings-group" data-testid="settings-topmost-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">置顶切换弹出非抢焦撤销提示条</div>
                  <div className="setting-row-desc">
                    通过轮盘或面板置顶任意窗口时，在屏幕顶部弹出轻量提示并附带「撤销」按钮，误操作 0.5 秒一键退回
                  </div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="置顶切换弹出撤销提示条"
                      data-testid="toggle-topmost-hud"
                      checked={settings.topmostHudEnabled !== false}
                      onChange={(e) =>
                        void handleSaveLocalSettings(
                          { topmostHudEnabled: e.target.checked },
                          e.target.checked ? "已开启置顶撤销提示条" : "已关闭置顶撤销提示条",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">为已置顶窗口显示边框</div>
                  <div className="setting-row-desc">
                    为每个置顶中的窗口绘制透鼠标彩色细边框，一眼分辨哪些窗口处于置顶状态，绝不拦截点击
                  </div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="为已置顶窗口显示边框"
                      data-testid="toggle-topmost-border"
                      checked={settings.topmostBorderEnabled !== false}
                      onChange={(e) =>
                        void handleSaveLocalSettings(
                          { topmostBorderEnabled: e.target.checked },
                          e.target.checked ? "已开启置顶窗口彩色边框" : "已关闭置顶窗口彩色边框",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">窗口顶部显示可点「📌 已置顶」徽章</div>
                  <div className="setting-row-desc">
                    避开标题栏右上角三键区，悬停提示并左键单击即可直接取消该窗口置顶
                  </div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="显示已置顶窗口顶部徽章"
                      data-testid="toggle-topmost-badge"
                      checked={settings.topmostBadgeEnabled !== false}
                      onChange={(e) =>
                        void handleSaveLocalSettings(
                          { topmostBadgeEnabled: e.target.checked },
                          e.target.checked ? "已开启顶部已置顶徽章" : "已关闭顶部已置顶徽章",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>

              <div className="setting-row is-subrow">
                <div className="setting-row-info">
                  <div className="setting-row-title">边框与徽章强调色</div>
                  <div className="setting-row-desc">
                    选择与当前桌面壁纸对比度最清晰的标识颜色（实时生效，无需重启）
                  </div>
                </div>
                <div className="setting-row-control">
                  <div className="topmost-color-swatches" role="radiogroup" aria-label="置顶边框颜色">
                    {[
                      { hex: "#2F81F7", label: "科技蓝" },
                      { hex: "#F59E0B", label: "琥珀金" },
                      { hex: "#10B981", label: "翡翠绿" },
                      { hex: "#EF4444", label: "珊瑚红" },
                      { hex: "#8B5CF6", label: "极光紫" },
                    ].map((c) => {
                      const active =
                        (settings.topmostBorderColor ?? "#2F81F7").toUpperCase() === c.hex;
                      return (
                        <button
                          key={c.hex}
                          type="button"
                          role="radio"
                          aria-checked={active}
                          aria-label={c.label}
                          title={`${c.label} (${c.hex})`}
                          data-testid={`topmost-color-${c.hex.slice(1)}`}
                          className={`topmost-color-swatch ${active ? "is-selected" : ""}`}
                          style={{ backgroundColor: c.hex }}
                          onClick={() =>
                            void handleSaveLocalSettings(
                              { topmostBorderColor: c.hex },
                              `置顶标识强调色已切换为${c.label}`,
                            )
                          }
                        />
                      );
                    })}
                  </div>
                </div>
              </div>

              <div className="setting-row is-subrow">
                <div className="setting-row-info">
                  <div className="setting-row-title">
                    当前已置顶窗口：{topmostWindows.length} 个
                  </div>
                  <div className="setting-row-desc">
                    也可随时在右下角系统托盘右键「📌 已置顶窗口」或超级面板顶部徽章中查看与取消
                  </div>
                </div>
                <div className="setting-row-control">
                  {onUnpinAllTopmost && (
                    <button
                      type="button"
                      className="btn-secondary"
                      data-testid="settings-unpin-all-btn"
                      disabled={topmostWindows.length === 0}
                      onClick={onUnpinAllTopmost}
                    >
                      🧹 一键取消全部置顶
                    </button>
                  )}
                </div>
              </div>

              {topmostWindows.length > 0 && (
                <div className="settings-topmost-list-wrap" data-testid="settings-topmost-list">
                  <ul className="settings-topmost-list" aria-label="当前已置顶窗口列表">
                    {topmostWindows.map((win) => {
                      const appShort = win.exe.replace(/\.exe$/i, "") || "窗口";
                      const titleText = win.title || "未命名窗口";
                      return (
                        <li
                          key={win.hwnd}
                          className="settings-topmost-item"
                          data-testid={`settings-topmost-item-${win.hwnd}`}
                        >
                          <span
                            className="settings-topmost-name"
                            title={`${win.exe} · ${titleText}`}
                          >
                            <span className="settings-topmost-app">[{appShort}]</span>{" "}
                            <span className="settings-topmost-title">{titleText}</span>
                            {win.isMinimized && (
                              <span className="settings-topmost-min-tag">已最小化</span>
                            )}
                          </span>
                          <button
                            type="button"
                            className="btn-secondary settings-topmost-unpin-btn"
                            data-testid={`settings-topmost-unpin-${win.hwnd}`}
                            aria-label={`取消置顶 ${titleText}`}
                            onClick={() => void handleUnpinSingleWindow(win.hwnd)}
                          >
                            取消置顶
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                </div>
              )}
            </div>

            <div className="settings-section-label">框选 OCR 与二维码</div>
            <div className="settings-group" data-testid="settings-ocr-tools-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">框选 OCR / 二维码结果展示方式</div>
                  <div className="setting-row-desc">
                    选区旁轻量浮窗会自动落在截图框外侧空档（绝不遮挡原图），看完失焦或 Esc 秒关，点「📌 钉住」可留桌面对照
                  </div>
                </div>
                <div className="setting-row-control">
                  <select
                    className="settings-select is-wide"
                    data-testid="select-ocr-popup-mode"
                    value={activeOcrMode}
                    onChange={(e) =>
                      void handleSaveLocalSettings(
                        { ocrPopupMode: e.target.value },
                        "已更新框选 OCR / 二维码结果展示方式",
                      )
                    }
                  >
                    <option value="side_popup">选区旁轻量浮窗快出（默认，不遮挡原图）</option>
                    <option value="classic_panel">经典完整大面板（620×540）</option>
                  </select>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">框选 OCR 识别后自动复制文本</div>
                  <div className="setting-row-desc">
                    开启后，框选松手瞬间识别完成即自动写入剪贴板，零点击直接 Ctrl+V 粘贴
                  </div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="框选 OCR 识别后自动复制文本"
                      data-testid="toggle-ocr-auto-copy"
                      checked={Boolean(settings.ocrAutoCopy)}
                      onChange={(e) =>
                        void handleSaveLocalSettings(
                          { ocrAutoCopy: e.target.checked },
                          e.target.checked ? "已开启 OCR 识别后自动复制" : "已关闭 OCR 自动复制",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>

              {activeOcrMode === "side_popup" && (
                <div className="setting-row is-subrow">
                  <div className="setting-row-info">
                    <div className="setting-row-title">工具浮窗记忆尺寸</div>
                    <div className="setting-row-desc">
                      当前记忆 {activeOcrW} × {activeOcrH} px（拖动浮窗边缘调整大小会自动记住）
                    </div>
                  </div>
                  <div className="setting-row-control">
                    <button
                      type="button"
                      className="btn-secondary"
                      data-testid="btn-reset-ocr-popup-size"
                      onClick={() =>
                        void handleSaveLocalSettings(
                          { ocrPopupWidth: 468, ocrPopupHeight: 340 },
                          "已恢复 OCR 工具浮窗默认尺寸 (468×340)",
                        )
                      }
                    >
                      恢复默认 468×340
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>
        )}

        {/* TAB 4: Search & Web (Container Tab vs Quick Side Popup, Browser & Long URL Protection) */}
        {activeTab === "search_url" && (
          <div className="settings-page" data-testid="settings-search-url-page">
            <header className="settings-page-header">
              <h2>搜索与网页</h2>
              <p>
                默认保持「浏览器标签页」习惯不变；也可随时切为划词词典式「旁边轻量小弹窗（看完即失）」，并配置指定浏览器与超长文本保护。
              </p>
            </header>

            <div className="settings-section-label">打开容器（默认保持标签页 · 可随时切换小弹窗）</div>
            <div className="settings-group">
              <div className="container-choice-grid" role="radiogroup" aria-label="搜索结果打开容器">
                <button
                  type="button"
                  role="radio"
                  aria-checked={activeContainer === "tab"}
                  data-testid="container-choice-tab"
                  className={`container-choice-card ${activeContainer === "tab" ? "is-selected" : ""}`}
                  onClick={() =>
                    void handleSaveLocalSettings(
                      { urlOpenContainer: "tab" },
                      "已设为「浏览器标签页（默认）」打开搜索结果",
                    )
                  }
                >
                  <div className="container-choice-head">
                    <span className="container-choice-title">🗂 浏览器标签页</span>
                    <span className="container-choice-badge">默认</span>
                  </div>
                  <p className="container-choice-desc">
                    直接在主浏览器新开标签页，适合深度阅读、多标签整理与日常主力浏览习惯。
                  </p>
                </button>

                <button
                  type="button"
                  role="radio"
                  aria-checked={activeContainer === "popup"}
                  data-testid="container-choice-popup"
                  className={`container-choice-card ${activeContainer === "popup" ? "is-selected" : ""}`}
                  onClick={() =>
                    void handleSaveLocalSettings(
                      { urlOpenContainer: "popup" },
                      "已切换为「旁边轻量小弹窗（看完即消失）」模式",
                    )
                  }
                >
                  <div className="container-choice-head">
                    <span className="container-choice-title">⚡ 旁边轻量小弹窗</span>
                    <span className="container-choice-badge is-accent">看完即失</span>
                  </div>
                  <p className="container-choice-desc">
                    光标旁弹出无标签栏小窗，点外部或按 Esc 自动消失；支持「📌 钉住」和「↗ 浏览器打开」无缝升级。
                  </p>
                </button>
              </div>

              {activeContainer === "popup" && (
                <>
                  <div className="setting-row is-subrow">
                    <div className="setting-row-info">
                      <div className="setting-row-title">小弹窗承载引擎</div>
                      <div className="setting-row-desc">
                        主浏览器无框小窗 100% 复用 Chrome/Edge 登录态与代理（Google AI / Perplexity 免重复登录）；内置 WebView2 适合零浏览器依赖或系统直连场景
                      </div>
                    </div>
                    <div className="setting-row-control">
                      <select
                        className="settings-select is-wide"
                        data-testid="select-quick-popup-engine"
                        value={activePopupEngine}
                        onChange={(e) =>
                          void handleSaveLocalSettings(
                            { quickPopupEngine: e.target.value },
                            "已更新小弹窗承载引擎",
                          )
                        }
                      >
                        <option value="browser_app">主浏览器无框小窗（Chrome/Edge，推荐）</option>
                        <option value="webview">内置 WebView2 轻量小窗（独立登录态）</option>
                      </select>
                    </div>
                  </div>

                  <div className="setting-row is-subrow">
                    <div className="setting-row-info">
                      <div className="setting-row-title">小弹窗记忆尺寸</div>
                      <div className="setting-row-desc">
                        当前记忆 {activePopupW} × {activePopupH} px（直接拖动小弹窗边缘也会自动记住）；双引擎对比会并排双开并在顶栏提供标签切换与「全开标签页」
                      </div>
                    </div>
                    <div className="setting-row-control">
                      <div className="seg-group" role="group" aria-label="小弹窗预设尺寸">
                        {[
                          { w: 480, h: 580, label: "紧凑 480×580" },
                          { w: 540, h: 640, label: "标准 540×640" },
                          { w: 680, h: 720, label: "宽屏 680×720" },
                        ].map((preset) => (
                          <button
                            key={preset.label}
                            type="button"
                            data-testid={`btn-popup-size-${preset.w}x${preset.h}`}
                            className={`seg-btn ${activePopupW === preset.w && activePopupH === preset.h ? "is-active" : ""}`}
                            onClick={() =>
                              void handleSaveLocalSettings(
                                { quickPopupWidth: preset.w, quickPopupHeight: preset.h },
                                `小弹窗默认尺寸已设为 ${preset.w}×${preset.h}`,
                              )
                            }
                          >
                            {preset.label}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>
                </>
              )}
            </div>

            <div className="settings-section-label">常规搜索与浏览器</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">常规搜索打开方式</div>
                  <div className="setting-row-desc">
                    决定选中常规/短文本触发 Google AI 或其他网页搜索时的执行方式
                  </div>
                </div>
                <div className="setting-row-control">
                  <select
                    className="settings-select is-wide"
                    data-testid="select-url-open-mode"
                    value={s.urlOpenMode ?? "direct_url"}
                    onChange={(e) =>
                      void handleTriggerToggle(
                        { urlOpenMode: e.target.value },
                        "已更新常规搜索打开方式",
                      )
                    }
                  >
                    <option value="direct_url">直接带词打开搜索页（默认，最快）</option>
                    <option value="ask_compose">先弹「补充提问」框，加问题再发送</option>
                    <option value="copy_and_open_base">复制内容并开空白页（直接 Ctrl+V）</option>
                  </select>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">打开网页使用的浏览器</div>
                  <div className="setting-row-desc">
                    可保持跟随 Windows 默认浏览器，或指定固定使用 Chrome / Edge / Firefox
                  </div>
                </div>
                <div className="setting-row-control">
                  <select
                    className="settings-select is-wide"
                    data-testid="select-url-browser"
                    value={activeBrowser}
                    onChange={(e) =>
                      void handleSaveLocalSettings(
                        { urlBrowser: e.target.value },
                        "已更新打开网页使用的浏览器",
                      )
                    }
                  >
                    <option value="system">跟随系统默认浏览器</option>
                    <option value="chrome">Google Chrome</option>
                    <option value="edge">Microsoft Edge</option>
                    <option value="firefox">Mozilla Firefox</option>
                    <option value="custom">自定义浏览器可执行文件…</option>
                  </select>
                </div>
              </div>

              {activeBrowser === "custom" && (
                <div className="setting-row is-subrow">
                  <div className="setting-row-info">
                    <div className="setting-row-title">自定义浏览器路径</div>
                    <div className="setting-row-desc">填写本机浏览器 .exe 完整路径</div>
                  </div>
                  <div className="setting-row-control">
                    <input
                      type="text"
                      className="settings-input"
                      data-testid="input-custom-browser-path"
                      placeholder="例如 C:\Program Files\...\browser.exe"
                      value={customBrowserInput}
                      onChange={(e) => setCustomBrowserInput(e.target.value)}
                    />
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() =>
                        void handleSaveLocalSettings(
                          { urlBrowser: "custom", urlBrowserPath: customBrowserInput.trim() },
                          "已保存自定义浏览器路径",
                        )
                      }
                    >
                      保存
                    </button>
                  </div>
                </div>
              )}
            </div>

            <div className="settings-section-label">超长文本保护（超出 URL 长度上限时）</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">超长 URL 处理偏好</div>
                  <div className="setting-row-desc">
                    记住偏好后不再反复弹窗打断；需要更改时随时回到这里调整
                  </div>
                </div>
                <div className="setting-row-control">
                  <select
                    className="settings-select is-wide"
                    data-testid="select-url-overflow-policy"
                    value={s.urlOverflowPolicy ?? "ask"}
                    onChange={(e) =>
                      void handleTriggerToggle(
                        { urlOverflowPolicy: e.target.value },
                        "已更新超长 URL 处理偏好",
                      )
                    }
                  >
                    <option value="ask">首次询问（勾选记住后以后直接执行）</option>
                    <option value="copy_and_open_base">复制全文并直开空白页（直接 Ctrl+V）</option>
                    <option value="truncate">自动截断至安全上限直接搜索</option>
                  </select>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">URL 编码长度上限</div>
                  <div className="setting-row-desc">
                    仅在采用「直接带词打开」时生效；现代浏览器通常稳定支持 4000 字节以上
                  </div>
                </div>
                <div className="setting-row-control">
                  <div className="seg-group" role="group" aria-label="URL 编码长度上限">
                    {[
                      { val: 1800, label: "1800 (~200字)" },
                      { val: 4000, label: "4000 (~440字)" },
                      { val: 8000, label: "8000 (~880字)" },
                    ].map((opt) => (
                      <button
                        key={opt.val}
                        type="button"
                        data-testid={`btn-url-limit-${opt.val}`}
                        className={`seg-btn ${(s.urlMaxEncodedChars ?? 1800) === opt.val ? "is-active" : ""}`}
                        onClick={() =>
                          void handleTriggerToggle(
                            { urlMaxEncodedChars: opt.val },
                            `URL 安全长度上限已设为 ${opt.val} 字节`,
                          )
                        }
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            </div>
          </div>
        )}

        {/* TAB 5: Ask Quick Prompts Management */}
        {activeTab === "ask_prompts" && (
          <div className="settings-page" data-testid="settings-ask-prompts-page">
            <header className="settings-page-header">
              <h2>补充提问与快捷模板</h2>
              <p>
                自由新增、编辑、排序或删除全部快捷提问项（包括默认项），与「补充提问」面板实时同步生效。
              </p>
            </header>

            <div className="settings-section-label">效率偏好</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">点击快捷项默认行为</div>
                  <div className="setting-row-desc">
                    按住 Shift + 点击可随时临时切换另一种方式；键盘 Alt+1~9 可直触前 9 项
                  </div>
                </div>
                <div className="setting-row-control">
                  <div className="seg-group" role="group" aria-label="快捷项点击方式">
                    <button
                      type="button"
                      data-testid="settings-ask-mode-send"
                      className={`seg-btn ${askChipClickMode === "send" ? "is-active" : ""}`}
                      onClick={() =>
                        void handleSaveAskPrefs(
                          { chipClickMode: "send" },
                          "快捷项已设为「点即直发」",
                        )
                      }
                    >
                      ⚡ 点即直发（推荐）
                    </button>
                    <button
                      type="button"
                      data-testid="settings-ask-mode-fill"
                      className={`seg-btn ${askChipClickMode === "fill" ? "is-active" : ""}`}
                      onClick={() =>
                        void handleSaveAskPrefs(
                          { chipClickMode: "fill" },
                          "快捷项已设为「点即填入微调」",
                        )
                      }
                    >
                      📝 点即填入
                    </button>
                  </div>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">默认目标 AI 引擎</div>
                  <div className="setting-row-desc">
                    打开「补充提问」时默认选中的引擎；选「跟随上次使用」可自动记住你刚切换过的引擎
                  </div>
                </div>
                <div className="setting-row-control">
                  <select
                    className="settings-select is-wide"
                    data-testid="select-ask-default-target"
                    value={askDefaultTarget}
                    onChange={(e) =>
                      void handleSaveAskPrefs(
                        { defaultTarget: e.target.value },
                        "已更新补充提问默认目标引擎",
                      )
                    }
                  >
                    <option value="last_used">跟随上次使用（推荐）</option>
                    {askTargetOptions.map((opt) => (
                      <option key={opt.id} value={opt.id}>
                        {opt.name}
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            </div>

            <div className="settings-section-bar">
              <span className="settings-section-label">
                快捷提问模板（{askQuickPrompts.length} 项 · Alt+1~9 速发）
              </span>
              <div className="settings-section-actions">
                <button
                  type="button"
                  className={`btn-secondary ${confirmResetPrompts ? "is-danger-confirm" : ""}`}
                  data-testid="settings-ask-reset-btn"
                  onClick={() => {
                    if (!confirmResetPrompts) {
                      setConfirmResetPrompts(true);
                      return;
                    }
                    setConfirmResetPrompts(false);
                    setPromptEditor(null);
                    void handleSaveAskPrefs({ resetDefaults: true }, "已恢复默认 6 条快捷提问");
                  }}
                >
                  {confirmResetPrompts ? "确认恢复默认 6 项？" : "↺ 恢复默认"}
                </button>
                <button
                  type="button"
                  className="btn-primary"
                  data-testid="settings-ask-add-btn"
                  onClick={() => setPromptEditor({ mode: "add", label: "", prompt: "" })}
                >
                  + 新增快捷提问
                </button>
              </div>
            </div>

            {promptEditor && (
              <div className="settings-group settings-group-pad settings-prompt-editor" data-testid="settings-ask-editor">
                <div className="settings-prompt-editor-head">
                  <strong>{promptEditor.mode === "add" ? "新增快捷提问" : "编辑快捷提问"}</strong>
                  <button
                    type="button"
                    className="btn-link"
                    onClick={() =>
                      setPromptEditor({
                        ...promptEditor,
                        prompt: promptEditor.prompt.includes("{{text}}")
                          ? promptEditor.prompt
                          : `${promptEditor.prompt}${promptEditor.prompt ? " " : ""}{{text}}`,
                      })
                    }
                  >
                    + 插入 {"{{text}}"} 占位符
                  </button>
                </div>

                <label className="settings-stack-field">
                  <span>快捷名称（显示在按钮上）</span>
                  <input
                    type="text"
                    className="settings-input is-full"
                    data-testid="settings-ask-editor-label"
                    placeholder="例如：架构评审 / 翻译成地道英文 / 提炼行动清单"
                    value={promptEditor.label}
                    onChange={(e) =>
                      setPromptEditor({ ...promptEditor, label: e.target.value })
                    }
                  />
                </label>

                <label className="settings-stack-field">
                  <span>提问模板 / 前缀</span>
                  <textarea
                    className="settings-textarea"
                    data-testid="settings-ask-editor-prompt"
                    rows={3}
                    placeholder="输入发给 AI 的固定指令；可选用 {{text}} 指定选中内容插入位置，留空默认附在末尾"
                    value={promptEditor.prompt}
                    onChange={(e) =>
                      setPromptEditor({ ...promptEditor, prompt: e.target.value })
                    }
                  />
                </label>

                {promptEditor.prompt.trim() && (
                  <div className="settings-prompt-preview">
                    <span className="settings-prompt-preview-tag">拼合预览</span>
                    <pre className="settings-prompt-preview-body">
                      {composeAskPayload(promptEditor.prompt, "Rust 所有权与借用")}
                    </pre>
                  </div>
                )}

                <div className="settings-action-footer">
                  <span className="setting-row-desc">保存后立即同步至超级面板，重启保留</span>
                  <div className="ask-footer-btns">
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => setPromptEditor(null)}
                    >
                      取消
                    </button>
                    <button
                      type="button"
                      className="btn-primary"
                      data-testid="settings-ask-editor-save"
                      disabled={!promptEditor.label.trim() && !promptEditor.prompt.trim()}
                      onClick={() => void handleSavePromptEditor()}
                    >
                      保存模板
                    </button>
                  </div>
                </div>
              </div>
            )}

            <div className="settings-group" data-testid="settings-ask-list">
              {askQuickPrompts.length === 0 ? (
                <div className="settings-empty-prompts">
                  <p>当前没有任何快捷提问项。</p>
                  <div className="ask-footer-btns">
                    <button
                      type="button"
                      className="btn-primary"
                      onClick={() => setPromptEditor({ mode: "add", label: "", prompt: "" })}
                    >
                      + 新增第一条
                    </button>
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() =>
                        void handleSaveAskPrefs({ resetDefaults: true }, "已恢复默认 6 条快捷提问")
                      }
                    >
                      ↺ 恢复默认 6 项
                    </button>
                  </div>
                </div>
              ) : (
                askQuickPrompts.map((item, idx) => (
                  <div
                    key={item.id}
                    className="setting-row settings-prompt-row"
                    data-testid={`settings-ask-row-${item.id}`}
                  >
                    <div className="settings-prompt-main">
                      <div className="settings-prompt-title-line">
                        <span className="settings-shortcut-badge">
                          {idx < 9 ? `Alt+${idx + 1}` : `#${idx + 1}`}
                        </span>
                        <span className="setting-row-title">{item.label}</span>
                      </div>
                      <div className="settings-prompt-body">{item.prompt}</div>
                    </div>
                    <div className="setting-row-control settings-prompt-actions">
                      <button
                        type="button"
                        className="ask-icon-btn"
                        data-testid={`settings-ask-up-${item.id}`}
                        disabled={idx === 0}
                        title="上移"
                        onClick={() =>
                          void handleSaveAskPrefs(
                            { quickPrompts: moveQuickPrompt(askQuickPrompts, item.id, "up") },
                            "已调整快捷项顺序",
                          )
                        }
                      >
                        ↑
                      </button>
                      <button
                        type="button"
                        className="ask-icon-btn"
                        data-testid={`settings-ask-down-${item.id}`}
                        disabled={idx === askQuickPrompts.length - 1}
                        title="下移"
                        onClick={() =>
                          void handleSaveAskPrefs(
                            { quickPrompts: moveQuickPrompt(askQuickPrompts, item.id, "down") },
                            "已调整快捷项顺序",
                          )
                        }
                      >
                        ↓
                      </button>
                      <button
                        type="button"
                        className="btn-secondary"
                        data-testid={`settings-ask-edit-${item.id}`}
                        onClick={() =>
                          setPromptEditor({
                            mode: "edit",
                            id: item.id,
                            label: item.label,
                            prompt: item.prompt,
                          })
                        }
                      >
                        编辑
                      </button>
                      <button
                        type="button"
                        className="btn-secondary is-danger-outline"
                        data-testid={`settings-ask-del-${item.id}`}
                        onClick={() => {
                          if (promptEditor?.mode === "edit" && promptEditor.id === item.id) {
                            setPromptEditor(null);
                          }
                          void handleSaveAskPrefs(
                            { quickPrompts: deleteQuickPrompt(askQuickPrompts, item.id) },
                            `已删除「${item.label}」`,
                          );
                        }}
                      >
                        删除
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        )}

        {/* TAB 6: Obsidian Plugin Sync */}
        {activeTab === "obsidian" && (
          <div className="settings-page" data-testid="settings-obsidian-page">
            <header className="settings-page-header">
              <h2>Obsidian 兄弟插件同步</h2>
              <p>自动扫描本机 obsidian.json 仓库，一键安装、升级并启用 omni-assistant 插件。</p>
            </header>

            <div className="settings-section-label">本机 Obsidian 仓库</div>
            <div className="settings-group settings-group-pad">
              {loadingVaults ? (
                <p className="setting-row-desc">正在扫描本机 Obsidian 仓库…</p>
              ) : vaults.length > 0 ? (
                <div className="vault-chip-list">
                  {vaults.map((v) => (
                    <button
                      key={v.path}
                      type="button"
                      className={`vault-chip ${vaultPathInput === v.path ? "is-selected" : ""}`}
                      onClick={() => setVaultPathInput(v.path)}
                      title={v.path}
                    >
                      <strong className="vault-chip-name">{v.name}</strong>
                      <span className="vault-chip-meta">
                        {v.pluginInstalled
                          ? `v${v.pluginVersion ?? "?"}${v.pluginEnabled ? " · 已启用" : " · 未启用"}`
                          : "未装插件"}
                      </span>
                    </button>
                  ))}
                </div>
              ) : (
                <p className="setting-row-desc">未自动扫描到仓库，可直接填写 Vault 目录路径。</p>
              )}

              <label className="settings-stack-field">
                <span>目标 Obsidian Vault 目录</span>
                <input
                  type="text"
                  className="settings-input is-full"
                  data-testid="input-vault-path"
                  placeholder="例如 D:\MyObsidianVault"
                  value={vaultPathInput}
                  onChange={(e) => setVaultPathInput(e.target.value)}
                />
              </label>
            </div>

            <div className="settings-section-label">插件来源与同步策略</div>
            <div className="settings-group settings-group-pad">
              <div className="settings-two-col">
                <label className="settings-stack-field">
                  <span>来源方式</span>
                  <select
                    className="settings-select is-full"
                    value={sourceKind}
                    onChange={(e) =>
                      setSourceKind(
                        e.target.value === "remote_base_url" ? "remote_base_url" : "local_dir",
                      )
                    }
                  >
                    <option value="local_dir">本地插件目录（dist/omni-assistant）</option>
                    <option value="remote_base_url">远程目录 URL</option>
                  </select>
                </label>

                <label className="settings-stack-field">
                  <span>{sourceKind === "local_dir" ? "本地源目录路径" : "远程 Base URL"}</span>
                  <input
                    type="text"
                    className="settings-input is-full"
                    data-testid="input-plugin-source"
                    placeholder={
                      sourceKind === "local_dir"
                        ? "例如 D:\\Repos\\...\\dist\\omni-assistant"
                        : "例如 https://.../dist/omni-assistant"
                    }
                    value={sourceLocation}
                    onChange={(e) => setSourceLocation(e.target.value)}
                  />
                </label>
              </div>

              {sourceKind === "remote_base_url" && (
                <label className="settings-stack-field">
                  <span>可选 Bearer Token（仅存本机 settings.json）</span>
                  <input
                    type="password"
                    className="settings-input is-full"
                    placeholder={
                      settings.pluginSourceHasToken ? "已保存本机 Token（留空保持不变）" : "公开源可留空"
                    }
                    value={sourceToken}
                    onChange={(e) => setSourceToken(e.target.value)}
                  />
                </label>
              )}

              <div className="settings-action-footer">
                <label className="setup-check">
                  <input
                    type="checkbox"
                    checked={autoSyncPlugin}
                    onChange={(e) => setAutoSyncPlugin(e.target.checked)}
                  />
                  <span>启动时自动同步最新插件</span>
                </label>
                <button
                  type="button"
                  className="btn-primary"
                  data-testid="btn-sync-plugin"
                  disabled={syncingPlugin}
                  onClick={() => void handleSyncPlugin()}
                >
                  {syncingPlugin ? "正在同步..." : "一键安装 / 同步插件并启用"}
                </button>
              </div>
            </div>
          </div>
        )}

        {/* TAB 7: Optional Plugin Marketplace */}
        {activeTab === "plugins" && (
          <PluginMarketplaceTab api={api} onToast={onToast} />
        )}

        {/* TAB 8: System & Updates */}
        {activeTab === "system" && (
          <div className="settings-page" data-testid="settings-system-page">
            <header className="settings-page-header">
              <h2>系统与更新</h2>
              <p>管理外观主题、版本自动更新、开机自启动与 Windows 系统集成。</p>
            </header>

            <div className="settings-section-label">外观</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">界面主题</div>
                  <div className="setting-row-desc">同步应用于面板、轮盘与设置窗口</div>
                </div>
                <div className="setting-row-control">
                  <div className="seg-group" role="group" aria-label="界面主题">
                    {(
                      [
                        { id: "system", label: "跟随系统" },
                        { id: "light", label: "浅色" },
                        { id: "dark", label: "深色" },
                      ] as const
                    ).map((t) => (
                      <button
                        key={t.id}
                        type="button"
                        data-testid={`theme-btn-${t.id}`}
                        className={`seg-btn ${settings.theme === t.id ? "is-active" : ""}`}
                        onClick={() =>
                          void handleSaveLocalSettings({ theme: t.id }, `已切换为${t.label}主题`)
                        }
                      >
                        {t.label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            </div>

            <div className="settings-section-label">自动更新</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">
                    当前版本 v{appVersion}
                    {latestUpdate?.hasUpdate && (
                      <span className="pill settings-new-ver-pill">
                        新版 v{latestUpdate.latestVersion}
                      </span>
                    )}
                  </div>
                  <div className="setting-row-desc">
                    自动下载校验 SHA256 并优雅重启，免手动解压与 PowerShell 脚本
                  </div>
                </div>
                <div className="setting-row-control">
                  <button
                    type="button"
                    className="btn-secondary"
                    data-testid="btn-check-update"
                    disabled={checkingUpdate || applyingUpdate}
                    onClick={() => void handleCheckUpdate()}
                  >
                    {checkingUpdate ? "检查中..." : "检查更新"}
                  </button>
                  <button
                    type="button"
                    className="btn-primary"
                    data-testid="btn-apply-update"
                    disabled={applyingUpdate}
                    onClick={() => void handleApplyUpdate()}
                  >
                    {applyingUpdate
                      ? `更新中 ${updateProgress ? `${updateProgress.percent}%` : "..."}`
                      : latestUpdate?.hasUpdate
                        ? `更新至 v${latestUpdate.latestVersion}`
                        : "检查并更新"}
                  </button>
                </div>
              </div>

              {updateProgress && (
                <div className="setting-row">
                  <div className="setup-progress" data-testid="update-progress" style={{ width: "100%" }}>
                    <div className="setup-progress-bar">
                      <div
                        className="setup-progress-fill"
                        style={{ width: `${Math.min(100, Math.max(4, updateProgress.percent))}%` }}
                      />
                    </div>
                    <span>{updateProgress.message}</span>
                  </div>
                </div>
              )}

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">自动检查新版本</div>
                  <div className="setting-row-desc">启动时及每 6 小时静默检查 GitHub Releases</div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="自动检查新版本"
                      checked={settings.autoCheckUpdate !== false}
                      onChange={(e) =>
                        void handleSaveLocalSettings(
                          { autoCheckUpdate: e.target.checked },
                          "已更新自动检查策略",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">后台静默自动更新</div>
                  <div className="setting-row-desc">发现新版时自动下载校验并重启生效</div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="后台静默自动更新"
                      checked={Boolean(settings.autoInstallUpdate)}
                      onChange={(e) =>
                        void handleSaveLocalSettings(
                          { autoInstallUpdate: e.target.checked },
                          "已更新静默更新策略",
                        )
                      }
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>
            </div>

            <div className="settings-section-label">Windows 系统集成</div>
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">开机自启动</div>
                  <div className="setting-row-desc">写入当前用户启动项（免管理员权限）</div>
                </div>
                <div className="setting-row-control">
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      aria-label="开机自启动"
                      data-testid="toggle-autostart"
                      checked={autostartEnabled}
                      onChange={() => void handleToggleAutostart()}
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-row-info">
                  <div className="setting-row-title">文件右键菜单、开始菜单与管理员权限</div>
                  <div className="setting-row-desc">
                    {isElevated
                      ? "当前已以管理员权限运行"
                      : ahkElevatedAboveSelf
                        ? "检测到管理员权限的 AHK，如需在提权窗口内长按右键可点右侧重启"
                        : "开始菜单搜索快捷方式、文件右键菜单与按需提权"}
                  </div>
                </div>
                <div className="setting-row-control">
                  {onToggleContextMenu && contextMenuStatus && (
                    <button type="button" className="btn-secondary" onClick={onToggleContextMenu}>
                      {contextMenuStatus.installed ? "卸载右键菜单" : "安装右键菜单"}
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => void handleCreateStartMenu()}
                  >
                    开始菜单快捷方式
                  </button>
                  {!isElevated && (
                    <button
                      type="button"
                      className="btn-secondary"
                      data-testid="btn-relaunch-admin"
                      onClick={() => void handleRelaunchAdmin()}
                    >
                      🛡️ 管理员重启
                    </button>
                  )}
                </div>
              </div>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
