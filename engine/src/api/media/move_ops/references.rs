//! Best-effort media reference batches use current authority and reversible writes.
//! Editor posts are rewritten through their record: the live copy is recorded as an edit and its file rewritten, and a draft that still names the file gets a new draft slot.
use super::BulkMoveEntry;
use crate::{
    api::{ApiError, auth::AuthUser},
    mutation_store::operation::Operation,
    serve::AppState,
};
use axum::http::HeaderMap;
use std::{
    collections::HashSet,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Write the new names into the posts that name the moved files. The files are
/// already moved, so only a refusal of the caller fails the request.
pub(super) async fn update(
    state: Arc<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    renames: Vec<BulkMoveEntry>,
) -> Result<(), ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "media-reference-admission",
        &state.project_dir.to_string_lossy(),
    )
    .await;
    match update_all(state, user, headers, renames).await {
        Err(error) if !crate::api::media::operations::is_refusal(&error) => {
            tracing::warn!(status = %error.status(), "Media moved but source references could not be updated");
            Ok(())
        }
        updated => updated,
    }
}

async fn update_all(
    state: Arc<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    renames: Vec<BulkMoveEntry>,
) -> Result<(), ApiError> {
    let draft_state = state.clone();
    let draft_user = user.clone();
    let draft_headers = headers.clone();
    let draft_renames: Vec<_> = renames
        .iter()
        .filter(|r| r.from != r.to)
        .map(|r| (r.from.clone(), r.to.clone()))
        .collect();
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let user = crate::api::web_host::SakkaWebHost::new(state.clone())
            .source_principal(user, &headers)
            .await?;
        crate::api::require_admin(&user)?;
        let writable = sakka_db::permissions::list_for_user(&state.pool, user.id)
            .await?
            .into_iter()
            .filter(|p| sakka_db::permissions::is_write_role(&p.role))
            .map(|p| p.space_slug)
            .collect();
        let mut tx = sakka_db::content_references::begin_write(&state.pool).await?;
        let locations = sakka_db::post_schedules::managed_locations(&mut **tx).await?;
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        rewrite_records(
            &mut tx,
            &operation,
            &state.project_dir,
            &user,
            &writable,
            &renames,
        )
        .await?;
        rewrite(
            &operation,
            state.project_dir.clone(),
            renames,
            writable,
            locations,
        )
        .await?;
        operation.finish(tx.commit().await).await
    })
    .await?;
    let actor = crate::api::post_documents::writer(&draft_state, &draft_user, &draft_headers)
        .map_err(|error| ApiError(error.status, error.message))?;
    let drafts = sakka_db::post_documents::rewrite_draft_media(
        &draft_state.pool,
        actor.actor(),
        &draft_renames,
    )
    .await
    .map_err(crate::api::posts::managed::record_write_error)?;
    for (location, error) in drafts.failed {
        let sakka_db::post_documents::PostLocation {
            space,
            category,
            slug,
        } = location;
        tracing::warn!(space, category, slug, %error, "media rename could not update a draft");
    }
    Ok(())
}

async fn rewrite_records(
    tx: &mut sakka_db::Transaction<'_>,
    operation: &Operation,
    project: &Path,
    user: &AuthUser,
    writable: &HashSet<String>,
    renames: &[BulkMoveEntry],
) -> Result<(), ApiError> {
    use sakka_db::post_documents::{
        FileEditOutcome, FileEditSource, live_sources_naming_in, record_file_edit_in,
    };
    let names: Vec<_> = renames.iter().map(|rename| rename.from.clone()).collect();
    let sources = live_sources_naming_in(tx, &names)
        .await
        .map_err(crate::api::posts::managed::record_write_error)?;
    for (location, raw) in sources {
        let sakka_db::post_documents::PostLocation {
            space,
            category,
            slug,
        } = &location;
        if !writable.contains(space) {
            continue;
        }
        let mut updated = raw;
        for rename in renames.iter().filter(|rename| rename.from != rename.to) {
            updated = updated.replace(
                &format!("\"{}\"", rename.from),
                &format!("\"{}\"", rename.to),
            );
        }
        let mut savepoint = sakka_db::savepoint(tx).await?;
        match record_file_edit_in(
            &mut savepoint,
            &location,
            &updated,
            Some(user.id).filter(|id| *id != 0),
            sakka_content::dates::now_seconds(),
            FileEditSource::Request,
        )
        .await
        {
            Ok(FileEditOutcome::Recorded { .. }) => {
                savepoint.commit().await?;
                operation
                    .write(
                        &project
                            .join("content")
                            .join(space)
                            .join(category)
                            .join(format!("{slug}.typ")),
                        updated.as_bytes(),
                    )
                    .await?;
            }
            Ok(
                FileEditOutcome::Unchanged
                | FileEditOutcome::NoRecord
                | FileEditOutcome::Removed { .. },
            ) => {
                savepoint.commit().await?;
            }
            Ok(FileEditOutcome::Ignored(reason)) => {
                savepoint.rollback().await?;
                tracing::warn!(
                    space,
                    category,
                    slug,
                    reason,
                    "media rename could not update an editor post"
                );
            }
            Err(error) => {
                savepoint.rollback().await?;
                if error.is_database_failure() {
                    return Err(crate::api::posts::managed::record_write_error(error));
                }
                tracing::warn!(space, category, slug, %error, "media rename could not update an editor post");
            }
        }
    }
    Ok(())
}

