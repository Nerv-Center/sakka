use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use git2::{Commit, Cred, Oid, Repository, Signature};
use serde::{Deserialize, Serialize};

use sakka_content::config::SiteConfig;

/// Serializes all git write operations (commit, squash) to prevent race
/// conditions where concurrent API requests could attribute file changes
/// to the wrong commit message.
static GIT_LOCK: Mutex<()> = Mutex::new(());

// --- Types ---

#[derive(Debug, Clone, Serialize)]
pub struct VersionEntry {
    pub id: String,
    pub full_id: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoStatus {
    pub initialized: bool,
    pub has_remote: bool,
    pub remote_url: Option<String>,
    pub unpushed_count: u32,
    pub total_versions: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffLine {
    pub kind: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum AuthMethod {
    #[serde(rename = "token")]
    Token { username: String, token: String },
    #[serde(rename = "ssh")]
    Ssh { key_path: Option<String> },
    #[serde(rename = "none")]
    None,
}

// --- Core operations ---

fn signature() -> Result<Signature<'static>> {
    Signature::now("Sakka CMS", "sakka@localhost").map_err(Into::into)
}

/// Open existing repo or initialize a new one at `project_dir`.
fn open_or_init(project_dir: &Path) -> Result<Repository> {
    match Repository::open(project_dir) {
        Ok(repo) => Ok(repo),
        Err(_) => {
            let repo = Repository::init(project_dir)
                .context("Failed to initialize git repository")?;

            // Create .gitignore
            let gitignore = "public/\n.sakka-cache\ntarget/\nweb/node_modules/\nweb/dist/\n";
            std::fs::write(project_dir.join(".gitignore"), gitignore)?;

            // Stage .gitignore and create initial commit
            {
                let mut index = repo.index()?;
                index.add_path(Path::new(".gitignore"))?;
                index.write()?;
                let tree_oid = index.write_tree()?;
                let tree = repo.find_tree(tree_oid)?;
                let sig = signature()?;

                repo.commit(
                    Some("HEAD"),
                    &sig,
                    &sig,
                    "Initial commit",
                    &tree,
                    &[],
                )?;
            }

            // Set HEAD to main branch
            repo.set_head("refs/heads/main")?;

            Ok(repo)
        }
    }
}

/// Stage all content/themes changes and commit.
/// Returns `Ok(Some(oid))` if committed, `Ok(None)` if nothing changed.
/// Acquires `GIT_LOCK` to prevent concurrent commit races.
pub fn commit_content(project_dir: &Path, message: &str) -> Result<Option<Oid>> {
    let _lock = GIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    commit_content_impl(project_dir, message)
}

/// Internal: commit without acquiring the lock (caller must hold it).
fn commit_content_impl(project_dir: &Path, message: &str) -> Result<Option<Oid>> {
    let repo = open_or_init(project_dir)?;
    let mut index = repo.index()?;

    // Stage content, themes, and lib (add new/modified, update handles deletions)
    index.add_all(["content/*", "themes/*", "lib/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["content/*", "themes/*", "lib/*"], None)?;
    index.write()?;

    let tree_oid = index.write_tree()?;
    let tree = repo.find_tree(tree_oid)?;

    // Check if there are actual changes vs HEAD
    if let Ok(head) = repo.head()
        && let Ok(head_commit) = head.peel_to_commit() {
            let head_tree = head_commit.tree()?;
            let diff = repo.diff_tree_to_tree(Some(&head_tree), Some(&tree), None)?;
            if diff.deltas().count() == 0 {
                return Ok(None);
            }

            let sig = signature()?;
            let oid = repo.commit(
                Some("HEAD"),
                &sig,
                &sig,
                message,
                &tree,
                &[&head_commit],
            )?;
            return Ok(Some(oid));
        }

    // No HEAD yet — first content commit
    let sig = signature()?;
    let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[])?;
    Ok(Some(oid))
}

/// Squash consecutive HEAD commits that only modify `rel_path` into one commit.
/// Used when publishing a draft post to collapse intermediate saves.
/// Falls back to a normal commit if there are fewer than 2 squashable commits.
/// Acquires `GIT_LOCK` to prevent concurrent commit races.
pub fn squash_post_commits(
    project_dir: &Path,
    rel_path: &str,
    message: &str,
) -> Result<Option<Oid>> {
    let _lock = GIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let repo = open_or_init(project_dir)?;

    let head = match repo.head() {
        Ok(h) => match h.peel_to_commit() {
            Ok(c) => c,
            Err(_) => return commit_content_impl(project_dir, message),
        },
        Err(_) => return commit_content_impl(project_dir, message),
    };

    // Walk from HEAD backward, collecting commits that ONLY modify our file
    let mut squashable: Vec<Oid> = Vec::new();
    let mut current = head;

    loop {
        if current.parent_count() == 0 {
            break; // Never squash the initial commit
        }

        if commit_only_modifies(&repo, &current, rel_path)? {
            squashable.push(current.id());
            current = current.parent(0)?;
        } else {
            break;
        }
    }

    if squashable.len() < 2 {
        // Nothing worth squashing — do a normal commit
        return commit_content_impl(project_dir, message);
    }

    // `current` is now the first non-squashable commit (our reset target)
    let reset_target = current;

    // Soft reset: moves HEAD back but keeps working tree + index intact
    repo.reset(
        reset_target.as_object(),
        git2::ResetType::Soft,
        None,
    )?;

    // Re-stage and commit (same as commit_content but repo is already open)
    let mut index = repo.index()?;
    index.add_all(["content/*", "themes/*", "lib/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["content/*", "themes/*", "lib/*"], None)?;
    index.write()?;

    let tree_oid = index.write_tree()?;
    let tree = repo.find_tree(tree_oid)?;

    // Check there are actual changes vs the reset target
    let target_tree = reset_target.tree()?;
    let diff = repo.diff_tree_to_tree(Some(&target_tree), Some(&tree), None)?;
    if diff.deltas().count() == 0 {
        return Ok(None);
    }

    let sig = signature()?;
    let oid = repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        message,
        &tree,
        &[&reset_target],
    )?;

    Ok(Some(oid))
}

/// Check if a commit exclusively modifies the given file path (no other files touched).
fn commit_only_modifies(repo: &Repository, commit: &Commit, rel_path: &str) -> Result<bool> {
    if commit.parent_count() == 0 {
        return Ok(false);
    }

    let parent = commit.parent(0)?;
    let parent_tree = parent.tree()?;
    let commit_tree = commit.tree()?;

    let diff = repo.diff_tree_to_tree(Some(&parent_tree), Some(&commit_tree), None)?;

    let mut has_target = false;
    let mut has_other = false;

    for delta in diff.deltas() {
        let path = delta
            .new_file()
            .path()
            .or_else(|| delta.old_file().path());

        match path.and_then(|p| p.to_str()) {
            Some(p) if p == rel_path => has_target = true,
            _ => {
                has_other = true;
                break;
            }
        }
    }

    Ok(has_target && !has_other)
}

/// Get version history for a specific file path (relative to project_dir).
/// Returns newest-first, capped at `limit`.
pub fn file_history(
    project_dir: &Path,
    rel_path: &str,
    limit: usize,
) -> Result<Vec<VersionEntry>> {
    let repo = match Repository::open(project_dir) {
        Ok(r) => r,
        Err(_) => return Ok(Vec::new()),
    };

    let head = match repo.head() {
        Ok(h) => h,
        Err(_) => return Ok(Vec::new()),
    };

    let mut revwalk = repo.revwalk()?;
    revwalk.push(head.target().context("HEAD has no target")?)?;
    revwalk.set_sorting(git2::Sort::TIME)?;

    let mut entries = Vec::new();

    for oid_result in revwalk {
        if entries.len() >= limit {
            break;
        }

        let oid = oid_result?;
        let commit = repo.find_commit(oid)?;

        // Check if this commit changed the file
        let current_blob = tree_entry_blob(&repo, &commit.tree()?, rel_path);

        let parent_blob = if commit.parent_count() > 0 {
            let parent = commit.parent(0)?;
            tree_entry_blob(&repo, &parent.tree()?, rel_path)
        } else {
            None
        };

        let changed = match (&current_blob, &parent_blob) {
            (Some(cur), Some(par)) => cur != par,
            (Some(_), None) => true,   // file was added
            (None, Some(_)) => true,   // file was deleted
            (None, None) => false,
        };

        if changed {
            let full_id = oid.to_string();
            let id = full_id[..8.min(full_id.len())].to_string();
            let time = commit.time();
            let timestamp = chrono::DateTime::from_timestamp(time.seconds(), 0)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default();

            let raw_msg = commit.message().unwrap_or("");
            let subject = commit.summary().unwrap_or(raw_msg).to_string();
            let note = raw_msg
                .find("\n\n")
                .map(|pos| raw_msg[pos + 2..].trim())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());

            entries.push(VersionEntry {
                id,
                full_id,
                message: subject,
                note,
                timestamp,
            });
        }
    }

    Ok(entries)
}

/// Get file content at a specific commit.
pub fn file_at_version(
    project_dir: &Path,
    commit_id: &str,
    rel_path: &str,
) -> Result<Option<String>> {
    let repo = Repository::open(project_dir).context("No git repository")?;
    let oid = Oid::from_str(commit_id).context("Invalid commit ID")?;
    let commit = repo.find_commit(oid)?;
    let tree = commit.tree()?;

    match tree.get_path(Path::new(rel_path)) {
        Ok(entry) => {
            let blob = repo.find_blob(entry.id())?;
            let content = std::str::from_utf8(blob.content())
                .context("File content is not valid UTF-8")?;
            Ok(Some(content.to_string()))
        }
        Err(_) => Ok(None),
    }
}

/// Restore a file to its state at a given commit. Writes to disk, does NOT commit.
pub fn restore_file(project_dir: &Path, commit_id: &str, rel_path: &str) -> Result<()> {
    let content = file_at_version(project_dir, commit_id, rel_path)?
        .context("File not found at this version")?;
    let path = project_dir.join(rel_path);
    std::fs::write(&path, content)?;
    Ok(())
}

/// Get a diff for a file between the given commit and its parent.
pub fn file_diff(project_dir: &Path, commit_id: &str, rel_path: &str) -> Result<Vec<DiffLine>> {
    let repo = Repository::open(project_dir).context("No git repository")?;
    let oid = Oid::from_str(commit_id).context("Invalid commit ID")?;
    let commit = repo.find_commit(oid)?;
    let new_tree = commit.tree()?;

    let old_tree = if commit.parent_count() > 0 {
        Some(commit.parent(0)?.tree()?)
    } else {
        None
    };

    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    opts.pathspec(rel_path);

    let diff = repo.diff_tree_to_tree(old_tree.as_ref(), Some(&new_tree), Some(&mut opts))?;

    let mut lines = Vec::new();

    diff.foreach(
        &mut |_, _| true,
        None,
        None,
        Some(&mut |_delta, _hunk, line| {
            let kind = match line.origin() {
                '+' => "add",
                '-' => "remove",
                ' ' => "context",
                _ => return true,
            };
            let content = std::str::from_utf8(line.content())
                .unwrap_or("")
                .trim_end_matches('\n')
                .to_string();
            lines.push(DiffLine {
                kind: kind.to_string(),
                content,
            });
            true
        }),
    )?;

    Ok(lines)
}

/// Get current repository status.
pub fn repo_status(project_dir: &Path) -> Result<RepoStatus> {
    let repo = match Repository::open(project_dir) {
        Ok(r) => r,
        Err(_) => {
            return Ok(RepoStatus {
                initialized: false,
                has_remote: false,
                remote_url: None,
                unpushed_count: 0,
                total_versions: 0,
            });
        }
    };

    let remote_url = repo
        .find_remote("origin")
        .ok()
        .and_then(|r| r.url().map(String::from));
    let has_remote = remote_url.is_some();

    // Count total commits
    let total_versions = count_commits(&repo);

    // Count unpushed commits (ahead of origin/main)
    let unpushed_count = if has_remote {
        count_unpushed(&repo)
    } else {
        total_versions
    };

    Ok(RepoStatus {
        initialized: true,
        has_remote,
        remote_url,
        unpushed_count,
        total_versions,
    })
}

/// Configure the remote "origin" (add or update URL).
pub fn configure_remote(project_dir: &Path, url: &str) -> Result<()> {
    let repo = open_or_init(project_dir)?;

    if repo.find_remote("origin").is_ok() {
        repo.remote_set_url("origin", url)?;
    } else {
        repo.remote("origin", url)?;
    }

    Ok(())
}

/// Push current branch to remote "origin".
pub fn push_to_remote(project_dir: &Path, auth: &AuthMethod) -> Result<()> {
    let repo = open_or_init(project_dir)?;
    let mut remote = repo
        .find_remote("origin")
        .context("No remote 'origin' configured")?;

    let mut callbacks = git2::RemoteCallbacks::new();

    match auth {
        AuthMethod::Token {
            username,
            token,
        } => {
            let u = username.clone();
            let t = token.clone();
            callbacks.credentials(move |_url, _username_from_url, _allowed_types| {
                Cred::userpass_plaintext(&u, &t)
            });
        }
        AuthMethod::Ssh { .. } => {
            anyhow::bail!("SSH authentication is not supported in this build. Use HTTPS with a personal access token instead.");
        }
        AuthMethod::None => {}
    }

    let mut push_options = git2::PushOptions::new();
    push_options.remote_callbacks(callbacks);

    remote.push(
        &["refs/heads/main:refs/heads/main"],
        Some(&mut push_options),
    )?;

    Ok(())
}

/// Called by API handlers after content mutations. Swallows errors.
pub fn try_commit(project_dir: &Path, message: &str) {
    match SiteConfig::load(project_dir) {
        Ok(config) if config.git.enabled => {
            if let Err(e) = commit_content(project_dir, message) {
                eprintln!("Warning: git commit failed: {}", e);
            }
        }
        _ => {}
    }
}

/// Like `try_commit` but squashes consecutive commits for the same file.
/// Used when publishing a draft to collapse intermediate save commits.
pub fn try_squash_and_commit(project_dir: &Path, rel_path: &str, message: &str) {
    match SiteConfig::load(project_dir) {
        Ok(config) if config.git.enabled => {
            if let Err(e) = squash_post_commits(project_dir, rel_path, message) {
                eprintln!("Warning: git squash commit failed: {}", e);
            }
        }
        _ => {}
    }
}

/// Async version of `try_commit`: runs on the blocking thread pool so it
/// doesn't starve Tokio's async worker threads.
pub async fn try_commit_async(project_dir: PathBuf, message: String) {
    let _ = tokio::task::spawn_blocking(move || {
        try_commit(&project_dir, &message);
    })
    .await;
}

/// Async version of `try_squash_and_commit`: runs on the blocking thread pool.
pub async fn try_squash_async(project_dir: PathBuf, rel_path: String, message: String) {
    let _ = tokio::task::spawn_blocking(move || {
        try_squash_and_commit(&project_dir, &rel_path, &message);
    })
    .await;
}

// ---------------------------------------------------------------------------
// Coalescing commit queue — batches rapid commits into one
// ---------------------------------------------------------------------------

use std::sync::Arc;
use tokio::sync::{mpsc, Notify};

/// A commit queue that coalesces rapid commits within a short window.
/// Instead of 4 parallel saves → 4 git commits, they become 1 commit
/// with combined messages.
pub struct CommitQueue {
    tx: mpsc::UnboundedSender<CommitRequest>,
    /// Notified after each flush — callers can await this to know their
    /// commit was included in a batch.
    flushed: Arc<Notify>,
}

struct CommitRequest {
    message: String,
    /// Some requests need squash semantics (publish flow).
    squash: Option<String>, // rel_path
}

impl CommitQueue {
    /// Create a new queue and spawn the background flush task.
    /// `delay` controls how long to wait for additional commits before flushing.
    pub fn spawn(project_dir: PathBuf, delay: std::time::Duration) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let flushed = Arc::new(Notify::new());
        let flushed_clone = flushed.clone();
        tokio::spawn(Self::flush_loop(project_dir, rx, flushed_clone, delay));
        Self { tx, flushed }
    }

    /// Enqueue a commit and wait until the next flush includes it.
    pub async fn commit(&self, message: String) {
        let notified = self.flushed.notified();
        let _ = self.tx.send(CommitRequest { message, squash: None });
        notified.await;
    }

    /// Enqueue a squash commit and wait until the next flush includes it.
    pub async fn squash(&self, rel_path: String, message: String) {
        let notified = self.flushed.notified();
        let _ = self.tx.send(CommitRequest { message, squash: Some(rel_path) });
        notified.await;
    }

    /// Enqueue without waiting (fire-and-forget).
    pub fn commit_fire_and_forget(&self, message: String) {
        let _ = self.tx.send(CommitRequest { message, squash: None });
    }

    async fn flush_loop(
        project_dir: PathBuf,
        mut rx: mpsc::UnboundedReceiver<CommitRequest>,
        flushed: Arc<Notify>,
        delay: std::time::Duration,
    ) {
        loop {
            // Wait for the first request
            let first = match rx.recv().await {
                Some(r) => r,
                None => return, // channel closed
            };

            // Collect more requests within the delay window
            tokio::time::sleep(delay).await;
            let mut requests = vec![first];
            while let Ok(r) = rx.try_recv() {
                requests.push(r);
            }

            // Separate squash requests from regular ones
            let mut squash_map: std::collections::HashMap<String, Vec<String>> =
                std::collections::HashMap::new();
            let mut regular_messages: Vec<String> = Vec::new();

            for req in requests {
                if let Some(rel_path) = req.squash {
                    squash_map.entry(rel_path).or_default().push(req.message);
                } else {
                    regular_messages.push(req.message);
                }
            }

            let dir = project_dir.clone();
            let _ = tokio::task::spawn_blocking(move || {
                // Handle squash requests first
                for (rel_path, messages) in &squash_map {
                    let combined = messages.join("\n");
                    try_squash_and_commit(&dir, rel_path, &combined);
                }

                // Handle regular commits — batch into one
                if !regular_messages.is_empty() {
                    let combined = if regular_messages.len() == 1 {
                        regular_messages.into_iter().next().unwrap()
                    } else {
                        regular_messages.join("\n")
                    };
                    try_commit(&dir, &combined);
                }
            })
            .await;

            // Notify all waiters that the flush completed
            flushed.notify_waiters();
        }
    }
}

// --- Helpers ---

/// Get the blob OID for a file at a given path in a tree, or None.
fn tree_entry_blob(repo: &Repository, tree: &git2::Tree<'_>, rel_path: &str) -> Option<Oid> {
    tree.get_path(Path::new(rel_path))
        .ok()
        .and_then(|entry| {
            let obj = entry.to_object(repo).ok()?;
            if obj.as_blob().is_some() {
                Some(entry.id())
            } else {
                None
            }
        })
}

fn count_commits(repo: &Repository) -> u32 {
    let Ok(head) = repo.head() else { return 0 };
    let Some(oid) = head.target() else { return 0 };
    let Ok(mut revwalk) = repo.revwalk() else { return 0 };
    let _ = revwalk.push(oid);
    revwalk.count() as u32
}

fn count_unpushed(repo: &Repository) -> u32 {
    let Ok(head) = repo.head() else { return 0 };
    let Some(local_oid) = head.target() else { return 0 };

    let remote_oid = repo
        .find_reference("refs/remotes/origin/main")
        .ok()
        .and_then(|r| r.target());

    let Some(remote_oid) = remote_oid else {
        // No remote tracking branch — all commits are unpushed
        return count_commits(repo);
    };

    // Count commits reachable from local but not from remote
    let Ok(mut revwalk) = repo.revwalk() else { return 0 };
    let _ = revwalk.push(local_oid);
    let _ = revwalk.hide(remote_oid);
    revwalk.count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};
    use tempfile::TempDir;

    /// Set up a minimal git repo with content directory and an initial post.
    fn setup_project(tmp: &Path) {
        // Create content structure
        let cat_dir = tmp.join("content").join("blog").join("general");
        std::fs::create_dir_all(&cat_dir).unwrap();
        std::fs::write(
            cat_dir.join("_category.toml"),
            "name = \"General\"\n",
        ).unwrap();

        // sakka.toml so git is enabled
        std::fs::write(
            tmp.join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"\"\n\n[git]\nenabled = true\n",
        ).unwrap();

        // Create initial post
        std::fs::write(
            cat_dir.join("hello.typ"),
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nInitial body\n",
        ).unwrap();

        // Initialize repo with initial commit
        commit_content(tmp, "Initial content").unwrap();
    }

    #[test]
    fn sequential_commits_all_recorded() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let post_path = tmp.path()
            .join("content/blog/general/hello.typ");

        for i in 0..10 {
            std::fs::write(
                &post_path,
                format!("---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nBody v{}\n", i),
            ).unwrap();
            let result = commit_content(tmp.path(), &format!("Update #{}", i));
            assert!(result.is_ok(), "Commit #{} failed: {:?}", i, result.err());
            assert!(result.unwrap().is_some(), "Commit #{} had no changes", i);
        }

        // Verify commits exist (initial setup + 10 updates)
        let repo = Repository::open(tmp.path()).unwrap();
        let count = count_commits(&repo);
        assert!(count >= 11, "Expected at least 11 commits, got {}", count);

        // Verify git repo is not corrupted — file history should include
        // all 10 updates plus the initial creation
        let history = file_history(tmp.path(), "content/blog/general/hello.typ", 100).unwrap();
        assert_eq!(history.len(), 11, "Expected 11 file-level changes (1 create + 10 updates), got {}", history.len());
    }

    #[test]
    fn concurrent_commits_no_corruption() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let n_threads = 8;
        let barrier = Arc::new(Barrier::new(n_threads));
        let project_dir = tmp.path().to_path_buf();

        let handles: Vec<_> = (0..n_threads)
            .map(|i| {
                let barrier = Arc::clone(&barrier);
                let dir = project_dir.clone();
                std::thread::spawn(move || {
                    // Each thread creates its own file to avoid write conflicts on the same file
                    let post_path = dir
                        .join("content/blog/general")
                        .join(format!("post-{}.typ", i));
                    std::fs::write(
                        &post_path,
                        format!(
                            "---\ntitle = \"Post {}\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nThread {} content\n",
                            i, i
                        ),
                    ).unwrap();

                    // Synchronize all threads to commit at the same time
                    barrier.wait();

                    commit_content(&dir, &format!("Thread {} commit", i))
                })
            })
            .collect();

        let mut successes = 0;
        let mut errors = 0;

        for handle in handles {
            match handle.join().unwrap() {
                Ok(Some(_)) => successes += 1,
                Ok(None) => {} // no changes (another thread already committed this)
                Err(_) => errors += 1,
            }
        }

        // At least some commits should succeed
        assert!(successes > 0, "No concurrent commits succeeded");

        // Verify the repo is not corrupted — we can still open it and read history
        let repo = Repository::open(tmp.path()).unwrap();
        let head = repo.head().unwrap();
        let _commit = head.peel_to_commit().unwrap();
        let _tree = _commit.tree().unwrap();

        // All post files should exist on disk
        for i in 0..n_threads {
            let path = project_dir
                .join("content/blog/general")
                .join(format!("post-{}.typ", i));
            assert!(path.exists(), "post-{}.typ missing after concurrent commits", i);
        }

        // The repo should be in a valid state — history should be walkable
        let total = count_commits(&repo);
        assert!(total >= 2, "Expected at least 2 commits, got {}", total);

        eprintln!(
            "Concurrent commit results: {} successes, {} errors, {} total commits",
            successes, errors, total
        );
    }

    #[test]
    fn concurrent_updates_same_file() {
        // This is the dangerous case: multiple threads modifying the same file simultaneously
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let n_threads = 5;
        let barrier = Arc::new(Barrier::new(n_threads));
        let project_dir = tmp.path().to_path_buf();

        let handles: Vec<_> = (0..n_threads)
            .map(|i| {
                let barrier = Arc::clone(&barrier);
                let dir = project_dir.clone();
                std::thread::spawn(move || {
                    let post_path = dir.join("content/blog/general/hello.typ");
                    std::fs::write(
                        &post_path,
                        format!(
                            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nVersion from thread {}\n",
                            i
                        ),
                    ).unwrap();

                    barrier.wait();

                    commit_content(&dir, &format!("Thread {} update", i))
                })
            })
            .collect();

        let mut successes = 0;
        let mut errors = 0;

        for handle in handles {
            match handle.join().unwrap() {
                Ok(Some(_)) => successes += 1,
                Ok(None) => {} // no diff vs HEAD
                Err(_) => errors += 1,
            }
        }

        // Verify repo integrity — this is the key assertion
        let repo = Repository::open(tmp.path()).unwrap();
        let head = repo.head().unwrap();
        let commit = head.peel_to_commit().unwrap();
        let tree = commit.tree().unwrap();

        // Tree must be valid and contain the file
        assert!(
            tree.get_path(Path::new("content/blog/general/hello.typ")).is_ok(),
            "hello.typ missing from HEAD tree after concurrent updates"
        );

        // The file on disk should have content from one of the threads
        let content = std::fs::read_to_string(
            project_dir.join("content/blog/general/hello.typ")
        ).unwrap();
        assert!(
            content.contains("Version from thread"),
            "File content corrupted: {}",
            content
        );

        eprintln!(
            "Same-file concurrent results: {} successes, {} errors",
            successes, errors
        );
    }

    #[test]
    fn commit_no_changes_returns_none() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        // Commit again without changing anything
        let result = commit_content(tmp.path(), "No-op commit").unwrap();
        assert!(result.is_none(), "Expected None for no-change commit");
    }

    #[test]
    fn squash_collapses_consecutive_edits() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let post_path = tmp.path().join("content/blog/general/hello.typ");
        let rel_path = "content/blog/general/hello.typ";

        // Make 5 consecutive edits to the same file
        for i in 0..5 {
            std::fs::write(
                &post_path,
                format!("---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nEdit {}\n", i),
            ).unwrap();
            commit_content(tmp.path(), &format!("Draft save #{}", i)).unwrap();
        }

        let repo = Repository::open(tmp.path()).unwrap();
        let before_count = count_commits(&repo);
        drop(repo);

        // Now squash
        std::fs::write(
            &post_path,
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nPublished!\n",
        ).unwrap();
        let result = squash_post_commits(tmp.path(), rel_path, "Publish hello");
        assert!(result.is_ok(), "Squash failed: {:?}", result.err());

        let repo = Repository::open(tmp.path()).unwrap();
        let after_count = count_commits(&repo);

        assert!(
            after_count < before_count,
            "Squash should reduce commit count: before={}, after={}",
            before_count, after_count
        );
    }

    #[test]
    fn file_history_returns_correct_entries() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let post_path = tmp.path().join("content/blog/general/hello.typ");

        // Make 3 edits
        for i in 0..3 {
            std::fs::write(
                &post_path,
                format!("---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nRevision {}\n", i),
            ).unwrap();
            commit_content(tmp.path(), &format!("Update: rev{}", i)).unwrap();
        }

        let history = file_history(tmp.path(), "content/blog/general/hello.typ", 100).unwrap();

        // 3 updates + 1 initial = 4 changes
        assert_eq!(history.len(), 4, "Expected 4 history entries, got {}", history.len());

        // All update messages should be present (don't assert on order —
        // commits within the same second may have non-deterministic TIME ordering)
        let messages: Vec<&str> = history.iter().map(|e| e.message.as_str()).collect();
        assert!(messages.iter().any(|m| m.contains("rev0")), "rev0 missing from {:?}", messages);
        assert!(messages.iter().any(|m| m.contains("rev1")), "rev1 missing from {:?}", messages);
        assert!(messages.iter().any(|m| m.contains("rev2")), "rev2 missing from {:?}", messages);
    }

    #[test]
    fn file_at_version_roundtrip() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let post_path = tmp.path().join("content/blog/general/hello.typ");
        let original = std::fs::read_to_string(&post_path).unwrap();

        // Modify the file
        std::fs::write(
            &post_path,
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ntags = []\n---\n\nModified body\n",
        ).unwrap();
        commit_content(tmp.path(), "Modify hello").unwrap();

        // Get history — find the initial version by message
        let history = file_history(tmp.path(), "content/blog/general/hello.typ", 100).unwrap();
        assert!(history.len() >= 2);

        let initial = history.iter().find(|e| e.message.contains("Initial")).unwrap();
        let old_version = file_at_version(
            tmp.path(),
            &initial.full_id,
            "content/blog/general/hello.typ",
        ).unwrap();

        assert_eq!(old_version.unwrap(), original);
    }
}
