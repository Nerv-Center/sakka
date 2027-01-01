//! Section-page rendering shared by publication and isolated editor previews.
//! Theme templates own the chrome; document validation precedes rendering.
use super::*;
use crate::page_document::{
    ManagedSnippet, PageDocument, PageSection, PageSectionProps, SnippetPlacement, scoped_css,
};
use anyhow::bail;
mod catalog;
mod collections;
mod fragment;
mod links;
mod owner;
mod pagination;
mod sections;
pub(super) use fragment::{SidebarFeeds, prepare_sidebar_feeds, sidebar_fragment};
pub use pagination::section_page_count;

/// Public post choices available to a space's Portal, including its own
/// unlisted articles only when those articles are individually public.
pub fn portal_collection_posts(graph: &ContentGraph, space: SpaceId) -> Vec<ContentId> {
    collections::public_posts(graph, owner::Owner::SpacePortal(space))
}

/// Public post choices available to the home Portal: the site-wide public
/// pool, without the posts of unlisted spaces.
pub fn home_collection_posts(graph: &ContentGraph) -> Vec<ContentId> {
    collections::public_posts(graph, owner::Owner::Home)
}

/// Distinct authored credits per space from the same public pool used by feeds.
pub fn collection_bylines(graph: &ContentGraph) -> Vec<(String, String)> {
    all_public_posts(graph)
        .into_iter()
        .filter_map(|id| {
            let byline = graph
                .content(id)
                .frontmatter
                .byline
                .as_ref()
                .filter(|value| !value.is_empty())?;
            Some((
                graph.parent_space_of_content(id).1.slug.clone(),
                byline.clone(),
            ))
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Render one validated document using the same theme and feed partials as the site.
/// `run_scripts` is false for ordinary editor previews, regardless of permission.
pub fn render_section_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    title: &str,
    slug: &str,
    document: &PageDocument,
    snippets: &[ManagedSnippet],
    run_scripts: bool,
    preview: bool,
) -> Result<String> {
    render_section_page_number(
        engine,
        graph,
        themes_dir,
        title,
        slug,
        document,
        snippets,
        run_scripts,
        preview,
        1,
    )
}

/// Render a static archive page. Page numbers are one-based and bounded by the collection.
pub fn render_section_page_number(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    themes_dir: &Path,
    title: &str,
    slug: &str,
    document: &PageDocument,
    snippets: &[ManagedSnippet],
    run_scripts: bool,
    preview: bool,
    page: usize,
) -> Result<String> {
    SectionPageRenderer::new(
        engine,
        graph,
        themes_dir,
        title,
        slug,
        document,
        snippets,
        run_scripts,
        preview,
    )?
    .render(page)
}

/// Prepared public collections reused across every static page of one document.
/// Preparation validates the document and never renders article bodies.
pub struct SectionPageRenderer<'a> {
    engine: &'a TemplateEngine,
    graph: &'a ContentGraph,
    themes_dir: &'a Path,
    title: &'a str,
    slug: &'a str,
    owner: owner::Owner<'a>,
    document: &'a PageDocument,
    snippets: &'a [ManagedSnippet],
    run_scripts: bool,
    preview: bool,
    posts: Vec<ContentId>,
    spaces: Vec<SpaceView>,
    public_urls: std::collections::HashSet<String>,
    collections: std::collections::HashMap<String, Vec<ContentId>>,
    page_count: usize,
}

impl<'a> SectionPageRenderer<'a> {
    /// Validate once and select all public feeds for this document.
    pub fn new(
        engine: &'a TemplateEngine,
        graph: &'a ContentGraph,
        themes_dir: &'a Path,
        title: &'a str,
        slug: &'a str,
        document: &'a PageDocument,
        snippets: &'a [ManagedSnippet],
        run_scripts: bool,
        preview: bool,
    ) -> Result<Self> {
        Self::owned(
            engine,
            graph,
            themes_dir,
            title,
            owner::Owner::Page(slug),
            document,
            snippets,
            run_scripts,
            preview,
        )
    }

    /// Render an authored blog-space index with immutable ownership and theme.
    pub fn for_portal(
        engine: &'a TemplateEngine,
        graph: &'a ContentGraph,
        themes_dir: &'a Path,
        space: SpaceId,
        document: &'a PageDocument,
        snippets: &'a [ManagedSnippet],
        run_scripts: bool,
        preview: bool,
    ) -> Result<Self> {
        Self::owned(
            engine,
            graph,
            themes_dir,
            &graph.space(space).config.name,
            owner::Owner::SpacePortal(space),
            document,
            snippets,
            run_scripts,
            preview,
        )
    }

    /// Supporting pages use their owner's theme and a stable CSS/script identity.
    pub fn for_space_page(
        engine: &'a TemplateEngine,
        graph: &'a ContentGraph,
        themes_dir: &'a Path,
        space: SpaceId,
        page: &'a crate::space_page::SpacePageSnapshot,
        snippets: &'a [ManagedSnippet],
        run_scripts: bool,
        preview: bool,
    ) -> Result<Self> {
        Self::owned(
            engine,
            graph,
            themes_dir,
            &page.draft.title,
            owner::Owner::SpacePage(space, page),
            &page.draft.document,
            snippets,
            run_scripts,
            preview,
        )
    }

    /// Render the instance home Portal at the site root with the homepage
    /// theme, the homepage token scope and no sidebar.
    pub fn for_home(
        engine: &'a TemplateEngine,
        graph: &'a ContentGraph,
        themes_dir: &'a Path,
        document: &'a PageDocument,
        snippets: &'a [ManagedSnippet],
        run_scripts: bool,
        preview: bool,
    ) -> Result<Self> {
        Self::owned(
            engine,
            graph,
            themes_dir,
            &graph.config().title,
            owner::Owner::Home,
            document,
            snippets,
            run_scripts,
            preview,
        )
    }

    fn owned(
        engine: &'a TemplateEngine,
        graph: &'a ContentGraph,
        themes_dir: &'a Path,
        title: &'a str,
        owner: owner::Owner<'a>,
        document: &'a PageDocument,
        snippets: &'a [ManagedSnippet],
        run_scripts: bool,
        preview: bool,
    ) -> Result<Self> {
        owner.check(graph, document)?;
        let slug = owner.slug(graph);
        let posts = collections::public_posts(graph, owner);
        let spaces = build_spaces_list(graph);
        let public_urls = posts
            .iter()
            .map(|&id| graph.url_path(id, &graph.config().base_url))
            .collect();
        let (collections, page_count) = collections::prepare(graph, document, &posts, owner)?;
        owner.check_routes(graph, page_count)?;
        Ok(Self {
            engine,
            graph,
            themes_dir,
            title,
            slug,
            owner,
            document,
            snippets,
            run_scripts,
            preview,
            posts,
            spaces,
            public_urls,
            collections,
            page_count,
        })
    }

    /// Number of pages in the selected archive, including an empty first page.
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// External script source scoped to this document's immutable owner.
    pub fn scripts(&self) -> Result<String> {
        if !self.run_scripts {
            return Ok(String::new());
        }
        document_scripts(
            self.document,
            self.snippets,
            self.slug,
            &self.owner.root(self.graph),
            &self.owner.section_prefix(self.graph),
        )
    }

    /// Render a one-based page using the prepared public collections.
    pub fn render(&self, page: usize) -> Result<String> {
        let Self {
            engine,
            graph,
            themes_dir,
            title,
            slug,
            document,
            snippets,
            run_scripts,
            preview,
            ..
        } = *self;
        if page == 0 || page > self.page_count {
            bail!("Page number is outside this collection");
        }
        let space = self
            .owner
            .space()
            .map(|id| (id, graph.space(id)))
            .or_else(|| {
                document
                    .space
                    .as_ref()
                    .and_then(|slug| graph.spaces().into_iter().find(|(_, s)| &s.slug == slug))
            });
        // A page can belong to a private space, which is not in the graph.
        let space_slug = space
            .map(|(_, s)| s.slug.as_str())
            .or(document.space.as_deref());
        let theme = document
            .theme
            .as_deref()
            .or_else(|| space.as_ref().and_then(|(_, s)| s.config.theme.as_deref()))
            .unwrap_or_else(|| self.owner.default_theme(graph));
        let scope = space
            .as_ref()
            .map(|(_, s)| format!("space.{}", s.slug))
            .unwrap_or_else(|| self.owner.default_scope().into());
        let mut ctx = Context::new();
        insert_site_scoped(&mut ctx, graph, theme, &scope);
        insert_nav(&mut ctx, graph);
        if let Some((id, _)) = space {
            navigation::insert(
                &mut ctx,
                engine,
                graph,
                id,
                theme,
                &pagination::url(&self.owner.public_base(graph), page),
            )?;
        }
        ctx.insert("page_title", title);
        ctx.insert(
            "page_url",
            &pagination::url(&self.owner.public_base(graph), page),
        );
        ctx.insert("page_editor_preview", &preview);
        ctx.insert("editor_preview", &preview);
        if let Some((id, data)) = space {
            let base_path = format!("/{}/{}", type_prefix(&data.config.space_type), data.slug);
            ctx.insert("space", &serde_json::json!({"name":data.config.name,"slug":data.slug,"description":data.config.description.clone().unwrap_or_default(),"base_path":base_path,"post_count":graph.post_count_for_space(id),"space_type":data.config.space_type}));
            ctx.insert("admin_path", &format!("spaces/{}", data.slug));
            ctx.insert(
                "categories",
                &graph
                    .categories_of(id)
                    .iter()
                    .map(|(_, c)| serde_json::json!({"name":c.config.name,"slug":c.slug}))
                    .collect::<Vec<_>>(),
            );
        } else {
            let base_path = match self.owner {
                owner::Owner::Home => String::new(),
                owner::Owner::Page(_)
                | owner::Owner::SpacePortal(_)
                | owner::Owner::SpacePage(..) => format!("/{slug}"),
            };
            ctx.insert(
                "space",
                &serde_json::json!({"name":title,"description":"","slug":"","base_path":base_path}),
            );
            ctx.insert("categories", &Vec::<String>::new());
        }
        ctx.insert("card_specs", &build_card_specs(themes_dir, graph));
        ctx.insert("catalog", &build_card_catalog(themes_dir, theme));
        ctx.insert(
            "card_style_default",
            &theme_default_card_style(themes_dir, theme),
        );

        let mut css = include_str!("section_page/styles.css").to_owned();
        let mut scripts = String::new();
        let page_id = self.owner.root(graph);
        let section_prefix = self.owner.section_prefix(graph);
        let public_base = self.owner.public_base(graph);
        if document.css_enabled {
            css.push_str(&scoped_css(&document.css, &page_id)?);
        }
        if preview && run_scripts && document.script_enabled {
            append_script(
                &mut scripts,
                snippets,
                document.script.as_deref(),
                &page_id,
                preview,
            )?;
        }
        let mut content = format!("<div id=\"{page_id}\" class=\"section-page\">");
        {
            let mut renderer = sections::Sections {
                engine,
                graph,
                themes_dir,
                theme,
                posts: &self.posts,
                spaces: &self.spaces,
                public_urls: &self.public_urls,
                collections: &self.collections,
                ctx: &mut ctx,
                css: &mut css,
                scripts: &mut scripts,
                snippets,
                run_scripts,
                preview,
                page,
                public_base: &public_base,
                root_prefix: &section_prefix,
                owner_key: space_slug.and_then(|slug| graph.link_owner(slug)),
            };
            content.push_str(&renderer.render(&document.sections, true)?);
        }
        content.push_str("</div>");
        if !preview
            && run_scripts
            && !document_scripts(document, snippets, slug, &page_id, &section_prefix)?.is_empty()
        {
            let script_path = self.owner.script_path(graph);
            scripts = format!(
                "<script src=\"{}/static/{script_path}\" defer></script>",
                escape_attr(&graph.config().base_url)
            );
        }
        ctx.insert("content", &content);
        ctx.insert("has_hero_heading", &has_hero_heading(&document.sections));
        // The home renders with the engine's template whatever the theme's
        // `section_page.html` holds, so copies made before the home became a
        // Portal still get the home's title, head tags and no page heading.
        let home_template = crate::render::templates::HOME_PAGE_TEMPLATE;
        let template = match self.owner {
            owner::Owner::Home if engine.has_template(theme, home_template) => home_template,
            _ if engine.has_template(theme, "section_page.html") => "section_page.html",
            _ => "page.html",
        };
        let audience = if let Some(id) = self.owner.space() {
            SidebarRoute::Archive(&graph.space(id).slug)
        } else {
            SidebarRoute::Page {
                slug,
                space: space_slug,
            }
        };
        let no_sidebar = match self.owner {
            owner::Owner::Home => true,
            owner::Owner::SpacePage(_, page) => {
                page.draft.sidebar == crate::space_page::SpacePageSidebar::None
            }
            owner::Owner::Page(_) | owner::Owner::SpacePortal(_) => false,
        };
        let html = if no_sidebar {
            engine.render(theme, template, &ctx)?
        } else {
            sidebars::render(engine, graph, theme, template, &ctx, audience)?
        };
        // CSS scanner permits strings: escaping a closing style tag keeps authored
        // text inside its stylesheet even when a string contains HTML markup.
        let css = css.replace('<', "\\3c ");
        let html = html.replacen("</head>", &format!("<style>{css}</style></head>"), 1);
        let mut html = html;
        let end = html.rfind("</body>").unwrap_or(html.len());
        html.insert_str(end, &scripts);
        Ok(html)
    }
}

fn has_hero_heading(sections: &[PageSection]) -> bool {
    match sections.first().map(|section| &section.props) {
        Some(PageSectionProps::Hero { title, .. }) => !title.is_empty(),
        Some(PageSectionProps::Masthead {}) => true,
        Some(PageSectionProps::Group { sections }) => has_hero_heading(sections),
        _ => false,
    }
}

fn authored_sections() -> &'static tera::Tera {
    static TEMPLATES: LazyLock<tera::Tera> = LazyLock::new(|| {
        let mut engine = tera::Tera::default();
        engine
            .add_raw_template("section.html", include_str!("section_page/section.html"))
            .expect("built-in section template");
        engine
    });
    &TEMPLATES
}

