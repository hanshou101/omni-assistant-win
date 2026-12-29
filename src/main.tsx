import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./App.css";
import { EyedropperOverlay } from "./components/EyedropperOverlay";
import { PinWindow } from "./components/PinWindow";
import { QuickPopupBar } from "./components/QuickPopupBar";
import { RadialMenu } from "./components/RadialMenu";
import { SettingsWindow } from "./components/SettingsWindow";
import { SnipOverlay } from "./components/SnipOverlay";
import { ToolResultPopup } from "./components/ToolResultPopup";
import { TopmostHud } from "./components/TopmostHud";

import type { SettingsTabId } from "./components/SetupUpdatePanel";

declare global {
  interface Window {
    __OMNI_VIEW__?: string;
    __OMNI_PIN_ID__?: string;
    __OMNI_SETTINGS_TAB__?: string;
  }
}

const VALID_SETTINGS_TABS: readonly SettingsTabId[] = [
  "interaction",
  "search_url",
  "ask_prompts",
  "obsidian",
  "system",
];

function parseSettingsTab(raw: string | null | undefined): SettingsTabId | undefined {
  if (!raw) return undefined;
  const norm = raw.trim().toLowerCase() as SettingsTabId;
  return VALID_SETTINGS_TABS.includes(norm) ? norm : undefined;
}

function resolveRootView(): React.ReactElement {
  const params = new URLSearchParams(window.location.search);
  const hash = window.location.hash.replace(/^#/, "");
  const view = window.__OMNI_VIEW__ ?? params.get("view") ?? hash.split("/")[0] ?? "super-panel";

  if (view === "settings") {
    const tab = parseSettingsTab(window.__OMNI_SETTINGS_TAB__ ?? params.get("tab"));
    return <SettingsWindow initialTab={tab} />;
  }
  if (view === "radial-menu") {
    return <RadialMenu />;
  }
  if (view === "quick-popup-bar") {
    return <QuickPopupBar />;
  }
  if (view === "tool-result") {
    return <ToolResultPopup />;
  }
  if (view === "topmost-hud") {
    return <TopmostHud />;
  }
  if (view === "snip-overlay") {
    return <SnipOverlay />;
  }
  if (view === "eyedropper") {
    return <EyedropperOverlay />;
  }
  if (view === "pin") {
    const pinId =
      window.__OMNI_PIN_ID__ ?? params.get("id") ?? hash.split("/")[1] ?? "pin-preview";
    return <PinWindow pinId={pinId} />;
  }
  return <App />;
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{resolveRootView()}</React.StrictMode>,
);
