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
use tokio::runtime::Handle;

pub(super) fn resume_render(
    handle: &Handle,
    project: &Path,
    pool: &sakka_db::Pool,
    capture: sakka_db::build_revision::Capture,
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
    let guard = handle
        .block_on(crate::mutation_store::recovery::read(project, pool))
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
    handle.block_on(sakka_db::build_revision::check_capture(
        pool,
        policy_capture,
    ))?;
    if compiled.is_some() && !themes.unchanged(&project.join("themes"))? {
        return Err(sakka_db::build_revision::PublicInputChanged.into());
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
