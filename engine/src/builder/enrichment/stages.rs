//! Source admission between server stages. The dedicated worker joins all
//! compiler jobs before it enters recovery and checks the captured inputs.
use crate::builder::{
    enrichment::themes::ThemeInputs,
    hooks::run_hooks,
    pipeline,
    publications::mutation_error,
    render::{CardInputs, compilation},
};
use crate::media_read::DbMediaRows;
use crate::publication::{BuildGeneration, PreparedGeneration};
use anyhow::Result;
use std::path::{Path, PathBuf};

pub(super) fn resume_render(
    rows: &DbMediaRows,
    project: &Path,
    capture: sakka_db::build_revision::Capture,
    policy: sakka_db::build_revision::Policy,
    mut themes: ThemeInputs,
    compiled: Option<&compilation::Compiled>,
    metadata: Option<&compilation::PageMetadata>,
) -> Result<crate::mutation_store::ReadGate> {
    if let Some(result) = compiled {
        themes.retain_space_cards(&result.graph);
        if let Some(pages) = metadata {
            themes.include_structures(result.graph.unique_themes(), &pages.themes);
        }
    }
    #[cfg(test)]
    rows.handle
        .block_on(crate::api::auth::credential_race_tests::pause(
            "build-before-theme-recheck",
            &project.to_string_lossy(),
        ));
    let guard = rows
        .handle
        .block_on(crate::mutation_store::recovery::read(project, &rows.pool))
        .map_err(mutation_error)?;
    // The input-keyed cache remains usable even if this generation is stale.
    if let Some(result) = compiled {
        compilation::save(&result.cache, project);
    }
    // A writer may have already corrected the source that failed compilation.
    // Failed attempts need only the revision check and never render pages.
    let policy_capture = if compiled.is_some() {
        capture
    } else {
        capture.strict()
    };
    rows.handle
        .block_on(sakka_db::build_revision::check_capture(
            &rows.pool,
            policy_capture,
        ))?;
    if compiled.is_some() && !themes.unchanged(&project.join("themes"))? {
        let changed = anyhow::Error::new(sakka_db::build_revision::PublicInputChanged);
        // Only a final attempt with real work may schedule another round.
        // Do not turn a page validation error into a background retry.
        if metadata.is_some() && matches!(policy, sakka_db::build_revision::Policy::AllowAdditions)
        {
            return Err(changed.context(crate::builder::queue::ThemeFollowUp));
        }
        return Err(changed);
    }
    Ok(guard)
}

/// Keep the generation on the drawing thread even when the caller goes away.
/// All card workers and the card store finish before any new source admission.
pub(super) async fn draw_cards(
    project: PathBuf,
    generation: BuildGeneration,
    cards: CardInputs,
    rows: DbMediaRows,
) -> Result<BuildGeneration> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("sakka-build-cards".into())
        .spawn(move || {
            #[cfg(test)]
            rows.handle
                .block_on(crate::api::auth::credential_race_tests::pause(
                    "build-cards",
                    &project.to_string_lossy(),
                ));
            let result = cards.draw(&project, generation.path(), &rows);
            let _ = tx.send(result.map(|()| generation));
        })
        .map_err(|e| anyhow::anyhow!("Failed to spawn card thread: {e}"))?;
    rx.await
        .map_err(|_| anyhow::anyhow!("Card thread panicked"))?
}

pub(super) async fn prepare_generation(
    project: PathBuf,
    generation: BuildGeneration,
    pool: &sakka_db::Pool,
    hooks: Vec<String>,
    base_url: String,
    compress: bool,
) -> Result<(PathBuf, PreparedGeneration)> {
    // Hooks may see newer committed files than the rendered pages. Recover
    // interrupted edits first, and protect the whole sequence of commands.
    let guard = if hooks.is_empty() {
        None
    } else {
        Some(
            crate::mutation_store::recovery::read(&project, pool)
                .await
                .map_err(mutation_error)?,
        )
    };
    tokio::task::spawn_blocking(move || {
        if let Some(_guard) = guard {
            run_hooks(&hooks, "post_build", &project, generation.path())?;
        }
        pipeline::prepare_output(
            #[cfg(test)]
            Some(&project),
            generation.path(),
            &base_url,
            compress,
        )?;
        Ok((project, generation.prepare_publication()?))
    })
    .await?
}
