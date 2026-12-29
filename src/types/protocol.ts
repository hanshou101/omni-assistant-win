export type TriggerSource =
  | "long_right_click"
  | "middle_click"
  | "double_tap_ctrl"
  | "side_button"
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

export type RadialInteractionMode =
  | "unified"
  | "hold_drag_auto_outer"
  | "hold_flick_release"
  | "hover_exit_waiting_release"
  | "hover_exit_active";

export interface RadialSlotItem {
  index: number;
  dir: string;
  actionId: string;
  label: string;
  subtitle: string;
  icon: string;
  isOpenPanel: boolean;
  isActiveState?: boolean;
}

export interface RadialOpenPayload {
  mode: RadialInteractionMode;
  slots: RadialSlotItem[];
  contextLabel: string;
  deadzonePx: number;
  hoverTriggerPx: number;
  windowSize: number;
  theme: "system" | "light" | "dark" | string;
  isClamped?: boolean;
  initialMove?: RadialMovePayload;
}

export interface RadialMovePayload {
  dx: number;
  dy: number;
  sector: number | null;
  armed?: boolean;
  outerUnlocked?: boolean;
}

export interface RadialModePayload {
  mode: RadialInteractionMode;
}

export interface PanelLayoutPayload {
  compact: boolean;
  reverseOrder: boolean;
  suppressWheelMs: number;
}

export interface ActionSettings {
  longRightClickEnabled?: boolean;
  longRightClickMs: number;
  longRightClickMoveTolerancePx: number;
  longRightClickMode?: "radial_hover_exit" | "panel" | string;
  middleClickEnabled: boolean;
  middleButtonMode?: "radial_or_panel" | "panel_only" | "radial_only" | string;
  doubleTapCtrlEnabled?: boolean;
  sideButtonTrigger?: "none" | "xbutton1" | "xbutton2" | string;
  sideButtonMode?: "radial" | "panel" | string;
  panelLayout?: "compact_cursor_anchor" | "classic_full" | string;
  radialDeadzonePx?: number;
  radialHoverTriggerPx?: number;
  radialContextMode?: "hybrid_anchored" | "fixed_global" | "full_context_profiles" | string;
  radialSlots?: Record<string, string[]>;
  autoHideOnBlur?: boolean;
  clipboardHotkey: string;
  clipboardAutoPasteWindowSec: number;
  urlMaxEncodedChars: number;
  urlOpenMode?: "direct_url" | "ask_compose" | "copy_and_open_base" | string;
  urlOverflowPolicy?: "ask" | "copy_and_open_base" | "truncate" | string;
}

export interface UpdateTriggerSettingsRequest {
  longRightClickEnabled?: boolean;
  longRightClickMs?: number;
  longRightClickMode?: string;
  middleClickEnabled?: boolean;
  middleButtonMode?: string;
  doubleTapCtrlEnabled?: boolean;
  autoHideOnBlur?: boolean;
  sideButtonTrigger?: string;
  sideButtonMode?: string;
  panelLayout?: string;
  radialDeadzonePx?: number;
  radialHoverTriggerPx?: number;
  radialContextMode?: string;
  urlOpenMode?: string;
  urlOverflowPolicy?: string;
  urlMaxEncodedChars?: number;
}

