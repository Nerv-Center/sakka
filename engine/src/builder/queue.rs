//! Coalesces requests covered by one input load and returns that build's actual result.
//! A detached worker owns builds, so cancelling a waiter cannot release a writer lock.

use crate::builder::BuildReport;
use crate::builder::{BuildOperation, jobs::Jobs};
use crate::builder::{pipeline, publications};
use anyhow::Result;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tokio::sync::oneshot;

type Completion = std::result::Result<BuildReport, String>;

pub(crate) const BUILD_ATTEMPTS: u32 = 3;

/// A theme file write need not request a build. Only the last attempt for a
/// real ticket or publication can ask the worker to capture the new theme.
#[derive(Debug)]
pub(super) struct ThemeFollowUp;

impl std::fmt::Display for ThemeFollowUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Theme inputs changed before rendering")
    }
}

#[derive(Default)]
struct Requests {
    next: u64,
    running: bool,
    /// The last build failed before it rendered anything.
    could_not_start: bool,
    /// See [`BuildQueue::last_started`].
    last_started: Option<jiff::Timestamp>,
    waiters: Vec<(u64, oneshot::Sender<Completion>)>,
    jobs: Jobs,
}

impl Requests {
    fn enqueue(&mut self) -> (oneshot::Receiver<Completion>, bool) {
        self.next = self
            .next
            .checked_add(1)
            .expect("build request counter exhausted");
        let (tx, rx) = oneshot::channel();
        self.waiters.push((self.next, tx));
        let start = !self.running;
        self.running = true;
        (rx, start)
    }

    fn complete(&mut self, through: u64, result: Completion) -> bool {
        match &result {
            Err(error) => tracing::error!("Rebuild failed: {error}"),
            // Logged here, not by callers, so builds that a write requested
            // report them too.
            Ok(report) => {
                for summary in report.summaries() {
                    tracing::warn!("{summary}");
                }
            }
        }
        self.jobs.complete(through, &result);
        let pending = self
            .waiters
            .partition_point(|(ticket, _)| *ticket <= through);
        for (_, tx) in self.waiters.drain(..pending) {
            let _ = tx.send(result.clone());
        }
        self.running = !self.waiters.is_empty();
        self.running
    }
}

/// Serializes rebuilds, coalescing only requests received before input loading.
/// Requests during rendering or enrichment receive a subsequent build's result.
pub struct BuildQueue {
    project_dir: PathBuf,
    output_dir: PathBuf,
    pool: sakka_db::Pool,
    requests: Mutex<Requests>,
    commits: OnceLock<sakka_git::CommitQueue>,
    local_media_backends: OnceLock<HashSet<String>>,
    #[cfg(test)]
    attempts: std::sync::atomic::AtomicU32,
}

impl BuildQueue {
    pub fn new(project_dir: PathBuf, output_dir: PathBuf, pool: sakka_db::Pool) -> Arc<Self> {
        Arc::new(Self {
            project_dir,
            output_dir,
            pool,
            requests: Mutex::new(Requests::default()),
            commits: OnceLock::new(),
            local_media_backends: OnceLock::new(),
            #[cfg(test)]
            attempts: std::sync::atomic::AtomicU32::new(0),
        })
    }

    /// Attach the source commit queue once; later calls retain the first queue.
    pub fn set_commits(&self, commits: sakka_git::CommitQueue) {
        let _ = self.commits.set(commits);
    }

    /// Attach the configured backends that store originals in `media/`.
    pub fn set_local_media_backends(&self, names: HashSet<String>) {
        let _ = self.local_media_backends.set(names);
    }

    fn request(self: &Arc<Self>) -> oneshot::Receiver<Completion> {
        self.enqueue_and_start(self.requests.lock().expect("build queue requests poisoned"))
    }

    /// Enqueue a request under the held lock, release it, then start a worker
    /// if none is running.
    fn enqueue_and_start(
        self: &Arc<Self>,
        mut requests: MutexGuard<'_, Requests>,
    ) -> oneshot::Receiver<Completion> {
        let (completion, start) = requests.enqueue();
        drop(requests);
        self.start_worker(start);
        completion
    }

