import type { BridgeStatusSummary, ContextMenuStatus, LocalSettings } from "../types/protocol";

interface StatusBarProps {
  bridgeStatus: BridgeStatusSummary;
  contextMenuStatus: ContextMenuStatus;
  theme: LocalSettings["theme"];
  hasUpdate?: boolean;
  onProbeBridge: () => void;
  onOpenSetupUpdate: () => void;
  onOpenActionsYaml: () => void;
  onToggleContextMenu: () => void;
  onCycleTheme: () => void;
}

const THEME_LABELS: Record<LocalSettings["theme"], string> = {
  system: "跟随",
  light: "浅色",
  dark: "深色",
};

const THEME_TITLES: Record<LocalSettings["theme"], string> = {
  system: "主题: 跟随系统（点击切换）",
  light: "主题: 浅色（点击切换）",
  dark: "主题: 深色（点击切换）",
};

export function StatusBar({
  bridgeStatus,
  contextMenuStatus,
  theme,
  hasUpdate = false,
  onProbeBridge,
  onOpenSetupUpdate,
  onOpenActionsYaml,
  onToggleContextMenu,
  onCycleTheme,
}: StatusBarProps) {
  const bridgeFullLabel = bridgeStatus.connected
    ? `Obsidian 已连接${bridgeStatus.vaultName ? ` · ${bridgeStatus.vaultName}` : ""}`
    : "独立 L1 模式 · 重试桥接";

  return (
    <footer className="status-bar" data-testid="status-bar">
      <button
        type="button"
        className={`bridge-pill ${bridgeStatus.connected ? "is-online" : "is-offline"}`}
        onClick={onProbeBridge}
        title={
          bridgeStatus.connected
            ? `${bridgeFullLabel}${bridgeStatus.message ? ` (${bridgeStatus.message})` : ""}`
            : (bridgeStatus.message ?? "点击重新探测 Obsidian 本地桥接")
        }
      >
        <span className="status-dot" aria-hidden="true" />
        <span className="bridge-pill-text">{bridgeFullLabel}</span>
      </button>

      <div className="status-tools">
        <button
          type="button"
          className={`status-btn ${hasUpdate ? "has-update-badge" : ""}`}
          data-testid="status-setup-btn"
          onClick={onOpenSetupUpdate}
          title={hasUpdate ? "打开设置（有新版本可用）" : "打开设置"}
        >
          ⚙ 设置
          {hasUpdate && <span className="status-update-dot" aria-label="有新版本" />}
        </button>
        <button
          type="button"
          className="status-btn"
          onClick={onToggleContextMenu}
          title={
            contextMenuStatus.installed
              ? "Win10 HKCU 右键菜单已安装，点击卸载"
              : "免管理员安装 Win10 原生 HKCU 级联右键菜单"
          }
        >
          {contextMenuStatus.installed ? "右键已装" : "装右键"}
        </button>
        <button
          type="button"
          className="status-btn"
          onClick={onOpenActionsYaml}
          title="用默认编辑器打开 actions.yaml（保存后自动热重载）"
        >
          actions.yaml
        </button>
        <button
          type="button"
          className="status-btn"
          onClick={onCycleTheme}
          title={THEME_TITLES[theme]}
        >
          {THEME_LABELS[theme]}
        </button>
      </div>
    </footer>
  );
}
