import type { ContextPayload, TriggerSource } from "../types/protocol";

const TRIGGER_LABELS: Record<TriggerSource, string> = {
  long_right_click: "长按右键",
  middle_click: "鼠标中键",
  hotkey_clipboard: "快捷键剪贴板",
  shell_context_menu: "Win10 右键菜单",
  cli: "命令行唤起",
  audio_hotkey: "语音热键",
};

interface ContextBannerProps {
  context: ContextPayload;
  onCopyPixel?: (hex: string) => void;
}

export function ContextBanner({ context, onCopyPixel }: ContextBannerProps) {
  const triggerLabel = TRIGGER_LABELS[context.trigger] ?? context.trigger;

  let summaryText = "当前无选中文本或文件，可使用窗口/系统快捷动作或输入前缀直达";
  let kindBadge = "空白上下文";

  if (context.kind === "url" && context.url) {
    kindBadge = "链接 URL";
    summaryText = context.url;
  } else if (context.kind === "text" && context.text) {
    const clean = context.text.replace(/\s+/g, " ").trim();
    const charCount = Array.from(context.text).length;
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
            title="UIA ElementFromPoint 预探元素矩形（供 Wave 2 智能吸框消费）"
          >
            框 {context.targetRect.width}×{context.targetRect.height}
          </span>
        )}
      </div>

      <div className="context-preview" title={summaryText}>
        {summaryText}
      </div>

      {context.terminalGuarded && (
        <div className="terminal-guard-notice" role="status" data-testid="terminal-guard-notice">
          🛡️ {context.guardReason ?? "已触发终端 SIGINT 防护：未向终端窗口模拟 Ctrl+C"}
        </div>
      )}
    </header>
  );
}
