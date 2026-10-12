//! Builds public site output and exposes synchronous, asynchronous, and queued entrypoints.

mod assets;
mod enrichment;
mod markup;
mod og_images;
mod queue;
mod render;

pub use enrichment::{append_component_vars_pub, build_async, write_custom_snippets_pub};
pub(crate) use enrichment::resolve_structure_by_theme;
pub use queue::BuildQueue;
pub use render::build;

#[cfg(test)]
mod tests;

/// Standalone page data passed from the async build layer.
pub struct PageData {
    pub slug: String,
    pub title: String,
    pub mode: String,
    pub body: String,
    pub layout: String,
    pub in_nav: bool,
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

/// Outcome of a build beyond plain success/failure: right now, just which
/// themes (if any) were silently excluded and fell back to the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct BuildReport {
    pub theme_exclusions: Vec<ThemeExclusion>,
}
