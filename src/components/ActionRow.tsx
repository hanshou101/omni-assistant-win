import { isMultimodalAction } from "../lib/funnel";
import type { ActionItem } from "../types/protocol";

interface ActionRowProps {
  action: ActionItem;
  selected: boolean;
  prefixArg?: string;
  onSelect: () => void;
  onExecute: () => void;
}

function ActionGlyph({ name }: { name: string }) {
  switch (name) {
    case "sparkles":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M10 2.5 11.8 7.6 17 9.5l-5.2 1.9L10 16.5l-1.8-5.1L3 9.5l5.2-1.9L10 2.5Z" />
        </svg>
      );
    case "columns":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="3" y="3.5" width="6" height="13" rx="1.4" />
          <rect x="11" y="3.5" width="6" height="13" rx="1.4" />
        </svg>
      );
    case "book":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M4 4.5A2.5 2.5 0 0 1 6.5 2H16v15H6.5A2.5 2.5 0 0 0 4 19V4.5Z" />
          <path d="M4 15.5A2.5 2.5 0 0 1 6.5 13H16" />
        </svg>
      );
    case "inbox":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M3 11.5 5 4h10l2 7.5V16a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-4.5Z" />
          <path d="M3 11.5h4l1.5 2h3l1.5-2h4" />
        </svg>
      );
    case "terminal":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="2.5" y="3.5" width="15" height="13" rx="2" />
          <path d="m6 8 2.8 2.3L6 12.6M10.5 12.6H14" />
        </svg>
      );
    case "pin":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M7 3.5h6l-1 4.5 2.5 2.5v1.5h-9V10.5L8 8 7 3.5Z" />
          <path d="M10 12v5" />
        </svg>
      );
    case "copy":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="7" y="7" width="9.5" height="9.5" rx="1.5" />
          <path d="M13 7V4.5A1.5 1.5 0 0 0 11.5 3h-7A1.5 1.5 0 0 0 3 4.5v7A1.5 1.5 0 0 0 4.5 13H7" />
        </svg>
      );
    case "archive":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="2.5" y="3.5" width="15" height="4" rx="1" />
          <path d="M4 7.5v8A1.5 1.5 0 0 0 5.5 17h9a1.5 1.5 0 0 0 1.5-1.5v-8M8 11h4" />
        </svg>
      );
    case "palette":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <circle cx="10" cy="10" r="7" />
          <circle cx="7.5" cy="8.5" r="1" fill="currentColor" />
          <circle cx="10.5" cy="6.8" r="1" fill="currentColor" />
          <circle cx="13" cy="9.2" r="1" fill="currentColor" />
        </svg>
      );
    case "scan":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M3 6.5V4.5A1.5 1.5 0 0 1 4.5 3h2M13.5 3h2A1.5 1.5 0 0 1 17 4.5v2M17 13.5v2a1.5 1.5 0 0 1-1.5 1.5h-2M6.5 17h-2A1.5 1.5 0 0 1 3 15.5v-2" />
          <path d="M6 10h8M7.5 7.2h5M7.5 12.8h5" />
        </svg>
      );
    case "eye":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M2.5 10s3-5 7.5-5 7.5 5 7.5 5-3 5-7.5 5-7.5-5-7.5-5Z" />
          <circle cx="10" cy="10" r="2.2" />
        </svg>
      );
    case "scissors":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <circle cx="6" cy="6" r="2.2" />
          <circle cx="6" cy="14" r="2.2" />
          <path d="M7.8 7.5 16.5 14M7.8 12.5 16.5 6" />
        </svg>
      );
    case "qrcode":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <rect x="3" y="3" width="5" height="5" rx="0.8" />
          <rect x="12" y="3" width="5" height="5" rx="0.8" />
          <rect x="3" y="12" width="5" height="5" rx="0.8" />
          <path d="M12 12h2v2h-2zM15 15h2v2h-2zM15 12h2" />
        </svg>
      );
    case "sliders":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M3 6h14M3 10h14M3 14h14" />
          <circle cx="7" cy="6" r="1.5" fill="currentColor" />
          <circle cx="13" cy="10" r="1.5" fill="currentColor" />
          <circle cx="9" cy="14" r="1.5" fill="currentColor" />
        </svg>
      );
    case "waveform":
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M3 10v0M6 7v6M9.5 4v12M13 6.5v7M16.5 9v2" strokeLinecap="round" />
        </svg>
      );
    default:
      return (
        <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7">
          <path d="M11 2.5 4.5 11h5l-1 6.5L15.5 9h-5l.5-6.5Z" />
        </svg>
      );
  }
}

export function ActionRow({
  action,
  selected,
  prefixArg,
  onSelect,
  onExecute,
}: ActionRowProps) {
  const isMultimodal = isMultimodalAction(action);
  const isExtSlot = Boolean(action.extensionSlot);

  return (
    <button
      type="button"
      role="option"
      aria-selected={selected}
      data-action-id={action.id}
      className={`action-row ${selected ? "is-selected" : ""}`}
      onMouseEnter={onSelect}
      onClick={onExecute}
    >
      <span className="action-icon" aria-hidden="true">
        <ActionGlyph name={action.icon} />
      </span>

      <span className="action-body">
        <span className="action-title-line">
          <span className="action-name">{action.name}</span>
          {action.kind === "obsidian_buerguo" ? (
            <kbd className="prefix-pill">
              {action.prefix && action.prefix.toLowerCase() !== "beg"
                ? `beg / ${action.prefix}`
                : "beg"}
            </kbd>
          ) : (
            action.prefix && <kbd className="prefix-pill">{action.prefix}</kbd>
          )}
          {prefixArg !== undefined && prefixArg.length > 0 && (
            <span className="prefix-arg-preview">→ “{prefixArg}”</span>
          )}
        </span>
        {action.description && <span className="action-desc">{action.description}</span>}
      </span>

      <span className="action-badges">
        {isExtSlot ? (
          <span className="layer-tag layer-w2">扩展管线</span>
        ) : isMultimodal ? (
          <span className="layer-tag layer-mm">多模态</span>
        ) : action.layer === "L2" ? (
          <span className="layer-tag layer-l2">Obsidian</span>
        ) : (
          <span className="layer-tag layer-l1">L1 秒开</span>
        )}
        {selected && <kbd className="enter-hint">↵</kbd>}
      </span>
    </button>
  );
}
