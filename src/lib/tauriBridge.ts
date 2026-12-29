import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ActionExecutionResult,
  ActionsConfig,
  AttentionAlertPayload,
  BootstrapState,
  BridgeStatusSummary,
  ContextMenuStatus,
  ContextPayload,
  ExecuteActionRequest,
  FinishSnipRequest,
  FinishSnipResponse,
  HandoffConnectionTestResult,
  ImageProcessOp,
  ImageProcessResult,
  LocalSettings,
  MediaTranscribeConfig,
  MultimodalFileInspect,
  ObsidianVaultInfo,
  OcrResultPayload,
  PanelLayoutPayload,
  ParsedHandoffConfig,
  PinImagePayload,
  PixelMagnifierPatch,
  PluginMarketState,
  PluginSyncResult,
  QrScanResult,
  QuickPopupStatePayload,
  RadialModePayload,
  RadialMovePayload,
  RadialOpenPayload,
  RemoteHandoffSource,
  ScreenRect,
  SnipSessionSnapshot,
  StandaloneVlmConfig,
  StartVlmStreamRequest,
  SyncObsidianPluginRequest,
  ToolResultHandoffRequest,
  ToolResultPayload,
  TopmostHudPayload,
  TopmostStateSnapshot,
  UpdateActionsCatalogRequest,
  UpdateApplyResult,
  UpdateAskPreferencesRequest,
  UpdateCheckResult,
  UpdateProgressEvent,
  UpdateRadialSlotsRequest,
  UpdateTriggerSettingsRequest,
  VlmConfigStatus,
  VlmStreamEvent,
} from "../types/protocol";