export interface ActionItem {
  id: string;
  name: string;
  description?: string;
  prefix?: string;
  aliases?: string[];
  icon: string;
  layer: ActionLayer;
  pinToSuperPanel: boolean;
  enabled?: boolean;
  contexts: ContextKind[];
  kind: ActionKind;
  template?: string;
  templates?: string[];
  longTextFallback?: string;
  systemAction?: string;
  commandId?: string;
  prompt?: string;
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

export interface AskQuickPrompt {
  id: string;
  label: string;
  prompt: string;
}

export interface UpdateAskPreferencesRequest {
  quickPrompts?: AskQuickPrompt[];
  resetDefaults?: boolean;
  chipClickMode?: "send" | "fill";
  defaultTarget?: string;
  lastTargetActionId?: string;
}

export interface UpdateRadialSlotsRequest {
  profile: "default" | "empty" | "text" | "image" | "files" | string;
  slots?: string[] | null;
}

export interface ActionCatalogPatchItem {
  id: string;
  enabled: boolean;
  pinToSuperPanel: boolean;
  contexts: ContextKind[];
}

export interface UpdateActionsCatalogRequest {
  items: ActionCatalogPatchItem[];
}

export interface LocalSettings {
  theme: "system" | "light" | "dark";
  vaultPath?: string;
  autoCheckUpdate?: boolean;
  autoInstallUpdate?: boolean;
  enableWebviewLowMemory?: boolean;
  webviewLowMemoryDelaySecs: number;
  extraTerminalBlacklist: string[];
  urlBrowser?: "system" | "chrome" | "edge" | "firefox" | "custom" | string;
  urlBrowserPath?: string;
  hasStandaloneVlm?: boolean;
  vlmProvider?: string;
  vlmBaseUrl?: string;
  vlmModel?: string;
  hasMediaTranscribe?: boolean;
  mediaTranscribeProvider?: string;
  mediaTranscribeEndpoint?: string;
  mediaTranscribeModel?: string;
  hasPluginSource?: boolean;
  pluginSourceKind?: string;
  pluginSourceLocation?: string;
  pluginSourceHasToken?: boolean;
  pluginSourceAutoSync?: boolean;
  askQuickPrompts?: AskQuickPrompt[];
  askChipClickMode?: "send" | "fill" | string;
  askDefaultTarget?: string;
  askLastTargetActionId?: string;
  urlOpenContainer?: "tab" | "popup" | string;
  quickPopupEngine?: "browser_app" | "webview" | string;
  quickPopupWidth?: number;
  quickPopupHeight?: number;
  ocrPopupMode?: "side_popup" | "classic_panel" | string;
  ocrAutoCopy?: boolean;
  ocrPopupWidth?: number;
  ocrPopupHeight?: number;
  topmostHudEnabled?: boolean;
  topmostBorderEnabled?: boolean;
  topmostBadgeEnabled?: boolean;
  topmostBorderColor?: string;
  pluginMarketSources?: string[];
}

export interface TopmostWindowInfo {
  hwnd: number;
  title: string;
  exe: string;
  pid: number;
  managedByUs: boolean;
  isMinimized?: boolean;
}

export interface TopmostHudPayload {
  hwnd: number;
  isTopmost: boolean;
  appName: string;
  windowTitle: string;
  theme: "system" | "light" | "dark" | string;
  sequence: number;
  summaryMessage?: string;
}

export interface TopmostStateSnapshot {
  windows: TopmostWindowInfo[];
  foregroundIsTopmost: boolean;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseUrl: string;
  releaseNotes: string;
  portableAssetName?: string;
  portableDownloadUrl?: string;
  setupAssetName?: string;
  setupDownloadUrl?: string;
  checksumsUrl?: string;
  checkedAt: string;
}

export interface UpdateProgressEvent {
  stage: string;
  message: string;
  downloadedBytes: number;
  totalBytes?: number;
  percent: number;
}

export interface UpdateApplyResult {
  updated: boolean;
  restarting: boolean;
  targetVersion: string;
  mode: string;
  sha256: string;
  message: string;
}

export interface ObsidianVaultInfo {
  name: string;
  path: string;
  open: boolean;
  pluginInstalled: boolean;
  pluginVersion?: string;
  pluginEnabled: boolean;
}

export interface SyncObsidianPluginRequest {
  vaultPath: string;
  kind: "local_dir" | "remote_base_url";
  location: string;
  authToken?: string;
  autoSyncOnStartup: boolean;
}

export interface PluginSyncResult {
  ok: boolean;
  vaultPath: string;
  pluginDir: string;
  version: string;
  enabledInCommunityPlugins: boolean;
  message: string;
}

export interface BootstrapState {
  appVersion?: string;
  context: ContextPayload;
  actionsConfig: ActionsConfig;
  bridgeStatus: BridgeStatusSummary;
  contextMenuStatus: ContextMenuStatus;
  settings: LocalSettings;
  homeDir: string;
  actionsPath: string;
  ahkDetected?: boolean;
  ahkElevatedAboveSelf?: boolean;
  isElevated?: boolean;
  rawInputActive?: boolean;
  panelPinned?: boolean;
  autostartEnabled?: boolean;
  latestUpdate?: UpdateCheckResult | null;
  topmostWindows?: TopmostWindowInfo[];
  foregroundIsTopmost?: boolean;
}

export interface ExecuteActionRequest {
  actionId: string;
  overrideText?: string;
  forceTruncateUrl?: boolean;
  copyAndOpenBaseUrl?: boolean;
  skipAskCompose?: boolean;
  openContainerOverride?: "tab" | "popup";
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

// ---------- Wave 2 Multimodal Types ----------

export interface OcrWordBox {
  text: string;
  rect: ScreenRect;
}

export interface OcrLineResult {
  text: string;
  rawText: string;
  words: OcrWordBox[];
}

export interface OcrResultPayload {
  text: string;
  rawText: string;
  language: string;
  lines: OcrLineResult[];
  elapsedMs: number;
  sourceLabel: string;
  imageDataUrl?: string;
  imageTempPath?: string;
  imageWidth: number;
  imageHeight: number;
}

export type VlmProvider = "open_ai" | "gemini";
export type VlmConfigSource = "obsidian_bridge" | "local_settings";

export interface VlmConfigStatus {
  configured: boolean;
  source?: VlmConfigSource;
  provider?: VlmProvider;
  model?: string;
  baseUrl?: string;
  message: string;
  setupHint?: string;
}

export interface StandaloneVlmConfig {
  provider: string;
  baseUrl: string;
  apiKey: string;
  model: string;
}

export interface VlmPreset {
  id: string;
  label: string;
  prompt: string;
}

export interface VlmChatTurn {
  role: "user" | "assistant";
  content: string;
}

export interface VlmStreamEvent {
  requestId: string;
  delta: string;
  done: boolean;
  error?: string;
  model?: string;
  source?: VlmConfigSource;
}

export interface StartVlmStreamRequest {
  requestId: string;
  prompt: string;
  history: VlmChatTurn[];
  imageDataUrl?: string;
  imageTempPath?: string;
  mediaMime?: string;
}

export type SnapCandidateKind = "uia_element" | "window";

export interface SnapCandidateRect {
  rect: ScreenRect;
  kind: SnapCandidateKind;
  label?: string;
}

export type SnipMode = "toolbar" | "ocr" | "vlm" | "qr" | "pin";

export interface SnipSessionSnapshot {
  bounds: ScreenRect;
  mode: SnipMode;
  wgcSupported: boolean;
  backgroundDataUrl: string;
  uiaRects: SnapCandidateRect[];
  windowRects: SnapCandidateRect[];
}

export interface FinishSnipRequest {
  region: ScreenRect;
  action: "pin" | "ocr" | "vlm" | "qr" | "copy" | "archive";
}

export interface FinishSnipResponse {
  ok: boolean;
  message: string;
  pinId?: string;
}

export interface PinImagePayload {
  id: string;
  width: number;
  height: number;
  dataUrl: string;
  tempPath: string;
}

export interface QrCodeMatch {
  content: string;
  isUrl: boolean;
  version: number;
  eccLevel: number;
  bounds: [CursorPos, CursorPos, CursorPos, CursorPos];
}

export interface QrScanResult {
  codes: QrCodeMatch[];
  elapsedMs: number;
  sourceLabel: string;
  imageWidth: number;
  imageHeight: number;
}

export interface SampledColor {
  hex: string;
  rgb: [number, number, number];
  rgbCss: string;
  hslCss: string;
  contrastHex: string;
}

export interface PixelMagnifierPatch {
  centerX: number;
  centerY: number;
  gridSize: number;
  pixelsHex: string[];
  centerColor: SampledColor;
}

export type ImageProcessOp =
  | "compress_lossless"
  | "compress_lossy"
  | "convert_webp"
  | "to_data_uri_base64";

export interface ImageProcessResult {
  op: ImageProcessOp;
  sourcePath: string;
  outputPath?: string;
  originalBytes: number;
  outputBytes: number;
  savingsPercent: number;
  dataUri?: string;
  width: number;
  height: number;
  mime: string;
  message: string;
}

export interface PdfQuickInfo {
  path: string;
  fileName: string;
  sizeBytes: number;
  pdfVersion: string;
  pageCountEstimate: number;
  title?: string;
  author?: string;
  textPreview: string;
  canSendToVlm: boolean;
}

export interface MediaQuickInfo {
  path: string;
  fileName: string;
  ext: string;
  mediaKind: "audio" | "video";
  mime: string;
  sizeBytes: number;
  durationSecs?: number;
  sampleRateHz?: number;
  channels?: number;
  containerSummary: string;
  transcribeSupported: boolean;
}

export type MultimodalFileInspect =
  | {
      kind: "image";
      path: string;
      fileName: string;
      sizeBytes: number;
      width: number;
      height: number;
      mime: string;
      previewDataUrl: string;
    }
  | ({ kind: "pdf" } & PdfQuickInfo)
  | ({ kind: "media" } & MediaQuickInfo)
  | {
      kind: "unsupported";
      path: string;
      fileName: string;
      sizeBytes: number;
      message: string;
    };

export type MultimodalCategory =
  | "image"
  | "pdf"
  | "audio"
  | "video"
  | "text_or_url"
  | "mixed_files"
  | "empty";

export interface MultimodalRouteHint {
  category: MultimodalCategory;
  badgeLabel: string;
  recommendedActionIds: string[];
  primaryFilePath?: string;
  supportsOcr: boolean;
  supportsVlm: boolean;
  supportsQr: boolean;
  supportsImageProcess: boolean;
  supportsMediaTranscribe: boolean;
}

export interface MediaTranscribeConfig {
  provider: "openai_whisper" | "gemini_multimodal" | "custom_http";
  endpointUrl: string;
  apiKey?: string;
  model: string;
  language?: string;
}

export type OpenVlmBubblePayload = {
  kind: "open_vlm_bubble";
  configStatus: VlmConfigStatus;
  presets: VlmPreset[];
  initialPrompt?: string;
  imageDataUrl?: string;
  imageTempPath?: string;
  mediaMime?: string;
  mediaLabel?: string;
  pdfInfo?: PdfQuickInfo;
};

export type FileProcessPanelPayload = {
  kind: "file_process_panel";
  inspect: MultimodalFileInspect;
  routeHint: MultimodalRouteHint;
  hasMediaTranscribe: boolean;
  mediaTranscribeProvider?: string;
  mediaTranscribeEndpoint?: string;
  mediaTranscribeModel?: string;
};

export interface QuickPopupTabItem {
  title: string;
  url: string;
}

export interface QuickPopupStatePayload {
  visible: boolean;
  engine: "browser_app" | "webview" | string;
  actionId: string;
  actionName: string;
  tabs: QuickPopupTabItem[];
  activeIndex: number;
  pinned: boolean;
  tiled: boolean;
  currentUrl: string;
}

export type ToolResultPayload =
  | {
      kind: "ocr";
      result: OcrResultPayload;
      autoCopied: boolean;
      anchorRect: ScreenRect;
      pinned: boolean;
    }
  | {
      kind: "qr";
      result: QrScanResult;
      anchorRect: ScreenRect;
      pinned: boolean;
    };

export interface ToolResultHandoffRequest {
  action: "google_ai" | "buerguo" | "inbox" | "vlm" | "open_url" | "resnip_ocr" | "resnip_qr";
  text: string;
  imageDataUrl?: string;
  imageTempPath?: string;
  sourceLabel?: string;
}

export type ActionExecutionResult =
  | {
      kind: "opened_urls";
      urls: string[];
      message: string;
    }
  | {
      kind: "open_quick_popup";
      actionId: string;
      actionName: string;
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
      kind: "ocr_result";
      result: OcrResultPayload;
    }
  | {
      kind: "qr_result";
      result: QrScanResult;
    }
  | {
      kind: "open_ask_compose";
      initialTargetActionId: string;
      quotedText: string;
    }
  | OpenVlmBubblePayload
  | FileProcessPanelPayload
  | {
      kind: "launch_overlay";
      overlay: "snip" | "eyedropper";
      mode?: string;
      message: string;
    };

// ---------- v0.2.8 Optional Plugin Marketplace & Remote Handoff Alert Types ----------

export interface PluginCatalogEntry {
  id: string;
  name: string;
  version: string;
  protocol: string;
  runtimeKind: string;
  author: string;
  category: string;
  icon: string;
  description: string;
  homepage: string;
  minAppVersion: string;
  permissions: string[];
  tags: string[];
  manifestUrl: string;
  manifestSha256: string;
  schemaUrl: string;
  schemaSha256: string;
  packageSha256: string;
  sourceUrl: string;
  isOfficial: boolean;
}

export interface PluginSchemaOption {
  value: string;
  label: string;
}

export interface PluginSchemaQuickAction {
  id: string;
  label: string;
}

export interface PluginSchemaField {
  key: string;
  type: "text" | "url" | "password" | "number" | "select" | "boolean" | "handoff_sources" | string;
  label: string;
  description?: string;
  default?: unknown;
  min?: number;
  max?: number;
  placeholder?: string;
  options?: PluginSchemaOption[];
}

export interface PluginSchemaDoc {
  schemaVersion?: number;
  pluginId?: string;
  title?: string;
  description?: string;
  quickActions?: PluginSchemaQuickAction[];
  fields?: PluginSchemaField[];
}

export interface SourceConnectionState {
  sourceId: string;
  sourceName: string;
  mode: string;
  connected: boolean;
  lastEventAt?: string;
  lastError?: string;
}

export interface PluginRuntimeStatus {
  running: boolean;
  dndEnabled: boolean;
  activeSources: number;
  connectedSources: number;
  pendingAlerts: number;
  lastEventAt?: string;
  lastError?: string;
  sourceStates: SourceConnectionState[];
}

export interface InstalledPluginView {
  id: string;
  name: string;
  version: string;
  runtimeKind: string;
  icon: string;
  description: string;
  enabled: boolean;
  installedAt: string;
  updatedAt: string;
  sourceUrl: string;
  packageSha256: string;
  hasUpdate: boolean;
  latestVersion?: string;
  manifest: Record<string, unknown>;
  schema: PluginSchemaDoc;
  config: Record<string, unknown>;
}

export interface PluginMarketState {
  catalog: PluginCatalogEntry[];
  installed: InstalledPluginView[];
  customSources: string[];
  catalogSourceNote: string;
  warnings: string[];
  lastRefreshedAt: string;
  handoffRuntime: PluginRuntimeStatus;
}

export interface RemoteHandoffSource {
  id: string;
  name: string;
  enabled: boolean;
  protocol: string;
  endpointUrl: string;
  streamUrl: string;
  ackUrlTemplate: string;
  authHeaderName: string;
  authToken: string;
  hasAuthToken?: boolean;
  clearAuthToken?: boolean;
  transport: "sse_with_poll_fallback" | "poll" | string;
  pollIntervalSec: number;
  minPriority?: "P0" | "P1" | "P2" | string;
  ignoreRateLimited?: boolean;
}

export interface ParsedHandoffConfig {
  protocol: string;
  name: string;
  endpointUrl: string;
  streamUrl: string;
  ackUrlTemplate: string;
  authHeaderName: string;
  authToken: string;
  pollIntervalSec: number;
  minPriority: "P0" | "P1" | "P2" | string;
  ignoreRateLimited: boolean;
}

export interface HandoffConnectionTestResult {
  ok: boolean;
  sourceName: string;
  schemaVersion: string;
  pendingCount: number;
  totalCount: number;
  latencyMs: number;
  message: string;
}

export interface HandoffAlertItem {
  id: string;
  title: string;
  summary: string;
  value_badge: string;
  priority: "P0" | "P1" | "P2" | string;
  mode: "replayable" | "live_session" | string;
  status: string;
  steps: string[];
  action_url: string;
  launch_mode: string;
  expires_at?: string | null;
  created_at: string;
  updated_at: string;
  rate_limited: boolean;
  snoozed_until?: string | null;
  ack_url?: string | null;
}

export interface AttentionAlertPayload {
  sourceId: string;
  sourceName: string;
  item: HandoffAlertItem;
  ackUrl: string;
  snoozeMinutes: number;
  launchContainer: "browser_app" | "browser_tab" | "builtin_webview" | string;
  enableSound: boolean;
  dndEnabled: boolean;
  isLocalTest: boolean;
  queueTotal: number;
  theme: "system" | "light" | "dark" | string;
  sequence: number;
}
