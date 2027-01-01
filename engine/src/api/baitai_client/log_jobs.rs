//! The hub's queue as the Logs page reads it.
//!
//! A read has a short limit of its own, so a hub that is down or slow cannot
//! hold up the other log sources. One read runs at a time: a request that
//! arrives meanwhile waits for its answer. No answer is kept after that.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use baitai_types::HubAdminJobsResponse;
use tokio::sync::watch;

/// Limit for the whole read, from its start to the parsed answer.
const LOG_READ_LIMIT: Duration = Duration::from_secs(3);

/// `None` until the read ends. Errors are text, so that waiters can share them.
type Answer = Option<Result<Arc<HubAdminJobsResponse>, String>>;

#[derive(Default)]
pub(crate) struct LogJobs {
    running: Mutex<Option<watch::Receiver<Answer>>>,
}

impl LogJobs {
    /// Join the read that is running, or start one.
    pub(crate) async fn read(
        self: &Arc<Self>,
        hub_url: &str,
        admin_key: &str,
    ) -> Result<HubAdminJobsResponse> {
        let mut answer = self.join(hub_url, admin_key);
        let answer = answer
            .wait_for(Option::is_some)
            .await
            .context("baitai-hub read ended without an answer")?
            .clone();
        match answer.expect("waited for an answer") {
            Ok(jobs) => Ok(Arc::unwrap_or_clone(jobs)),
            Err(error) => Err(anyhow!(error)),
        }
    }

    fn join(self: &Arc<Self>, hub_url: &str, admin_key: &str) -> watch::Receiver<Answer> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        // A closed channel belongs to a read that ended without an answer.
        if let Some(answer) = running.as_ref()
            && answer.has_changed().is_ok()
        {
            return answer.clone();
        }
        let (sender, receiver) = watch::channel(None);
        *running = Some(receiver.clone());
        let reads = self.clone();
        let (hub_url, admin_key) = (hub_url.to_owned(), admin_key.to_owned());
        // A task of its own: the request that started it may be dropped while others wait.
        tokio::spawn(async move {
            let answer = fetch(hub_url, admin_key).await;
            // Make way for the next read before anyone learns of this answer.
            *reads.running.lock().unwrap_or_else(PoisonError::into_inner) = None;
            let _ = sender.send(Some(
                answer.map(Arc::new).map_err(|error| format!("{error:#}")),
            ));
        });
        receiver
    }
}

async fn fetch(hub_url: String, admin_key: String) -> Result<HubAdminJobsResponse> {
    let deadline = Instant::now() + LOG_READ_LIMIT;
    let read = tokio::task::spawn_blocking(move || {
        // The call can wait for a free blocking thread.
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(!remaining.is_zero(), "no time left to ask baitai-hub");
        super::list_jobs_blocking(&hub_url, &admin_key, remaining)
    });
    tokio::time::timeout_at(deadline.into(), read)
        .await
        .context("baitai-hub did not answer in time")?
        .context("baitai-hub list-jobs task panicked")?
}
