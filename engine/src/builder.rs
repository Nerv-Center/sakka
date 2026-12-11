//! Builds public site output through synchronous CLI and queued server entrypoints.

mod assets;
mod cli_build;
pub(crate) use cli_build::build as build_cli;
#[cfg(feature = "serve")]
mod enrichment;
#[cfg(feature = "serve")]
mod jobs;
mod markup;
mod og_images;
mod pipeline;
#[cfg(feature = "serve")]
pub(crate) mod publications;
#[cfg(feature = "serve")]
mod queue;
mod render;

/// The theme every site starts from, which the others can inherit, by the name
/// of its folder.
pub(crate) const BASE_THEME: &str = "vanilla-base";

#[cfg(feature = "serve")]
pub use jobs::BuildOperation;
#[cfg(all(test, feature = "serve"))]
pub use jobs::BuildStatus;
#[cfg(test)]
pub use pipeline::build;
#[cfg(feature = "serve")]
pub use queue::BuildQueue;

#[cfg(test)]
#[cfg(feature = "serve")]
mod tests;

/// Standalone page data passed from the async build layer.
pub struct PageData {
    pub slug: String,
    pub title: String,
    pub mode: String,
    pub body: String,
    pub layout: String,
    pub in_nav: bool,
    pub snippets: std::sync::Arc<Vec<sakka_content::page_document::ManagedSnippet>>,
}

/// One theme (or per-scope theme assignment) that couldn't be used as
/// configured and fell back to the site default — surfaced through the
/// build result so a caller doesn't need to tail server logs to notice.
/// `theme` is the name/slug that couldn't be used; `reason` is a one-line
/// human-readable cause (the underlying Tera error, or which scope's
/// assignment was dangling).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct ThemeExclusion {
    pub theme: String,
    pub reason: String,
}

/// Outcome of a build beyond plain success/failure: which themes (if any)
/// were silently excluded and fell back to the default, which posts the
/// build hid because their `publish_at` is not a time, and which spaces,
/// categories and posts it left out because their slug breaks the
/// identifier rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct BuildReport {
    pub theme_exclusions: Vec<ThemeExclusion>,
    pub invalid_publish_times: Vec<sakka_content::content::publish_at::InvalidPublishAt>,
    pub invalid_addresses: Vec<sakka_content::identifier::InvalidAddress>,
}

/// Build one theme's editor assets outside the public output generation.
/// The preview token owns the destination and removes it when it expires.
#[cfg(feature = "serve")]
pub(crate) async fn build_preview_theme_assets(
    project_dir: &std::path::Path,
    pool: &sakka_db::Pool,
    theme: &str,
    output_dir: &std::path::Path,
    sources_lease: std::sync::Arc<crate::mutation_store::ReadGate>,
) -> anyhow::Result<()> {
    let default_theme = crate::site_themes::default_theme(pool, project_dir).await?;
    let themes_dir = project_dir.join("themes");
    let theme_name = theme.to_owned();
    let output = output_dir.to_owned();
    let sources = themes_dir.clone();
    let default = default_theme.clone();
    let capture = sources_lease.clone();
    tokio::task::spawn_blocking(move || {
        let _sources = capture;
        assets::copy_theme_static_assets(&sources, &output, &default, &[&theme_name])
    })
    .await??;
    enrichment::append_component_vars(output_dir, &themes_dir, pool, &default_theme).await?;
    let config = crate::site_config::load(project_dir).await?;
    let (css, _) =
        enrichment::resolve_custom_snippets(pool, config.security.allow_custom_js).await?;
    if !css.is_empty() {
        enrichment::append_custom_css(output_dir, &css).await?;
    }
    Ok(())
}
