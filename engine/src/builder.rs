//! Builds public site output through synchronous CLI and queued server entrypoints.

mod assets;
mod cli_build;
pub(crate) use cli_build::build as build_cli;
#[cfg(feature = "serve")]
mod enrichment;
mod hooks;
#[cfg(feature = "serve")]
mod jobs;
mod markup;
mod og_images;
mod pipeline;
#[cfg(feature = "serve")]
pub(crate) mod publications;
#[cfg(feature = "serve")]
mod queue;
#[cfg(feature = "serve")]
mod rebuild_on_change;
mod render;

use sakka_content::navigation::private_links;

/// The theme every site starts from, which the others can inherit, by the name
/// of its folder.
pub(crate) const BASE_THEME: &str = "vanilla-base";

#[cfg(feature = "serve")]
pub use jobs::BuildOperation;
#[cfg(all(test, feature = "serve"))]
pub use jobs::BuildStatus;
#[cfg(all(test, feature = "serve"))]
pub use pipeline::build;
#[cfg(feature = "serve")]
pub use queue::BuildQueue;
#[cfg(feature = "serve")]
pub(crate) use rebuild_on_change::{RebuildOnChange, build_if_changed_since, change_counters};

#[cfg(test)]
mod test_config;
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
    /// Addresses of left-out content that published menus, buttons or links
    /// pointed at; those links were dropped from the site.
    pub links_to_left_out: Vec<String>,
    /// Links in public menus, pages, Portals and sidebars that were left out
    /// of the site because they lead into a private space, and lists there
    /// whose posts were left out because they are in one.
    pub links_to_private_spaces: Vec<private_links::PrivateSpaceLink>,
}

impl BuildReport {
    /// One line for the log naming what the build left out: the count and
    /// the first addresses, how many linked addresses were removed from menus
    /// and pages. `None` when the build left nothing out. The full lists are
    /// in the report.
    pub fn left_out_summary(&self) -> Option<String> {
        const NAMED: usize = 3;
        let addresses = |count: usize| if count == 1 { "address" } else { "addresses" };
        let mut parts = Vec::new();
        let count = self.invalid_addresses.len();
        if count > 0 {
            let possessive = if count == 1 { "its" } else { "their" };
            let named: Vec<&str> = self
                .invalid_addresses
                .iter()
                .take(NAMED)
                .map(|left_out| left_out.address.as_str())
                .collect();
            let mut part = format!(
                "{count} {} left out of the site because {possessive} slug breaks the identifier rule: {}",
                addresses(count),
                named.join(", ")
            );
            if count > NAMED {
                part.push_str(&format!(" (and {} more)", count - NAMED));
            }
            parts.push(part);
        }
        let links = self.links_to_left_out.len();
        if links > 0 {
            parts.push(format!(
                "{links} linked {} removed from menus and pages",
                addresses(links)
            ));
        }
        (!parts.is_empty()).then(|| parts.join("; "))
    }

    /// One line for the log naming the links and post lists that lead into a
    /// private space: the count, and the first ones with their documents. A
    /// list that also picks public posts stays on the site with those.
    pub fn private_links_summary(&self) -> Option<String> {
        let count = self.links_to_private_spaces.len();
        let (subject, action) = match count {
            0 => return None,
            1 => (
                "link or post list leads into a private space; that part is",
                "Remove it or make the space public.",
            ),
            _ => (
                "links or post lists lead into private spaces; those parts are",
                "Remove them or make the spaces public.",
            ),
        };
        Some(format!(
            "{count} {subject} not on the site: {}. {action}",
            private_links::named(&self.links_to_private_spaces)
        ))
    }

    /// The lines a server or a command line build prints about content and
    /// links that are not on the site.
    pub fn summaries(&self) -> impl Iterator<Item = String> {
        self.left_out_summary()
            .into_iter()
            .chain(self.private_links_summary())
    }
}

/// The shared sidebars of one render, from their published (or overriding)
/// snapshots. [`SharedSidebars::new`] checks each sidebar's document again,
/// CSS included, so it runs on the blocking pool. `permit` is the preview slot
/// to keep while validation runs, even if the request is cancelled. `preview`
/// alone decides how the sidebars render.
///
/// [`SharedSidebars::new`]: sakka_content::render::pages::SharedSidebars::new
#[cfg(feature = "serve")]
pub(crate) async fn shared_sidebars(
    snapshots: Vec<sakka_content::sidebar_document::SidebarSnapshot>,
    snippets: Vec<sakka_content::page_document::ManagedSnippet>,
    run_scripts: bool,
    preview: bool,
    permit: Option<std::sync::Arc<crate::serve::PreviewPermit>>,
) -> anyhow::Result<sakka_content::render::pages::SharedSidebars> {
    crate::blocking::run(move || {
        let _permit = permit;
        sakka_content::render::pages::SharedSidebars::new(snapshots, snippets, run_scripts, preview)
    })
    .await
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