export const EVENT_CONTEXT_UPDATED = "omni://context-updated";
export const EVENT_PANEL_LAYOUT = "omni://panel-layout";
export const EVENT_RADIAL_OPEN = "omni://radial-open";
export const EVENT_RADIAL_MOVE = "omni://radial-move";
export const EVENT_RADIAL_MODE = "omni://radial-mode";
export const EVENT_RADIAL_CLOSE = "omni://radial-close";
export const EVENT_ACTIONS_UPDATED = "omni://actions-updated";
export const EVENT_SETTINGS_UPDATED = "omni://settings-updated";
export const EVENT_SETTINGS_NAVIGATE = "omni://settings-navigate";
export const EVENT_ACTIONS_ERROR = "omni://actions-error";
export const EVENT_BRIDGE_UPDATED = "omni://bridge-updated";
export const EVENT_ACTION_TOAST = "omni://action-toast";
export const EVENT_VLM_STREAM_CHUNK = "omni://vlm-stream-chunk";
export const EVENT_MULTIMODAL_RESULT = "omni://multimodal-result";
export const EVENT_PANEL_PINNED = "omni://panel-pinned";
export const EVENT_UPDATE_AVAILABLE = "omni://update-available";
export const EVENT_UPDATE_PROGRESS = "omni://update-progress";
export const EVENT_QUICK_POPUP_STATE = "omni://quick-popup-state";
export const EVENT_TOOL_RESULT_OPEN = "omni://tool-result-open";
export const EVENT_TOPMOST_HUD = "omni://topmost-hud";
export const EVENT_TOPMOST_UPDATED = "omni://topmost-updated";
export const EVENT_ATTENTION_ALERT = "omni://attention-alert";
export const EVENT_PLUGINS_UPDATED = "omni://plugins-updated";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export interface OmniBridgeApi {
  getBootstrapState(): Promise<BootstrapState>;
  executePanelAction(request: ExecuteActionRequest): Promise<ActionExecutionResult>;
  hidePanelAndRestoreFocus(): Promise<void>;
  setPanelPinned(pinned: boolean): Promise<boolean>;
  resizeSuperPanelMode(expanded: boolean): Promise<void>;
  commitRadialSector(sector: number): Promise<void>;
  cancelRadialMenu(): Promise<void>;
  updateTriggerSettings(request: UpdateTriggerSettingsRequest): Promise<ActionsConfig>;
  updateRadialSlots(request: UpdateRadialSlotsRequest): Promise<ActionsConfig>;
  updateActionsCatalog(request: UpdateActionsCatalogRequest): Promise<ActionsConfig>;
  openSettingsWindow(tab?: string): Promise<void>;
  createStartMenuShortcut(): Promise<string>;
  setAutostartEnabled(enabled: boolean): Promise<boolean>;
  openExternalUrl(url: string): Promise<void>;
  openActionsYaml(): Promise<void>;
  probeBridgeHealth(): Promise<BridgeStatusSummary>;
  installContextMenu(): Promise<ContextMenuStatus>;
  uninstallContextMenu(): Promise<ContextMenuStatus>;
  updateLocalSettings(settings: LocalSettings): Promise<LocalSettings>;
  updateAskPreferences(request: UpdateAskPreferencesRequest): Promise<LocalSettings>;
  checkForUpdate(): Promise<UpdateCheckResult>;
  applyUpdate(): Promise<UpdateApplyResult>;
  discoverObsidianVaults(): Promise<ObsidianVaultInfo[]>;
  syncObsidianPlugin(request: SyncObsidianPluginRequest): Promise<PluginSyncResult>;
  relaunchAsAdmin(): Promise<void>;
  copyToClipboard(text: string): Promise<void>;
  readClipboardText(): Promise<string | null>;

  // Wave 2 Multimodal commands
  runOcrOnContext(preferredLang?: string, imagePath?: string): Promise<OcrResultPayload>;
  getVlmConfigStatus(): Promise<VlmConfigStatus>;
  saveStandaloneVlmConfig(config: StandaloneVlmConfig): Promise<VlmConfigStatus>;
  startVlmStream(request: StartVlmStreamRequest): Promise<VlmConfigStatus>;
  cancelVlmStream(requestId: string): Promise<void>;
  startSnipSession(mode?: string): Promise<SnipSessionSnapshot>;
  getSnipSessionSnapshot(): Promise<SnipSessionSnapshot>;
  probeUiaRectAt(x: number, y: number): Promise<ScreenRect | null>;
  finishSnipRegion(request: FinishSnipRequest): Promise<FinishSnipResponse>;
  cancelSnipSession(): Promise<void>;
  startEyedropperSession(): Promise<SnipSessionSnapshot>;
  sampleEyedropperPatch(x: number, y: number): Promise<PixelMagnifierPatch>;
  pickEyedropperColor(colorValue: string): Promise<void>;
  cancelEyedropperSession(): Promise<void>;
  getPinImage(pinId: string): Promise<PinImagePayload>;
  resizePinWindow(pinId: string, width: number, height: number): Promise<void>;
  closePinWindow(pinId: string): Promise<void>;
  pinCopyImage(pinId: string): Promise<string>;
  pinSaveImage(pinId: string): Promise<string>;
  pinArchiveToVault(pinId: string): Promise<string>;
  pinHandoffToPanel(pinId: string, target: "ocr" | "vlm" | "qr"): Promise<void>;
  decodeQrCurrentContext(imagePath?: string): Promise<QrScanResult>;
  inspectMultimodalFile(path: string): Promise<MultimodalFileInspect>;
  processImageFile(path: string, op: ImageProcessOp, quality?: number): Promise<ImageProcessResult>;
  archivePathToVault(path: string): Promise<string>;
  saveMediaTranscribeConfig(config: MediaTranscribeConfig): Promise<LocalSettings>;
  runMediaTranscribe(path: string): Promise<string>;
  openPdfInVlm(path: string): Promise<ActionExecutionResult>;

  // v0.2.5 Quick Search Popup & Tool Result Side Popup
  getQuickPopupState(): Promise<QuickPopupStatePayload>;
  quickPopupSetPinned(pinned: boolean): Promise<boolean>;
  quickPopupPromoteToBrowser(index?: number, all?: boolean): Promise<void>;
  quickPopupSelectTab(index: number): Promise<void>;
  quickPopupNavigate(op: "back" | "forward" | "reload"): Promise<void>;
  quickPopupCopyUrl(): Promise<string>;
  quickPopupClose(): Promise<void>;
  getToolResultState(): Promise<ToolResultPayload | null>;
  setToolResultPinned(pinned: boolean): Promise<boolean>;
  closeToolResultPopup(): Promise<void>;
  toolResultHandoffAction(request: ToolResultHandoffRequest): Promise<string>;

  // v0.2.6 TopMost window tracking, floating undo HUD & global management
  getTopmostWindows(): Promise<TopmostStateSnapshot>;
  setWindowTopmost(hwnd: number, topmost: boolean, showHud?: boolean): Promise<TopmostStateSnapshot>;
  unpinAllTopmostWindows(showHud?: boolean): Promise<number>;
  getTopmostHudState(): Promise<TopmostHudPayload | null>;
  hideTopmostHud(): Promise<void>;

  // v0.2.8 Optional Plugin Marketplace & Remote Handoff Alert
  getPluginMarketState(forceRefresh?: boolean): Promise<PluginMarketState>;
  installPlugin(pluginId: string): Promise<PluginMarketState>;
  setPluginEnabled(pluginId: string, enabled: boolean): Promise<PluginMarketState>;
  uninstallPlugin(pluginId: string, keepConfig: boolean): Promise<PluginMarketState>;
  savePluginConfig(pluginId: string, config: Record<string, unknown>): Promise<PluginMarketState>;
  updatePluginMarketSources(sources: string[]): Promise<PluginMarketState>;
  parseHandoffConfigJson(rawJson: string): Promise<ParsedHandoffConfig>;
  testHandoffSource(
    source: RemoteHandoffSource,
    minPriority?: string,
    ignoreRateLimited?: boolean,
  ): Promise<HandoffConnectionTestResult>;
  triggerLocalTestAttentionAlert(): Promise<void>;
  getAttentionAlertState(): Promise<AttentionAlertPayload | null>;
  respondAttentionAlert(
    action: "opened" | "snooze" | "dismiss" | "hide_only",
    snoozeMinutes?: number,
  ): Promise<void>;
  setHandoffDnd(enabled: boolean): Promise<boolean>;

  // Backend push events
  onContextUpdated(cb: (payload: ContextPayload) => void): Promise<UnlistenFn>;
  onPanelLayout(cb: (layout: PanelLayoutPayload) => void): Promise<UnlistenFn>;
  onRadialOpen(cb: (payload: RadialOpenPayload) => void): Promise<UnlistenFn>;
  onRadialMove(cb: (payload: RadialMovePayload) => void): Promise<UnlistenFn>;
  onRadialMode(cb: (payload: RadialModePayload) => void): Promise<UnlistenFn>;
  onRadialClose(cb: () => void): Promise<UnlistenFn>;
  onActionsUpdated(cb: (config: ActionsConfig) => void): Promise<UnlistenFn>;
  onSettingsUpdated(cb: (settings: LocalSettings) => void): Promise<UnlistenFn>;
  onSettingsNavigate(cb: (tab: string) => void): Promise<UnlistenFn>;
  onActionsError(cb: (message: string) => void): Promise<UnlistenFn>;
  onBridgeUpdated(cb: (status: BridgeStatusSummary) => void): Promise<UnlistenFn>;
  onActionToast(cb: (toast: { ok: boolean; message: string }) => void): Promise<UnlistenFn>;
  onVlmStreamChunk(cb: (event: VlmStreamEvent) => void): Promise<UnlistenFn>;
  onMultimodalResult(cb: (result: ActionExecutionResult) => void): Promise<UnlistenFn>;
  onPanelPinned(cb: (pinned: boolean) => void): Promise<UnlistenFn>;
  onUpdateAvailable(cb: (info: UpdateCheckResult) => void): Promise<UnlistenFn>;
  onUpdateProgress(cb: (progress: UpdateProgressEvent) => void): Promise<UnlistenFn>;
  onQuickPopupState(cb: (payload: QuickPopupStatePayload) => void): Promise<UnlistenFn>;
  onToolResultOpen(cb: (payload: ToolResultPayload) => void): Promise<UnlistenFn>;
  onTopmostHud(cb: (payload: TopmostHudPayload) => void): Promise<UnlistenFn>;
  onTopmostUpdated(cb: (payload: TopmostStateSnapshot) => void): Promise<UnlistenFn>;
  onAttentionAlert(cb: (payload: AttentionAlertPayload) => void): Promise<UnlistenFn>;
  onPluginsUpdated(cb: () => void): Promise<UnlistenFn>;
}

