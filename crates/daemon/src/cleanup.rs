//! Removes runner images nothing needs any more (older versions after an update, replaced CLI
//! images, untagged leftovers), so they don't pile up gigabytes on the engine. Sandboxes, disks
//! and snapshots are never touched.

use std::time::Duration;

use crate::AppState;
use crate::clis::BuildStatus;

/// After start, so the current image is downloaded and running agents have their containers.
const FIRST_RUN: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

pub async fn run(state: AppState) {
    tokio::time::sleep(FIRST_RUN).await;
    loop {
        collect(&state).await;
        tokio::time::sleep(EVERY).await;
    }
}

/// One pass; skipped while a CLI image builds, since the new image is not saved as current yet.
pub async fn collect(state: &AppState) {
    if state.clis.get().0 == BuildStatus::Building {
        return;
    }
    // Without the current CLI image known, nothing may go.
    let keep = match crate::clis::load(state).await {
        Ok(stored) => stored.image,
        Err(e) => {
            tracing::warn!(error = %e, "image cleanup skipped: cannot read the CLI settings");
            return;
        }
    };
    match state.backend.collect_garbage(keep.as_deref()).await {
        Ok(g) if g.images > 0 || g.bytes > 0 => tracing::info!(
            images = g.images,
            freed_mb = g.bytes / 1_000_000,
            "removed runner images nothing uses"
        ),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "image cleanup failed"),
    }
}
