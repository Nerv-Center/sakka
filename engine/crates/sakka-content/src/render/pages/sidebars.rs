//! Composes published shared sidebars into theme-declared regions. Instances
//! belong to one content graph and cache its public feed index once per render
//! session. Draft overrides are explicit and used only by isolated previews or
//! the generation currently being published.

use super::*;
use crate::page_document::ManagedSnippet;
use crate::sidebar_document::{SectionAudience, SidebarSnapshot};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Default)]
pub struct SharedSidebars {
    snapshots: Vec<SidebarSnapshot>,
    targets: HashMap<(String, String), usize>,
    snippets: Vec<ManagedSnippet>,
    posts: OnceLock<Vec<ContentId>>,
    feeds: Vec<OnceLock<section_page::SidebarFeeds>>,
    pub preview: bool,
    run_scripts: bool,
}

#[derive(Clone, Copy)]
pub enum SidebarRoute<'a> {
    Page {
        slug: &'a str,
        /// The space the page belongs to, which can be private.
        space: Option<&'a str>,
    },
    Archive(&'a str),
    Article(&'a str),
}

impl SharedSidebars {
    pub fn snapshots(&self) -> &[SidebarSnapshot] {
        &self.snapshots
    }

    pub fn new(
        snapshots: Vec<SidebarSnapshot>,
        snippets: Vec<ManagedSnippet>,
        run_scripts: bool,
        preview: bool,
    ) -> Result<Self> {
        anyhow::ensure!(snapshots.len() <= 64, "Too many shared sidebars");
        let mut targets = HashMap::new();
        for (index, snapshot) in snapshots.iter().enumerate() {
            snapshot.draft.validate(&snapshot.slug)?;
            for target in &snapshot.draft.targets {
                anyhow::ensure!(
                    targets
                        .insert((target.kind().into(), target.slug().into()), index)
                        .is_none(),
                    "Multiple sidebars assigned to the same target"
                );
            }
        }
        Ok(Self {
            feeds: (0..snapshots.len()).map(|_| OnceLock::new()).collect(),
            snapshots,
            targets,
            snippets,
            posts: OnceLock::new(),
            preview,
            run_scripts,
        })
    }

    pub fn scripts(&self) -> Result<Vec<(String, String)>> {
        self.snapshots
            .iter()
            .map(|s| {
                Ok((
                    s.slug.clone(),
                    if self.run_scripts {
                        section_page::document_scripts(
                            &s.draft.document,
                            &self.snippets,
                            &s.slug,
                            &format!("sidebar-{}", s.slug),
                            &format!("sidebar-{}-section-", s.slug),
                        )?
                    } else {
                        String::new()
                    },
                ))
            })
            .collect()
    }

    pub(crate) fn themes(&self) -> impl Iterator<Item = &str> {
        self.snapshots
            .iter()
            .filter_map(|s| s.draft.document.theme.as_deref())
    }
}

pub(super) fn render(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    theme: &str,
    template: &str,
    ctx: &Context,
    route: SidebarRoute<'_>,
) -> Result<String> {
    let registry = &engine.shared_sidebars;
    let (kind, slug, audience) = match route {
        SidebarRoute::Page { slug, .. } => ("page", slug, SectionAudience::Pages),
        SidebarRoute::Archive(slug) => ("space", slug, SectionAudience::Pages),
        SidebarRoute::Article(slug) => ("space", slug, SectionAudience::Articles),
    };
    let Some(index) = registry.targets.get(&(kind.into(), slug.into())) else {
        return engine.render(theme, template, ctx);
    };
    anyhow::ensure!(
        engine.supports_sidebar(theme),
        "Theme '{theme}' does not support a shared sidebar"
    );
    let snapshot = &registry.snapshots[*index];
    let feeds = registry.feeds[*index].get_or_init(|| {
        let has_posts = snapshot
            .draft
            .document
            .all_sections()
            .expect("validated sidebar")
            .iter()
            .any(|s| {
                matches!(
                    s.props,
                    crate::page_document::PageSectionProps::Posts { .. }
                )
            });
        let posts = if has_posts {
            registry
                .posts
                .get_or_init(|| all_public_posts(graph))
                .as_slice()
        } else {
            &[]
        };
        section_page::prepare_sidebar_feeds(graph, &snapshot.draft.document, posts)
            .expect("validated sidebar")
    });
    let (content, css, scripts) = section_page::sidebar_fragment(
        engine,
        graph,
        snapshot,
        &registry.snippets,
        feeds,
        audience,
        match route {
            SidebarRoute::Page { space, .. } => space.and_then(|slug| graph.link_owner(slug)),
            SidebarRoute::Archive(space) | SidebarRoute::Article(space) => graph.owner_key(space),
        },
        registry.run_scripts,
        registry.preview,
    )?;
    let mut ctx = ctx.clone();
    ctx.insert("shared_sidebar", &content);
    ctx.insert("page_editor_preview", &registry.preview);
    ctx.insert("editor_preview", &registry.preview);
    let html = engine.render(theme, template, &ctx)?;
    let mut html = html.replacen(
        "</head>",
        &format!("<style>{}</style></head>", css.replace('<', "\\3c ")),
        1,
    );
    let end = html.rfind("</body>").unwrap_or(html.len());
    html.insert_str(end, &scripts);
    Ok(html)
}

#[cfg(test)]
mod tests;
