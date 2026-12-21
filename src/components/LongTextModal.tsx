import { useEffect, useRef, useState } from "react";
import type { UrlExpansionOutcome } from "../types/protocol";

type ExceedsOutcome = Extract<UrlExpansionOutcome, { status: "exceeds_limit" }>;

interface LongTextModalProps {
  actionName: string;
  outcome: ExceedsOutcome;
  onConfirmTruncate: (remember: boolean) => void;
  onCopyAndOpenBase: (remember: boolean) => void;
  onCancel: () => void;
}

export function LongTextModal({
  actionName,
  outcome,
  onConfirmTruncate,
  onCopyAndOpenBase,
  onCancel,
}: LongTextModalProps) {
  // Efficiency-first: default checked so user only chooses ONCE and never gets interrupted again!
  const [remember, setRemember] = useState(true);
  const primaryBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const focusPrimary = () => primaryBtnRef.current?.focus();
    focusPrimary();
    const timer = window.setTimeout(focusPrimary, 50);
    window.addEventListener("focus", focusPrimary);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", focusPrimary);
    };
  }, []);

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
          <p className="subpanel-subtitle">
            动作：{actionName}（选一次即可记住偏好，以后超长直接执行不再打断）
          </p>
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

      <label className="longtext-remember-row" data-testid="longtext-remember-label">
        <input
          type="checkbox"
          data-testid="longtext-remember-checkbox"
          checked={remember}
          onChange={(e) => setRemember(e.target.checked)}
        />
        <span>
          <strong>记住本次偏好</strong>，以后超长直接执行不再弹窗（随时可在「⚙ 更新与插件」修改）
        </span>
      </label>

      <div className="longtext-actions">
        <button
          ref={primaryBtnRef}
          autoFocus
          type="button"
          className="btn-primary"
          data-testid="confirm-copy-open-base"
          onClick={() => onCopyAndOpenBase(remember)}
        >
          复制全文并打开空白页（推荐，零丢字，直接 Ctrl+V）
        </button>
        <button
          type="button"
          className="btn-secondary"
          data-testid="confirm-truncate-open"
          onClick={() => onConfirmTruncate(remember)}
        >
          截断至前 {outcome.truncatedChars} 字并直接搜索
        </button>
        <button type="button" className="btn-ghost" data-testid="cancel-longtext-btn" onClick={onCancel}>
          取消 (Esc)
        </button>
      </div>
    </section>
  );
}
