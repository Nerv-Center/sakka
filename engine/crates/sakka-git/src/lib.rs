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

// --- Types ---

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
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
            let repo =
                Repository::init(project_dir).context("Failed to initialize git repository")?;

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
    let mut index = repo.index()?;

    // Stage themes and lib only — content is tracked by per-codename repos
    index.add_all(["themes/*", "lib/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["themes/*", "lib/*"], None)?;
    index.write()?;

    let tree_oid = index.write_tree()?;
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
    let mut index = repo.index()?;
    index.add_all(["themes/*", "lib/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["themes/*", "lib/*"], None)?;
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

/// Get version history for a specific file path (relative to project_dir).
/// Returns newest-first, capped at `limit`.
pub fn file_history(project_dir: &Path, rel_path: &str, limit: usize) -> Result<Vec<VersionEntry>> {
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
            (Some(_), None) => true, // file was added
            (None, Some(_)) => true, // file was deleted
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
            let subject = commit
                .summary()
                .ok()
                .flatten()
                .unwrap_or(raw_msg)
                .to_string();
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
            let content =
                std::str::from_utf8(blob.content()).context("File content is not valid UTF-8")?;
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
    let mut index = repo.index()?;
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["*"], None)?;
    let tree_oid = index.write_tree()?;
    index.write()?;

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
        let mut index = repo.index()?;
        index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
        index.update_all(["*"], None)?;
        let tree_oid = index.write_tree()?;
        index.write()?;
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

    let mut index = repo.index()?;
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["*"], None)?;
    index.write()?;

    let tree_oid = index.write_tree()?;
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

/// File history within a codename repo.
/// `rel_path` is relative to the codename repo root (e.g. "blog/general/hello.typ").
pub fn codename_file_history(
    project_dir: &Path,
    codename: &str,
    rel_path: &str,
    limit: usize,
) -> Result<Vec<VersionEntry>> {
    let repo_path = project_dir.join(".repos").join(codename);
    file_history(&repo_path, rel_path, limit)
}

/// File content at a version within a codename repo.
pub fn codename_file_at_version(
    project_dir: &Path,
    codename: &str,
    commit_id: &str,
    rel_path: &str,
) -> Result<Option<String>> {
    let repo_path = project_dir.join(".repos").join(codename);
    file_at_version(&repo_path, commit_id, rel_path)
}

/// File diff within a codename repo.
pub fn codename_file_diff(
    project_dir: &Path,
    codename: &str,
    commit_id: &str,
    rel_path: &str,
) -> Result<Vec<DiffLine>> {
    let repo_path = project_dir.join(".repos").join(codename);
    file_diff(&repo_path, commit_id, rel_path)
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

/// Get the blob OID for a file at a given path in a tree, or None.
fn tree_entry_blob(repo: &Repository, tree: &git2::Tree<'_>, rel_path: &str) -> Option<Oid> {
    tree.get_path(Path::new(rel_path)).ok().and_then(|entry| {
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

/// Per-commit metadata extracted from a git repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitMeta {
    /// Unix timestamp (seconds) of the commit.
    pub timestamp: i64,
    /// Author email (e.g. `alice@example.com`).
    pub email: String,
    /// Author display name (e.g. "Alice Smith").
    pub author_name: String,
}

/// Return the per-commit metadata for every commit that touched `rel_path`,
/// newest first.  Returns an empty `Vec` if the path was never tracked.
///
/// Uses `git log -- <path>` semantics: traverses HEAD's history and emits
/// one entry per commit where the path's tree entry differs from its
/// parent.  Renames are NOT followed (limitation; revisit if slug-rename
/// continuity becomes important).
pub fn log_for_path(repo_dir: &Path, rel_path: &str) -> Result<Vec<GitCommitMeta>> {
    let repo = match Repository::open(repo_dir) {
        Ok(r) => r,
        Err(_) => return Ok(Vec::new()), // no repo, no history
    };
    let head = match repo.head() {
        Ok(r) => r,
        Err(_) => return Ok(Vec::new()),
    };
    let head_oid = match head.target() {
        Some(o) => o,
        None => return Ok(Vec::new()),
    };

    let mut revwalk = repo.revwalk()?;
    revwalk.set_sorting(git2::Sort::TIME)?;
    revwalk.push(head_oid)?;

    let path = Path::new(rel_path);
    let mut out = Vec::new();
    for oid_res in revwalk {
        let oid = oid_res?;
        let commit = repo.find_commit(oid)?;
        let tree = commit.tree()?;
        let cur_entry = tree.get_path(path).ok().map(|e| e.id());

        let parent_entry = if commit.parent_count() == 0 {
            None
        } else {
            let parent = commit.parent(0)?;
            let parent_tree = parent.tree()?;
            parent_tree.get_path(path).ok().map(|e| e.id())
        };

        // Emit when the path's blob changed (or appeared / disappeared) at this commit.
        if cur_entry != parent_entry {
            let author = commit.author();
            out.push(GitCommitMeta {
                timestamp: author.when().seconds(),
                email: author.email().unwrap_or("").to_string(),
                author_name: author.name().unwrap_or("").to_string(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};
    use tempfile::TempDir;

    /// Set up a minimal git repo with themes directory and an initial template.
    /// Root repo tracks themes/* and lib/* (NOT content — that's in codename repos).
    fn setup_project(tmp: &Path) {
        // Create theme structure (root repo tracks themes/)
        let theme_dir = tmp.join("themes").join("default");
        std::fs::create_dir_all(&theme_dir).unwrap();
        std::fs::write(
            theme_dir.join("layout.html"),
            "<html><body>{{ content }}</body></html>\n",
        )
        .unwrap();

        // sakka.toml so git is enabled
        std::fs::write(
            tmp.join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"\"\n\n[git]\nenabled = true\n",
        )
        .unwrap();

        // Initialize repo with initial commit
        commit_content(tmp, "Initial content").unwrap();
    }

    #[test]
    fn sequential_commits_all_recorded() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let file_path = tmp.path().join("themes/default/layout.html");

        for i in 0..10 {
            std::fs::write(
                &file_path,
                format!("<html><body>Version {}</body></html>\n", i),
            )
            .unwrap();
            let result = commit_content(tmp.path(), &format!("Update #{}", i));
            assert!(result.is_ok(), "Commit #{} failed: {:?}", i, result.err());
            assert!(result.unwrap().is_some(), "Commit #{} had no changes", i);
        }

        let repo = Repository::open(tmp.path()).unwrap();
        let count = count_commits(&repo);
        assert!(count >= 11, "Expected at least 11 commits, got {}", count);

        let history = file_history(tmp.path(), "themes/default/layout.html", 100).unwrap();
        assert_eq!(
            history.len(),
            11,
            "Expected 11 file-level changes (1 create + 10 updates), got {}",
            history.len()
        );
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
                    // Each thread creates its own file to avoid write conflicts
                    let file_path = dir
                        .join("themes/default")
                        .join(format!("partial-{}.html", i));
                    std::fs::write(&file_path, format!("<div>Thread {} content</div>\n", i))
                        .unwrap();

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
                .join("themes/default")
                .join(format!("partial-{}.html", i));
            assert!(
                path.exists(),
                "partial-{}.html missing after concurrent commits",
                i
            );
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
                    let file_path = dir.join("themes/default/layout.html");
                    std::fs::write(
                        &file_path,
                        format!("<html><body>Version from thread {}</body></html>\n", i),
                    )
                    .unwrap();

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
            tree.get_path(Path::new("themes/default/layout.html"))
                .is_ok(),
            "layout.html missing from HEAD tree after concurrent updates"
        );

        // The file on disk should have content from one of the threads
        let content =
            std::fs::read_to_string(project_dir.join("themes/default/layout.html")).unwrap();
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

        let file_path = tmp.path().join("themes/default/layout.html");
        let rel_path = "themes/default/layout.html";

        for i in 0..5 {
            std::fs::write(&file_path, format!("<html>Edit {}</html>\n", i)).unwrap();
            commit_content(tmp.path(), &format!("Draft save #{}", i)).unwrap();
        }

        let repo = Repository::open(tmp.path()).unwrap();
        let before_count = count_commits(&repo);
        drop(repo);

        std::fs::write(&file_path, "<html>Published!</html>\n").unwrap();
        let result = squash_post_commits(tmp.path(), rel_path, "Publish theme");
        assert!(result.is_ok(), "Squash failed: {:?}", result.err());

        let repo = Repository::open(tmp.path()).unwrap();
        let after_count = count_commits(&repo);

        assert!(
            after_count < before_count,
            "Squash should reduce commit count: before={}, after={}",
            before_count,
            after_count
        );
    }

    #[test]
    fn file_history_returns_correct_entries() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let file_path = tmp.path().join("themes/default/layout.html");

        for i in 0..3 {
            std::fs::write(&file_path, format!("<html>Revision {}</html>\n", i)).unwrap();
            commit_content(tmp.path(), &format!("Update: rev{}", i)).unwrap();
        }

        let history = file_history(tmp.path(), "themes/default/layout.html", 100).unwrap();

        assert_eq!(
            history.len(),
            4,
            "Expected 4 history entries, got {}",
            history.len()
        );

        let messages: Vec<&str> = history.iter().map(|e| e.message.as_str()).collect();
        assert!(
            messages.iter().any(|m| m.contains("rev0")),
            "rev0 missing from {:?}",
            messages
        );
        assert!(
            messages.iter().any(|m| m.contains("rev1")),
            "rev1 missing from {:?}",
            messages
        );
        assert!(
            messages.iter().any(|m| m.contains("rev2")),
            "rev2 missing from {:?}",
            messages
        );
    }

    #[test]
    fn file_at_version_roundtrip() {
        let tmp = TempDir::new().unwrap();
        setup_project(tmp.path());

        let file_path = tmp.path().join("themes/default/layout.html");
        let original = std::fs::read_to_string(&file_path).unwrap();

        std::fs::write(&file_path, "<html>Modified</html>\n").unwrap();
        commit_content(tmp.path(), "Modify layout").unwrap();

        let history = file_history(tmp.path(), "themes/default/layout.html", 100).unwrap();
        assert!(history.len() >= 2);

        let initial = history
            .iter()
            .find(|e| e.message.contains("Initial"))
            .unwrap();
        let old_version =
            file_at_version(tmp.path(), &initial.full_id, "themes/default/layout.html").unwrap();

        assert_eq!(old_version.unwrap(), original);
    }

    // --- Codename repo tests ---

    #[test]
    fn commit_to_codename_creates_repo_and_commits() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let content_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&content_dir).unwrap();
        std::fs::write(
            content_dir.join("hello.typ"),
            "#set page(paper: \"a4\")\nHello",
        )
        .unwrap();

        let result = commit_to_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            "Create hello post",
        )
        .unwrap();

        assert!(result.is_some());
        assert!(root.join(".repos/public/blog/general/hello.typ").exists());

        let history = codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].message, "Create hello post");
    }

    #[test]
    fn commit_to_codename_no_changes_returns_none() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let content_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&content_dir).unwrap();
        std::fs::write(content_dir.join("hello.typ"), "Hello").unwrap();

        commit_to_codename(root, "public", &["content/blog/general/hello.typ"], "First").unwrap();

        let result = commit_to_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            "No change",
        )
        .unwrap();

        assert!(result.is_none());
    }

    #[test]
    fn full_mirror_space_copies_recursively() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let blog = root.join("content/blog/general");
        std::fs::create_dir_all(&blog).unwrap();
        std::fs::write(blog.join("a.typ"), "Post A").unwrap();
        std::fs::write(blog.join("b.typ"), "Post B").unwrap();

        let tutorials = root.join("content/blog/tutorials");
        std::fs::create_dir_all(&tutorials).unwrap();
        std::fs::write(tutorials.join("c.typ"), "Post C").unwrap();

        full_mirror_space(root, "public", "blog").unwrap();

        assert!(root.join(".repos/public/blog/general/a.typ").exists());
        assert!(root.join(".repos/public/blog/general/b.typ").exists());
        assert!(root.join(".repos/public/blog/tutorials/c.typ").exists());
    }

    #[test]
    fn mirror_handles_file_deletion() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let content_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&content_dir).unwrap();
        std::fs::write(content_dir.join("hello.typ"), "Hello").unwrap();

        commit_to_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            "Create",
        )
        .unwrap();
        assert!(root.join(".repos/public/blog/general/hello.typ").exists());

        std::fs::remove_file(content_dir.join("hello.typ")).unwrap();
        commit_to_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            "Delete",
        )
        .unwrap();
        assert!(!root.join(".repos/public/blog/general/hello.typ").exists());
    }

    #[test]
    fn codename_restore_writes_to_both_locations() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let content_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&content_dir).unwrap();
        std::fs::write(content_dir.join("hello.typ"), "Version 1").unwrap();

        let oid = commit_to_codename(root, "pub", &["content/blog/general/hello.typ"], "V1")
            .unwrap()
            .unwrap();

        std::fs::write(content_dir.join("hello.typ"), "Version 2").unwrap();
        commit_to_codename(root, "pub", &["content/blog/general/hello.typ"], "V2").unwrap();

        let short_id = format!("{}", oid);
        codename_restore_file(root, "pub", &short_id, "content/blog/general/hello.typ").unwrap();

        assert_eq!(
            std::fs::read_to_string(content_dir.join("hello.typ")).unwrap(),
            "Version 1"
        );
        assert_eq!(
            std::fs::read_to_string(root.join(".repos/pub/blog/general/hello.typ")).unwrap(),
            "Version 1"
        );
    }

    #[test]
    fn two_codenames_independent() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let c1 = root.join("content/blog/general");
        std::fs::create_dir_all(&c1).unwrap();
        std::fs::write(c1.join("a.typ"), "A").unwrap();

        let c2 = root.join("content/wiki/general");
        std::fs::create_dir_all(&c2).unwrap();
        std::fs::write(c2.join("b.typ"), "B").unwrap();

        let r1 = commit_to_codename(root, "public", &["content/blog/general/a.typ"], "Blog post");
        let r2 = commit_to_codename(
            root,
            "private",
            &["content/wiki/general/b.typ"],
            "Wiki page",
        );

        assert!(r1.unwrap().is_some());
        assert!(r2.unwrap().is_some());

        // Each repo has its own history
        let h1 = codename_file_history(root, "public", "blog/general/a.typ", 10).unwrap();
        let h2 = codename_file_history(root, "private", "wiki/general/b.typ", 10).unwrap();
        assert_eq!(h1.len(), 1);
        assert_eq!(h2.len(), 1);
    }

    #[test]
    fn codename_repo_status_works() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // Not initialized yet
        let status = codename_repo_status(root, "public").unwrap();
        assert!(!status.initialized);

        // Create a commit
        let content_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&content_dir).unwrap();
        std::fs::write(content_dir.join("a.typ"), "A").unwrap();
        commit_to_codename(root, "public", &["content/blog/general/a.typ"], "First").unwrap();

        let status = codename_repo_status(root, "public").unwrap();
        assert!(status.initialized);
        assert_eq!(status.total_versions, 1);
    }

    #[test]
    fn migrate_untrack_content_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        open_or_init(root).unwrap();

        migrate_root_repo_untrack_content(root).unwrap();

        let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap();
        assert!(gitignore.contains("content/"));
        assert!(gitignore.contains(".repos/"));

        // Run again
        migrate_root_repo_untrack_content(root).unwrap();

        let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap();
        assert_eq!(gitignore.matches("content/").count(), 1);
        assert_eq!(gitignore.matches(".repos/").count(), 1);
    }

    #[test]
    fn full_codename_workflow() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        open_or_init(root).unwrap();
        migrate_root_repo_untrack_content(root).unwrap();

        let blog_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&blog_dir).unwrap();
        std::fs::write(blog_dir.join("hello.typ"), "Version 1").unwrap();

        full_mirror_space(root, "public", "blog").unwrap();
        let oid1 = commit_to_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            "Create hello",
        )
        .unwrap();
        assert!(oid1.is_some());

        std::fs::write(blog_dir.join("hello.typ"), "Version 2").unwrap();
        let oid2 = commit_to_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            "Update hello",
        )
        .unwrap();
        assert!(oid2.is_some());

        let history = codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].message, "Update hello");
        assert_eq!(history[1].message, "Create hello");

        // Restore to version 1
        let v1_id = &history[1].full_id;
        codename_restore_file(root, "public", v1_id, "content/blog/general/hello.typ").unwrap();

        let restored = std::fs::read_to_string(blog_dir.join("hello.typ")).unwrap();
        assert_eq!(restored, "Version 1");

        let cn_status = codename_repo_status(root, "public").unwrap();
        assert!(cn_status.initialized);
        assert!(cn_status.total_versions >= 2);
    }

    // -----------------------------------------------------------------------
    // Regression tests — prove bugs exist BEFORE fixing
    // -----------------------------------------------------------------------

    /// BUG: Codename repos have no squash support. When a draft post is saved
    /// 5 times then published, squash_post_commits only works on the root repo.
    /// The codename repo retains all 5 individual commits instead of collapsing
    /// them into one "Publish" commit.
    ///
    /// Expected after fix: a `squash_in_codename` function collapses consecutive
    /// single-file commits in a codename repo, producing 1 commit from 5 edits.
    #[test]
    fn regression_codename_squash_not_supported() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let content_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&content_dir).unwrap();

        // Simulate 5 draft saves
        for i in 0..5 {
            std::fs::write(content_dir.join("hello.typ"), format!("Draft edit {}", i)).unwrap();
            commit_to_codename(
                root,
                "public",
                &["content/blog/general/hello.typ"],
                &format!("Save draft {}", i),
            )
            .unwrap();
        }

        let history = codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
        assert_eq!(
            history.len(),
            5,
            "pre-squash: should have 5 individual commits"
        );

        // Publish: squash consecutive single-file edits into one commit
        std::fs::write(content_dir.join("hello.typ"), "Published version").unwrap();
        squash_in_codename(
            root,
            "public",
            &["content/blog/general/hello.typ"],
            "blog/general/hello.typ",
            "Publish hello",
        )
        .unwrap();

        let final_history =
            codename_file_history(root, "public", "blog/general/hello.typ", 10).unwrap();
        // The 5 draft edits collapse into 1 squashed "Publish" commit,
        // plus the initial commit (which can't be squashed into) = 2 total
        assert_eq!(
            final_history.len(),
            2,
            "codename repo squash should collapse drafts: initial + squashed publish = 2"
        );
        assert_eq!(final_history[0].message, "Publish hello");
    }

    #[test]
    fn log_for_path_returns_per_commit_metadata() {
        let td = tempfile::tempdir().unwrap();
        let repo = Repository::init(td.path()).unwrap();

        // Initial commit with file A.
        let file_a = td.path().join("a.txt");
        std::fs::write(&file_a, "first").unwrap();
        {
            let mut idx = repo.index().unwrap();
            idx.add_path(Path::new("a.txt")).unwrap();
            idx.write().unwrap();
            let tree_oid = idx.write_tree().unwrap();
            let tree = repo.find_tree(tree_oid).unwrap();
            let sig = git2::Signature::new("Alice", "alice@example.com", &git2::Time::new(1000, 0))
                .unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
                .unwrap();
        }

        // Second commit modifying A.
        std::fs::write(&file_a, "second").unwrap();
        {
            let mut idx = repo.index().unwrap();
            idx.add_path(Path::new("a.txt")).unwrap();
            idx.write().unwrap();
            let tree_oid = idx.write_tree().unwrap();
            let tree = repo.find_tree(tree_oid).unwrap();
            let parent_oid = repo.head().unwrap().target().unwrap();
            let parent = repo.find_commit(parent_oid).unwrap();
            let sig =
                git2::Signature::new("Bob", "bob@example.com", &git2::Time::new(2000, 0)).unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "update", &tree, &[&parent])
                .unwrap();
        }

        let commits = log_for_path(td.path(), "a.txt").unwrap();
        assert_eq!(commits.len(), 2, "two commits touched a.txt");
        // Newest first (matches `git log` default).
        assert_eq!(commits[0].email, "bob@example.com");
        assert_eq!(commits[0].author_name, "Bob");
        assert_eq!(commits[0].timestamp, 2000);
        assert_eq!(commits[1].email, "alice@example.com");
        assert_eq!(commits[1].author_name, "Alice");
        assert_eq!(commits[1].timestamp, 1000);
    }

    #[test]
    fn log_for_path_returns_empty_for_untracked_file() {
        let td = tempfile::tempdir().unwrap();
        let repo = Repository::init(td.path()).unwrap();
        // Make at least one commit so HEAD exists.
        let file_a = td.path().join("a.txt");
        std::fs::write(&file_a, "x").unwrap();
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new("a.txt")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::new("X", "x@x", &git2::Time::new(1, 0)).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();

        let commits = log_for_path(td.path(), "never-existed.txt").unwrap();
        assert_eq!(commits.len(), 0);
    }

    /// BUG: root repo's commit_content_impl still stages content/* alongside
    /// themes/* and lib/*. After the per-space-git migration, content should
    /// ONLY be tracked in codename repos, not in the root repo. Any content
    /// change committed via the root path leaks into root repo history.
    #[test]
    fn regression_root_repo_still_stages_content() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // Init root repo
        open_or_init(root).unwrap();

        // Create a content file and a theme file
        let content_dir = root.join("content/blog/general");
        std::fs::create_dir_all(&content_dir).unwrap();
        std::fs::write(content_dir.join("post.typ"), "A post").unwrap();

        let theme_dir = root.join("themes/default");
        std::fs::create_dir_all(&theme_dir).unwrap();
        std::fs::write(theme_dir.join("layout.html"), "<html>").unwrap();

        // Commit via root repo
        let oid = commit_content(root, "Mixed commit").unwrap();
        assert!(oid.is_some());

        // Check what was committed — content should NOT appear in root repo
        let history = file_history(root, "content/blog/general/post.typ", 10).unwrap();
        assert_eq!(
            history.len(),
            0,
            "BUG: root repo should NOT track content/ — content belongs in codename repos"
        );

        // But themes should still be tracked
        let theme_history = file_history(root, "themes/default/layout.html", 10).unwrap();
        assert_eq!(
            theme_history.len(),
            1,
            "root repo should still track themes/"
        );
    }
}
