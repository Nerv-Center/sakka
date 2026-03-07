use anyhow::Result;
use serde::Serialize;
use tera::Context;

use crate::content::graph::{
    CategoryId, ContentData, ContentGraph, ContentId, SpaceId,
};

use super::templates::TemplateEngine;

#[derive(Serialize)]
struct SiteView {
    title: String,
    base_url: String,
    description: String,
    default_license: String,
}

#[derive(Serialize)]
struct SpaceNav {
    name: String,
    slug: String,
}

#[derive(Serialize)]
struct SpaceView {
    name: String,
    slug: String,
    description: String,
    post_count: usize,
}

#[derive(Serialize)]
struct CategoryView {
    name: String,
    slug: String,
    description: String,
    post_count: usize,
}

#[derive(Serialize)]
struct PostView {
    title: String,
    date: String,
    tags: Vec<String>,
    summary: String,
    slug: String,
    body: String,
    url: String,
    sticky: bool,
    visibility: String,
    parent: String,
    license: String,
    license_name: String,
    license_badge: String,
    license_url: String,
    cover: String,
    og_image: String,
}

#[derive(Serialize)]
struct WikiAncestorView {
    title: String,
    url: String,
}

#[derive(Serialize)]
struct PaginationView {
    current_page: usize,
    total_pages: usize,
    has_prev: bool,
    has_next: bool,
    prev_url: String,
    next_url: String,
}

#[derive(Serialize)]
struct BacklinkView {
    title: String,
    url: String,
}

#[derive(Serialize)]
struct SeriesView {
    slug: String,
    episodes: Vec<SeriesEpisodeView>,
    current_episode: u32,
}

#[derive(Serialize)]
struct SeriesEpisodeView {
    title: String,
    url: String,
    episode: u32,
}

impl SiteView {
    fn from_graph(graph: &ContentGraph) -> Self {
        let config = graph.config();
        SiteView {
            title: config.title.clone(),
            base_url: config.base_url.clone(),
            description: config.description.clone().unwrap_or_default(),
            default_license: config.default_license.clone().unwrap_or_default(),
        }
    }
}

fn space_nav(graph: &ContentGraph) -> Vec<SpaceNav> {
    graph
        .spaces()
        .iter()
        .map(|(_, data)| SpaceNav {
            name: data.config.name.clone(),
            slug: data.slug.clone(),
        })
        .collect()
}

/// Returns `(display_name, badge_filename, deed_url)` for a license slug.
fn license_meta(slug: &str) -> (&'static str, &'static str, &'static str) {
    match slug {
        "CC-BY-4.0"       => ("CC BY 4.0",       "by.svg",       "https://creativecommons.org/licenses/by/4.0/"),
        "CC-BY-SA-4.0"    => ("CC BY-SA 4.0",    "by-sa.svg",    "https://creativecommons.org/licenses/by-sa/4.0/"),
        "CC-BY-NC-4.0"    => ("CC BY-NC 4.0",    "by-nc.svg",    "https://creativecommons.org/licenses/by-nc/4.0/"),
        "CC-BY-NC-SA-4.0" => ("CC BY-NC-SA 4.0", "by-nc-sa.svg", "https://creativecommons.org/licenses/by-nc-sa/4.0/"),
        "CC-BY-ND-4.0"    => ("CC BY-ND 4.0",    "by-nd.svg",    "https://creativecommons.org/licenses/by-nd/4.0/"),
        "CC-BY-NC-ND-4.0" => ("CC BY-NC-ND 4.0", "by-nc-nd.svg", "https://creativecommons.org/licenses/by-nc-nd/4.0/"),
        "CC0-1.0"         => ("CC0 1.0",          "cc-zero.svg",  "https://creativecommons.org/publicdomain/zero/1.0/"),
        "GFDL-1.3"        => ("GFDL 1.3",         "gfdl.svg",     "https://www.gnu.org/licenses/fdl-1.3.html"),
        _                 => ("", "", ""),
    }
}

