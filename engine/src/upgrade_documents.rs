//! Startup reconciliation for posts saved under the earlier file rules.
//! Rewrites or records files only for posts absent from the active export and without a
//! queued or building publication. It runs before the first sync while startup holds the
//! project, never deletes files, and logs and skips a post it cannot handle.
use crate::builder::publications::{file_edits::read_file, post_exports::checked_path};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_content::source_error::SourceError;
use sakka_db::post_documents::{self, DocumentError, FileEditOutcome, PostLocation, RecordFile};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;

#[derive(Debug, Default)]
pub(crate) struct UpgradeFilesReport {
    pub(crate) released: Vec<PostLocation>,
    pub(crate) written: Vec<PostLocation>,
    pub(crate) recorded: Vec<PostLocation>,
    pub(crate) unsupported: Vec<(String, String)>,
    pub(crate) skipped: Vec<(PostLocation, String)>,
}

pub(crate) async fn upgrade_files(pool: &sakka_db::Pool, project: &Path) -> UpgradeFilesReport {
    let mut report = UpgradeFilesReport::default();
    if let Err(error) = upgrade_records(pool, project, &mut report).await {
        tracing::error!(error = %error, "Post file upgrade stopped");
        return report;
    }
    list_unsupported(pool, project, &mut report).await;
    report
}

pub(crate) async fn commit_written(
    pool: &sakka_db::Pool,
    queue: &sakka_git::CommitQueue,
    written: &[PostLocation],
) {
    let mut spaces = BTreeMap::<&str, Vec<String>>::new();
    for location in written {
        spaces.entry(&location.space).or_default().push(format!(
            "content/{}/{}/{}.typ",
            location.space, location.category, location.slug,
        ));
    }
    for (space, files) in spaces {
        crate::api::commit_to_space(
            pool,
            queue,
            space,
            files,
            format!("Write published post files in {space}"),
        )
        .await;
    }
}

async fn upgrade_records(
    pool: &sakka_db::Pool,
    project: &Path,
    report: &mut UpgradeFilesReport,
) -> anyhow::Result<()> {
    let content = project.join("content");
    if !tokio::task::spawn_blocking(move || content.is_dir()).await? {
        return Ok(());
    }
    let exported = sakka_db::post_exports::active_receipt(pool)
        .await?
        .map(|receipt| receipt.exported_post_ids)
        .unwrap_or_default();
    let mut after = String::new();
    loop {
        let records = post_documents::record_files(pool, &after).await?;
        if records.is_empty() {
            return Ok(());
        }
        for record in records {
            after = record.post_id.clone();
            match upgrade_record(pool, project, &exported, &record, report).await {
                Ok(()) => {}
                Err(error) if error.is_database_failure() => return Err(error.into()),
                Err(error) => {
                    let location = &record.location;
                    let reason = error.cause();
                    tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug, %reason, "Post file skipped");
                    report.skipped.push((location.clone(), reason));
                }
            }
        }
    }
}