async fn rewrite(
    operation: &Operation,
    project: PathBuf,
    renames: Vec<BulkMoveEntry>,
    writable: HashSet<String>,
    locations: Vec<sakka_db::post_documents::PostLocation>,
) -> Result<(), ApiError> {
    if writable.is_empty() {
        return Ok(());
    }
    operation
        .change(move |journal| {
            let project = project.canonicalize()?;
            let root = project.join("content");
            if crate::project_lock::ordinary(&root)?.is_none() {
                return Ok(());
            }
            let managed = crate::source_paths::ManagedPostPaths::new(&project, &locations);
            let pairs: Vec<_> = renames
                .into_iter()
                .filter(|r| r.from != r.to)
                .map(|r| (format!("\"{}\"", r.from), format!("\"{}\"", r.to)))
                .collect();
            if pairs.is_empty() {
                return Ok(());
            }
            for entry in walkdir::WalkDir::new(&root)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| {
                    crate::project_lock::ordinary(entry.path()).is_ok_and(|meta| meta.is_some())
                })
                .filter_map(Result::ok)
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path();
                let permitted = path
                    .strip_prefix(&root)
                    .ok()
                    .and_then(|r| r.components().next())
                    .and_then(|c| c.as_os_str().to_str())
                    .is_some_and(|space| writable.contains(space));
                if !permitted || managed.contains_path(path) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy();
                let limit = if matches!(name.as_ref(), "_space.toml" | "_category.toml") {
                    1024 * 1024
                } else if path.extension().is_some_and(|ext| ext == "typ") {
                    8 * 1024 * 1024
                } else {
                    continue;
                };
                let Ok(file) = std::fs::File::open(path) else {
                    continue;
                };
                if managed.contains_file(&file) {
                    continue;
                }
                let mut raw = String::new();
                if file.take(limit + 1).read_to_string(&mut raw).is_err()
                    || raw.len() as u64 > limit
                {
                    continue;
                }
                let mut updated = raw.clone();
                for (from, to) in &pairs {
                    if updated.contains(from) {
                        updated = updated.replace(from, to);
                    }
                }
                if updated != raw {
                    journal.write(path.strip_prefix(&project)?, updated.as_bytes())?;
                }
            }
            Ok(())
        })
        .await
}

#[cfg(test)]
pub(super) fn update_media_references(
    project: &std::path::Path,
    from: &str,
    to: &str,
    writable: &HashSet<String>,
) {
    bulk_update_media_references(
        project,
        &[BulkMoveEntry {
            from: from.into(),
            to: to.into(),
        }],
        writable,
    );
}

#[cfg(test)]
pub(super) fn bulk_update_media_references(
    project: &std::path::Path,
    renames: &[BulkMoveEntry],
    writable: &HashSet<String>,
) {
    let (project, renames, writable) = (project.to_owned(), renames.to_vec(), writable.clone());
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(async move {
            let pool = sakka_db::test_support::pool().await;
            let work_pool = pool.clone();
            crate::mutation_store::operation::run(
                project.clone(),
                pool.clone(),
                move |operation| async move {
                    let mut tx = sakka_db::content_references::begin_write(&work_pool).await?;
                    operation
                        .enlist(
                            sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?,
                        )
                        .await?;
                    rewrite(&operation, project, renames, writable, vec![]).await?;
                    operation.finish(tx.commit().await).await
                },
            )
            .await
            .unwrap();
            sakka_db::test_support::cleanup(pool).await;
        });
}
