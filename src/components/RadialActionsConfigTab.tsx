import { useMemo, useState } from "react";
import type { OmniBridgeApi } from "../lib/tauriBridge";
import type {
  ActionCatalogPatchItem,
  ActionItem,
  ActionsConfig,
  ContextKind,
} from "../types/protocol";

export type RadialProfileKey = "empty" | "text" | "image" | "files" | "default";

const OPEN_FULL_PANEL_ACTION_ID = "__open_full_panel__";
const ASK_AI_COMPOSE_ACTION_ID = "__ask_google_ai__";

const DIRECTIONS: ReadonlyArray<{ index: number; arrow: string; name: string }> = [
  { index: 0, arrow: "↑", name: "正上 · 1号位" },
  { index: 1, arrow: "↗", name: "右上 · 2号位" },
  { index: 2, arrow: "→", name: "正右 · 3号位" },
  { index: 3, arrow: "↘", name: "右下 · 4号位" },
  { index: 4, arrow: "↓", name: "正下 · 5号位" },
  { index: 5, arrow: "↙", name: "左下 · 6号位" },
  { index: 6, arrow: "←", name: "正左 · 7号位" },
  { index: 7, arrow: "↖", name: "左上 · 末位" },
];

// 3x3 compass visual mapping: -1 is center hub
const COMPASS_CELLS: readonly number[] = [7, 0, 1, 6, -1, 2, 5, 4, 3];

export const DEFAULT_PROFILE_SLOTS: Record<RadialProfileKey, readonly string[]> = {
  empty: [
    "google-ai-search",
    "ocr-local-slot",
    "snip-pin-slot",
    "obsidian-buerguo",
    "win-toggle-topmost",
    "color-pick-cursor",
    "qr-decode-slot",
    OPEN_FULL_PANEL_ACTION_ID,
  ],
  text: [
    "google-ai-search",
    ASK_AI_COMPOSE_ACTION_ID,
    "obsidian-buerguo",
    "obsidian-inbox",
    "dual-ai-compare",
    "google-web-udm14",
    "snip-pin-slot",
    OPEN_FULL_PANEL_ACTION_ID,
  ],
  image: [
    "ocr-local-slot",
    "vlm-ask-slot",
    "qr-decode-slot",
    "file-process-slot",
    "snip-pin-slot",
    "color-pick-cursor",
    "obsidian-archive",
    OPEN_FULL_PANEL_ACTION_ID,
  ],
  files: [
    "obsidian-archive",
    "file-process-slot",
    "win-copy-path",
    "win-open-terminal",
    "ocr-local-slot",
    "vlm-ask-slot",
    "qr-decode-slot",
    OPEN_FULL_PANEL_ACTION_ID,
  ],
  default: [
    "google-ai-search",
    ASK_AI_COMPOSE_ACTION_ID,
    "obsidian-buerguo",
    "obsidian-inbox",
    "dual-ai-compare",
    "google-web-udm14",
    "snip-pin-slot",
    OPEN_FULL_PANEL_ACTION_ID,
  ],
};

const PROFILE_META: ReadonlyArray<{
  key: RadialProfileKey;
  label: string;
  hint: string;
}> = [
  { key: "empty", label: "未选中 / 空白", hint: "未选中任何文字、图片或文件时长按右键唤起的轮盘" },
  { key: "text", label: "选中文本 / 链接", hint: "划选网页、文档或聊天文本时长按右键唤起的轮盘" },
  { key: "image", label: "图片 / 截图", hint: "剪贴板有图片或选中图片时唤起的轮盘" },
  { key: "files", label: "文件 / 音视频", hint: "在资源管理器选中文件或文件夹时唤起的轮盘" },
  { key: "default", label: "全局固定 / 兜底", hint: "当盘面策略为「全局固定」时统一生效，或作为未定制场景的默认基线" },
];

type SceneBucket = "all" | "empty" | "text" | "image" | "files";

