//! Shared-sidebar fragments use the ordinary section renderer and scoped assets.
//! Audience filtering happens before markup generation, including nested tabs.

use super::*;
use crate::page_document::PageSection;
use crate::sidebar_document::{SectionAudience, SidebarSnapshot};
use std::collections::{HashMap, HashSet};

/// Bounded feed selections shared unchanged by all routes in one render session.
#[derive(Debug, Default)]
pub(in crate::render::pages) struct SidebarFeeds {
    collections: HashMap<String, Vec<ContentId>>,
    public_urls: HashSet<String>,
}

pub(in crate::render::pages) fn prepare_sidebar_feeds(
    graph: &ContentGraph,
    document: &PageDocument,
    public: &[ContentId],
) -> Result<SidebarFeeds> {
    let (collections, _) =
        collections::prepare(graph, document, public, owner::Owner::Page("sidebar"))?;
    let public_urls = collections
        .values()
        .flatten()
        .map(|id| graph.url_path(*id, &graph.config().base_url))
        .collect();
    Ok(SidebarFeeds {
        collections,
        public_urls,
    })
}

fn filter(sections: &mut Vec<PageSection>, audience: SectionAudience) {
    sections.retain(|s| {
        s.show_on
            .is_none_or(|a| a == SectionAudience::All || a == audience)
    });
    for section in sections {
        match &mut section.props {
            PageSectionProps::Tabs { tabs, .. } => {
                for tab in tabs {
                    filter(&mut tab.sections, audience);
                }
            }
            PageSectionProps::Group { sections } => filter(sections, audience),
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::render::pages) fn sidebar_fragment(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    snapshot: &SidebarSnapshot,
    snippets: &[ManagedSnippet],
    feeds: &SidebarFeeds,
    audience: SectionAudience,
    owner_key: Option<&crate::navigation::ContentKey>,
    run_scripts: bool,
    preview: bool,
) -> Result<(String, String, String)> {
    let mut document = snapshot.draft.document.clone();
    filter(&mut document.sections, audience);
    let theme = document.theme.as_deref().expect("validated sidebar theme");
    let root = format!("sidebar-{}", snapshot.slug);
    let prefix = format!("{root}-section-");
    let spaces = build_spaces_list(graph);
    let mut collections = std::collections::HashMap::new();
    for section in document.all_sections()? {
        if matches!(
            section.props,
            PageSectionProps::Posts { .. } | PageSectionProps::FeaturedPosts { .. }
        ) {
            collections.insert(section.id.clone(), feeds.collections[&section.id].clone());
        }
    }
    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, "default");
    ctx.insert("page_editor_preview", &preview);
    ctx.insert("sidebar_article", &(audience == SectionAudience::Articles));
    ctx.insert(
        "space",
        &serde_json::json!({"name":snapshot.draft.title,"description":""}),
    );
    ctx.insert("card_specs", &build_card_specs(engine.themes_dir(), graph));
    ctx.insert("catalog", &build_card_catalog(engine.themes_dir(), theme));
    ctx.insert(
        "card_style_default",
        &theme_default_card_style(engine.themes_dir(), theme),
    );
    let mut css = include_str!("styles.css").to_string();
    if document.css_enabled {
        css.push_str(&scoped_css(&document.css, &root)?);
    }
    let mut scripts = String::new();
    if preview && run_scripts && document.script_enabled {
        append_script(
            &mut scripts,
            snippets,
            document.script.as_deref(),
            &root,
            true,
        )?;
    }
    let body = sections::Sections {
        engine,
        graph,
        themes_dir: engine.themes_dir(),
        theme,
        posts: &[],
        spaces: &spaces,
        public_urls: &feeds.public_urls,
        collections: &collections,
        ctx: &mut ctx,
        css: &mut css,
        scripts: &mut scripts,
        snippets,
        run_scripts,
        preview,
        page: 1,
        public_base: "",
        root_prefix: &prefix,
        owner_key,
    }
    .render(&document.sections, true)?;
    if !preview
        && run_scripts
        && !document_scripts(&document, snippets, &snapshot.slug, &root, &prefix)?.is_empty()
    {
        scripts = format!(
            "<script src=\"{}/static/sidebars/{}.js\" defer></script>",
            escape_attr(&graph.config().base_url),
            snapshot.slug
        );
    }
    Ok((
        format!("<div id=\"{root}\" class=\"shared-sidebar\">{body}</div>"),
        css,
        scripts,
    ))
}
