//! Builds public site output through synchronous CLI and queued server entrypoints.

mod assets;
#[cfg(feature = "serve")]
mod enrichment;
mod markup;
mod og_images;
#[cfg(feature = "serve")]
mod queue;
#[cfg(feature = "serve")]
mod jobs;
#[cfg(feature = "serve")]
mod publications;
mod render;
mod pipeline;

#[cfg(feature = "serve")]
pub use queue::BuildQueue;
#[cfg(feature = "serve")]
pub use jobs::BuildOperation;
#[cfg(all(test, feature = "serve"))]
pub use jobs::BuildStatus;
pub use pipeline::build;

#[cfg(all(test, feature = "serve"))]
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

/// Outcome of a build beyond plain success/failure: right now, just which
/// themes (if any) were silently excluded and fell back to the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct BuildReport {
    pub theme_exclusions: Vec<ThemeExclusion>,
}