const SCENE_CHIPS: ReadonlyArray<{
  key: Exclude<SceneBucket, "all">;
  label: string;
  kinds: readonly ContextKind[];
}> = [
  { key: "empty", label: "未选中", kinds: ["empty", "window"] },
  { key: "text", label: "文本", kinds: ["text", "url"] },
  { key: "image", label: "图片", kinds: ["image"] },
  { key: "files", label: "文件", kinds: ["files"] },
];

function shortLabelForActionId(actionId: string, actionsById: Map<string, ActionItem>): string {
  if (actionId === OPEN_FULL_PANEL_ACTION_ID) return "更多";
  if (actionId === ASK_AI_COMPOSE_ACTION_ID) return "补充提问";
  const presets: Record<string, string> = {
    "google-ai-search": "Google AI",
    "dual-ai-compare": "双引擎",
    "google-web-udm14": "纯网页",
    "perplexity-search": "Perplexity",
    "chatgpt-search": "ChatGPT",
    "claude-search": "Claude",
    "grok-search": "Grok",
    "obsidian-buerguo": "不贰过",
    "obsidian-inbox": "收件箱",
    "obsidian-archive": "归档Vault",
    "win-copy-path": "复制路径",
    "win-open-terminal": "开终端",
    "win-toggle-topmost": "窗口置顶",
    "win-clean-clipboard": "纯文本",
    "obsidian-cockpit-dashboard": "驾驶舱",
    "color-pick-cursor": "取色器",
    "ocr-local-slot": "离线 OCR",
    "vlm-ask-slot": "AI 看图",
    "snip-pin-slot": "吸框贴图",
    "qr-decode-slot": "二维码",
    "file-process-slot": "文件处理",
  };
  if (presets[actionId]) return presets[actionId];
  const act = actionsById.get(actionId);
  if (!act) return actionId;
  return act.name.slice(0, 6);
}

interface RadialActionsConfigTabProps {
  api: OmniBridgeApi;
  actionsConfig: ActionsConfig;
  onActionsConfigChanged: (cfg: ActionsConfig) => void;
  onToast: (ok: boolean, message: string) => void;
}

