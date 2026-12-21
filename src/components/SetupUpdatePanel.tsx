import { useEffect, useState } from "react";
import type { OmniBridgeApi } from "../lib/tauriBridge";
import type {
  ActionsConfig,
  LocalSettings,
  ObsidianVaultInfo,
  UpdateCheckResult,
  UpdateProgressEvent,
} from "../types/protocol";

interface SetupUpdatePanelProps {
  api: OmniBridgeApi;
  appVersion: string;
  actionsConfig: ActionsConfig;
  settings: LocalSettings;
  ahkDetected: boolean;
  ahkElevatedAboveSelf: boolean;
  isElevated: boolean;
  rawInputActive: boolean;
  autostartEnabled: boolean;
  latestUpdate: UpdateCheckResult | null;
  updateProgress: UpdateProgressEvent | null;
  onActionsConfigChanged: (cfg: ActionsConfig) => void;
  onSettingsChanged: (next: LocalSettings) => void;
  onAutostartChanged: (enabled: boolean) => void;
  onUpdateChecked: (info: UpdateCheckResult) => void;
  onToast: (ok: boolean, message: string) => void;
  onBack: () => void;
}

export function SetupUpdatePanel({
  api,
  appVersion,
  actionsConfig,
  settings,
  ahkDetected,
  ahkElevatedAboveSelf,
  isElevated,
  rawInputActive,
  autostartEnabled,
  latestUpdate,
  updateProgress,
  onActionsConfigChanged,
  onSettingsChanged,
  onAutostartChanged,
  onUpdateChecked,
  onToast,
  onBack,
}: SetupUpdatePanelProps) {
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

  useEffect(() => {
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
  }, [api]);

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    try {
      const info = await api.checkForUpdate();
      onUpdateChecked(info);
      onToast(
        true,
        info.hasUpdate
          ? `发现新版本 v${info.latestVersion}，可一键下载校验并自动重启更新`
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

  const handleToggleUpdatePolicy = async (patch: Partial<LocalSettings>) => {
    const next: LocalSettings = { ...settings, ...patch };
    try {
      const saved = await api.updateLocalSettings(next);
      onSettingsChanged(saved);
      onToast(true, "更新策略已保存");
    } catch (err) {
      onToast(false, `保存更新策略失败: ${String(err)}`);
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

  const s = actionsConfig.settings;

  return (
    <section className="setup-panel" data-testid="setup-update-panel">
      <div className="subpanel-header">
        <div>
          <h3>设置、自动更新与 Obsidian 插件一键同步</h3>
          <p className="subpanel-meta">
            当前引擎 v{appVersion} · 免 PowerShell 脚本自动更新 · 零改脚本兼容 AHK 右键手势
          </p>
        </div>
        <button type="button" className="btn-secondary" onClick={onBack}>
          返回面板 (Esc)
        </button>
      </div>

      {/* 1. Self Auto-Update */}
      <div className="setup-card">
        <div className="setup-card-title">
          <span>✨ 引擎自动更新（SHA256 校验＋自动替换重启）</span>
          <span className="pill">
            {latestUpdate?.hasUpdate
              ? `新版 v${latestUpdate.latestVersion}`
              : `当前 v${appVersion}`}
          </span>
        </div>

        <div className="setup-btn-row">
          <button
            type="button"
            className="btn-secondary"
            data-testid="btn-check-update"
            disabled={checkingUpdate || applyingUpdate}
            onClick={() => void handleCheckUpdate()}
          >
            {checkingUpdate ? "正在检查..." : "检查新版本"}
          </button>
          <button
            type="button"
            className="btn-primary"
            data-testid="btn-apply-update"
            disabled={applyingUpdate}
            onClick={() => void handleApplyUpdate()}
          >
            {applyingUpdate
              ? `正在更新 ${updateProgress ? `${updateProgress.percent}%` : "..."}`
              : latestUpdate?.hasUpdate
                ? `一键更新至 v${latestUpdate.latestVersion} 并重启`
                : "检查并立即更新"}
          </button>
        </div>

        {updateProgress && (
          <div className="setup-progress" data-testid="update-progress">
            <div className="setup-progress-bar">
              <div
                className="setup-progress-fill"
                style={{ width: `${Math.min(100, Math.max(4, updateProgress.percent))}%` }}
              />
            </div>
            <span>{updateProgress.message}</span>
          </div>
        )}

        <div className="setup-checks">
          <label className="setup-check">
            <input
              type="checkbox"
              checked={settings.autoCheckUpdate !== false}
              onChange={(e) =>
                void handleToggleUpdatePolicy({ autoCheckUpdate: e.target.checked })
              }
            />
            <span>启动与每 6 小时自动检查新版本</span>
          </label>
          <label className="setup-check">
            <input
              type="checkbox"
              checked={Boolean(settings.autoInstallUpdate)}
              onChange={(e) =>
                void handleToggleUpdatePolicy({ autoInstallUpdate: e.target.checked })
              }
            />
            <span>发现新版时后台自动下载、校验 SHA256 并静默升级重启</span>
          </label>
        </div>
      </div>

      {/* 2. Obsidian Plugin Auto-Discovery & One-Click Sync */}
      <div className="setup-card">
        <div className="setup-card-title">
          <span>🔌 Obsidian 兄弟插件一键安装与同步</span>
          <span className="pill">自动读取 obsidian.json</span>
        </div>

        {loadingVaults ? (
          <p className="setup-hint">正在扫描本机 Obsidian 仓库...</p>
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
          <p className="setup-hint">未自动扫描到 Obsidian 仓库，可直接粘贴 Vault 目录路径。</p>
        )}

        <div className="setup-form-grid">
          <label className="setup-field">
            <span>目标 Obsidian Vault 目录（或插件目录）</span>
            <input
              type="text"
              data-testid="input-vault-path"
              placeholder="例如 D:\MyObsidianVault"
              value={vaultPathInput}
              onChange={(e) => setVaultPathInput(e.target.value)}
            />
          </label>

          <div className="setup-source-row">
            <label className="setup-field">
              <span>插件来源方式</span>
              <select
                value={sourceKind}
                onChange={(e) =>
                  setSourceKind(
                    e.target.value === "remote_base_url" ? "remote_base_url" : "local_dir",
                  )
                }
              >
                <option value="local_dir">本地插件目录（如 dist/omni-assistant）</option>
                <option value="remote_base_url">远程目录 URL（支持本机私有 Token）</option>
              </select>
            </label>
            <label className="setup-field setup-field-grow">
              <span>{sourceKind === "local_dir" ? "本地源目录路径" : "远程 Base URL"}</span>
              <input
                type="text"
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
            <label className="setup-field">
              <span>可选 Bearer Token（仅存本机 settings.json，私有仓使用）</span>
              <input
                type="password"
                placeholder={
                  settings.pluginSourceHasToken ? "已保存本机 Token（留空保持不变）" : "留空表示公开源"
                }
                value={sourceToken}
                onChange={(e) => setSourceToken(e.target.value)}
              />
            </label>
          )}
        </div>

        <div className="setup-btn-row">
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

      {/* 3. v0.2.0 Interaction Modes (Scheme A + B, with 1-click Classic Fallback) */}
      <div className="setup-card" data-testid="setup-interaction-card">
        <div className="setup-card-title">
          <span>🎯 交互方式与 8 方向轮盘（方案 A+B，可随时切回老方式）</span>
          <span className="pill">
            {rawInputActive ? "Raw Input 旁路已就绪" : "WH_MOUSE_LL 模式"}
            {ahkDetected ? " · 已检测到 AHK" : ""}
          </span>
        </div>

        <p className="setup-hint">
          默认启用 <strong>方案 A（8 方向轮盘）＋ 方案 B（指针即首项·0px 紧凑面板）</strong>：长按右键拉出大边界自动触发，松手按所在扇区触发、停在中心即取消；中键短点开紧凑面板、按住甩出盲操、轮盘中心松手纯取消；已用三层无夺焦＋钩子滚轮拦截彻底消除 AHK 误滚屏。
        </p>

        <div className="setup-form-grid">
          <div className="setup-source-row">
            <label className="setup-field setup-field-grow">
              <span>鼠标中键交互方式</span>
              <select
                data-testid="select-middle-mode"
                value={s.middleButtonMode ?? "radial_or_panel"}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { middleButtonMode: e.target.value },
                    "已更新鼠标中键交互模式",
                  )
                }
              >
                <option value="radial_or_panel">甩轮盘 / 短点面板（轮盘中心松手取消）</option>
                <option value="panel_only">仅单击弹出面板（v0.1.4 老方式）</option>
                <option value="radial_only">仅按住甩动 8 方向轮盘</option>
              </select>
            </label>

            <label className="setup-field setup-field-grow">
              <span>长按右键交互方式（零改 AHK 共存）</span>
              <select
                data-testid="select-long-right-mode"
                value={s.longRightClickMode ?? "radial_hover_exit"}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { longRightClickMode: e.target.value },
                    "已更新长按右键交互模式",
                  )
                }
              >
                <option value="radial_hover_exit">8 方向轮盘（出大边界自发 / 松手按区发）</option>
                <option value="panel">直接弹出面板（v0.1.4 老方式）</option>
              </select>
            </label>
          </div>

          <div className="setup-source-row">
            <label className="setup-field setup-field-grow">
              <span>面板弹出样式</span>
              <select
                data-testid="select-panel-layout"
                value={s.panelLayout ?? "compact_cursor_anchor"}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { panelLayout: e.target.value },
                    "已更新面板弹出样式",
                  )
                }
              >
                <option value="compact_cursor_anchor">指针即首项 · 0px 紧凑面板（推荐）</option>
                <option value="classic_full">经典完整大面板（v0.1.4 老样式）</option>
              </select>
            </label>

            <label className="setup-field setup-field-grow">
              <span>8 方向轮盘盘面策略</span>
              <select
                data-testid="select-radial-context-mode"
                value={s.radialContextMode ?? "hybrid_anchored"}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { radialContextMode: e.target.value },
                    "已更新 8 方向轮盘盘面策略",
                  )
                }
              >
                <option value="hybrid_anchored">混合锚定（↖全量固定，其余按上下文）</option>
                <option value="fixed_global">全局固定 8 方位（纯肌肉记忆）</option>
                <option value="full_context_profiles">按上下文 4 套独立盘面（文/图/文件/空）</option>
              </select>
            </label>
          </div>

          <div className="setup-source-row">
            <label className="setup-field setup-field-grow">
              <span>URL 超长处理偏好（免重复弹窗，效率优先）</span>
              <select
                data-testid="select-url-overflow-policy"
                value={s.urlOverflowPolicy ?? "ask"}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { urlOverflowPolicy: e.target.value },
                    "已更新 URL 超长处理偏好",
                  )
                }
              >
                <option value="ask">首次询问（勾选记住后自动直发）</option>
                <option value="copy_and_open_base">复制全文并直开空白页（零丢字，直接 Ctrl+V）</option>
                <option value="truncate">自动截断至安全上限并直接搜索</option>
              </select>
            </label>

            <label className="setup-field">
              <span>URL 编码长度上限</span>
              <select
                data-testid="select-url-max-chars"
                value={String(s.urlMaxEncodedChars ?? 1800)}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { urlMaxEncodedChars: Number(e.target.value) },
                    `已更新 URL 安全长度上限为 ${e.target.value} 字节`,
                  )
                }
              >
                <option value="1800">1800 字节（~200 汉字，最稳）</option>
                <option value="4000">4000 字节（~440 汉字，推荐）</option>
                <option value="8000">8000 字节（~880 汉字）</option>
              </select>
            </label>
          </div>

          <div className="setup-source-row">
            <label className="setup-field">
              <span>鼠标侧键绑定</span>
              <select
                data-testid="select-side-button"
                value={s.sideButtonTrigger ?? "none"}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { sideButtonTrigger: e.target.value },
                    "已更新鼠标侧键绑定",
                  )
                }
              >
                <option value="none">关闭侧键</option>
                <option value="xbutton1">侧键 1 (返回键)</option>
                <option value="xbutton2">侧键 2 (前进键)</option>
              </select>
            </label>
            <label className="setup-field">
              <span>侧键交互方式</span>
              <select
                data-testid="select-side-button-mode"
                value={s.sideButtonMode ?? "radial"}
                onChange={(e) =>
                  void handleTriggerToggle(
                    { sideButtonMode: e.target.value },
                    "已更新侧键交互方式",
                  )
                }
              >
                <option value="radial">按住甩动 8 方向轮盘</option>
                <option value="panel">单击弹出面板</option>
              </select>
            </label>
          </div>
        </div>

        <div className="setup-btn-row">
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
                "已恢复 v0.2.0 推荐交互（8 方向轮盘 + 指针即首项面板）",
              )
            }
          >
            ✨ 恢复 v0.2.0 推荐方案 (A+B)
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
                "已切回 v0.1.4 经典中键/长按右键大面板老方式",
              )
            }
          >
            ↩ 切回 v0.1.4 老方式
          </button>
        </div>

        <div className="setup-checks">
          <label className="setup-check">
            <input
              type="checkbox"
              checked={s.longRightClickEnabled !== false}
              onChange={(e) =>
                void handleTriggerToggle(
                  { longRightClickEnabled: e.target.checked },
                  e.target.checked ? "已开启长按右键唤起（与 AHK 共存）" : "已关闭长按右键唤起",
                )
              }
            />
            <span>长按右键唤起（≥{s.longRightClickMs}ms 原地不动，免改脚本兼容 AHK）</span>
          </label>
          <div className="setup-inline-ms">
            <span>长按判定时长：</span>
            {[220, 260, 340, 450].map((ms) => (
              <button
                key={ms}
                type="button"
                className={`preset-chip ${s.longRightClickMs === ms ? "is-active-chip" : ""}`}
                onClick={() =>
                  void handleTriggerToggle(
                    { longRightClickMs: ms },
                    `已将长按右键判定时长设为 ${ms}ms`,
                  )
                }
              >
                {ms}ms
              </button>
            ))}
          </div>
          <label className="setup-check">
            <input
              type="checkbox"
              checked={s.middleClickEnabled}
              onChange={(e) =>
                void handleTriggerToggle(
                  { middleClickEnabled: e.target.checked },
                  e.target.checked ? "已开启鼠标中键唤起" : "已关闭鼠标中键唤起",
                )
              }
            />
            <span>鼠标中键单击唤起</span>
          </label>
          <label className="setup-check">
            <input
              type="checkbox"
              checked={s.autoHideOnBlur !== false}
              onChange={(e) =>
                void handleTriggerToggle(
                  { autoHideOnBlur: e.target.checked },
                  e.target.checked ? "已开启点击窗口外自动关闭" : "已关闭失焦自动隐藏",
                )
              }
            />
            <span>点击窗口外部自动关闭面板（支持右上角 📌 固定）</span>
          </label>
          <label className="setup-check">
            <input
              type="checkbox"
              checked={Boolean(s.doubleTapCtrlEnabled)}
              onChange={(e) =>
                void handleTriggerToggle(
                  { doubleTapCtrlEnabled: e.target.checked },
                  e.target.checked ? "已开启双击 Ctrl 唤起" : "已关闭双击 Ctrl 唤起",
                )
              }
            />
            <span>双击 Ctrl 唤起（默认关闭：注意微信输入法默认用 Ctrl 切中英文）</span>
          </label>
          <label className="setup-check">
            <input type="checkbox" checked={autostartEnabled} onChange={() => void handleToggleAutostart()} />
            <span>开机自启动（免管理员 HKCU）</span>
          </label>
        </div>

        <div className="setup-btn-row">
          <button type="button" className="btn-secondary" onClick={() => void handleCreateStartMenu()}>
            补建开始菜单快捷方式
          </button>
          {!isElevated && (
            <button
              type="button"
              className="btn-secondary"
              data-testid="btn-relaunch-admin"
              onClick={() => void handleRelaunchAdmin()}
              title="如果 AHK 以管理员运行且你需要也在管理员窗口内长按右键，可一键以管理员权限重启"
            >
              {ahkElevatedAboveSelf
                ? "🛡️ 以管理员权限重启（匹配管理员 AHK）"
                : "🛡️ 以管理员权限重启"}
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
