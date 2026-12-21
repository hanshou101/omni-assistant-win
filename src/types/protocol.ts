export type TriggerSource =
  | "long_right_click"
  | "middle_click"
  | "hotkey_clipboard"
  | "shell_context_menu"
  | "cli"
  | "audio_hotkey";

export type ContextKind =
  | "text"
  | "url"
  | "image"
  | "files"
  | "audio"
  | "video"
  | "color"
  | "window"
  | "empty";

export type FileCategory =
  | "image"
  | "pdf"
  | "audio"
  | "video"
  | "text"
  | "code"
  | "folder"
  | "other";

export interface ImageContext {
  mime: string;
  base64?: string;
  tempPath?: string;
  width: number;
  height: number;
  source: "clipboard" | "file" | "region_capture" | "uia_element";
}

export interface FileEntry {
  path: string;
  name: string;
  ext: string;
  isDir: boolean;
  category: FileCategory;
}

export interface CursorPos {
  x: number;
  y: number;
}

export interface ScreenRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ForegroundApp {
  exe: string;
  title: string;
  pid: number;
  isTerminal: boolean;
}

export interface ContextPayload {
  version: string;
  capturedAt: string;
  trigger: TriggerSource;
  kind: ContextKind;
  text?: string;
  url?: string;
  image?: ImageContext;
  files?: FileEntry[];
  cursor: CursorPos;
  targetRect?: ScreenRect;
  pixelHex?: string;
  foregroundApp?: ForegroundApp;
  terminalGuarded?: boolean;
  guardReason?: string;
}

export type ActionLayer = "L1" | "L2";

export type ActionKind =
  | "url"
  | "url_multi"
  | "ocr_local"
  | "vlm_ask"
  | "snip_pin"
  | "qr_decode"
  | "color_pick"
  | "file_process"
  | "win_system"
  | "obsidian_inbox"
  | "obsidian_buerguo"
  | "obsidian_archive"
  | "obsidian_cockpit";

export interface ActionSettings {
  longRightClickMs: number;
  longRightClickMoveTolerancePx: number;
  middleClickEnabled: boolean;
  clipboardHotkey: string;
  clipboardAutoPasteWindowSec: number;
  urlMaxEncodedChars: number;
}

export interface ActionItem {
  id: string;
  name: string;
  description?: string;
  prefix?: string;
  icon: string;
  layer: ActionLayer;
  pinToSuperPanel: boolean;
  contexts: ContextKind[];
  kind: ActionKind;
  template?: string;
  templates?: string[];
  longTextFallback?: string;
  systemAction?: string;
  commandId?: string;
  extensionSlot?: string;
}

export interface ActionsConfig {
  version: number;
  settings: ActionSettings;
  actions: ActionItem[];
}

export interface BridgeStatusSummary {
  connected: boolean;
  port?: number;
  vaultName?: string;
  vaultPath?: string;
  pluginVersion?: string;
  hasLifeCockpit: boolean;
  hasBuErGuo: boolean;
  hasAiConfig: boolean;
  message?: string;
}

export interface ContextMenuStatus {
  installed: boolean;
  installedRoots: string[];
  missingRoots: string[];
}

export interface LocalSettings {
  theme: "system" | "light" | "dark";
  vaultPath?: string;
  webviewLowMemoryDelaySecs: number;
  extraTerminalBlacklist: string[];
}

export interface BootstrapState {
  context: ContextPayload;
  actionsConfig: ActionsConfig;
  bridgeStatus: BridgeStatusSummary;
  contextMenuStatus: ContextMenuStatus;
  settings: LocalSettings;
  homeDir: string;
  actionsPath: string;
}

export interface ExecuteActionRequest {
  actionId: string;
  overrideText?: string;
  forceTruncateUrl?: boolean;
  copyAndOpenBaseUrl?: boolean;
}

export interface BuErGuoHit {
  title: string;
  path: string;
  snippet: string;
  obsidianUri: string;
}

export type UrlExpansionOutcome =
  | {
      status: "ready";
      url: string;
      encodedLen: number;
    }
  | {
      status: "exceeds_limit";
      encodedLen: number;
      limit: number;
      rawChars: number;
      truncatedChars: number;
      truncatedUrl: string;
      baseUrl: string;
      fallback?: string;
    };

export type ActionExecutionResult =
  | {
      kind: "opened_urls";
      urls: string[];
      message: string;
    }
  | {
      kind: "url_length_exceeded";
      actionId: string;
      actionName: string;
      outcome: Extract<UrlExpansionOutcome, { status: "exceeds_limit" }>;
    }
  | {
      kind: "message";
      ok: boolean;
      message: string;
      copiedText?: string;
    }
  | {
      kind: "bu_er_guo_results";
      query: string;
      hits: BuErGuoHit[];
      offline: boolean;
      message?: string;
    }
  | {
      kind: "wave2_extension_slot";
      slot: string;
      actionName: string;
      message: string;
      pixelHex?: string;
    };