export function RadialActionsConfigTab({
  api,
  actionsConfig,
  onActionsConfigChanged,
  onToast,
}: RadialActionsConfigTabProps) {
  const [selectedProfile, setSelectedProfile] = useState<RadialProfileKey>("empty");
  const [focusedSector, setFocusedSector] = useState<number>(0);
  const [catalogFilter, setCatalogFilter] = useState<SceneBucket>("all");
  const [busy, setBusy] = useState(false);

  const actionsById = useMemo(
    () => new Map(actionsConfig.actions.map((a) => [a.id, a])),
    [actionsConfig.actions],
  );

  const customSlotsMap = actionsConfig.settings.radialSlots ?? {};
  const hasCustomOverride = Boolean(customSlotsMap[selectedProfile]?.length);

  const effectiveSlots: string[] = useMemo(() => {
    const fallback = DEFAULT_PROFILE_SLOTS[selectedProfile];
    const raw = customSlotsMap[selectedProfile] ?? fallback;
    const out: string[] = [];
    for (let i = 0; i < 8; i++) {
      out.push(raw[i] ?? fallback[i]);
    }
    return out;
  }, [customSlotsMap, selectedProfile]);

  const activeProfileMeta =
    PROFILE_META.find((p) => p.key === selectedProfile) ?? PROFILE_META[0];

  const handleSaveSlots = async (nextSlots: string[], okMsg: string) => {
    setBusy(true);
    try {
      const updated = await api.updateRadialSlots({
        profile: selectedProfile,
        slots: nextSlots,
      });
      onActionsConfigChanged(updated);
      onToast(true, okMsg);
    } catch (err) {
      onToast(false, `保存轮盘位置失败: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleSlotChange = (index: number, nextActionId: string) => {
    const next = [...effectiveSlots];
    next[index] = nextActionId;
    setFocusedSector(index);
    const dir = DIRECTIONS[index].arrow;
    void handleSaveSlots(
      next,
      `已将「${activeProfileMeta.label}」${dir} 位置设为 ${shortLabelForActionId(nextActionId, actionsById)}`,
    );
  };

  const handleSwapSlot = (index: number, delta: -1 | 1) => {
    const target = (index + delta + 8) % 8;
    const next = [...effectiveSlots];
    const tmp = next[index];
    next[index] = next[target];
    next[target] = tmp;
    setFocusedSector(target);
    void handleSaveSlots(
      next,
      `已交换 ${DIRECTIONS[index].arrow} 与 ${DIRECTIONS[target].arrow} 的功能位置`,
    );
  };

  const handleResetProfile = async () => {
    setBusy(true);
    try {
      const updated = await api.updateRadialSlots({
        profile: selectedProfile,
        slots: null,
      });
      onActionsConfigChanged(updated);
      onToast(true, `已恢复「${activeProfileMeta.label}」为默认 8 方位布局`);
    } catch (err) {
      onToast(false, `恢复默认布局失败: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleContextModeChange = async (nextMode: string) => {
    setBusy(true);
    try {
      const updated = await api.updateTriggerSettings({ radialContextMode: nextMode });
      onActionsConfigChanged(updated);
      onToast(true, "已更新轮盘 8 方位盘面策略");
    } catch (err) {
      onToast(false, `保存盘面策略失败: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const persistCatalog = async (nextActions: ActionItem[], okMsg: string) => {
    setBusy(true);
    try {
      const items: ActionCatalogPatchItem[] = nextActions.map((a) => ({
        id: a.id,
        enabled: a.enabled !== false,
        pinToSuperPanel: Boolean(a.pinToSuperPanel),
        contexts: a.contexts,
      }));
      const updated = await api.updateActionsCatalog({ items });
      onActionsConfigChanged(updated);
      onToast(true, okMsg);
    } catch (err) {
      onToast(false, `保存功能配置失败: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleToggleEnabled = (id: string) => {
    const enabledCount = actionsConfig.actions.filter((a) => a.enabled !== false).length;
    const target = actionsConfig.actions.find((a) => a.id === id);
    if (!target) return;
    if (target.enabled !== false && enabledCount <= 1) {
      onToast(false, "至少保留 1 个启用功能");
      return;
    }
    const next = actionsConfig.actions.map((a) =>
      a.id === id ? { ...a, enabled: a.enabled === false } : a,
    );
    void persistCatalog(
      next,
      target.enabled === false ? `已启用「${target.name}」` : `已停用「${target.name}」`,
    );
  };

  const handleTogglePin = (id: string) => {
    const target = actionsConfig.actions.find((a) => a.id === id);
    if (!target) return;
    const next = actionsConfig.actions.map((a) =>
      a.id === id ? { ...a, pinToSuperPanel: !a.pinToSuperPanel } : a,
    );
    void persistCatalog(
      next,
      !target.pinToSuperPanel
        ? `已将「${target.name}」置顶到推荐面板`
        : `已取消「${target.name}」面板置顶`,
    );
  };

  const handleToggleScene = (id: string, chip: (typeof SCENE_CHIPS)[number]) => {
    const target = actionsConfig.actions.find((a) => a.id === id);
    if (!target) return;
    const hasScene = chip.kinds.some((k) => target.contexts.includes(k));
    let nextContexts: ContextKind[];
    if (hasScene) {
      nextContexts = target.contexts.filter((k) => !chip.kinds.includes(k));
    } else {
      const merged = new Set<ContextKind>(target.contexts);
      for (const k of chip.kinds) merged.add(k);
      nextContexts = Array.from(merged);
    }
    const next = actionsConfig.actions.map((a) =>
      a.id === id ? { ...a, contexts: nextContexts } : a,
    );
    void persistCatalog(
      next,
      hasScene
        ? `已从「${chip.label}」场景移除「${target.name}」`
        : `已将「${target.name}」加入「${chip.label}」场景`,
    );
  };

  const handleMoveAction = (id: string, delta: -1 | 1) => {
    const idx = actionsConfig.actions.findIndex((a) => a.id === id);
    const targetIdx = idx + delta;
    if (idx < 0 || targetIdx < 0 || targetIdx >= actionsConfig.actions.length) return;
    const next = [...actionsConfig.actions];
    const [moved] = next.splice(idx, 1);
    next.splice(targetIdx, 0, moved);
    void persistCatalog(next, `已调整「${moved.name}」的默认排序`);
  };

  const filteredActions = useMemo(() => {
    if (catalogFilter === "all") return actionsConfig.actions;
    const chip = SCENE_CHIPS.find((c) => c.key === catalogFilter);
    if (!chip) return actionsConfig.actions;
    return actionsConfig.actions.filter((a) =>
      chip.kinds.some((k) => a.contexts.includes(k)),
    );
  }, [actionsConfig.actions, catalogFilter]);

  return (
    <div className="settings-page" data-testid="settings-radial-actions-page">
      <header className="settings-page-header">
        <h2>轮盘方位与各场景功能配置</h2>
        <p>
          按「未选中 / 选中文本 / 图片 / 文件 / 全局默认」分别定制 8 方向轮盘每个方位的功能；未选中默认首项为 Google AI，末位 ↖ 保留「更多」展开详细操作。
        </p>
      </header>

      <div className="settings-section-label">1. 各场景 8 方向轮盘位置配置</div>
      <div className="settings-group radial-config-card">
        <div className="setting-row">
          <div className="setting-row-info">
            <div className="setting-row-title">盘面切换策略</div>
            <div className="setting-row-desc">
              混合锚定默认按当前场景自动切换下方对应盘面；选「全局固定」则所有场景共用「全局固定 / 兜底」盘面
            </div>
          </div>
          <div className="setting-row-control">
            <select
              className="settings-select"
              data-testid="radial-cfg-context-mode"
              disabled={busy}
              value={actionsConfig.settings.radialContextMode ?? "hybrid_anchored"}
              onChange={(e) => void handleContextModeChange(e.target.value)}
            >
              <option value="hybrid_anchored">混合锚定（按场景切换，推荐）</option>
              <option value="fixed_global">全局固定 8 方位（纯肌肉记忆）</option>
              <option value="full_context_profiles">按上下文 4 套独立盘面</option>
            </select>
          </div>
        </div>

        <div className="radial-profile-tabs" role="tablist" aria-label="轮盘场景选择">
          {PROFILE_META.map((p) => {
            const isSelected = selectedProfile === p.key;
            const isCustom = Boolean(customSlotsMap[p.key]?.length);
            return (
              <button
                key={p.key}
                type="button"
                role="tab"
                aria-selected={isSelected}
                data-testid={`radial-profile-tab-${p.key}`}
                className={`radial-profile-tab ${isSelected ? "is-active" : ""}`}
                onClick={() => setSelectedProfile(p.key)}
              >
                <span>{p.label}</span>
                {isCustom && <span className="radial-custom-dot" title="已自定义" />}
              </button>
            );
          })}
        </div>

        <div className="radial-profile-banner">
          <span className="radial-profile-hint">
            {activeProfileMeta.hint}
            {hasCustomOverride ? " · 已自定义" : " · 当前使用内置推荐布局"}
          </span>
          <button
            type="button"
            className="btn-secondary is-compact"
            data-testid="radial-reset-profile-btn"
            disabled={busy || !hasCustomOverride}
            onClick={() => void handleResetProfile()}
          >
            ↩ 恢复该场景默认
          </button>
        </div>

        <div className="radial-editor-layout">
          {/* Live 3x3 Compass Preview */}
          <div className="radial-compass-preview" aria-label="8 方向轮盘实时预览">
            {COMPASS_CELLS.map((slotIdx, cellIdx) => {
              if (slotIdx === -1) {
                return (
                  <div key={`hub-${cellIdx}`} className="radial-compass-hub">
                    <span className="radial-compass-hub-title">轮盘</span>
                    <span className="radial-compass-hub-sub">点击方位编辑</span>
                  </div>
                );
              }
              const dir = DIRECTIONS[slotIdx];
              const actId = effectiveSlots[slotIdx];
              const isMore = actId === OPEN_FULL_PANEL_ACTION_ID;
              const isFocused = focusedSector === slotIdx;
              return (
                <button
                  key={dir.arrow}
                  type="button"
                  data-testid={`compass-cell-${slotIdx}`}
                  className={`radial-compass-cell ${isFocused ? "is-focused" : ""} ${isMore ? "is-more" : ""}`}
                  onClick={() => setFocusedSector(slotIdx)}
                >
                  <span className="radial-compass-dir">{dir.arrow}</span>
                  <span className="radial-compass-label">
                    {shortLabelForActionId(actId, actionsById)}
                  </span>
                </button>
              );
            })}
          </div>

          {/* 8 Slot Assignment Rows */}
          <div className="radial-slots-list">
            {DIRECTIONS.map((dir) => {
              const currentId = effectiveSlots[dir.index];
              const isFocused = focusedSector === dir.index;
              return (
                <div
                  key={dir.index}
                  className={`radial-slot-row ${isFocused ? "is-focused" : ""}`}
                  data-testid={`radial-slot-row-${dir.index}`}
                  onClick={() => setFocusedSector(dir.index)}
                >
                  <span className="radial-slot-badge">
                    <strong>{dir.arrow}</strong>
                    <span>{dir.name}</span>
                  </span>
                  <select
                    className="settings-select radial-slot-select"
                    aria-label={`${dir.name} 功能`}
                    data-testid={`radial-slot-select-${dir.index}`}
                    disabled={busy}
                    value={currentId}
                    onChange={(e) => handleSlotChange(dir.index, e.target.value)}
                  >
                    <optgroup label="内置特殊功能">
                      <option value={OPEN_FULL_PANEL_ACTION_ID}>
                        更多（滑过去展开完整详细操作面板）
                      </option>
                      <option value={ASK_AI_COMPOSE_ACTION_ID}>
                        补充提问（带选字补充问题问 AI）
                      </option>
                    </optgroup>
                    <optgroup label="全部可用功能">
                      {currentId !== OPEN_FULL_PANEL_ACTION_ID &&
                        currentId !== ASK_AI_COMPOSE_ACTION_ID &&
                        !actionsById.has(currentId) && (
                          <option value={currentId}>
                            {shortLabelForActionId(currentId, actionsById)} ({currentId})
                          </option>
                        )}
                      {actionsConfig.actions.map((act) => (
                        <option key={act.id} value={act.id}>
                          {act.name}
                          {act.prefix ? ` (${act.prefix})` : ""}
                          {act.enabled === false ? " [已停用]" : ""}
                        </option>
                      ))}
                    </optgroup>
                  </select>
                  <div className="radial-slot-swap">
                    <button
                      type="button"
                      className="btn-icon-mini"
                      data-testid={`radial-slot-up-${dir.index}`}
                      title="与上一个方位交换位置"
                      disabled={busy}
                      onClick={(e) => {
                        e.stopPropagation();
                        handleSwapSlot(dir.index, -1);
                      }}
                    >
                      ↑
                    </button>
                    <button
                      type="button"
                      className="btn-icon-mini"
                      data-testid={`radial-slot-down-${dir.index}`}
                      title="与下一个方位交换位置"
                      disabled={busy}
                      onClick={(e) => {
                        e.stopPropagation();
                        handleSwapSlot(dir.index, 1);
                      }}
                    >
                      ↓
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </div>

      <div className="settings-section-label">2. 全部功能开关、适用场景与面板排序</div>
      <div className="settings-group action-catalog-card">
        <div className="catalog-toolbar">
          <div className="seg-group" role="group" aria-label="按场景筛选功能">
            {(
              [
                { key: "all", label: `全部 (${actionsConfig.actions.length})` },
                { key: "empty", label: "未选中" },
                { key: "text", label: "选文本" },
                { key: "image", label: "图片" },
                { key: "files", label: "文件" },
              ] as const
            ).map((f) => (
              <button
                key={f.key}
                type="button"
                data-testid={`catalog-filter-${f.key}`}
                className={`seg-btn ${catalogFilter === f.key ? "is-active" : ""}`}
                onClick={() => setCatalogFilter(f.key)}
              >
                {f.label}
              </button>
            ))}
          </div>
          <span className="catalog-toolbar-hint">
            勾选适用场景决定功能何时在面板中自动推荐；排序决定默认靠前程度
          </span>
        </div>

        <div className="action-catalog-list" data-testid="action-catalog-list">
          {filteredActions.map((act) => {
            const globalIdx = actionsConfig.actions.findIndex((x) => x.id === act.id);
            const isEnabled = act.enabled !== false;
            return (
              <div
                key={act.id}
                className={`catalog-row ${!isEnabled ? "is-disabled" : ""}`}
                data-testid={`catalog-row-${act.id}`}
              >
                <label className="toggle-switch is-mini" title={isEnabled ? "已启用" : "已停用"}>
                  <input
                    type="checkbox"
                    aria-label={`启用 ${act.name}`}
                    data-testid={`catalog-enable-${act.id}`}
                    disabled={busy}
                    checked={isEnabled}
                    onChange={() => handleToggleEnabled(act.id)}
                  />
                  <span className="toggle-slider" />
                </label>

                <div className="catalog-info">
                  <div className="catalog-title-line">
                    <span className="catalog-name">{act.name}</span>
                    {act.prefix && <span className="catalog-prefix">{act.prefix}</span>}
                  </div>
                  {act.description && <div className="catalog-desc">{act.description}</div>}
                </div>

                <div className="catalog-scenes" role="group" aria-label={`${act.name} 适用场景`}>
                  {SCENE_CHIPS.map((chip) => {
                    const active = chip.kinds.some((k) => act.contexts.includes(k));
                    return (
                      <button
                        key={chip.key}
                        type="button"
                        data-testid={`catalog-scene-${act.id}-${chip.key}`}
                        aria-pressed={active}
                        disabled={busy}
                        className={`scene-chip-btn ${active ? "is-on" : ""}`}
                        onClick={() => handleToggleScene(act.id, chip)}
                      >
                        {chip.label}
                      </button>
                    );
                  })}
                </div>

                <div className="catalog-ops">
                  <button
                    type="button"
                    data-testid={`catalog-pin-${act.id}`}
                    aria-pressed={Boolean(act.pinToSuperPanel)}
                    disabled={busy}
                    title={act.pinToSuperPanel ? "已置顶到推荐面板（点击取消）" : "置顶到推荐面板"}
                    className={`btn-pin-mini ${act.pinToSuperPanel ? "is-pinned" : ""}`}
                    onClick={() => handleTogglePin(act.id)}
                  >
                    ★
                  </button>
                  <button
                    type="button"
                    className="btn-icon-mini"
                    data-testid={`catalog-up-${act.id}`}
                    title="上移（默认更靠前）"
                    disabled={busy || globalIdx <= 0}
                    onClick={() => handleMoveAction(act.id, -1)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    className="btn-icon-mini"
                    data-testid={`catalog-down-${act.id}`}
                    title="下移"
                    disabled={busy || globalIdx >= actionsConfig.actions.length - 1}
                    onClick={() => handleMoveAction(act.id, 1)}
                  >
                    ↓
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
