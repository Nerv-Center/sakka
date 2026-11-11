use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};

use anyhow::{Context, Result};
use git2::{Commit, Cred, Oid, Repository, Signature};
use serde::{Deserialize, Serialize};

use sakka_content::config::SiteConfig;

/// Per-repo lock map. Each repo path gets its own mutex so commits to
/// different codename repos don't serialize against each other.
static REPO_LOCKS: std::sync::LazyLock<StdMutex<HashMap<PathBuf, Arc<StdMutex<()>>>>> =
    std::sync::LazyLock::new(|| StdMutex::new(HashMap::new()));

fn repo_lock(repo_path: &Path) -> Arc<StdMutex<()>> {
    let mut map = REPO_LOCKS.lock().unwrap();
    map.entry(repo_path.to_path_buf())
        .or_insert_with(|| Arc::new(StdMutex::new(())))
        .clone()
}

mod history;
mod staging;
pub use history::{
    DiffLine, GitCommitMeta, VersionEntry, codename_file_at_version, codename_file_diff,
    codename_file_history, codename_file_history_current_incarnation, codename_file_history_since,
    codename_head_matches_source, codename_head_oid, file_at_version, file_diff, file_history,
    file_history_current_incarnation, log_for_path,
};

// --- Types ---

#[derive(Debug, Clone, Serialize)]
pub struct RepoStatus {
    pub initialized: bool,
    pub has_remote: bool,
    pub remote_url: Option<String>,
    pub unpushed_count: u32,
    pub total_versions: u32,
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
            let repo =
                Repository::init(project_dir).context("Failed to initialize git repository")?;

            // Create .gitignore
            let gitignore = "public/\n.sakka-cache\ntarget/\nweb/node_modules/\nweb/dist/\n";
            std::fs::write(project_dir.join(".gitignore"), gitignore)?;

            // Stage .gitignore and create initial commit
            {
                staging::protect(&repo)?;
                let mut index = repo.index()?;
                index.add_path(Path::new(".gitignore"))?;

                let tree_oid = staging::write_tree(&mut index)?;
                let tree = repo.find_tree(tree_oid)?;
                let sig = signature()?;

                repo.commit(Some("HEAD"), &sig, &sig, "Initial commit", &tree, &[])?;
            }

            // Set HEAD to main branch
            repo.set_head("refs/heads/main")?;

            Ok(repo)
        }
    }
}

/// Stage all content/themes changes and commit.
/// Returns `Ok(Some(oid))` if committed, `Ok(None)` if nothing changed.
/// Acquires per-repo lock to prevent concurrent commit races.
pub fn commit_content(project_dir: &Path, message: &str) -> Result<Option<Oid>> {
    let lock = repo_lock(project_dir);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    commit_content_impl(project_dir, message)
}