fn post_view_from_content(graph: &ContentGraph, content_id: ContentId) -> PostView {
    let data = graph.content(content_id);
    let url = graph.url_path(content_id, &graph.config().base_url);
    let effective_license = data
        .frontmatter
        .license
        .clone()
        .or_else(|| graph.config().default_license.clone())
        .unwrap_or_default();
    let (lic_name, lic_badge, lic_url) = license_meta(&effective_license);
    let (cat_id, cat) = graph.parent_category(content_id);
    let (_, sub) = graph.parent_space_of_category(cat_id);
    let og_image = format!("{}/{}/{}/og-image.png", sub.slug, cat.slug, data.slug);

    PostView {
        title: data.frontmatter.title.clone(),
        date: data.frontmatter.date.clone(),
        tags: data.frontmatter.tags.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        slug: data.slug.clone(),
        body: data.compiled_html.clone().unwrap_or_default(),
        url,
        sticky: data.frontmatter.sticky,
        visibility: data.frontmatter.visibility.clone(),
        parent: data.frontmatter.parent.clone().unwrap_or_default(),
        license: effective_license,
        license_name: lic_name.to_string(),
        license_badge: lic_badge.to_string(),
        license_url: lic_url.to_string(),
        cover: data.frontmatter.cover.clone().unwrap_or_default(),
        og_image,
    }
}

/// Sort posts sticky-first, then by date descending.
fn sort_sticky_then_date(posts: &mut [PostView]) {
    posts.sort_by(|a, b| b.sticky.cmp(&a.sticky).then(b.date.cmp(&a.date)));
}

fn theme_for_space(graph: &ContentGraph, space: SpaceId) -> &str {
    let sub = graph.space(space);
    sub.config
        .theme
        .as_deref()
        .unwrap_or(graph.config().theme())
}

pub fn render_home(engine: &TemplateEngine, graph: &ContentGraph) -> Result<String> {
    let theme = graph.config().theme();
    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));

    ctx.insert(
        "spaces",
        &graph
            .spaces()
            .iter()
            .map(|(sub_id, data)| SpaceView {
                name: data.config.name.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_space(*sub_id),
            })
            .collect::<Vec<_>>(),
    );
    engine.render(theme, "home.html", &ctx)
}

pub fn render_space_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let space_type = graph.space(space).config.space_type.clone();
    match space_type.as_str() {
        "wiki" if engine.has_template(theme_for_space(graph, space), "wiki_index.html") => {
            render_wiki_index(engine, graph, space)
        }
        "notes" if engine.has_template(theme_for_space(graph, space), "notes_index.html") => {
            render_notes_index(engine, graph, space)
        }
        _ => render_blog_space_index(engine, graph, space),
    }
}

fn render_blog_space_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
        },
    );
    ctx.insert(
        "categories",
        &graph
            .categories_of(space)
            .iter()
            .map(|(cat_id, data)| CategoryView {
                name: data.config.name.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_category(*cat_id),
            })
            .collect::<Vec<_>>(),
    );

    // Recent posts across all categories (public only, sticky first)
    let mut recent: Vec<PostView> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility == "public")
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    sort_sticky_then_date(&mut recent);
    recent.truncate(10);
    ctx.insert("recent_posts", &recent);

    engine.render(theme, "space_index.html", &ctx)
}

fn render_wiki_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);

    // All public pages, sorted alphabetically
    let mut pages: Vec<PostView> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility == "public")
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    pages.sort_by(|a, b| a.title.cmp(&b.title));

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
        },
    );
    ctx.insert("pages", &pages);

    engine.render(theme, "wiki_index.html", &ctx)
}

fn render_notes_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let space_data = graph.space(space);

    // All public notes, sorted by date descending
    let mut notes: Vec<PostView> = graph
        .categories_of(space)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .filter(|(_, data)| data.frontmatter.visibility == "public")
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    notes.sort_by(|a, b| b.date.cmp(&a.date));

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));
    ctx.insert(
        "space",
        &SpaceView {
            name: space_data.config.name.clone(),
            slug: space_data.slug.clone(),
            description: space_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_space(space),
        },
    );
    ctx.insert("notes", &notes);

    engine.render(theme, "notes_index.html", &ctx)
}

