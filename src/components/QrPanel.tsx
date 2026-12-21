import type { QrScanResult } from "../types/protocol";

interface QrPanelProps {
  result: QrScanResult;
  onOpenUrl: (url: string) => void;
  onCopyText: (text: string) => void;
  onSearchGoogleAi: (text: string) => void;
  onSendToInbox: (text: string) => void;
  onResnipQr: () => void;
  onBack: () => void;
}

export function QrPanel({
  result,
  onOpenUrl,
  onCopyText,
  onSearchGoogleAi,
  onSendToInbox,
  onResnipQr,
  onBack,
}: QrPanelProps) {
  return (
    <section className="subpanel multimodal-panel" data-testid="qr-panel">
      <div className="subpanel-header">
        <div>
          <h3 className="subpanel-title">离线二维码识别（rqrr 纯 Rust）</h3>
          <p className="subpanel-subtitle">
            {result.sourceLabel} · 识别到 {result.codes.length} 枚二维码 · {result.elapsedMs}ms ·{" "}
            {result.imageWidth}×{result.imageHeight}
          </p>
        </div>
        <div className="header-actions-inline">
          <button type="button" className="btn-ghost" onClick={onResnipQr}>
            框选扫码
          </button>
          <button type="button" className="btn-ghost" onClick={onBack}>
            返回 (Esc)
          </button>
        </div>
      </div>

      {result.codes.length === 0 ? (
        <div className="empty-fallback-box">
          <p>未在当前图片中检测到有效二维码（已自动尝试反色深色模式检测）。</p>
          <button type="button" className="btn-primary" onClick={onResnipQr}>
            框选屏幕区域重新识别二维码
          </button>
        </div>
      ) : (
        <ul className="qr-list">
          {result.codes.map((code, idx) => (
            <li key={`${code.content}-${idx}`} className="qr-card" data-testid={`qr-card-${idx}`}>
              <div className="qr-card-top">
                <span className="pill pill-trigger">
                  #{idx + 1} {code.isUrl ? "网页链接 URL" : "纯文本内容"}
                </span>
                <span className="qr-meta">
                  v{code.version} · ECC {code.eccLevel}
                </span>
              </div>
              <div className="qr-content-box">{code.content}</div>
              <div className="multimodal-action-bar">
                {code.isUrl && (
                  <button
                    type="button"
                    className="btn-primary"
                    data-testid={`qr-open-url-${idx}`}
                    onClick={() => onOpenUrl(code.content)}
                  >
                    一键打开链接
                  </button>
                )}
                <button
                  type="button"
                  className={code.isUrl ? "btn-secondary" : "btn-primary"}
                  data-testid={`qr-copy-${idx}`}
                  onClick={() => onCopyText(code.content)}
                >
                  复制内容
                </button>
                {!code.isUrl && (
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => onSearchGoogleAi(code.content)}
                  >
                    Google AI 搜索
                  </button>
                )}
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => onSendToInbox(code.content)}
                >
                  收入收件箱
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
