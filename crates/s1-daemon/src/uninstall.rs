use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::MissedTickBehavior;

use crate::engine::Engine;

const CHECK_EVERY: Duration = Duration::from_secs(5);
const MISSES: u32 = 2;

pub fn watch(engine: &Arc<Engine>, app: PathBuf) {
    let engine = Arc::downgrade(engine);
    tokio::spawn(async move {
        removed(&app).await;
        let Some(engine) = engine.upgrade() else {
            return;
        };
        match engine.request_stop() {
            Ok(()) => tracing::info!(app = %app.display(), "the app was removed, stopping"),
            Err(error) => tracing::error!(%error, "could not stop after the app was removed"),
        }
    });
}

async fn removed(app: &Path) {
    let mut checks = tokio::time::interval(CHECK_EVERY);
    checks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut misses = 0;
    while misses < MISSES {
        checks.tick().await;
        match tokio::fs::try_exists(app).await {
            Ok(true) => misses = 0,
            Ok(false) => misses += 1,
            Err(error) => {
                tracing::warn!(app = %app.display(), %error, "could not check the app");
                misses = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_update_swap_is_not_a_removal() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("s1code");
        let mut watching = Box::pin(removed(&app));
        assert!(
            tokio::time::timeout(CHECK_EVERY / 2, &mut watching)
                .await
                .is_err()
        );
        std::fs::write(&app, []).unwrap();
        assert!(
            tokio::time::timeout(CHECK_EVERY * 10, &mut watching)
                .await
                .is_err()
        );
        std::fs::remove_file(&app).unwrap();
        tokio::time::timeout(CHECK_EVERY * MISSES, &mut watching)
            .await
            .unwrap();
    }
}
