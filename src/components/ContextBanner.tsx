import type {
  ContextPayload,
  TopmostWindowInfo,
  TriggerSource,
  UpdateCheckResult,
} from "../types/protocol";

const TRIGGER_LABELS: Record<TriggerSource, string> = {
  long_right_click: "长按右键",
  middle_click: "鼠标中键",
  double_tap_ctrl: "双击 Ctrl",
  side_button: "鼠标侧键",
  hotkey_clipboard: "快捷键剪贴板",
  shell_context_menu: "Win10 右键菜单",
  cli: "外部/CLI 唤起",
  audio_hotkey: "语音热键",
};

interface ContextBannerProps {
  context: ContextPayload;
  pinned?: boolean;
  autoHideOnBlur?: boolean;
  showElevatedAhkHint?: boolean;
  availableUpdate?: UpdateCheckResult | null;
  topmostWindows?: TopmostWindowInfo[];
  topmostDrawerOpen?: boolean;
  onToggleTopmostDrawer?: () => void;
  onUnpinTopmostWindow?: (hwnd: number) => void;
  onUnpinAllTopmost?: () => void;
  onOpenToolsSettings?: () => void;
  onCopyPixel?: (hex: string) => void;
  onTogglePin?: () => void;
  onClose?: () => void;
  onRelaunchAsAdmin?: () => void;
  onDismissElevatedAhkHint?: () => void;
  onApplyUpdate?: () => void;
}

