//! Records outside edits and deletions of recorded posts' files before a build reads its inputs.
//! Reads are bounded; skipped files keep their stored copy. This module does not export files.
use crate::builder::publications::post_exports::{checked_path, metadata};
use sakka_db::post_documents::{self, FileEditOutcome, PostLocation};
use std::io::Read;
use std::path::Path;

pub(crate) async fn record_changed_files(
    pool: &sakka_db::Pool,
    project: &Path,
) -> anyhow::Result<usize> {
    let content = project.join("content");
    if !tokio::task::spawn_blocking(move || content.is_dir()).await? {
        tracing::warn!(project = %project.display(), "Post files skipped: content folder is missing");
        return Ok(0);
    }
    let files = post_documents::live_files(pool).await?;
    let mut count = 0;
    for file in files {
        let location = file.location;
        let read_project = project.to_owned();
        let read_location = location.clone();
        let observed =
            tokio::task::spawn_blocking(move || read_file(&read_project, &read_location)).await?;
        let result = match observed {
            Ok(Some(text)) if post_documents::source_hash(&text) == file.source_hash => continue,
            Ok(None) if file.file_removed => continue,
            Ok(Some(text)) => post_documents::record_file_edit(pool, &location, &text, None).await,
            Ok(None) => post_documents::record_file_removal(pool, &location).await,
            Err(error) => {
                tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug, %error, "Post file skipped");
                continue;
            }
        };
        match result {
            Ok(FileEditOutcome::Recorded { .. }) => {
                count += 1;
                tracing::info!(space = %location.space, category = %location.category, slug = %location.slug, "Post file edit recorded");
            }
            Ok(FileEditOutcome::Removed { .. }) => {
                count += 1;
                tracing::info!(space = %location.space, category = %location.category, slug = %location.slug, "Post file removal recorded");
            }
            Ok(FileEditOutcome::Ignored(reason)) => {
                tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug, %reason, "Post file skipped");
            }
            Err(error) => {
                tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug, reason = %error.cause(), "Post file skipped");
            }
            Ok(FileEditOutcome::NoRecord | FileEditOutcome::Unchanged) => {}
        }
    }
    Ok(count)
}

pub(crate) fn read_file(project: &Path, location: &PostLocation) -> anyhow::Result<Option<String>> {
    let path = checked_path(project, location, false)?;
    if metadata(&path)?.is_none() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= 8 * 1024 * 1024, "larger than 8 MiB");
    let text = String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("not UTF-8"))?;
    Ok(Some(text))
}
