import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ActionExecutionResult,
  ActionsConfig,
  BootstrapState,
  BridgeStatusSummary,
  ContextMenuStatus,
  ContextPayload,
  ExecuteActionRequest,
  LocalSettings,
} from "../types/protocol";

export const EVENT_CONTEXT_UPDATED = "omni://context-updated";
export const EVENT_ACTIONS_UPDATED = "omni://actions-updated";
export const EVENT_ACTIONS_ERROR = "omni://actions-error";
export const EVENT_BRIDGE_UPDATED = "omni://bridge-updated";
export const EVENT_ACTION_TOAST = "omni://action-toast";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export interface OmniBridgeApi {
  getBootstrapState(): Promise<BootstrapState>;
  executePanelAction(request: ExecuteActionRequest): Promise<ActionExecutionResult>;
  hidePanelAndRestoreFocus(): Promise<void>;
  openExternalUrl(url: string): Promise<void>;
  openActionsYaml(): Promise<void>;
  probeBridgeHealth(): Promise<BridgeStatusSummary>;
  installContextMenu(): Promise<ContextMenuStatus>;
  uninstallContextMenu(): Promise<ContextMenuStatus>;
  updateLocalSettings(settings: LocalSettings): Promise<LocalSettings>;
  copyToClipboard(text: string): Promise<void>;
  onContextUpdated(cb: (payload: ContextPayload) => void): Promise<UnlistenFn>;
  onActionsUpdated(cb: (config: ActionsConfig) => void): Promise<UnlistenFn>;
  onActionsError(cb: (message: string) => void): Promise<UnlistenFn>;
  onBridgeUpdated(cb: (status: BridgeStatusSummary) => void): Promise<UnlistenFn>;
  onActionToast(cb: (toast: { ok: boolean; message: string }) => void): Promise<UnlistenFn>;
}

const noopUnlisten: UnlistenFn = () => {};

export function createTauriBridgeApi(): OmniBridgeApi {
  return {
    getBootstrapState: () => invoke<BootstrapState>("get_bootstrap_state"),
    executePanelAction: (request) =>
      invoke<ActionExecutionResult>("execute_panel_action", { request }),
    hidePanelAndRestoreFocus: () => invoke<void>("hide_panel_and_restore_focus"),
    openExternalUrl: (url) => invoke<void>("open_external_url", { url }),
    openActionsYaml: () => invoke<void>("open_actions_yaml"),
    probeBridgeHealth: () => invoke<BridgeStatusSummary>("probe_bridge_health"),
    installContextMenu: () => invoke<ContextMenuStatus>("install_context_menu"),
    uninstallContextMenu: () => invoke<ContextMenuStatus>("uninstall_context_menu"),
    updateLocalSettings: (settings) =>
      invoke<LocalSettings>("update_local_settings", { settings }),
    copyToClipboard: (text) => invoke<void>("copy_to_clipboard", { text }),
    onContextUpdated: (cb) =>
      isTauriRuntime()
        ? listen<ContextPayload>(EVENT_CONTEXT_UPDATED, (e) => cb(e.payload))
        : Promise.resolve(noopUnlisten),
    onActionsUpdated: (cb) =>
      isTauriRuntime()
        ? listen<ActionsConfig>(EVENT_ACTIONS_UPDATED, (e) => cb(e.payload))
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
  };
}
