use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Coordinates WebView2 memory target level transitions:
/// - After the Super Panel stays hidden for `idle_delay_secs` (default 60s), switches WebView2
///   to `COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW`.
/// - Immediately before showing the Super Panel, cancels any pending Low transition and switches
///   back to `COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL`.
#[derive(Clone)]
pub struct WebViewMemoryKeeper {
    generation: Arc<AtomicU64>,
    idle_delay_secs: Arc<AtomicU64>,
}

impl WebViewMemoryKeeper {
    pub fn new(idle_delay_secs: u64) -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(0)),
            idle_delay_secs: Arc::new(AtomicU64::new(idle_delay_secs.max(1))),
        }
    }

    pub fn set_idle_delay_secs(&self, secs: u64) {
        self.idle_delay_secs.store(secs.max(1), Ordering::SeqCst);
    }

    /// Call before showing the window. Cancels any armed Low timer and invokes `restore_normal`.
    pub fn notify_will_show<F>(&self, restore_normal: F)
    where
        F: FnOnce(),
    {
        self.generation.fetch_add(1, Ordering::SeqCst);
        restore_normal();
    }

    /// Call right after hiding the window. After `idle_delay_secs` without a show, runs `enter_low`.
    pub fn notify_hidden<F>(&self, enter_low: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let delay = Duration::from_secs(self.idle_delay_secs.load(Ordering::SeqCst));
        self.notify_hidden_with_duration(delay, enter_low);
    }

    pub fn notify_hidden_with_duration<F>(&self, delay: Duration, enter_low: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let token = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let gen = Arc::clone(&self.generation);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            if gen.load(Ordering::SeqCst) == token {
                enter_low();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[tokio::test]
    async fn rapid_show_cancels_pending_low_memory_transition() {
        let keeper = WebViewMemoryKeeper::new(60);
        let lowered = Arc::new(AtomicBool::new(false));
        let restored = Arc::new(AtomicBool::new(false));

        let token = keeper.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let gen = Arc::clone(&keeper.generation);
        let lowered_clone = Arc::clone(&lowered);
        let task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            if gen.load(Ordering::SeqCst) == token {
                lowered_clone.store(true, Ordering::SeqCst);
            }
        });

        tokio::time::sleep(Duration::from_millis(10)).await;
        let restored_clone = Arc::clone(&restored);
        keeper.notify_will_show(move || {
            restored_clone.store(true, Ordering::SeqCst);
        });

        task.await.unwrap();
        assert!(restored.load(Ordering::SeqCst));
        assert!(!lowered.load(Ordering::SeqCst));
    }
}