fn append_script(
    out: &mut String,
    snippets: &[ManagedSnippet],
    id: Option<&str>,
    root: &str,
    preview: bool,
) -> Result<()> {
    let Some(script) = snippets.iter().find(|s| {
        Some(s.id.as_str()) == id
            && s.enabled
            && s.placement == SnippetPlacement::Pages
            && s.snippet_type == "js"
    }) else {
        return Ok(());
    };
    // Raw HTML closing tags are not JavaScript; reject instead of changing code
    // or allowing a script attachment to inject new elements into the document.
    if script.code.to_ascii_lowercase().contains("</script") {
        bail!("Script '{}' contains a closing script tag", script.name);
    }
    let marker = if preview {
        " data-sakka-preview-script"
    } else {
        ""
    };
    out.push_str(&format!("<script{marker}>(()=>{{const root=document.getElementById({});if(root){{\n{}\n}}}})();</script>",serde_json::to_string(root)?,script.code));
    Ok(())
}

/// External production script: keeps public pages compatible with script-src self.
pub fn section_page_scripts(
    document: &PageDocument,
    snippets: &[ManagedSnippet],
    slug: &str,
) -> Result<String> {
    document_scripts(
        document,
        snippets,
        slug,
        &format!("page-{slug}"),
        "section-",
    )
}

