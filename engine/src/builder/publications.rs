//! Reconciles durable publication requests under the existing output writer.
//! Drafts become public only after generation activation; interrupted builds do
//! not alter published snapshots, and pending requests survive process restarts.

use crate::builder::{BuildReport, enrichment::build_in_generation};
use crate::publication::BuildGeneration;
use anyhow::Result;
use sakka_db::publications;
use std::path::PathBuf;
mod exports;
pub(super) mod owned_exports;
pub(super) mod post_exports;

pub(super) async fn reconcile(
    pool: &sakka_db::Pool,
    generation: &BuildGeneration,
    project: &std::path::Path,
) -> Result<()> {
    let probe = generation.activation_probe();
    let active = tokio::task::spawn_blocking(move || probe.active_id()).await??;
    if let Some(active) = active.as_deref() {
        post_exports::finalize(pool, active, project).await?;
        owned_exports::finalize(pool, active, project).await?;
    }
    for op in publications::building(pool).await? {
        if op.generation.is_some() && op.generation == active {
            exports::finalize(pool, &op, project).await?;
            publications::succeed(pool, &op.id).await?;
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
) -> Result<BuildReport> {
    let writer = generation.keep_writer();
    let activation_probe = generation.activation_probe();
    let generation_id = generation.id().to_owned();
    reconcile(&pool, &generation, &project).await?;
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
                    publications::terminal(&pool, &op.as_ref().unwrap().id, "failed", "The requested document is unavailable. Check the document and publish again.").await?;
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
        build_in_generation(project, generation, false, build_pool, input).await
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
                exports::finalize(&pool, op, &export_project).await?;
                publications::succeed(&pool, &op.id).await?;
            }
            Err(error) => {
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
