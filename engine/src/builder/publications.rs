//! Reconciles durable publication requests under the existing output writer.
//! Drafts become public only after generation activation; interrupted builds do
//! not alter published snapshots, and pending requests survive process restarts.

use crate::builder::{BuildReport, enrichment::build_in_generation};
use crate::publication::BuildGeneration;
use anyhow::Result;
use sakka_db::publications;
use std::path::PathBuf;
pub(super) mod commits;
mod exports;
pub(crate) mod file_edits;
pub(super) mod owned_exports;
pub(crate) mod post_exports;

pub(in crate::builder) fn mutation_error(error: crate::api::ApiError) -> anyhow::Error {
    anyhow::anyhow!("Source coordination failed (HTTP {})", error.status())
}

pub(in crate::builder) async fn coordinate<T, W, F>(
    project: PathBuf,
    pool: sakka_db::Pool,
    gate: crate::mutation_store::WriteGate,
    work: W,
) -> Result<T>
where
    T: Send + 'static,
    W: FnOnce(crate::mutation_store::operation::Operation) -> F + Send + 'static,
    F: std::future::Future<Output = Result<T>> + Send + 'static,
{
    crate::mutation_store::operation::run_prepared(
        project,
        pool,
        gate,
        move |operation| async move { Ok(work(operation).await) },
    )
    .await
    .map_err(mutation_error)?
}

pub(super) async fn reconcile(
    pool: &sakka_db::Pool,
    generation: &BuildGeneration,
    project: &std::path::Path,
    succeeded: &mut Vec<publications::SucceededPost>,
) -> Result<()> {
    let probe = generation.activation_probe();
    let active = tokio::task::spawn_blocking(move || probe.active_id()).await??;
    let gate = crate::mutation_store::recovery::acquire(project, pool)
        .await
        .map_err(mutation_error)?;
    let operations = publications::building(pool).await?;
    let pending = operations.clone();
    let source_project = project.to_owned();
    let source_pool = pool.clone();
    let source_active = active.clone();
    coordinate(
        project.to_owned(),
        pool.clone(),
        gate,
        move |operation| async move {
            let (post, owned) = if let Some(active) = source_active.as_deref() {
                (
                    post_exports::recovery_plan(&source_pool, active, &source_project).await?,
                    sakka_db::space_exports::get(&source_pool, active).await?,
                )
            } else {
                (None, None)
            };
            // Recovery has no content graph; the left-out keys come from the
            // stored references, as a build derives them. Read before the
            // write transaction takes the connection.
            let left_out = if owned.is_some() {
                sakka_content::navigation::identity::left_out(
                    &sakka_db::space_exports::references(&source_pool).await?,
                )
                .into_keys()
                .collect()
            } else {
                Default::default()
            };
            let mut portals = Vec::new();
            for op in &pending {
                if op.generation.is_some()
                    && op.generation == source_active
                    && let Some(plan) = exports::plan(&source_pool, op, &source_project).await?
                {
                    portals.push(plan);
                }
            }
            let mut tx = sakka_db::content_references::begin_write(&source_pool).await?;
            operation
                .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
                .await
                .map_err(mutation_error)?;
            if let Some(post) = post {
                post_exports::apply_plan(&operation, &source_project, post).await?;
                sakka_db::post_exports::finish_in(
                    &mut tx,
                    source_active
                        .as_deref()
                        .expect("a recovery plan exists only for an active export"),
                )
                .await?;
            }
            if let Some(owned) = owned {
                let kept =
                    owned_exports::apply_snapshot(&operation, &source_project, owned, left_out)
                        .await?;
                if !kept.is_empty() {
                    tracing::warn!(
                        "{} export file(s) kept at their previous version because they link to content left out of the site: {}",
                        kept.len(),
                        kept.join(", ")
                    );
                }
            }
            for (path, bytes) in portals {
                operation
                    .write(&path, &bytes)
                    .await
                    .map_err(mutation_error)?;
            }
            operation
                .finish(tx.commit().await)
                .await
                .map_err(mutation_error)
        },
    )
    .await?;
    for op in operations {
        if op.generation.is_some() && op.generation == active {
            if let Some(post) = publications::succeed(pool, &op.id).await? {
                succeeded.push(post);
            }
        } else {
            publications::terminal(
                pool,
                &op.id,
                "interrupted",
                "Publication was interrupted before activation. Publish again.",
            )
            .await?;
        }
    }
    let unfinished = sakka_db::post_exports::unfinished_generations(pool).await?;
    for id in unfinished {
        if active.as_deref() != Some(id.as_str()) {
            sakka_db::post_exports::abandon(pool, &id).await?;
        }
    }
    let post_active = match active.as_deref() {
        Some(id) if sakka_db::post_exports::get(pool, id).await?.is_some() => Some(id),
        _ => None,
    };
    // A CLI generation deliberately has no export receipt. Retain the last
    // finalized source-mirror receipt so the next server build can clean it up.
    if let Some(id) = post_active {
        sakka_db::post_exports::retain_active(pool, Some(id)).await?;
    }
    sakka_db::space_exports::retain_active(pool, None).await?;
    Ok(())
}