async fn upgrade_record(
    pool: &sakka_db::Pool,
    project: &Path,
    exported: &BTreeSet<String>,
    record: &RecordFile,
    report: &mut UpgradeFilesReport,
) -> Result<(), DocumentError> {
    let location = &record.location;
    let read_project = project.to_owned();
    let read_location = location.clone();
    let observed = tokio::task::spawn_blocking(move || read_file(&read_project, &read_location))
        .await
        .map_err(anyhow::Error::from)
        .and_then(|result| result);
    let text = match observed {
        Ok(text) => text,
        Err(error) => {
            let reason = format!("{error:#}");
            tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug, %reason, "Post file skipped");
            report.skipped.push((location.clone(), reason));
            return Ok(());
        }
    };
    let file_hash = text.as_deref().map(post_documents::source_hash);
    if let Some(hash) = record.untouched_hash.as_deref()
        && file_hash.as_deref() == Some(hash)
        && post_documents::release_untouched_record(pool, &record.post_id, hash).await?
    {
        tracing::info!(space = %location.space, category = %location.category, slug = %location.slug, "Unused editor record removed; the post is read from its file again");
        report.released.push(location.clone());
        return Ok(());
    }
    if exported.contains(&record.post_id) || record.publishing {
        return Ok(());
    }
    let Some(live_hash) = record.live_hash.as_deref() else {
        return Ok(());
    };
    match (&text, file_hash.as_deref()) {
        (None, _) if record.live_is_legacy => return Ok(()),
        (Some(_), Some(hash)) if hash == live_hash => return Ok(()),
        (Some(text), Some(hash))
            if !post_documents::is_known_source(pool, &record.post_id, hash).await? =>
        {
            match post_documents::record_file_edit(pool, location, text, None).await? {
                FileEditOutcome::Recorded { .. } => {
                    tracing::info!(space = %location.space, category = %location.category, slug = %location.slug, "Post file edit recorded");
                    report.recorded.push(location.clone());
                }
                FileEditOutcome::Ignored(reason) => {
                    tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug, %reason, "Post file skipped");
                    report.skipped.push((location.clone(), reason));
                }
                FileEditOutcome::NoRecord
                | FileEditOutcome::Unchanged
                | FileEditOutcome::Removed { .. } => {}
            }
            return Ok(());
        }
        _ => {}
    }
    let Some(live_text) = post_documents::live_source_text(pool, &record.post_id).await? else {
        return Ok(());
    };
    let write_project = project.to_owned();
    let write_location = location.clone();
    let result = tokio::task::spawn_blocking(move || {
        write_file(
            &write_project,
            &write_location,
            &live_text,
            file_hash.as_deref(),
        )
    })
    .await
    .map_err(anyhow::Error::from)
    .and_then(|result| result);
    match result {
        Ok(()) => {
            tracing::info!(space = %location.space, category = %location.category, slug = %location.slug, "Post file written from its published copy");
            report.written.push(location.clone());
        }
        Err(error) => {
            let reason = format!("{error:#}");
            tracing::warn!(space = %location.space, category = %location.category, slug = %location.slug, %reason, "Post file skipped");
            report.skipped.push((location.clone(), reason));
        }
    }
    Ok(())
}

async fn list_unsupported(pool: &sakka_db::Pool, project: &Path, report: &mut UpgradeFilesReport) {
    let result: anyhow::Result<()> = async {
        let blogs: BTreeSet<String> = sakka_db::spaces::list(pool)
            .await?
            .into_iter()
            .filter(|space| space.space_type == "blog")
            .map(|space| space.slug)
            .collect();
        let content = project.join("content");
        let sources =
            tokio::task::spawn_blocking(move || sakka_db::posts::list_sources(&content)).await??;
        let mut conn = pool.acquire().await?;
        for (space, category, slug, path) in sources {
            if !blogs.contains(&space)
                || sakka_db::posts::managed_at_in(&mut conn, &space, &category, &slug)
                    .await?
                    .is_some()
            {
                continue;
            }
            if let Some(reason) =
                tokio::task::spawn_blocking(move || unsupported_reason(&path)).await?
            {
                let path = format!("content/{space}/{category}/{slug}.typ");
                tracing::warn!(path = %path, %reason, "Post file cannot be opened in the editor");
                report.unsupported.push((path, reason));
            }
        }
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::warn!(error = %error, "Post file check skipped");
    }
}

fn write_file(
    project: &Path,
    location: &PostLocation,
    text: &str,
    expected: Option<&str>,
) -> anyhow::Result<()> {
    let path = checked_path(project, location, true)?;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Post export parent is missing"))?;
    let mut temporary = tempfile::Builder::new()
        .prefix("_published-")
        .suffix(".tmp")
        .tempfile_in(parent)?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    let observed = read_file(project, location)?
        .as_deref()
        .map(post_documents::source_hash);
    anyhow::ensure!(
        observed.as_deref() == expected,
        "Post file changed while it was being written"
    );
    temporary.persist(&path).map_err(|error| error.error)?;
    Ok(())
}

fn unsupported_reason(path: &Path) -> Option<String> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    if let Err(error) = std::fs::File::open(path)
        .and_then(|file| file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes))
    {
        return Some(format!("Cannot read the file: {error}"));
    }
    let len = bytes.len();
    if len > 8 * 1024 * 1024 {
        return Some(post_documents::unsupported_source_reason(
            SourceError::Limit,
            len,
        ));
    }
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(_) => return Some("This post is not UTF-8 text".into()),
    };
    SourceEnvelope::parse(text)
        .err()
        .map(|error| post_documents::unsupported_source_reason(error, len))
}

#[cfg(test)]
mod tests;
