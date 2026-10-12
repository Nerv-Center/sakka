//! Blog and wiki article rendering, including navigation and public metadata.
//! Shared collection projections remain in the parent module.
use crate::render::pages::*;

pub fn render_post_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    let space_type = graph.space(sub_id).config.space_type.clone();
    if space_type == "wiki"
        && engine.has_template(theme_for_space(graph, sub_id), "wiki_page.html")
    {
        return render_wiki_page(engine, graph, content);
    }
    render_blog_post_page(engine, graph, content)
}

fn render_blog_post_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    let theme = theme_for_space(graph, sub_id);
    let sub_data = graph.space(sub_id);
    let (cat_id, cat_data) = graph.parent_category(content);

    let prefix = type_prefix(&sub_data.config.space_type);
    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: format!("/{}/{}", prefix, sub_data.slug),
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert(
        "category",
        &CategoryView {
            name: cat_data.config.name.clone(),
            slug: cat_data.slug.clone(),
            description: cat_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_category(cat_id),
        },
    );
    ctx.insert("post", &post_view_from_content(graph, content));

    // Prev/next post navigation (by date within the same category)
    let siblings = graph.contents_of(cat_id);
    let mut has_cat_prev = false;
    let mut has_cat_next = false;
    if let Some(pos) = siblings.iter().position(|(cid, _)| *cid == content) {
        // contents_of returns date-descending, so "next" = newer (pos-1), "prev" = older (pos+1)
        if pos + 1 < siblings.len() {
            has_cat_prev = true;
            let (prev_id, prev_data) = &siblings[pos + 1];
            ctx.insert(
                "prev_post",
                &PostLink {
                    title: prev_data.frontmatter.title.clone(),
                    url: graph.url_path(*prev_id, &graph.config().base_url),
                },
            );
        }
        if pos > 0 {
            has_cat_next = true;
            let (next_id, next_data) = &siblings[pos - 1];
            ctx.insert(
                "next_post",
                &PostLink {
                    title: next_data.frontmatter.title.clone(),
                    url: graph.url_path(*next_id, &graph.config().base_url),
                },
            );
        }
    }

    // Space-level prev/next — fills in when category nav has no link in that direction
    if !has_cat_prev || !has_cat_next {
        let mut space_posts: Vec<(ContentId, &ContentData)> = graph
            .categories_of(sub_id)
            .iter()
            .flat_map(|(cid, _)| graph.contents_of(*cid))
            .filter(|(_, d)| !d.frontmatter.draft)
            .collect();
        space_posts.sort_by(|(_, a), (_, b)| b.frontmatter.date.cmp(&a.frontmatter.date));
        if let Some(pos) = space_posts.iter().position(|(cid, _)| *cid == content) {
            if !has_cat_prev && pos + 1 < space_posts.len() {
                let (prev_id, prev_data) = &space_posts[pos + 1];
                ctx.insert(
                    "prev_post_space",
                    &PostLink {
                        title: prev_data.frontmatter.title.clone(),
                        url: graph.url_path(*prev_id, &graph.config().base_url),
                    },
                );
            }
            if !has_cat_next && pos > 0 {
                let (next_id, next_data) = &space_posts[pos - 1];
                ctx.insert(
                    "next_post_space",
                    &PostLink {
                        title: next_data.frontmatter.title.clone(),
                        url: graph.url_path(*next_id, &graph.config().base_url),
                    },
                );
            }
        }
    }

    // Admin bar: edit path for this post
    let post_slug = &graph.content(content).slug;
    ctx.insert("edit_path", &format!("{}/{}/{}", sub_data.slug, cat_data.slug, post_slug));

    // Backlinks
    let backlinks: Vec<BacklinkView> = graph
        .backlinks_to(content)
        .iter()
        .map(|(cid, data)| BacklinkView {
            title: data.frontmatter.title.clone(),
            url: graph.url_path(*cid, &graph.config().base_url),
        })
        .collect();
    ctx.insert("backlinks", &backlinks);

    // Series navigation
    if let Some((series_id, series_data, current_ep)) = graph.series_of(content) {
        let episodes: Vec<SeriesEpisodeView> = graph
            .series_episodes(series_id)
            .iter()
            .map(|(cid, data, ep)| SeriesEpisodeView {
                title: data.frontmatter.title.clone(),
                url: graph.url_path(*cid, &graph.config().base_url),
                episode: *ep,
            })
            .collect();
        ctx.insert(
            "series",
            &SeriesView {
                slug: series_data.slug.clone(),
                episodes,
                current_episode: current_ep,
            },
        );
    }

    engine.render(theme, "post.html", &ctx)
}