/// Internal: commit without acquiring the lock (caller must hold it).
fn commit_content_impl(project_dir: &Path, message: &str) -> Result<Option<Oid>> {
    let repo = open_or_init(project_dir)?;
    staging::protect(&repo)?;
    let mut index = repo.index()?;

    // Stage themes and lib only — content is tracked by per-codename repos
    index.add_all(["themes/*", "lib/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["themes/*", "lib/*"], None)?;

    let tree_oid = staging::write_tree(&mut index)?;
    let tree = repo.find_tree(tree_oid)?;

    // Check if there are actual changes vs HEAD
    if let Ok(head) = repo.head()
        && let Ok(head_commit) = head.peel_to_commit()
    {
        let head_tree = head_commit.tree()?;
        let diff = repo.diff_tree_to_tree(Some(&head_tree), Some(&tree), None)?;
        if diff.deltas().count() == 0 {
            return Ok(None);
        }

        let sig = signature()?;
        let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&head_commit])?;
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
/// Acquires per-repo lock to prevent concurrent commit races.
pub fn squash_post_commits(
    project_dir: &Path,
    rel_path: &str,
    message: &str,
) -> Result<Option<Oid>> {
    let lock = repo_lock(project_dir);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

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
    repo.reset(reset_target.as_object(), git2::ResetType::Soft, None)?;

    // Re-stage and commit — themes and lib only (content in codename repos)
    staging::protect(&repo)?;
    let mut index = repo.index()?;
    index.add_all(["themes/*", "lib/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["themes/*", "lib/*"], None)?;

    let tree_oid = staging::write_tree(&mut index)?;
    let tree = repo.find_tree(tree_oid)?;

    // Check there are actual changes vs the reset target
    let target_tree = reset_target.tree()?;
    let diff = repo.diff_tree_to_tree(Some(&target_tree), Some(&tree), None)?;
    if diff.deltas().count() == 0 {
        return Ok(None);
    }

    let sig = signature()?;
    let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&reset_target])?;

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
        let path = delta.new_file().path().or_else(|| delta.old_file().path());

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

/// Restore a file to its state at a given commit. Writes to disk, does NOT commit.
pub fn restore_file(project_dir: &Path, commit_id: &str, rel_path: &str) -> Result<()> {
    let content = file_at_version(project_dir, commit_id, rel_path)?
        .context("File not found at this version")?;
    let path = project_dir.join(rel_path);
    std::fs::write(&path, content)?;
    Ok(())
}

/// Get current repository status.
pub fn repo_status(project_dir: &Path) -> Result<RepoStatus> {
    repo_status_at(project_dir)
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
        AuthMethod::Token { username, token } => {
            let u = username.clone();
            let t = token.clone();
            callbacks.credentials(move |_url, _username_from_url, _allowed_types| {
                Cred::userpass_plaintext(&u, &t)
            });
        }
        AuthMethod::Ssh { .. } => {
            anyhow::bail!(
                "SSH authentication is not supported in this build. Use HTTPS with a personal access token instead."
            );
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
// Per-codename repo operations
// ---------------------------------------------------------------------------

/// Open or initialize a codename repo. Unlike the root repo, codename repos
/// don't need a .gitignore or initial commit scaffolding.
fn open_or_init_codename(repo_path: &Path) -> Result<Repository> {
    if repo_path.join(".git").exists() {
        return Ok(Repository::open(repo_path)?);
    }
    std::fs::create_dir_all(repo_path)?;
    let repo = Repository::init(repo_path)?;
    repo.set_head("refs/heads/main")?;
    Ok(repo)
}

/// Copy changed files from content/ to the codename repo directory.
/// Paths in `changed_files` are relative to project root (e.g. "content/blog/general/hello.typ").
/// They're mirrored into repo_path with "content/" stripped (e.g. "blog/general/hello.typ").
fn mirror_files(project_dir: &Path, repo_path: &Path, changed_files: &[&str]) -> Result<()> {
    for rel_path in changed_files {
        let src = project_dir.join(rel_path);
        let inner = rel_path.strip_prefix("content/").unwrap_or(rel_path);
        let dst = repo_path.join(inner);

        if src.exists() {
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&src, &dst)?;
        } else {
            // File was deleted — remove from mirror too
            if dst.exists() {
                std::fs::remove_file(&dst)?;
            }
        }
    }
    Ok(())
}

/// Mirror an entire space directory from content/ to a codename repo.
/// Used when a space is first assigned to a codename.
pub fn full_mirror_space(project_dir: &Path, codename: &str, space_slug: &str) -> Result<()> {
    let src_dir = project_dir.join("content").join(space_slug);
    let dst_dir = project_dir.join(".repos").join(codename).join(space_slug);

    if !src_dir.exists() {
        return Ok(());
    }

    fn copy_recursive(src: &Path, dst: &Path) -> Result<()> {
        if src.is_dir() {
            std::fs::create_dir_all(dst)?;
            for entry in std::fs::read_dir(src)? {
                let entry = entry?;
                let name = entry.file_name();
                copy_recursive(&src.join(&name), &dst.join(&name))?;
            }
        } else if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
            std::fs::copy(src, dst)?;
        }
        Ok(())
    }

    copy_recursive(&src_dir, &dst_dir)
}

/// Commit content changes to a codename repo.
///
/// 1. Ensures `.repos/{codename}/` has an initialized git repo
/// 2. Mirrors `changed_files` from `content/` to `.repos/{codename}/`
/// 3. Stages all changes and commits
///
/// `changed_files` are paths relative to project root (e.g. `content/blog/general/hello.typ`).
/// Returns None if no changes vs HEAD.
pub fn commit_to_codename(
    project_dir: &Path,
    codename: &str,
    changed_files: &[&str],
    message: &str,
) -> Result<Option<Oid>> {
    let repo_path = project_dir.join(".repos").join(codename);
    let lock = repo_lock(&repo_path);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    // Mirror files
    mirror_files(project_dir, &repo_path, changed_files)?;

    let repo = open_or_init_codename(&repo_path)?;

    // Stage all changes
    staging::protect(&repo)?;
    let mut index = repo.index()?;
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["*"], None)?;
    let tree_oid = staging::write_tree(&mut index)?;

    let tree = repo.find_tree(tree_oid)?;
    let sig = signature()?;

    // Check for actual changes vs HEAD
    if let Ok(head) = repo.head() {
        let parent = head.peel_to_commit()?;
        let parent_tree = parent.tree()?;
        let diff = repo.diff_tree_to_tree(Some(&parent_tree), Some(&tree), None)?;
        if diff.deltas().count() == 0 {
            return Ok(None);
        }
        let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&parent])?;
        Ok(Some(oid))
    } else {
        let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[])?;
        Ok(Some(oid))
    }
}

/// Squash consecutive single-file commits in a codename repo, then recommit.
/// Used when publishing a draft to collapse intermediate save commits.
/// `rel_path` is relative to the codename repo root (e.g. "blog/general/hello.typ").
pub fn squash_in_codename(
    project_dir: &Path,
    codename: &str,
    changed_files: &[&str],
    rel_path: &str,
    message: &str,
) -> Result<Option<Oid>> {
    let repo_path = project_dir.join(".repos").join(codename);
    let lock = repo_lock(&repo_path);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    // Mirror first
    mirror_files(project_dir, &repo_path, changed_files)?;

    let repo = open_or_init_codename(&repo_path)?;

    let head = match repo.head() {
        Ok(h) => match h.peel_to_commit() {
            Ok(c) => c,
            Err(_) => {
                // No commits yet — just do a normal commit
                drop(_guard);
                return commit_to_codename(project_dir, codename, changed_files, message);
            }
        },
        Err(_) => {
            drop(_guard);
            return commit_to_codename(project_dir, codename, changed_files, message);
        }
    };

    // Walk from HEAD backward, collecting commits that ONLY modify our file
    let mut squashable: Vec<Oid> = Vec::new();
    let mut current = head;

    loop {
        if current.parent_count() == 0 {
            break;
        }
        if commit_only_modifies(&repo, &current, rel_path)? {
            squashable.push(current.id());
            current = current.parent(0)?;
        } else {
            break;
        }
    }

    if squashable.len() < 2 {
        // Nothing worth squashing — normal commit
        staging::protect(&repo)?;
        let mut index = repo.index()?;
        index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
        index.update_all(["*"], None)?;
        let tree_oid = staging::write_tree(&mut index)?;

        let tree = repo.find_tree(tree_oid)?;
        let sig = signature()?;

        if let Ok(head_ref) = repo.head() {
            let parent = head_ref.peel_to_commit()?;
            let parent_tree = parent.tree()?;
            let diff = repo.diff_tree_to_tree(Some(&parent_tree), Some(&tree), None)?;
            if diff.deltas().count() == 0 {
                return Ok(None);
            }
            let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&parent])?;
            return Ok(Some(oid));
        }
        let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[])?;
        return Ok(Some(oid));
    }

    // `current` is the first non-squashable commit (reset target)
    let reset_target = current;

    repo.reset(reset_target.as_object(), git2::ResetType::Soft, None)?;

    staging::protect(&repo)?;
    let mut index = repo.index()?;
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["*"], None)?;

    let tree_oid = staging::write_tree(&mut index)?;
    let tree = repo.find_tree(tree_oid)?;

    let target_tree = reset_target.tree()?;
    let diff = repo.diff_tree_to_tree(Some(&target_tree), Some(&tree), None)?;
    if diff.deltas().count() == 0 {
        return Ok(None);
    }

    let sig = signature()?;
    let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&reset_target])?;

    Ok(Some(oid))
}

/// Push a codename repo to its remote.
pub fn push_codename(
    project_dir: &Path,
    codename: &str,
    remote_url: &str,
    auth: &AuthMethod,
) -> Result<()> {
    let repo_path = project_dir.join(".repos").join(codename);
    let repo = Repository::open(&repo_path)
        .map_err(|_| anyhow::anyhow!("Codename repo '{}' not initialized", codename))?;

    if repo.find_remote("origin").is_ok() {
        repo.remote_set_url("origin", remote_url)?;
    } else {
        repo.remote("origin", remote_url)?;
    }

    let mut remote = repo.find_remote("origin")?;
    let mut callbacks = git2::RemoteCallbacks::new();

    match auth {
        AuthMethod::Token { username, token } => {
            let u = username.clone();
            let t = token.clone();
            callbacks.credentials(move |_url, _username_from_url, _allowed_types| {
                Cred::userpass_plaintext(&u, &t)
            });
        }
        AuthMethod::Ssh { .. } => {
            anyhow::bail!("SSH authentication is not supported");
        }
        AuthMethod::None => {}
    }

    let mut push_opts = git2::PushOptions::new();
    push_opts.remote_callbacks(callbacks);

    remote.push(&["refs/heads/main:refs/heads/main"], Some(&mut push_opts))?;

    Ok(())
}

/// Get status of a codename repo.
pub fn codename_repo_status(project_dir: &Path, codename: &str) -> Result<RepoStatus> {
    let repo_path = project_dir.join(".repos").join(codename);
    repo_status_at(&repo_path)
}

/// Get repo status for an arbitrary repo path.
fn repo_status_at(repo_path: &Path) -> Result<RepoStatus> {
    let repo = match Repository::open(repo_path) {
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
        .and_then(|r| r.url().ok().map(String::from));
    let has_remote = remote_url.is_some();
    let total = count_commits(&repo);
    let unpushed = if has_remote {
        count_unpushed(&repo)
    } else {
        total
    };

    Ok(RepoStatus {
        initialized: true,
        has_remote,
        remote_url,
        unpushed_count: unpushed,
        total_versions: total,
    })
}

/// Restore a file from a codename repo version.
/// Writes to both the codename repo mirror AND the content working copy.
pub fn codename_restore_file(
    project_dir: &Path,
    codename: &str,
    commit_id: &str,
    content_rel_path: &str,
) -> Result<()> {
    let repo_path = project_dir.join(".repos").join(codename);
    let inner = content_rel_path
        .strip_prefix("content/")
        .unwrap_or(content_rel_path);

    let content = file_at_version(&repo_path, commit_id, inner)?
        .ok_or_else(|| anyhow::anyhow!("File not found at version {}", commit_id))?;

    // Write to content working copy
    let content_path = project_dir.join(content_rel_path);
    if let Some(parent) = content_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&content_path, &content)?;

    // Write to codename repo mirror
    let mirror_path = repo_path.join(inner);
    if let Some(parent) = mirror_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&mirror_path, &content)?;

    Ok(())
}

/// One-time migration: remove content/ and .repos/ from root repo tracking.
/// Idempotent — safe to call on every startup.
pub fn migrate_root_repo_untrack_content(project_dir: &Path) -> Result<()> {
    if let Ok(repo) = Repository::open(project_dir) {
        staging::protect(&repo)?;
        let mut index = repo.index()?;
        staging::strip_private(&mut index)?;
        index.write()?;
    }
    let gitignore_path = project_dir.join(".gitignore");

    let existing = std::fs::read_to_string(&gitignore_path).unwrap_or_default();
    let needs_content = !existing.lines().any(|l| l.trim() == "content/");
    let needs_repos = !existing.lines().any(|l| l.trim() == ".repos/");

    if !needs_content && !needs_repos {
        return Ok(());
    }

    let mut content = existing;
    if needs_content {
        if !content.ends_with('\n') && !content.is_empty() {
            content.push('\n');
        }
        content.push_str("content/\n");
    }
    if needs_repos {
        if !content.ends_with('\n') && !content.is_empty() {
            content.push('\n');
        }
        content.push_str(".repos/\n");
    }
    std::fs::write(&gitignore_path, &content)?;

    // Remove content/ from git index (if tracked)
    if let Ok(repo) = Repository::open(project_dir) {
        staging::protect(&repo)?;
        let mut index = repo.index()?;
        let _ = index.remove_all(["content/*"], None);
        index.write()?;
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Coalescing commit queue — batches rapid commits into one
// ---------------------------------------------------------------------------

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
    pub fn spawn(project_dir: PathBuf, delay: std::time::Duration) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let flushed = Arc::new(Notify::new());
        let flushed_clone = flushed.clone();
        tokio::spawn(Self::flush_loop(project_dir, rx, flushed_clone, delay));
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

    async fn flush_loop(
        project_dir: PathBuf,
        mut rx: mpsc::UnboundedReceiver<CommitRequest>,
        flushed: Arc<Notify>,
        delay: std::time::Duration,
    ) {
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
            let _ = tokio::task::spawn_blocking(move || {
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

// --- Helpers ---

fn count_commits(repo: &Repository) -> u32 {
    let Ok(head) = repo.head() else { return 0 };
    let Some(oid) = head.target() else { return 0 };
    let Ok(mut revwalk) = repo.revwalk() else {
        return 0;
    };
    let _ = revwalk.push(oid);
    revwalk.count() as u32
}

fn count_unpushed(repo: &Repository) -> u32 {
    let Ok(head) = repo.head() else { return 0 };
    let Some(local_oid) = head.target() else {
        return 0;
    };

    let remote_oid = repo
        .find_reference("refs/remotes/origin/main")
        .ok()
        .and_then(|r| r.target());

    let Some(remote_oid) = remote_oid else {
        // No remote tracking branch — all commits are unpushed
        return count_commits(repo);
    };

    // Count commits reachable from local but not from remote
    let Ok(mut revwalk) = repo.revwalk() else {
        return 0;
    };
    let _ = revwalk.push(local_oid);
    let _ = revwalk.hide(remote_oid);
    revwalk.count() as u32
}

#[cfg(test)]
mod tests;
