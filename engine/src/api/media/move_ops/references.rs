//! Best-effort media reference batches use current authority and reversible writes.
//! Managed source mirrors remain immutable; only legacy sources are rewritten.
use super::BulkMoveEntry;
use crate::{
    api::{ApiError, auth::AuthUser},
    mutation_store::operation::Operation,
    serve::AppState,
};
use axum::http::HeaderMap;
use std::{collections::HashSet, io::Read, path::PathBuf, sync::Arc};

pub(super) async fn update(
    state: Arc<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    renames: Vec<BulkMoveEntry>,
) -> Result<(), ApiError> {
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
        let locations = sakka_db::post_schedules::managed_locations(&mut *tx).await?;
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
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
    .await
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
