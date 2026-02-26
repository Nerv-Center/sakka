use anyhow::{Context, Result};
use git2::{Commit, Cred, Oid, Repository, Signature};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::config::SiteConfig;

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
pub fn commit_content(project_dir: &Path, message: &str) -> Result<Option<Oid>> {
    let repo = open_or_init(project_dir)?;
    let mut index = repo.index()?;

    // Stage content and themes (add new/modified, update handles deletions)
    index.add_all(["content/*", "themes/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["content/*", "themes/*"], None)?;
    index.write()?;

    let tree_oid = index.write_tree()?;
    let tree = repo.find_tree(tree_oid)?;

    // Check if there are actual changes vs HEAD
    if let Ok(head) = repo.head() {
        if let Ok(head_commit) = head.peel_to_commit() {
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
    }

    // No HEAD yet — first content commit
    let sig = signature()?;
    let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[])?;
    Ok(Some(oid))
}

/// Squash consecutive HEAD commits that only modify `rel_path` into one commit.
/// Used when publishing a draft post to collapse intermediate saves.
/// Falls back to `commit_content` if there are fewer than 2 squashable commits.
pub fn squash_post_commits(
    project_dir: &Path,
    rel_path: &str,
    message: &str,
) -> Result<Option<Oid>> {
    let repo = open_or_init(project_dir)?;

    let head = match repo.head() {
        Ok(h) => match h.peel_to_commit() {
            Ok(c) => c,
            Err(_) => return commit_content(project_dir, message),
        },
        Err(_) => return commit_content(project_dir, message),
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
        return commit_content(project_dir, message);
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
    index.add_all(["content/*", "themes/*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["content/*", "themes/*"], None)?;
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
