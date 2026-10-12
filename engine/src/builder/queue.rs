//! Coalesces requests covered by one input load and returns that build's actual result.
//! A detached worker owns builds, so cancelling a waiter cannot release a writer lock.

use anyhow::Result;
use crate::builder::BuildReport;
use crate::builder::{enrichment::build_in_generation, pipeline};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

type Completion = std::result::Result<BuildReport, String>;

#[derive(Default)]
struct Requests {
    next: u64,
    running: bool,
    waiters: Vec<(u64, oneshot::Sender<Completion>)>,
}

impl Requests {
    fn enqueue(&mut self) -> (oneshot::Receiver<Completion>, bool) {
        self.next = self.next.checked_add(1).expect("build request counter exhausted");
        let (tx, rx) = oneshot::channel();
        self.waiters.push((self.next, tx));
        let start = !self.running;
        self.running = true;
        (rx, start)
    }

    fn complete(&mut self, through: u64, result: Completion) -> bool {
        let pending = self.waiters.partition_point(|(ticket, _)| *ticket <= through);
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
}

impl BuildQueue {
    pub fn new(project_dir: PathBuf, output_dir: PathBuf, pool: sakka_db::Pool) -> Arc<Self> {
        Arc::new(Self { project_dir, output_dir, pool, requests: Mutex::new(Requests::default()) })
    }

    fn request(self: &Arc<Self>) -> oneshot::Receiver<Completion> {
        let (rx, start) = self.requests.lock().unwrap().enqueue();
        if start {
            let worker = Arc::clone(self);
            let handle = tokio::spawn(async move { worker.run().await; });
            let monitor = Arc::clone(self);
            tokio::spawn(async move {
                if let Err(error) = handle.await {
                    let mut requests = monitor.requests.lock().unwrap();
                    let through = requests.next;
                    requests.complete(through, Err(format!("Build worker failed: {error}")));
                }
            });
        }
        rx
    }

    async fn run(self: Arc<Self>) {
        loop {
            // Waiting for another process must happen before the ticket snapshot
            // and all source/DB reads. Requests received while waiting are covered.
            let generation = pipeline::begin(self.output_dir.clone()).await;
            let through = self.requests.lock().unwrap().next;
            let result = match generation {
                Ok(generation) => build_in_generation(self.project_dir.clone(), generation,
                    false, self.pool.clone()).await,
                Err(error) => Err(error),
            }.map_err(|error| format!("{error:#}"));
            if !self.requests.lock().unwrap().complete(through, result) { break; }
        }
    }

    /// Request and await the build covering this request, including failures.
    pub async fn build(self: &Arc<Self>) -> Result<BuildReport> {
        self.request().await?.map_err(anyhow::Error::msg)
    }

    /// Publish exactly one saved page revision under the same cross-process
    /// writer lock that every build acquires before reading database inputs.
    /// A stale revision returns None without changing public output.
    pub async fn publish_page(self: &Arc<Self>, slug: &str, expected: i64) -> Result<Option<BuildReport>> {
        let generation = pipeline::begin(self.output_dir.clone()).await?;
        let writer = generation.keep_writer();
        let Some(previous) = sakka_db::page_drafts::promote(&self.pool,slug,expected).await? else {
            return Ok(None);
        };
        // Catch a worker panic as a build failure too; the retained writer stays
        // owned by this task until its published snapshot has been restored.
        let project = self.project_dir.clone();
        let pool = self.pool.clone();
        let result = tokio::spawn(async move {
            build_in_generation(project,generation,false,pool).await
        }).await.unwrap_or_else(|error|Err(anyhow::anyhow!("Page build worker failed: {error}")));
        if result.is_err() {
            sakka_db::page_drafts::restore_published(&self.pool,slug,expected,&previous).await?;
        }
        drop(writer);
        result.map(Some)
    }

    /// Enqueue immediately; report errors without cancelling work when callers leave.
    pub fn build_background(self: &Arc<Self>) {
        let completion = self.request();
        tokio::spawn(async move {
            match completion.await {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => tracing::error!("Background rebuild failed: {error}"),
                Err(error) => tracing::error!("Background rebuild worker lost: {error}"),
            }
        });
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;
