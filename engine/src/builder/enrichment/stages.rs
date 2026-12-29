//! Source admission between server stages. The dedicated worker joins all
//! compiler jobs before it enters recovery and checks the captured inputs.
use crate::builder::{
    enrichment::themes::ThemeInputs, publications::mutation_error, render::compilation,
};
use crate::cache::BuildCache;
use anyhow::Result;
use std::path::Path;
use tokio::runtime::Handle;

pub(super) fn resume_render(
    handle: &Handle,
    project: &Path,
    pool: &sakka_db::Pool,
    revision: i64,
    themes: &ThemeInputs,
    cache: Option<&BuildCache>,
) -> Result<crate::mutation_store::ReadGate> {
    let guard = handle
        .block_on(crate::mutation_store::recovery::read(project, pool))
        .map_err(mutation_error)?;
    // The input-keyed cache remains usable even if this generation is stale.
    if let Some(cache) = cache {
        compilation::save(cache, project);
    }
    // A writer may have already corrected the source that failed compilation.
    // Failed attempts need only the revision check and never render pages.
    if handle.block_on(sakka_db::build_revision::read(pool))? != revision
        || (cache.is_some() && !themes.unchanged(&project.join("themes"))?)
    {
        return Err(sakka_db::build_revision::PublicInputChanged.into());
    }
    Ok(guard)
}