    fn start_worker(self: &Arc<Self>, start: bool) {
        if start {
            let worker = Arc::clone(self);
            let handle = tokio::spawn(async move {
                worker.run().await;
            });
            let monitor = Arc::clone(self);
            tokio::spawn(async move {
                if let Err(error) = handle.await {
                    let mut requests = monitor
                        .requests
                        .lock()
                        .expect("build queue requests poisoned");
                    let through = requests.next;
                    requests.complete(through, Err(format!("Build worker failed: {error}")));
                }
            });
        }
    }

    /// Accept a manual rebuild without waiting for the writer or rendering.
    /// Capacity is checked before adding any work to the queue.
    pub fn start_tracked(self: &Arc<Self>) -> Option<BuildOperation> {
        let mut requests = self.requests.lock().expect("build queue requests poisoned");
        #[allow(
            clippy::unwrap_in_result,
            reason = "a u64 counter that grows by one per build request cannot reach its maximum"
        )]
        let ticket = requests
            .next
            .checked_add(1)
            .expect("build request counter exhausted");
        let operation = requests.jobs.accept(ticket)?;
        let (_, start) = requests.enqueue();
        drop(requests);
        self.start_worker(start);
        Some(operation)
    }

    /// Request a rebuild without waiting for it, like `build_background`, and
    /// track its result for `operation` when there is room. The rebuild is
    /// requested either way; `None` means its result is not tracked.
    pub fn build_background_tracked(self: &Arc<Self>) -> Option<BuildOperation> {
        let mut requests = self.requests.lock().expect("build queue requests poisoned");
        #[allow(
            clippy::unwrap_in_result,
            reason = "a u64 counter that grows by one per build request cannot reach its maximum"
        )]
        let ticket = requests
            .next
            .checked_add(1)
            .expect("build request counter exhausted");
        let operation = requests.jobs.accept(ticket);
        let (_, start) = requests.enqueue();
        drop(requests);
        self.start_worker(start);
        operation
    }

    pub fn operation(&self, id: &str) -> Option<BuildOperation> {
        self.requests
            .lock()
            .expect("build queue requests poisoned")
            .jobs
            .get(id)
    }

    /// Whether a build is running or about to start.
    pub(crate) fn is_running(&self) -> bool {
        self.requests
            .lock()
            .expect("build queue requests poisoned")
            .running
    }

    /// Whether the last build failed before it rendered anything, because it
    /// could not open the output or read the database. What it was requested
    /// for is still to be built, and the queue does not try again by itself.
    pub(crate) fn could_not_start(&self) -> bool {
        self.requests
            .lock()
            .expect("build queue requests poisoned")
            .could_not_start
    }

    /// When the last build that could start did so, just before it read any
    /// content. It shows no post that was released later. A build that failed
    /// counts too, because the next one would mostly fail as well, unless a
    /// publication ended with it: the next build runs without that one. `None`
    /// until a build counts.
    pub(crate) fn last_started(&self) -> Option<jiff::Timestamp> {
        self.requests
            .lock()
            .expect("build queue requests poisoned")
            .last_started
    }

    /// How many builds have been requested since the queue was created,
    /// counting requests that a single build covers.
    #[cfg(test)]
    pub(crate) fn requested(&self) -> u64 {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .next
    }

    /// Poison the request lock, as a thread that panics while holding it
    /// would.
    #[cfg(test)]
    pub(crate) fn poison_requests(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = self.requests.lock();
            panic!("poison the build queue requests");
        }));
    }

    /// Wait until no build is running or queued.
    #[cfg(test)]
    pub(crate) async fn idle(&self) {
        while self.is_running() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    #[cfg(test)]
    pub(crate) fn attempts(&self) -> u32 {
        self.attempts.load(std::sync::atomic::Ordering::Relaxed)
    }

    async fn run(self: Arc<Self>) {
        loop {
            let last_started = self.last_started();
            let mut attempt = 1;
            let (began, before, through, result) = loop {
                #[cfg(test)]
                self.attempts
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                // Waiting for another process must happen before the ticket snapshot
                // and all source/DB reads. Requests received while waiting are covered.
                let generation = pipeline::begin(self.output_dir.clone()).await;
                let before = sakka_db::publications::next_queued_id(&self.pool)
                    .await
                    .ok()
                    .flatten();
                let (through, requested) = {
                    let mut requests = self.requests.lock().expect("build queue requests poisoned");
                    let through = requests.next;
                    // Stays set when the worker panics before the build renders.
                    requests.could_not_start = true;
                    requests.jobs.building(through);
                    (through, !requests.waiters.is_empty())
                };
                let started = sakka_content::dates::now();
                let mut succeeded = Vec::new();
                let prepared = match generation {
                    Ok(generation) => publications::prepare(
                        &self.project_dir,
                        &generation,
                        &self.pool,
                        &mut succeeded,
                    )
                    .await
                    .map(|()| generation),
                    Err(error) => Err(error),
                };
                let began = prepared.is_ok();
                {
                    let mut requests = self.requests.lock().expect("build queue requests poisoned");
                    requests.could_not_start = !began;
                    if began {
                        requests.last_started = Some(started);
                    }
                }
                let result = match prepared {
                    Ok(generation) => {
                        publications::build(
                            self.project_dir.clone(),
                            generation,
                            self.pool.clone(),
                            self.local_media_backends.get().cloned(),
                            &mut succeeded,
                            if attempt == BUILD_ATTEMPTS {
                                publications::Attempt::Final { requested }
                            } else {
                                publications::Attempt::Retryable
                            },
                        )
                        .await
                    }
                    Err(error) => Err(error),
                };
                publications::commits::commit_succeeded(self.commits.get(), &self.pool, &succeeded)
                    .await;
                if result
                    .as_ref()
                    .is_err_and(sakka_db::build_revision::public_input_changed)
                    && attempt < BUILD_ATTEMPTS
                {
                    tracing::info!(
                        attempt = attempt + 1,
                        "Public content changed during the build; building again"
                    );
                    attempt += 1;
                    continue;
                }
                break (began, before, through, result);
            };
            let (result, needs_follow_up) = match result {
                Ok(completed) => (Ok(completed.report), completed.needs_follow_up),
                Err(error) => (Err(format!("{error:#}")), error.is::<ThemeFollowUp>()),
            };
            // Accepted jobs from a previous process have no in-memory waiter.
            // Drain them too, without opening a second concurrent worker.
            let queued = if began {
                match sakka_db::publications::next_queued_id(&self.pool).await {
                    // A failed operation can leave another queued one. A
                    // failure without progress must not spin on the same job.
                    Ok(next) => {
                        let progressed = result.is_ok() || next != before;
                        if result.is_err() && progressed {
                            self.requests
                                .lock()
                                .expect("build queue requests poisoned")
                                .last_started = last_started;
                        }
                        next.is_some() && progressed
                    }
                    Err(error) => {
                        tracing::error!("Could not read pending publications: {error:#}");
                        false
                    }
                }
            } else {
                false
            };
            let mut requests = self.requests.lock().expect("build queue requests poisoned");
            let more = requests.complete(through, result);
            requests.running = more || queued || needs_follow_up;
            if !requests.running {
                break;
            }
        }
    }

    /// Request and await the build covering this request, including failures.
    pub async fn build(self: &Arc<Self>) -> Result<BuildReport> {
        self.request().await?.map_err(anyhow::Error::msg)
    }

    /// Enqueue immediately; report errors without cancelling work when callers leave.
    pub fn build_background(self: &Arc<Self>) {
        report_background(self.request());
    }

    /// `build_background` for a `Drop` implementation, which must not panic.
    /// Nothing is requested outside a tokio runtime, where no worker can
    /// start, or with a poisoned request lock, where no worker can finish.
    pub(crate) fn build_background_from_drop(self: &Arc<Self>) {
        if tokio::runtime::Handle::try_current().is_err() {
            tracing::error!("Background rebuild not requested: no async runtime");
            return;
        }
        let Ok(requests) = self.requests.lock() else {
            tracing::error!("Background rebuild not requested: the build queue is poisoned");
            return;
        };
        report_background(self.enqueue_and_start(requests));
    }
}

/// Log the result of a background build; nobody waits for it.
fn report_background(completion: oneshot::Receiver<Completion>) {
    tokio::spawn(async move {
        match completion.await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => tracing::error!("Background rebuild failed: {error}"),
            Err(error) => tracing::error!("Background rebuild worker lost: {error}"),
        }
    });
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;
