import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./App.css";
import { EyedropperOverlay } from "./components/EyedropperOverlay";
import { PinWindow } from "./components/PinWindow";
import { RadialMenu } from "./components/RadialMenu";
import { SettingsWindow } from "./components/SettingsWindow";
import { SnipOverlay } from "./components/SnipOverlay";

declare global {
  interface Window {
    __OMNI_VIEW__?: string;
    __OMNI_PIN_ID__?: string;
  }
}

function resolveRootView(): React.ReactElement {
  const params = new URLSearchParams(window.location.search);
  const hash = window.location.hash.replace(/^#/, "");
  const view = window.__OMNI_VIEW__ ?? params.get("view") ?? hash.split("/")[0] ?? "super-panel";

  if (view === "settings") {
    return <SettingsWindow />;
  }
  if (view === "radial-menu") {
    return <RadialMenu />;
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
