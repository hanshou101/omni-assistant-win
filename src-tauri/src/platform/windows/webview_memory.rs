use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows_core::Interface;

/// Toggle WebView2 process memory target level via `ICoreWebView2_19::SetMemoryUsageTargetLevel`:
/// - `low = true` after 60s hidden to keep resident RAM minimal.
/// - `low = false` right before showing the super panel for instant wake-up responsiveness.
pub fn set_webview_memory_low(window: &tauri::WebviewWindow, low: bool) {
    let target = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };

    let res = window.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        match controller.CoreWebView2() {
            Ok(core) => match core.cast::<ICoreWebView2_19>() {
                Ok(core19) => {
                    if let Err(err) = core19.SetMemoryUsageTargetLevel(target) {
                        tracing::warn!("SetMemoryUsageTargetLevel({low}) failed: {err}");
                    } else {
                        tracing::debug!(
                            "WebView2 memory target level switched to {}",
                            if low { "LOW" } else { "NORMAL" }
                        );
                    }
                }
                Err(err) => {
                    tracing::debug!(
                        "ICoreWebView2_19 not supported by installed WebView2 runtime: {err}"
                    );
                }
            },
            Err(err) => {
                tracing::warn!("failed to obtain ICoreWebView2 from controller: {err}");
            }
        }
    });

    if let Err(err) = res {
        tracing::warn!("with_webview failed when toggling memory target level: {err}");
    }
}