pub fn render_category_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
    category: CategoryId,
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let sub_data = graph.space(space);
    let cat_data = graph.category(category);

    let mut all_posts: Vec<PostView> = graph
        .contents_of(category)
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility == "public")
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    sort_sticky_then_date(&mut all_posts);

    let total_pages = ((all_posts.len() as f64) / (per_page as f64)).ceil() as usize;
    let total_pages = total_pages.max(1);
    let start = (page - 1) * per_page;
    let posts: Vec<&PostView> = all_posts.iter().skip(start).take(per_page).collect();

    let base_path = format!(
        "{}/{}/{}/",
        graph.config().base_url,
        sub_data.slug,
        cat_data.slug
    );

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert(
        "category",
        &CategoryView {
            name: cat_data.config.name.clone(),
            slug: cat_data.slug.clone(),
            description: cat_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_category(category),
        },
    );
    ctx.insert("posts", &posts);
    ctx.insert(
        "pagination",
        &PaginationView {
            current_page: page,
            total_pages,
            has_prev: page > 1,
            has_next: page < total_pages,
            prev_url: if page == 2 {
                base_path.clone()
            } else {
                format!("{}page/{}/", base_path, page - 1)
            },
            next_url: format!("{}page/{}/", base_path, page + 1),
        },
    );


    engine.render(theme, "category_index.html", &ctx)
}

pub fn render_tag_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
    tag: &str,
    content_ids: &[(ContentId, &ContentData)],
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_space(graph, space);
    let sub_data = graph.space(space);

    let mut all_posts: Vec<PostView> = content_ids
        .iter()
        .filter(|(_, data)| data.frontmatter.visibility == "public")
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    sort_sticky_then_date(&mut all_posts);

    let total_pages = ((all_posts.len() as f64) / (per_page as f64)).ceil() as usize;
    let total_pages = total_pages.max(1);
    let start = (page - 1) * per_page;
    let page_posts: Vec<&PostView> = all_posts.iter().skip(start).take(per_page).collect();

    let base_path = format!(
        "{}/{}/tags/{}/",
        graph.config().base_url,
        sub_data.slug,
        tag
    );

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
            slug: sub_data.slug.clone(),
        },
    );
    ctx.insert("tag", tag);
    ctx.insert("posts", &page_posts);
    ctx.insert(
        "pagination",
        &PaginationView {
            current_page: page,
            total_pages,
            has_prev: page > 1,
            has_next: page < total_pages,
            prev_url: if page == 2 {
                base_path.clone()
            } else {
                format!("{}page/{}/", base_path, page - 1)
            },
            next_url: format!("{}page/{}/", base_path, page + 1),
        },
    );


    engine.render(theme, "tag_index.html", &ctx)
}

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

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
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
    let content_parent = graph.content(content).frontmatter.parent.clone();

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));
    ctx.insert(
        "space",
        &SpaceNav {
            name: sub_data.config.name.clone(),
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

    // Parent page breadcrumb
    if let Some(ref parent_slug) = content_parent {
        if let Some(parent_id) = graph.find_by_slug_in_space(sub_id, parent_slug) {
            let parent_data = graph.content(parent_id);
            ctx.insert(
                "parent_page",
                &WikiAncestorView {
                    title: parent_data.frontmatter.title.clone(),
                    url: graph.url_path(parent_id, &graph.config().base_url),
                },
            );
        }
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

    engine.render(theme, "wiki_page.html", &ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_meta_known_slugs() {
        let (name, badge, url) = license_meta("CC-BY-4.0");
        assert_eq!(name, "CC BY 4.0");
        assert_eq!(badge, "by.svg");
        assert!(url.contains("creativecommons.org"));

        let (name, badge, url) = license_meta("CC0-1.0");
        assert_eq!(name, "CC0 1.0");
        assert_eq!(badge, "cc-zero.svg");
        assert!(url.contains("publicdomain"));

        let (name, badge, url) = license_meta("GFDL-1.3");
        assert_eq!(name, "GFDL 1.3");
        assert_eq!(badge, "gfdl.svg");
        assert!(url.contains("gnu.org"));
    }

    #[test]
    fn license_meta_unknown_returns_empty() {
        let (name, badge, url) = license_meta("MIT");
        assert_eq!(name, "");
        assert_eq!(badge, "");
        assert_eq!(url, "");
    }

    #[test]
    fn license_meta_all_rights_reserved_returns_empty() {
        let (name, badge, url) = license_meta("All Rights Reserved");
        assert_eq!(name, "");
        assert_eq!(badge, "");
        assert_eq!(url, "");
    }
}

pub fn render_404(engine: &TemplateEngine, graph: &ContentGraph) -> Result<String> {
    let theme = graph.config().theme();
    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("spaces_nav", &space_nav(graph));

    engine.render(theme, "404.html", &ctx)
}