const noopUnlisten: UnlistenFn = () => {};

export function createTauriBridgeApi(): OmniBridgeApi {
  return {
    getBootstrapState: () => invoke<BootstrapState>("get_bootstrap_state"),
    executePanelAction: (request) =>
      invoke<ActionExecutionResult>("execute_panel_action", { request }),
    hidePanelAndRestoreFocus: () => invoke<void>("hide_panel_and_restore_focus"),
    setPanelPinned: (pinned) => invoke<boolean>("set_panel_pinned", { pinned }),
    resizeSuperPanelMode: (expanded) => invoke<void>("resize_super_panel_mode", { expanded }),
    commitRadialSector: (sector) => invoke<void>("commit_radial_sector", { sector }),
    cancelRadialMenu: () => invoke<void>("cancel_radial_menu"),
    updateTriggerSettings: (request) =>
      invoke<ActionsConfig>("update_trigger_settings", { request }),
    updateRadialSlots: (request) =>
      invoke<ActionsConfig>("update_radial_slots", { request }),
    updateActionsCatalog: (request) =>
      invoke<ActionsConfig>("update_actions_catalog", { request }),
    openSettingsWindow: (tab) =>
      invoke<void>("open_settings_window", { tab: tab ?? null }),
    createStartMenuShortcut: () => invoke<string>("create_start_menu_shortcut_cmd"),
    setAutostartEnabled: (enabled) => invoke<boolean>("set_autostart_enabled_cmd", { enabled }),
    openExternalUrl: (url) => invoke<void>("open_external_url", { url }),
    openActionsYaml: () => invoke<void>("open_actions_yaml"),
    probeBridgeHealth: () => invoke<BridgeStatusSummary>("probe_bridge_health"),
    installContextMenu: () => invoke<ContextMenuStatus>("install_context_menu"),
    uninstallContextMenu: () => invoke<ContextMenuStatus>("uninstall_context_menu"),
    updateLocalSettings: (settings) =>
      invoke<LocalSettings>("update_local_settings", {
        settings: {
          theme: settings.theme,
          vaultPath: settings.vaultPath,
          autoCheckUpdate: settings.autoCheckUpdate !== false,
          autoInstallUpdate: Boolean(settings.autoInstallUpdate),
          enableWebviewLowMemory: Boolean(settings.enableWebviewLowMemory),
          webviewLowMemoryDelaySecs: settings.webviewLowMemoryDelaySecs,
          extraTerminalBlacklist: settings.extraTerminalBlacklist,
          urlBrowser: settings.urlBrowser ?? "system",
          urlBrowserPath: settings.urlBrowserPath ?? "",
          ...(settings.askQuickPrompts !== undefined
            ? { askQuickPrompts: settings.askQuickPrompts }
            : {}),
          ...(settings.askChipClickMode !== undefined
            ? { askChipClickMode: settings.askChipClickMode }
            : {}),
          ...(settings.askDefaultTarget !== undefined
            ? { askDefaultTarget: settings.askDefaultTarget }
            : {}),
          ...(settings.askLastTargetActionId !== undefined
            ? { askLastTargetActionId: settings.askLastTargetActionId }
            : {}),
          ...(settings.urlOpenContainer !== undefined
            ? { urlOpenContainer: settings.urlOpenContainer }
            : {}),
          ...(settings.quickPopupEngine !== undefined
            ? { quickPopupEngine: settings.quickPopupEngine }
            : {}),
          ...(settings.quickPopupWidth !== undefined
            ? { quickPopupWidth: settings.quickPopupWidth }
            : {}),
          ...(settings.quickPopupHeight !== undefined
            ? { quickPopupHeight: settings.quickPopupHeight }
            : {}),
          ...(settings.ocrPopupMode !== undefined ? { ocrPopupMode: settings.ocrPopupMode } : {}),
          ...(settings.ocrAutoCopy !== undefined ? { ocrAutoCopy: settings.ocrAutoCopy } : {}),
          ...(settings.ocrPopupWidth !== undefined ? { ocrPopupWidth: settings.ocrPopupWidth } : {}),
          ...(settings.ocrPopupHeight !== undefined
            ? { ocrPopupHeight: settings.ocrPopupHeight }
            : {}),
          ...(settings.topmostHudEnabled !== undefined
            ? { topmostHudEnabled: settings.topmostHudEnabled }
            : {}),
          ...(settings.topmostBorderEnabled !== undefined
            ? { topmostBorderEnabled: settings.topmostBorderEnabled }
            : {}),
          ...(settings.topmostBadgeEnabled !== undefined
            ? { topmostBadgeEnabled: settings.topmostBadgeEnabled }
            : {}),
          ...(settings.topmostBorderColor !== undefined
            ? { topmostBorderColor: settings.topmostBorderColor }
            : {}),
          ...(settings.pluginMarketSources !== undefined
            ? { pluginMarketSources: settings.pluginMarketSources }
            : {}),
        },
      }),
    updateAskPreferences: (request) =>
      invoke<LocalSettings>("update_ask_preferences", { request }),
    checkForUpdate: () => invoke<UpdateCheckResult>("check_for_update_cmd"),
    applyUpdate: () => invoke<UpdateApplyResult>("apply_update_cmd"),
    discoverObsidianVaults: () => invoke<ObsidianVaultInfo[]>("discover_obsidian_vaults_cmd"),
    syncObsidianPlugin: (request) =>
      invoke<PluginSyncResult>("sync_obsidian_plugin_cmd", { request }),
    relaunchAsAdmin: () => invoke<void>("relaunch_as_admin_cmd"),
    copyToClipboard: (text) => invoke<void>("copy_to_clipboard", { text }),
    readClipboardText: () => invoke<string | null>("read_clipboard_text"),

    runOcrOnContext: (preferredLang, imagePath) =>
      invoke<OcrResultPayload>("run_ocr_on_context", { preferredLang, imagePath }),
    getVlmConfigStatus: () => invoke<VlmConfigStatus>("get_vlm_config_status"),
    saveStandaloneVlmConfig: (config) =>
      invoke<VlmConfigStatus>("save_standalone_vlm_config", { config }),
    startVlmStream: (request) => invoke<VlmConfigStatus>("start_vlm_stream", { request }),
    cancelVlmStream: (requestId) => invoke<void>("cancel_vlm_stream", { requestId }),
    startSnipSession: (mode) => invoke<SnipSessionSnapshot>("start_snip_session", { mode }),
    getSnipSessionSnapshot: () => invoke<SnipSessionSnapshot>("get_snip_session_snapshot"),
    probeUiaRectAt: (x, y) => invoke<ScreenRect | null>("probe_uia_rect_at", { x, y }),
    finishSnipRegion: (request) => invoke<FinishSnipResponse>("finish_snip_region", { request }),
    cancelSnipSession: () => invoke<void>("cancel_snip_session"),
    startEyedropperSession: () => invoke<SnipSessionSnapshot>("start_eyedropper_session"),
    sampleEyedropperPatch: (x, y) =>
      invoke<PixelMagnifierPatch>("sample_eyedropper_patch", { x, y }),
    pickEyedropperColor: (colorValue) => invoke<void>("pick_eyedropper_color", { colorValue }),
    cancelEyedropperSession: () => invoke<void>("cancel_eyedropper_session"),
    getPinImage: (pinId) => invoke<PinImagePayload>("get_pin_image", { pinId }),
    resizePinWindow: (pinId, width, height) =>
      invoke<void>("resize_pin_window", { pinId, width, height }),
    closePinWindow: (pinId) => invoke<void>("close_pin_window", { pinId }),
    pinCopyImage: (pinId) => invoke<string>("pin_copy_image", { pinId }),
    pinSaveImage: (pinId) => invoke<string>("pin_save_image", { pinId }),
    pinArchiveToVault: (pinId) => invoke<string>("pin_archive_to_vault", { pinId }),
    pinHandoffToPanel: (pinId, target) => invoke<void>("pin_handoff_to_panel", { pinId, target }),
    decodeQrCurrentContext: (imagePath) =>
      invoke<QrScanResult>("decode_qr_current_context", { imagePath }),
    inspectMultimodalFile: (path) =>
      invoke<MultimodalFileInspect>("inspect_multimodal_file_cmd", { path }),
    processImageFile: (path, op, quality) =>
      invoke<ImageProcessResult>("process_image_file_cmd", { request: { path, op, quality } }),
    archivePathToVault: (path) => invoke<string>("archive_path_to_vault", { path }),
    saveMediaTranscribeConfig: (config) =>
      invoke<LocalSettings>("save_media_transcribe_config", { config }),
    runMediaTranscribe: (path) => invoke<string>("run_media_transcribe", { path }),
    openPdfInVlm: (path) => invoke<ActionExecutionResult>("open_pdf_in_vlm", { path }),

    getQuickPopupState: () => invoke<QuickPopupStatePayload>("get_quick_popup_state"),
    quickPopupSetPinned: (pinned) => invoke<boolean>("quick_popup_set_pinned", { pinned }),
    quickPopupPromoteToBrowser: (index, all) =>
      invoke<void>("quick_popup_promote_to_browser", { index: index ?? null, all: Boolean(all) }),
    quickPopupSelectTab: (index) => invoke<void>("quick_popup_select_tab", { index }),
    quickPopupNavigate: (op) => invoke<void>("quick_popup_navigate", { op }),
    quickPopupCopyUrl: () => invoke<string>("quick_popup_copy_url"),
    quickPopupClose: () => invoke<void>("quick_popup_close"),
    getToolResultState: () => invoke<ToolResultPayload | null>("get_tool_result_state"),
    setToolResultPinned: (pinned) => invoke<boolean>("set_tool_result_pinned", { pinned }),
    closeToolResultPopup: () => invoke<void>("close_tool_result_popup"),
    toolResultHandoffAction: (request) =>
      invoke<string>("tool_result_handoff_action", { request }),

    getTopmostWindows: () => invoke<TopmostStateSnapshot>("get_topmost_windows"),
    setWindowTopmost: (hwnd, topmost, showHud = true) =>
      invoke<TopmostStateSnapshot>("set_window_topmost_cmd", { hwnd, topmost, showHud }),
    unpinAllTopmostWindows: (showHud = true) =>
      invoke<number>("unpin_all_topmost_windows_cmd", { showHud }),
    getTopmostHudState: () => invoke<TopmostHudPayload | null>("get_topmost_hud_state"),
    hideTopmostHud: () => invoke<void>("hide_topmost_hud_cmd"),

    getPluginMarketState: (forceRefresh = false) =>
      invoke<PluginMarketState>("get_plugin_market_state", { forceRefresh }),
    installPlugin: (pluginId) => invoke<PluginMarketState>("install_plugin_cmd", { pluginId }),
    setPluginEnabled: (pluginId, enabled) =>
      invoke<PluginMarketState>("set_plugin_enabled_cmd", { pluginId, enabled }),
    uninstallPlugin: (pluginId, keepConfig) =>
      invoke<PluginMarketState>("uninstall_plugin_cmd", { pluginId, keepConfig }),
    savePluginConfig: (pluginId, config) =>
      invoke<PluginMarketState>("save_plugin_config_cmd", { pluginId, config }),
    updatePluginMarketSources: (sources) =>
      invoke<PluginMarketState>("update_plugin_market_sources_cmd", { sources }),
    parseHandoffConfigJson: (rawJson) =>
      invoke<ParsedHandoffConfig>("parse_handoff_config_json_cmd", { rawJson }),
    testHandoffSource: (source, minPriority, ignoreRateLimited) =>
      invoke<HandoffConnectionTestResult>("test_handoff_source_cmd", {
        request: {
          source,
          ...(minPriority !== undefined ? { minPriority } : {}),
          ...(ignoreRateLimited !== undefined ? { ignoreRateLimited } : {}),
        },
      }),
    triggerLocalTestAttentionAlert: () => invoke<void>("trigger_local_test_attention_alert_cmd"),
    getAttentionAlertState: () => invoke<AttentionAlertPayload | null>("get_attention_alert_state"),
    respondAttentionAlert: (action, snoozeMinutes) =>
      invoke<void>("respond_attention_alert_cmd", {
        action,
        ...(snoozeMinutes !== undefined ? { snoozeMinutes } : {}),
      }),
    setHandoffDnd: (enabled) => invoke<boolean>("set_handoff_dnd_cmd", { enabled }),

    onContextUpdated: (cb) =>
      isTauriRuntime()
        ? listen<ContextPayload>(EVENT_CONTEXT_UPDATED, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onPanelLayout: (cb) =>
      isTauriRuntime()
        ? listen<PanelLayoutPayload>(EVENT_PANEL_LAYOUT, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onRadialOpen: (cb) =>
      isTauriRuntime()
        ? listen<RadialOpenPayload>(EVENT_RADIAL_OPEN, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onRadialMove: (cb) =>
      isTauriRuntime()
        ? listen<RadialMovePayload>(EVENT_RADIAL_MOVE, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onRadialMode: (cb) =>
      isTauriRuntime()
        ? listen<RadialModePayload>(EVENT_RADIAL_MODE, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onRadialClose: (cb) =>
      isTauriRuntime()
        ? listen<boolean>(EVENT_RADIAL_CLOSE, () => cb())
        : Promise.resolve(noopUnlisten),
    onActionsUpdated: (cb) =>
      isTauriRuntime()
        ? listen<ActionsConfig>(EVENT_ACTIONS_UPDATED, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onSettingsUpdated: (cb) =>
      isTauriRuntime()
        ? listen<LocalSettings>(EVENT_SETTINGS_UPDATED, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onSettingsNavigate: (cb) =>
      isTauriRuntime()
        ? listen<string>(EVENT_SETTINGS_NAVIGATE, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onActionsError: (cb) =>
      isTauriRuntime()
        ? listen<string>(EVENT_ACTIONS_ERROR, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onBridgeUpdated: (cb) =>
      isTauriRuntime()
        ? listen<BridgeStatusSummary>(EVENT_BRIDGE_UPDATED, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onActionToast: (cb) =>
      isTauriRuntime()
        ? listen<{ ok: boolean; message: string }>(EVENT_ACTION_TOAST, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onVlmStreamChunk: (cb) =>
      isTauriRuntime()
        ? listen<VlmStreamEvent>(EVENT_VLM_STREAM_CHUNK, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onMultimodalResult: (cb) =>
      isTauriRuntime()
        ? listen<ActionExecutionResult>(EVENT_MULTIMODAL_RESULT, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onPanelPinned: (cb) =>
      isTauriRuntime()
        ? listen<boolean>(EVENT_PANEL_PINNED, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onUpdateAvailable: (cb) =>
      isTauriRuntime()
        ? listen<UpdateCheckResult>(EVENT_UPDATE_AVAILABLE, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onUpdateProgress: (cb) =>
      isTauriRuntime()
        ? listen<UpdateProgressEvent>(EVENT_UPDATE_PROGRESS, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onQuickPopupState: (cb) =>
      isTauriRuntime()
        ? listen<QuickPopupStatePayload>(EVENT_QUICK_POPUP_STATE, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onToolResultOpen: (cb) =>
      isTauriRuntime()
        ? listen<ToolResultPayload>(EVENT_TOOL_RESULT_OPEN, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onTopmostHud: (cb) =>
      isTauriRuntime()
        ? listen<TopmostHudPayload>(EVENT_TOPMOST_HUD, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onTopmostUpdated: (cb) =>
      isTauriRuntime()
        ? listen<TopmostStateSnapshot>(EVENT_TOPMOST_UPDATED, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onAttentionAlert: (cb) =>
      isTauriRuntime()
        ? listen<AttentionAlertPayload>(EVENT_ATTENTION_ALERT, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onPluginsUpdated: (cb) =>
      isTauriRuntime()
        ? listen<boolean>(EVENT_PLUGINS_UPDATED, () => cb())
        : Promise.resolve(noopUnlisten),
  };
}
