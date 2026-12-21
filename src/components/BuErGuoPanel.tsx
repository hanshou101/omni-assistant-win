import type { BuErGuoHit } from "../types/protocol";

interface BuErGuoPanelProps {
  query: string;
  hits: BuErGuoHit[];
  offline: boolean;
  message?: string;
  onOpenUri: (uri: string) => void;
  onFallbackGoogleAi: (query: string) => void;
  onBack: () => void;
}

export function BuErGuoPanel({
  query,
  hits,
  offline,
  message,
  onOpenUri,
  onFallbackGoogleAi,
  onBack,
}: BuErGuoPanelProps) {
  return (
    <section className="subpanel buerguo-panel" data-testid="buerguo-panel">
      <div className="subpanel-header">
        <div>
          <h2 className="subpanel-title">《不贰过》检索结果</h2>
          <p className="subpanel-subtitle">关键词：{query || "（空）"}</p>
        </div>
        <button type="button" className="btn-ghost" onClick={onBack}>
          返回列表 (Esc)
        </button>
      </div>

      {offline && (
        <div className="notice-banner notice-warn">
          {message ?? "Obsidian 当前未运行，无法检索《不贰过》知识库。"}
        </div>
      )}

      {hits.length > 0 ? (
        <ul className="buerguo-list">
          {hits.map((hit) => (
            <li key={`${hit.path}-${hit.title}`} className="buerguo-card">
              <div className="buerguo-card-top">
                <span className="buerguo-hit-title">{hit.title}</span>
                <button
                  type="button"
                  className="btn-link"
                  onClick={() => onOpenUri(hit.obsidianUri)}
                >
                  在 Obsidian 打开 ↗
                </button>
              </div>
              <div className="buerguo-hit-path">{hit.path}</div>
              <p className="buerguo-hit-snippet">{hit.snippet}</p>
            </li>
          ))}
        </ul>
      ) : (
        <div className="empty-fallback-box">
          <p className="empty-fallback-text">
            {offline
              ? "Obsidian 离线状态下，你可以直接转用独立 L1 引擎检索："
              : "未在《不贰过》中命中相关避坑条目，建议立即转送 Google AI 搜索："}
          </p>
          <button
            type="button"
            className="btn-primary"
            data-testid="buerguo-fallback-udm50"
            onClick={() => onFallbackGoogleAi(query)}
          >
            一键转 Google AI 搜索 (udm=50) ↵
          </button>
        </div>
      )}

      {hits.length > 0 && (
        <div className="subpanel-footer">
          <button
            type="button"
            className="btn-secondary"
            onClick={() => onFallbackGoogleAi(query)}
          >
            同时用 Google AI (udm=50) 扩展搜索
          </button>
        </div>
      )}
    </section>
  );
}
