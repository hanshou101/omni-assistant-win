export type SettingsTabId =
  | "interaction"
  | "radial_actions"
  | "tools"
  | "search_url"
  | "ask_prompts"
  | "obsidian"
  | "plugins"
  | "system";

export interface SettingsTabMeta {
  readonly id: SettingsTabId;
  readonly icon: string;
  readonly label: string;
  readonly desc: string;
}

export const DEFAULT_SETTINGS_TAB: SettingsTabId = "interaction";

/**
 * Single Source of Truth for Settings window navigation tabs (MECE 8-tab IA).
 * Shared across `src/main.tsx`, `src/components/SettingsWindow.tsx`, and
 * `src/components/SetupUpdatePanel.tsx` (mirrored by `VALID_SETTINGS_TABS` in Rust).
 */
export const SETTINGS_TABS: readonly SettingsTabMeta[] = [
  {
    id: "interaction",
    icon: "🖱️",
    label: "唤起与面板",
    desc: "鼠标/键盘唤起与面板行为",
  },
  {
    id: "radial_actions",
    icon: "🎡",
    label: "轮盘与功能",
    desc: "盘面策略、8 方位与动作开关",
  },
  {
    id: "tools",
    icon: "🧰",
    label: "桌面工具",
    desc: "窗口置顶、框选 OCR 与二维码",
  },
  {
    id: "search_url",
    icon: "🔍",
    label: "搜索与网页",
    desc: "标签页/小弹窗、浏览器与长文本",
  },
  {
    id: "ask_prompts",
    icon: "💬",
    label: "补充提问",
    desc: "快捷模板增删改与偏好",
  },
  {
    id: "obsidian",
    icon: "🔌",
    label: "Obsidian 插件",
    desc: "仓库扫描与一键同步",
  },
  {
    id: "plugins",
    icon: "🧩",
    label: "插件市场",
    desc: "可选扩展插件与远程强提醒",
  },
  {
    id: "system",
    icon: "⚙️",
    label: "系统与更新",
    desc: "外观主题、自动更新与系统集成",
  },
] as const;

export const VALID_SETTINGS_TABS: readonly SettingsTabId[] = SETTINGS_TABS.map(
  (tab) => tab.id,
);

export function parseSettingsTab(
  raw: string | null | undefined,
): SettingsTabId | undefined {
  if (!raw) return undefined;
  const norm = raw.trim().toLowerCase() as SettingsTabId;
  return VALID_SETTINGS_TABS.includes(norm) ? norm : undefined;
}
