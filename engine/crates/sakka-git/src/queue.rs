//! Coalesce source-version requests into root and codename Git commits.
//! Capturing files and recording history are best-effort follow-up work.

use crate::{commit_to_codename, try_commit, try_squash_and_commit};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

use tokio::sync::{Notify, mpsc};

/// Where a commit should be directed.
#[derive(Debug, Clone)]
pub enum CommitTarget {
    /// Root repo: themes, lib, config.
    Root,
    /// Codename repo: content files for assigned spaces.
    Codename {
        codename: String,
        /// Files to mirror, relative to project root (e.g. "content/blog/general/hello.typ").
        mirror_files: Vec<String>,
    },
}

/// A commit queue that coalesces rapid commits within a short window.
/// Instead of 4 parallel saves → 4 git commits, they become 1 commit
/// with combined messages. Routes commits to root repo or codename repos.
#[derive(Clone)]
pub struct CommitQueue {
    tx: mpsc::UnboundedSender<CommitRequest>,
    /// Notified after each flush — callers can await this to know their
    /// commit was included in a batch.
    flushed: Arc<Notify>,
}

struct CommitRequest {
    message: String,
    target: CommitTarget,
    /// Some requests need squash semantics (publish flow).
    squash: Option<String>, // rel_path
}

impl CommitQueue {
    /// Create a new queue and spawn the background flush task.
    /// `delay` controls how long to wait for additional commits before flushing.
    /// `admit` recovers/leases project sources; its guard outlives blocking capture.
    pub fn spawn<L, F, G>(project_dir: PathBuf, delay: std::time::Duration, admit: L) -> Self
    where
        L: Fn() -> F + Send + Sync + 'static,
        F: std::future::Future<Output = anyhow::Result<G>> + Send + 'static,
        G: Send + 'static,
    {
        let (tx, rx) = mpsc::unbounded_channel();
        let flushed = Arc::new(Notify::new());
        let flushed_clone = flushed.clone();
        tokio::spawn(Self::flush_loop(
            project_dir,
            rx,
            flushed_clone,
            delay,
            admit,
        ));
        Self { tx, flushed }
    }

    /// Enqueue a root-repo commit (themes, lib, config) and wait.
    pub async fn commit(&self, message: String) {
        let notified = self.flushed.notified();
        let _ = self.tx.send(CommitRequest {
            message,
            target: CommitTarget::Root,
            squash: None,
        });
        notified.await;
    }

    /// Enqueue a root-repo squash commit and wait.
    pub async fn squash(&self, rel_path: String, message: String) {
        let notified = self.flushed.notified();
        let _ = self.tx.send(CommitRequest {
            message,
            target: CommitTarget::Root,
            squash: Some(rel_path),
        });
        notified.await;
    }

    /// Enqueue a content commit to a codename repo and wait.
    pub async fn commit_to_codename(
        &self,
        codename: String,
        mirror_files: Vec<String>,
        message: String,
    ) {
        let notified = self.flushed.notified();
        let _ = self.tx.send(CommitRequest {
            message,
            target: CommitTarget::Codename {
                codename,
                mirror_files,
            },
            squash: None,
        });
        notified.await;
    }

    /// Fire-and-forget variant for root commits.
    pub fn commit_fire_and_forget(&self, message: String) {
        let _ = self.tx.send(CommitRequest {
            message,
            target: CommitTarget::Root,
            squash: None,
        });
    }

    /// Fire-and-forget variant for codename commits.
    pub fn commit_to_codename_fire_and_forget(
        &self,
        codename: String,
        mirror_files: Vec<String>,
        message: String,
    ) {
        let _ = self.tx.send(CommitRequest {
            message,
            target: CommitTarget::Codename {
                codename,
                mirror_files,
            },
            squash: None,
        });
    }

    async fn flush_loop<L, F, G>(
        project_dir: PathBuf,
        mut rx: mpsc::UnboundedReceiver<CommitRequest>,
        flushed: Arc<Notify>,
        delay: std::time::Duration,
        admit: L,
    ) where
        L: Fn() -> F + Send + Sync + 'static,
        F: std::future::Future<Output = anyhow::Result<G>> + Send + 'static,
        G: Send + 'static,
    {
        loop {
            let first = match rx.recv().await {
                Some(r) => r,
                None => return,
            };

            tokio::time::sleep(delay).await;
            let mut requests = vec![first];
            while let Ok(r) = rx.try_recv() {
                requests.push(r);
            }

            // Separate by target
            let mut root_squash: HashMap<String, Vec<String>> = HashMap::new();
            let mut root_regular: Vec<String> = Vec::new();
            // codename -> (mirror_files, messages)
            let mut codename_batches: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();

            for req in requests {
                match req.target {
                    CommitTarget::Root => {
                        if let Some(rel_path) = req.squash {
                            root_squash.entry(rel_path).or_default().push(req.message);
                        } else {
                            root_regular.push(req.message);
                        }
                    }
                    CommitTarget::Codename {
                        codename,
                        mirror_files,
                    } => {
                        let entry = codename_batches.entry(codename).or_default();
                        entry.0.extend(mirror_files);
                        entry.1.push(req.message);
                    }
                }
            }

            let dir = project_dir.clone();
            let sources = match admit().await {
                Ok(sources) => sources,
                Err(error) => {
                    eprintln!("[sakka-git] source capture unavailable: {error}");
                    flushed.notify_waiters();
                    continue;
                }
            };
            let _ = tokio::task::spawn_blocking(move || {
                let _sources = sources;
                // Root repo: squash requests
                for (rel_path, messages) in &root_squash {
                    let combined = messages.join("\n");
                    try_squash_and_commit(&dir, rel_path, &combined);
                }

                // Root repo: regular commits
                if !root_regular.is_empty() {
                    let combined = if root_regular.len() == 1 {
                        root_regular.into_iter().next().unwrap()
                    } else {
                        root_regular.join("\n")
                    };
                    try_commit(&dir, &combined);
                }

                // Codename repos
                for (codename, (mirror_files, messages)) in &codename_batches {
                    let combined = if messages.len() == 1 {
                        messages[0].clone()
                    } else {
                        messages.join("\n")
                    };
                    let file_refs: Vec<&str> = mirror_files.iter().map(|s| s.as_str()).collect();
                    if let Err(e) = commit_to_codename(&dir, codename, &file_refs, &combined) {
                        eprintln!("[sakka-git] codename '{}' commit failed: {}", codename, e);
                    }
                }
            })
            .await;

            flushed.notify_waiters();
        }
    }
}
