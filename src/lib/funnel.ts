import type { ActionItem, ActionKind, ActionsConfig, ContextKind } from "../types/protocol";
import { fuzzyScore } from "./pinyin";

export type PanelFilterTab = "all" | "L1" | "L2" | "multimodal";

export const MULTIMODAL_KINDS = new Set<ActionKind>([
  "ocr_local",
  "vlm_ask",
  "snip_pin",
  "qr_decode",
  "color_pick",
  "file_process",
]);

export function isMultimodalAction(action: ActionItem): boolean {
  return MULTIMODAL_KINDS.has(action.kind);
}

export interface PrefixDispatch {
  action: ActionItem;
  prefix: string;
  argument: string;
}

export interface FunnelGroup {
  id: "prefix" | "pinned" | "recommended" | "multimodal" | "search";
  label: string;
  items: ActionItem[];
}

export interface FunnelResult {
  prefixDispatch: PrefixDispatch | null;
  groups: FunnelGroup[];
  flatItems: ActionItem[];
}

export function actionMatchesContext(action: ActionItem, kind: ContextKind): boolean {
  return action.contexts.length === 0 || action.contexts.includes(kind);
}

export function effectivePrefixes(action: ActionItem): string[] {
  const out: string[] = [];
  const pushUnique = (raw?: string) => {
    const t = raw?.trim().toLowerCase();
    if (t && !out.includes(t)) out.push(t);
  };
  pushUnique(action.prefix);
  if (action.aliases) {
    for (const a of action.aliases) pushUnique(a);
  }
  // Smooth v0.1.1 -> v0.1.2 compatibility: older actions.yaml using `bg` still supports intuitive `beg`.
  if (action.kind === "obsidian_buerguo") {
    pushUnique("beg");
  }
  return out;
}

/**
 * Detect prefix command syntax such as `ai rust tauri`, `beg git rebase`, legacy `bg git rebase`, `ocr`, or `vlm`.
 */
export function detectPrefixDispatch(
  actions: ActionItem[],
  query: string,
): PrefixDispatch | null {
  const trimmedStart = query.trimStart();
  const match = /^([a-zA-Z0-9_-]+)\s+(.*)$/s.exec(trimmedStart);
  if (!match) return null;
  const [, rawPrefix, rawArg] = match;
  const prefixLower = rawPrefix.toLowerCase();
  const action = actions.find(
    (a) => a.enabled !== false && effectivePrefixes(a).includes(prefixLower),
  );
  if (!action) return null;
  return {
    action,
    prefix: rawPrefix,
    argument: rawArg.trim(),
  };
}

/**
 * 3-tier Super Panel funnel:
 * - Instant prefix command (`ai <term>`, `bg <term>`, `vlm <prompt>`, etc.)
 * - Tier 1: Pinned high-frequency actions matching context
 * - Tier 2: Context-recommended L1/L2 actions
 * - Tier 3: Multimodal toolkit & extension slots + fuzzy/pinyin full-catalog search
 */
export function buildActionFunnel(
  config: ActionsConfig,
  contextKind: ContextKind,
  query: string,
  tab: PanelFilterTab = "all",
): FunnelResult {
  const activeActions = config.actions.filter((a) => a.enabled !== false);
  const tabFiltered = activeActions.filter((a) => {
    if (tab === "L1") return a.layer === "L1" && !isMultimodalAction(a);
    if (tab === "L2") return a.layer === "L2";
    if (tab === "multimodal") return isMultimodalAction(a);
    return true;
  });

  const trimmed = query.trim();
  if (trimmed.length > 0) {
    const prefixDispatch = detectPrefixDispatch(activeActions, query);
    if (prefixDispatch) {
      return {
        prefixDispatch,
        groups: [
          {
            id: "prefix",
            label: `前缀直达 · ${prefixDispatch.prefix}`,
            items: [prefixDispatch.action],
          },
        ],
        flatItems: [prefixDispatch.action],
      };
    }

    const scored = tabFiltered
      .map((action, index) => {
        const prefixes = effectivePrefixes(action);
        const qLower = trimmed.toLowerCase();
        const prefixScore = prefixes.includes(qLower)
          ? 140
          : prefixes.some((p) => p.startsWith(qLower))
            ? 110
            : 0;
        const nameScore = fuzzyScore(action.name, trimmed);
        const idScore = fuzzyScore(action.id, trimmed);
        const descScore = action.description
          ? Math.floor(fuzzyScore(action.description, trimmed) * 0.7)
          : 0;
        const best = Math.max(prefixScore, nameScore, idScore, descScore);
        if (best <= 0) return null;

        const ctxBonus = actionMatchesContext(action, contextKind) ? 15 : 0;
        const pinBonus = action.pinToSuperPanel ? 8 : 0;
        return { action, score: best + ctxBonus + pinBonus, index };
      })
      .filter((x): x is { action: ActionItem; score: number; index: number } => x !== null)
      .sort((a, b) => b.score - a.score || a.index - b.index);

    const items = scored.map((s) => s.action);
    return {
      prefixDispatch: null,
      groups:
        items.length > 0 ? [{ id: "search", label: `匹配动作 (${items.length})`, items }] : [],
      flatItems: items,
    };
  }

  // Empty query -> structured 3-tier funnel
  const candidates =
    tab === "multimodal"
      ? tabFiltered
      : tabFiltered.filter((a) => actionMatchesContext(a, contextKind));

  // For specific contexts (image/files/text/url/color), prioritize specialized actions
  // (<= 4 declared contexts) ahead of broad catch-all actions (e.g. legacy 6-context window pin)
  // while preserving YAML order within each specificity tier.
  const isSpecificCtx = contextKind !== "empty" && contextKind !== "window";
  const sortBySpecificity = (list: ActionItem[]): ActionItem[] => {
    if (!isSpecificCtx) return list;
    return list
      .map((item, idx) => ({
        item,
        idx,
        broad: item.contexts.length === 0 || item.contexts.length >= 5 ? 1 : 0,
      }))
      .sort((a, b) => a.broad - b.broad || a.idx - b.idx)
      .map((x) => x.item);
  };

  const pinned = sortBySpecificity(candidates.filter((a) => a.pinToSuperPanel && !a.extensionSlot));
  const recommended = sortBySpecificity(
    candidates.filter((a) => !a.pinToSuperPanel && !a.extensionSlot),
  );
  const slots = candidates.filter((a) => Boolean(a.extensionSlot));

  const groups: FunnelGroup[] = [];
  if (pinned.length > 0) {
    groups.push({ id: "pinned", label: "高频置顶", items: pinned });
  }
  if (recommended.length > 0) {
    groups.push({ id: "recommended", label: "上下文推荐", items: recommended });
  }
  if (slots.length > 0) {
    groups.push({ id: "multimodal", label: "多模态扩展管线", items: slots });
  }

  return {
    prefixDispatch: null,
    groups,
    flatItems: groups.flatMap((g) => g.items),
  };
}