pub(super) fn document_scripts(
    document: &PageDocument,
    snippets: &[ManagedSnippet],
    slug: &str,
    root: &str,
    section_prefix: &str,
) -> Result<String> {
    document.validate(slug)?;
    let mut out = String::new();
    let mut attach = |id: Option<&str>, root: String| -> Result<()> {
        if let Some(script) = snippets.iter().find(|s| {
            Some(s.id.as_str()) == id
                && s.enabled
                && s.placement == SnippetPlacement::Pages
                && s.snippet_type == "js"
        }) {
            out.push_str(&format!(
                "(()=>{{const root=document.getElementById({});if(root){{\n{}\n}}}})();\n",
                serde_json::to_string(&root)?,
                script.code
            ));
        }
        Ok(())
    };
    if document.script_enabled {
        attach(document.script.as_deref(), root.into())?;
    }
    for section in document.all_sections()? {
        if section.script_enabled {
            attach(
                section.script.as_deref(),
                format!("{section_prefix}{}", section.id),
            )?;
        }
    }
    Ok(out)
}

/// Add preview-only selection messaging without giving the parent DOM access.
pub fn page_editor_preview(html: &str, test_scripts: bool) -> String {
    document_editor_preview(html, test_scripts, "")
}

/// Limit selection controls to the document being edited when shared sections
/// and a page both contain a section with the same local identity.
pub fn document_editor_preview(html: &str, test_scripts: bool, root_id: &str) -> String {
    let bridge = include_str!("section_page/preview.js").replace(
        "TEST_INTERACTION",
        if test_scripts { "true" } else { "false" },
    );
    let mut html = html.to_owned();
    let end = html.rfind("</body>").unwrap_or(html.len());
    html.insert_str(
        end,
        &format!(
            "<script data-sakka-preview-script data-editor-root=\"{}\">{bridge}</script>",
            escape_attr(root_id)
        ),
    );
    html
}

#[cfg(test)]
mod home_tests;
#[cfg(test)]
mod portal_tests;
#[cfg(test)]
mod tests;
