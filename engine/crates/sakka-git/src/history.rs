//! Read Git revisions and path-specific commit metadata.
//! Repository writes and restoration remain in the parent module.

use std::path::Path;

use anyhow::{Context, Result};
use git2::{Oid, Repository};
use serde::Serialize;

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
pub struct DiffLine {
    pub kind: String,
    pub content: String,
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
