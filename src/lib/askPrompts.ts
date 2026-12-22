import type { ActionItem, AskQuickPrompt } from "../types/protocol";

export const DEFAULT_ASK_QUICK_PROMPTS: AskQuickPrompt[] = [
  {
    id: "explain-plain",
    label: "通俗解释",
    prompt: "请用通俗易懂的大白话解释下面这段内容的核心意思与背景：",
  },
  {
    id: "summarize-points",
    label: "总结要点",
    prompt: "请提炼下面这段内容最核心的 3-5 条关键要点：",
  },
  {
    id: "translate-zh",
    label: "翻译成中文",
    prompt: "请将下面这段内容准确、自然地翻译为中文，并解释关键专业术语：",
  },
  {
    id: "debug-error",
    label: "排查报错",
    prompt: "请直接定位下面这段报错或现象的根因，并给出最快的排查与修复步骤：",
  },
  {
    id: "concrete-examples",
    label: "举具体例子",
    prompt: "请结合实际场景，举 2 个具体例子帮我直观理解下面这段话：",
  },
  {
    id: "critical-review",
    label: "批判性审视",
    prompt: "请客观看待下面这段观点：它的前提假设、潜在漏洞与反例是什么？",
  },
];

/**
 * Combines a user question or quick prompt template with the quoted selected text.
 * Supports optional `{{text}}` placeholder for custom insertion position; otherwise appends
 * the quote cleanly as `「...」` for full backwards compatibility.
 */
export function composeAskPayload(questionOrPrompt: string, quotedText: string): string {
  const q = questionOrPrompt.trim();
  const ctx = quotedText.trim();
  if (!q) return ctx;
  if (q.includes("{{text}}")) {
    return q.split("{{text}}").join(ctx).trim();
  }
  if (ctx) return `${q}\n\n「${ctx}」`;
  return q;
}

export function resolveInitialAskTarget(
  targetOptions: ActionItem[],
  explicitInitialTargetId: string | undefined,
  defaultTargetSetting: string | undefined,
  lastTargetActionId: string | undefined,
): string {
  const hasOption = (id: string | undefined): id is string =>
    Boolean(id && targetOptions.some((a) => a.id === id));

  const isExplicitNonDefault =
    Boolean(explicitInitialTargetId) && explicitInitialTargetId !== "google-ai-search";

  if (isExplicitNonDefault && hasOption(explicitInitialTargetId)) {
    return explicitInitialTargetId!;
  }

  const pref = (defaultTargetSetting ?? "last_used").trim();
  if (pref !== "last_used" && hasOption(pref)) {
    return pref;
  }

  if (pref === "last_used" && hasOption(lastTargetActionId)) {
    return lastTargetActionId;
  }

  if (hasOption(explicitInitialTargetId)) {
    return explicitInitialTargetId;
  }

  return targetOptions[0]?.id ?? "google-ai-search";
}

export function createQuickPrompt(
  list: AskQuickPrompt[],
  labelRaw: string,
  promptRaw: string,
): AskQuickPrompt[] {
  const prompt = promptRaw.trim() || labelRaw.trim();
  const label = labelRaw.trim() || Array.from(prompt).slice(0, 12).join("");
  if (!label && !prompt) return list;

  const baseId = `custom-${Date.now().toString(36)}`;
  let id = baseId;
  let seq = 2;
  const existing = new Set(list.map((x) => x.id));
  while (existing.has(id)) {
    id = `${baseId}-${seq++}`;
  }

  return [...list, { id, label, prompt }];
}

export function updateQuickPrompt(
  list: AskQuickPrompt[],
  id: string,
  labelRaw: string,
  promptRaw: string,
): AskQuickPrompt[] {
  const prompt = promptRaw.trim() || labelRaw.trim();
  const label = labelRaw.trim() || Array.from(prompt).slice(0, 12).join("");
  if (!label && !prompt) return list;

  return list.map((item) => (item.id === id ? { ...item, label, prompt } : item));
}

export function deleteQuickPrompt(list: AskQuickPrompt[], id: string): AskQuickPrompt[] {
  return list.filter((item) => item.id !== id);
}

export function moveQuickPrompt(
  list: AskQuickPrompt[],
  id: string,
  direction: "up" | "down",
): AskQuickPrompt[] {
  const idx = list.findIndex((item) => item.id === id);
  if (idx < 0) return list;
  const targetIdx = direction === "up" ? idx - 1 : idx + 1;
  if (targetIdx < 0 || targetIdx >= list.length) return list;
  const next = [...list];
  const [moved] = next.splice(idx, 1);
  next.splice(targetIdx, 0, moved);
  return next;
}
