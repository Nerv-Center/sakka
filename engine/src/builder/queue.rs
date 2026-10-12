//! Serializes asynchronous rebuild requests using the existing queue semantics.

use anyhow::Result;
use crate::builder::BuildReport;
use crate::builder::enrichment::build_async;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::sync::watch;

/// Serializes site rebuilds so concurrent API mutations don't race.
///
/// Multiple callers can request a rebuild simultaneously. Only one rebuild
/// runs at a time. If requests arrive while a rebuild is in progress, they
/// are coalesced — a single follow-up rebuild satisfies all waiters.
///
/// Two calling patterns:
/// - `build()` — enqueue and wait for result (used by `/api/build`)
/// - `build_background()` — enqueue without waiting (used by post mutations)
pub struct BuildQueue {
    project_dir: PathBuf,
    output_dir: PathBuf,
    pool: sakka_db::Pool,
    /// Mutex ensures only one rebuild runs at a time.
    lock: Mutex<()>,
    /// Monotonic counter: incremented each time a rebuild completes.
    /// Callers snapshot the value before requesting, then wait until
    /// it advances — meaning a rebuild ran after their request.
    generation: watch::Sender<u64>,
    /// The most recent successful build's report (theme exclusions, etc.).
    /// A caller whose request gets coalesced into a concurrent build (see
    /// `build()` below) never runs `build_async` itself, so it has no report
    /// of its own — it's handed this one, which reflects the build that
    /// actually just ran and incorporated its request.
    last_report: Mutex<BuildReport>,
}

impl BuildQueue {
    pub fn new(project_dir: PathBuf, output_dir: PathBuf, pool: sakka_db::Pool) -> Arc<Self> {
        let (generation, _) = watch::channel(0u64);
        Arc::new(Self {
            project_dir,
            output_dir,
            pool,
            lock: Mutex::new(()),
            generation,
            last_report: Mutex::new(BuildReport::default()),
        })
    }

    /// Request a rebuild and wait for it to complete. Returns the build
    /// result. If a rebuild is already running, waits for it to finish, then
    /// runs one more (the state may have changed while the previous build ran).
    pub async fn build(&self) -> Result<BuildReport> {
        // Snapshot current generation before acquiring the lock.
        let before = *self.generation.borrow();

        // Acquire the lock — only one rebuild at a time.
        let _guard = self.lock.lock().await;

        // If generation advanced while we waited, a rebuild already ran
        // that incorporated our changes (it started after our request) —
        // hand back that build's own report rather than a synthesized one.
        if *self.generation.borrow() > before {
            return Ok(self.last_report.lock().await.clone());
        }

        let result = build_async(
            self.project_dir.clone(),
            self.output_dir.clone(),
            false,
            self.pool.clone(),
        ).await;

        if let Ok(report) = &result {
            *self.last_report.lock().await = report.clone();
        }

        // Advance generation to unblock other waiters — even on failure, so
        // waiters don't retry the same broken state forever.
        let next = *self.generation.borrow() + 1;
        let _ = self.generation.send(next);

        result
    }

    /// Request a rebuild without waiting for it to complete.
    /// Errors are logged, not propagated — the caller's data operation
    /// already succeeded.
    pub fn build_background(self: &Arc<Self>) {
        let this = Arc::clone(self);
        tokio::spawn(async move {
            if let Err(e) = this.build().await {
                tracing::error!("Background rebuild failed: {e}");
            }
        });
    }
}