fn render_wiki_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    let theme = theme_for_space(graph, sub_id);
    let sub_data = graph.space(sub_id);
    let (cat_id, cat_data) = graph.parent_category(content);

    // Clone slug and parent before any further borrows
    let content_slug = graph.content(content).slug.clone();
    let content_parent = graph.content(content).frontmatter.parent_slug.clone();

    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            base_path: format!("/wikis/{}", sub_data.slug),
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert(
        "category",
        &CategoryView {
            name: cat_data.config.name.clone(),
            slug: cat_data.slug.clone(),
            description: cat_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_category(cat_id),
        },
    );
    ctx.insert("post", &post_view_from_content(graph, content));

    // Admin bar: edit path for this wiki page
    ctx.insert("edit_path", &format!("{}/{}/{}", sub_data.slug, cat_data.slug, &content_slug));

    // Parent page breadcrumb
    if let Some(ref parent_slug) = content_parent
        && let Some(parent_id) = graph.find_by_slug_in_space(sub_id, parent_slug) {
            let parent_data = graph.content(parent_id);
            ctx.insert(
                "parent_page",
                &WikiAncestorView {
                    title: parent_data.frontmatter.title.clone(),
                    url: graph.url_path(parent_id, &graph.config().base_url),
                },
            );
        }

    // Child pages
    let children: Vec<PostView> = graph
        .children_of(sub_id, Some(&content_slug))
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility == "public")
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    ctx.insert("children", &children);

    // Backlinks
    let backlinks: Vec<BacklinkView> = graph
        .backlinks_to(content)
        .iter()
        .map(|(cid, data)| BacklinkView {
            title: data.frontmatter.title.clone(),
            url: graph.url_path(*cid, &graph.config().base_url),
        })
        .collect();
    ctx.insert("backlinks", &backlinks);

    // Sidebar tree with current page highlighted
    ctx.insert("sidebar", &wiki_sidebar(graph, sub_id, Some(&content_slug)));

    engine.render(theme, "wiki_page.html", &ctx)
}


#[derive(Serialize)]
pub(super) struct PostView {
    pub(super) title: String,
    pub(super) date: String,
    pub(super) tags: Vec<String>,
    pub(super) summary: String,
    pub(super) slug: String,
    pub(super) body: String,
    pub(super) url: String,
    pub(super) sticky: bool,
    pub(super) visibility: String,
    pub(super) parent: String,
    pub(super) license: String,
    pub(super) license_name: String,
    pub(super) license_badge: String,
    pub(super) license_url: String,
    pub(super) cover: String,
    pub(super) og_image: String,
    pub(super) read_time: usize,
    pub(super) toc: Vec<TocEntry>,
}

pub(super) fn post_view_from_content(graph: &ContentGraph, content_id: ContentId) -> PostView {
    let data = graph.content(content_id);
    let url = graph.url_path(content_id, &graph.config().base_url);
    let (cat_id, cat) = graph.parent_category(content_id);
    let (_, sub) = graph.parent_space_of_category(cat_id);
    // License cascade: post frontmatter → space default → site default → none
    let effective_license = data
        .frontmatter
        .license
        .clone()
        .or_else(|| sub.config.default_license.clone())
        .or_else(|| graph.config().default_license.clone())
        .unwrap_or_default();
    let (lic_name, lic_badge, lic_url) = license_meta(&effective_license);
    let prefix = type_prefix(&sub.config.space_type);
    let og_image = format!("{}/{}/{}/{}/og-image.png", prefix, sub.slug, cat.slug, data.slug);
    let raw_html = data.compiled_html.clone().unwrap_or_default();
    let rt = read_time(&raw_html);
    let (body, toc) = extract_toc(&raw_html);

    PostView {
        title: data.frontmatter.title.clone(),
        date: data.frontmatter.date.clone(),
        tags: data.frontmatter.tags.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        slug: data.slug.clone(),
        body,
        url,
        sticky: data.frontmatter.sticky,
        visibility: data.frontmatter.visibility.clone(),
        parent: data.frontmatter.parent_slug.clone().unwrap_or_default(),
        license: effective_license,
        license_name: lic_name.to_string(),
        license_badge: lic_badge.to_string(),
        license_url: lic_url.to_string(),
        cover: data.frontmatter.cover.as_deref()
            .map(|c| format!("{}/media/{}", graph.config().base_url, c))
            .unwrap_or_default(),
        og_image,
        read_time: rt,
        toc,
    }
}