pub(super) async fn build(
    project: PathBuf,
    generation: BuildGeneration,
    pool: sakka_db::Pool,
    local_media_backends: Option<std::collections::HashSet<String>>,
    succeeded: &mut Vec<publications::SucceededPost>,
    last_attempt: bool,
) -> Result<BuildReport> {
    let writer = generation.keep_writer();
    let activation_probe = generation.activation_probe();
    let generation_id = generation.id().to_owned();
    reconcile(&pool, &generation, &project, succeeded).await?;
    file_edits::record_changed_files(&pool, &project).await?;
    let op = match publications::next_queued_id(&pool).await? {
        Some(id) => publications::get(&pool, &id).await?,
        None => None,
    };
    if let Some(op) = &op {
        publications::start(&pool, &op.id, generation.id()).await?;
    }
    let input = op.as_ref().map(|op| publications::input(&pool, op));
    let input = match input {
        Some(input) => {
            match input.await {
                Ok(input) => Some(input),
                Err(error) => {
                    publications::terminal(&pool, &op.as_ref().expect("input exists only for an operation").id, "failed", "The requested document is unavailable. Check the document and publish again.").await?;
                    return Err(error);
                }
            }
        }
        None => None,
    };
    let build_pool = pool.clone();
    let export_project = project.clone();
    // The owner survives requester cancellation and a renderer panic. Retain
    // the writer until the database agrees with the activated filesystem.
    let result = tokio::spawn(async move {
        build_in_generation(
            project,
            generation,
            false,
            build_pool,
            local_media_backends,
            input,
        )
        .await
    })
    .await
    .unwrap_or_else(|error| Err(anyhow::anyhow!("Build worker failed: {error}")));
    if result
        .as_ref()
        .is_err_and(|error| error.is::<crate::builder::enrichment::ActivatedBuildError>())
    {
        // Activation already happened. Keep the operation and receipt intact
        // for reconciliation instead of falsely reporting a failed publication.
        return result;
    }
    if result.is_err()
        && !abandon_failed_generation(&pool, &activation_probe, &generation_id).await?
    {
        return result.map_err(|error| {
            anyhow::Error::new(crate::builder::enrichment::ActivatedBuildError::new(error))
        });
    }
    if let Some(op) = &op {
        match &result {
            Ok(_) => {
                // An export failure after activation stays recoverable. Do not
                // report a failed build or promote a newer, unsaved revision.
                let gate = crate::mutation_store::recovery::acquire(&export_project, &pool)
                    .await
                    .map_err(mutation_error)?;
                let (export_pool, project, export_op) =
                    (pool.clone(), export_project.clone(), op.clone());
                coordinate(
                    project.clone(),
                    pool.clone(),
                    gate,
                    move |operation| async move {
                        let portal = exports::plan(&export_pool, &export_op, &project).await?;
                        let mut tx =
                            sakka_db::content_references::begin_write(&export_pool).await?;
                        operation
                            .enlist(
                                sakka_db::filesystem_mutations::record(&mut tx, operation.id())
                                    .await?,
                            )
                            .await
                            .map_err(mutation_error)?;
                        if let Some((path, bytes)) = portal {
                            operation
                                .write(&path, &bytes)
                                .await
                                .map_err(mutation_error)?;
                        }
                        operation
                            .finish(tx.commit().await)
                            .await
                            .map_err(mutation_error)
                    },
                )
                .await?;
                if let Some(post) = publications::succeed(&pool, &op.id).await? {
                    succeeded.push(post);
                }
            }
            Err(error) => {
                if sakka_db::build_revision::public_input_changed(error) && !last_attempt {
                    publications::requeue(&pool, &op.id).await?;
                } else {
                    tracing::error!(operation = %op.id, "Publication build failed: {error:#}");
                    publications::terminal(
                        &pool,
                        &op.id,
                        "failed",
                        "Site build failed before activation. Check the server logs and publish again.",
                    )
                    .await?;
                }
            }
        }
    }
    if result.is_ok() {
        sakka_db::post_exports::retain_active(&pool, Some(&generation_id)).await?;
        sakka_db::space_exports::retain_active(&pool, None).await?;
    }
    drop(writer);
    result
}

async fn abandon_failed_generation(
    pool: &sakka_db::Pool,
    probe: &crate::publication::ActivationProbe,
    id: &str,
) -> Result<bool> {
    let probe = probe.clone();
    if tokio::task::spawn_blocking(move || probe.active_id())
        .await??
        .as_deref()
        == Some(id)
    {
        return Ok(false);
    }
    sakka_db::post_exports::abandon(pool, id).await?;
    Ok(true)
}
#[cfg(test)]
mod tests;