export function ContextBanner({
  context,
  pinned = false,
  autoHideOnBlur = true,
  showElevatedAhkHint = false,
  availableUpdate = null,
  topmostWindows = [],
  topmostDrawerOpen = false,
  onToggleTopmostDrawer,
  onUnpinTopmostWindow,
  onUnpinAllTopmost,
  onOpenToolsSettings,
  onCopyPixel,
  onTogglePin,
  onClose,
  onRelaunchAsAdmin,
  onDismissElevatedAhkHint,
  onApplyUpdate,
}: ContextBannerProps) {
  const triggerLabel = TRIGGER_LABELS[context.trigger] ?? context.trigger;

  let summaryText = "当前无选中文本或文件，可使用窗口/系统快捷动作或输入前缀直达";
  let kindBadge = "空白上下文";

  if (context.kind === "url" && context.url) {
    kindBadge = "链接 URL";
    summaryText = context.url;
  } else if (context.kind === "text" && context.text) {
    const clean = context.text.replace(/\s+/g, " ").trim();
    const charCount = Array.from(context.text.trim()).length;
    kindBadge = `选中文本 · ${charCount} 字`;
    summaryText = clean.length > 90 ? `${clean.slice(0, 90)}…` : clean;
  } else if (context.kind === "files" && context.files && context.files.length > 0) {
    const first = context.files[0];
    kindBadge =
      context.files.length === 1
        ? `文件 (${first.category})`
        : `${context.files.length} 个文件`;
    summaryText =
      context.files.length === 1
        ? first.path
        : `${first.name} 等 ${context.files.length} 项`;
  } else if (context.kind === "image" && context.image) {
    kindBadge = `图像 ${context.image.width}×${context.image.height}`;
    summaryText = context.image.tempPath ?? `来源: ${context.image.source}`;
  } else if (context.kind === "window" && context.foregroundApp) {
    kindBadge = "活动窗口";
    summaryText = context.foregroundApp.title || context.foregroundApp.exe;
  }

  return (
    <header className="context-banner" data-testid="context-banner">
      <div className="context-meta-row">
        <div className="context-pills-left">
          <span className="pill pill-trigger">{triggerLabel}</span>
          <span className="pill pill-kind">{kindBadge}</span>
          {context.foregroundApp?.exe && (
            <span className="pill pill-app" title={context.foregroundApp.title}>
              {context.foregroundApp.exe}
            </span>
          )}
          {context.pixelHex && (
            <button
              type="button"
              className="pill pill-color"
              title={`点击复制游标处像素色值 ${context.pixelHex}`}
              onClick={() => onCopyPixel?.(context.pixelHex!)}
            >
              <span
                className="color-dot"
                style={{ backgroundColor: context.pixelHex }}
                aria-hidden="true"
              />
              {context.pixelHex}
            </button>
          )}
          {context.targetRect && (
            <span
              className="pill pill-rect"
              title="UIA ElementFromPoint 预探元素矩形"
            >
              框 {context.targetRect.width}×{context.targetRect.height}
            </span>
          )}
          {topmostWindows.length > 0 && onToggleTopmostDrawer && (
            <button
              type="button"
              className={`pill pill-topmost ${topmostDrawerOpen ? "is-open" : ""}`}
              data-testid="panel-topmost-badge"
              aria-expanded={topmostDrawerOpen}
              title={`当前有 ${topmostWindows.length} 个已置顶窗口，点击查看并一键取消置顶`}
              onClick={onToggleTopmostDrawer}
            >
              📌 已置顶 {topmostWindows.length} {topmostDrawerOpen ? "▴" : "▾"}
            </button>
          )}
        </div>

        <div className="panel-window-controls">
          {autoHideOnBlur && onTogglePin && (
            <button
              type="button"
              className={`window-ctrl-btn ${pinned ? "is-pinned" : ""}`}
              data-testid="panel-pin-btn"
              aria-pressed={pinned}
              title={
                pinned
                  ? "已固定面板（点窗口外不会关闭；点击取消固定或按 Ctrl+P）"
                  : "固定面板（点窗口外时保持打开，Ctrl+P 切换）"
              }
              onClick={onTogglePin}
            >
              {pinned ? "📌 已固定" : "📌 固定"}
            </button>
          )}
          {onClose && (
            <button
              type="button"
              className="window-ctrl-btn window-close-btn"
              data-testid="panel-close-btn"
              aria-label="关闭面板"
              title="关闭面板（也可点击窗口外部或按 Esc）"
              onClick={onClose}
            >
              ✕
            </button>
          )}
        </div>
      </div>

      <div className="context-preview" title={summaryText}>
        {summaryText}
      </div>

      {topmostDrawerOpen && topmostWindows.length > 0 && (
        <div
          className="panel-topmost-drawer"
          data-testid="panel-topmost-drawer"
          role="region"
          aria-label="已置顶窗口管理"
        >
          <div className="panel-topmost-head">
            <span className="panel-topmost-title">
              📌 当前已置顶窗口（{topmostWindows.length} 个）
            </span>
            <div className="panel-topmost-head-actions">
              {onOpenToolsSettings && (
                <button
                  type="button"
                  className="panel-topmost-unpin-btn"
                  data-testid="panel-topmost-settings-btn"
                  title="打开「桌面工具」设置窗口置顶边框与提示"
                  onClick={onOpenToolsSettings}
                >
                  ⚙ 设置
                </button>
              )}
              {onUnpinAllTopmost && (
                <button
                  type="button"
                  className="panel-topmost-clear-btn"
                  data-testid="panel-topmost-clear-all-btn"
                  onClick={onUnpinAllTopmost}
                >
                  🧹 一键取消全部置顶
                </button>
              )}
            </div>
          </div>
          <div className="panel-topmost-list">
            {topmostWindows.map((win) => (
              <div
                key={win.hwnd}
                className="panel-topmost-row"
                data-testid={`panel-topmost-item-${win.hwnd}`}
              >
                <span className="panel-topmost-name" title={`${win.exe} · ${win.title}`}>
                  <strong>[{win.exe.replace(/\.exe$/i, "") || "窗口"}]</strong>{" "}
                  {win.title || "未命名窗口"}
                  {win.isMinimized ? "（已最小化）" : ""}
                </span>
                {onUnpinTopmostWindow && (
                  <button
                    type="button"
                    className="panel-topmost-unpin-btn"
                    data-testid={`panel-topmost-unpin-${win.hwnd}`}
                    onClick={() => onUnpinTopmostWindow(win.hwnd)}
                  >
                    取消置顶
                  </button>
                )}
              </div>
            ))}
          </div>
        </div>
      )}

      {context.terminalGuarded && (
        <div className="terminal-guard-notice" role="status" data-testid="terminal-guard-notice">
          🛡️ {context.guardReason ?? "已触发终端 SIGINT 防护：未向终端窗口模拟 Ctrl+C"}
        </div>
      )}

      {availableUpdate?.hasUpdate && (
        <div className="update-banner-notice" role="status" data-testid="update-banner-notice">
          <span>
            ✨ 发现新版本 v{availableUpdate.latestVersion}（当前 v{availableUpdate.currentVersion}），支持内置一键下载校验更新
          </span>
          {onApplyUpdate && (
            <button
              type="button"
              className="ahk-action-btn"
              data-testid="banner-apply-update-btn"
              onClick={onApplyUpdate}
            >
              一键更新
            </button>
          )}
        </div>
      )}

      {showElevatedAhkHint && (
        <div className="ahk-conflict-notice" role="status" data-testid="elevated-ahk-notice">
          <span className="ahk-notice-text" title="已通过 Raw Input 免改脚本与 AHK 共存（Chrome/桌面/Obsidian 等普通窗口已生效）；检测到 AHK 以管理员运行，若需在管理员窗口也零盲区生效可同级提权。">
            AHK 共存已就绪；AHK 为管理员进程，如需在管理员窗口生效可提权
          </span>
          <div className="ahk-notice-actions">
            {onRelaunchAsAdmin && (
              <button
                type="button"
                className="ahk-action-btn"
                data-testid="relaunch-admin-banner-btn"
                onClick={onRelaunchAsAdmin}
              >
                管理员重启
              </button>
            )}
            {onDismissElevatedAhkHint && (
              <button
                type="button"
                className="ahk-dismiss-btn"
                aria-label="不再提示"
                title="不再显示此提示"
                onClick={onDismissElevatedAhkHint}
              >
                ✕
              </button>
            )}
          </div>
        </div>
      )}
    </header>
  );
}
