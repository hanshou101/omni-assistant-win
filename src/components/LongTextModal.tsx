import type { UrlExpansionOutcome } from "../types/protocol";

type ExceedsOutcome = Extract<UrlExpansionOutcome, { status: "exceeds_limit" }>;

interface LongTextModalProps {
  actionName: string;
  outcome: ExceedsOutcome;
  onConfirmTruncate: () => void;
  onCopyAndOpenBase: () => void;
  onCancel: () => void;
}

export function LongTextModal({
  actionName,
  outcome,
  onConfirmTruncate,
  onCopyAndOpenBase,
  onCancel,
}: LongTextModalProps) {
  return (
    <section
      className="subpanel longtext-panel"
      role="alertdialog"
      aria-label="URL 编码超长确认"
      data-testid="longtext-modal"
    >
      <div className="subpanel-header">
        <div>
          <h2 className="subpanel-title">文本超出 URL 安全长度上限</h2>
          <p className="subpanel-subtitle">动作：{actionName}（严禁静默丢字，请明确选择处理方式）</p>
        </div>
      </div>

      <div className="longtext-stats">
        <div>
          <span className="stat-label">原始字符数</span>
          <strong>{outcome.rawChars} 字</strong>
        </div>
        <div>
          <span className="stat-label">URL 编码长度</span>
          <strong className="stat-danger">{outcome.encodedLen} 字节</strong>
        </div>
        <div>
          <span className="stat-label">配置上限</span>
          <strong>{outcome.limit} 字节</strong>
        </div>
      </div>

      {outcome.fallback && (
        <p className="longtext-hint">
          配置降级策略：<code>{outcome.fallback}</code>（Wave 2 将支持直接流式气泡问答）
        </p>
      )}

      <div className="longtext-actions">
        <button
          type="button"
          className="btn-primary"
          data-testid="confirm-copy-open-base"
          onClick={onCopyAndOpenBase}
        >
          复制全文并打开空白页（推荐，零丢字）
        </button>
        <button
          type="button"
          className="btn-secondary"
          data-testid="confirm-truncate-open"
          onClick={onConfirmTruncate}
        >
          截断至前 {outcome.truncatedChars} 字并直接搜索
        </button>
        <button type="button" className="btn-ghost" onClick={onCancel}>
          取消 (Esc)
        </button>
      </div>
    </section>
  );
}
