use anyhow::Result;
use serde::Serialize;
use tera::Context;

use crate::content::graph::{
    CategoryId, ContentData, ContentGraph, ContentId, SubblogId,
};

use super::templates::TemplateEngine;

#[derive(Serialize)]
struct SiteView {
    title: String,
    base_url: String,
    description: String,
}

#[derive(Serialize)]
struct SubblogNav {
    name: String,
    slug: String,
}

#[derive(Serialize)]
struct SubblogView {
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
        }
    }
}

fn subblog_nav(graph: &ContentGraph) -> Vec<SubblogNav> {
    graph
        .subblogs()
        .iter()
        .map(|(_, data)| SubblogNav {
            name: data.config.name.clone(),
            slug: data.slug.clone(),
        })
        .collect()
}

fn post_view_from_content(graph: &ContentGraph, content_id: ContentId) -> PostView {
    let data = graph.content(content_id);
    let url = graph.url_path(content_id, &graph.config().base_url);
    PostView {
        title: data.frontmatter.title.clone(),
        date: data.frontmatter.date.clone(),
        tags: data.frontmatter.tags.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        slug: data.slug.clone(),
        body: data.compiled_html.clone().unwrap_or_default(),
        url,
    }
}

fn theme_for_subblog(graph: &ContentGraph, subblog: SubblogId) -> &str {
    let sub = graph.subblog(subblog);
    sub.config
        .theme
        .as_deref()
        .unwrap_or(graph.config().theme())
}

pub fn render_home(engine: &TemplateEngine, graph: &ContentGraph) -> Result<String> {
    let theme = graph.config().theme();
    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("subblogs_nav", &subblog_nav(graph));
    ctx.insert(
        "subblogs",
        &graph
            .subblogs()
            .iter()
            .map(|(sub_id, data)| SubblogView {
                name: data.config.name.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_subblog(*sub_id),
            })
            .collect::<Vec<_>>(),
    );
    engine.render(theme, "home.html", &ctx)
}

pub fn render_subblog_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    subblog: SubblogId,
) -> Result<String> {
    let theme = theme_for_subblog(graph, subblog);
    let sub_data = graph.subblog(subblog);

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("subblogs_nav", &subblog_nav(graph));
    ctx.insert(
        "subblog",
        &SubblogView {
            name: sub_data.config.name.clone(),
            slug: sub_data.slug.clone(),
            description: sub_data.config.description.clone().unwrap_or_default(),
            post_count: graph.post_count_for_subblog(subblog),
        },
    );
    ctx.insert(
        "categories",
        &graph
            .categories_of(subblog)
            .iter()
            .map(|(cat_id, data)| CategoryView {
                name: data.config.name.clone(),
                slug: data.slug.clone(),
                description: data.config.description.clone().unwrap_or_default(),
                post_count: graph.post_count_for_category(*cat_id),
            })
            .collect::<Vec<_>>(),
    );

    // Recent posts across all categories
    let mut recent: Vec<PostView> = graph
        .categories_of(subblog)
        .iter()
        .flat_map(|(cat_id, _)| {
            graph
                .contents_of(*cat_id)
                .into_iter()
                .map(|(cid, _)| post_view_from_content(graph, cid))
        })
        .collect();
    recent.sort_by(|a, b| b.date.cmp(&a.date));
    recent.truncate(10);
    ctx.insert("recent_posts", &recent);

    engine.render(theme, "subblog_index.html", &ctx)
}

pub fn render_category_index(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    subblog: SubblogId,
    category: CategoryId,
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_subblog(graph, subblog);
    let sub_data = graph.subblog(subblog);
    let cat_data = graph.category(category);

    let all_posts: Vec<PostView> = graph
        .contents_of(category)
        .iter()
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();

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
    ctx.insert("subblogs_nav", &subblog_nav(graph));
    ctx.insert(
        "subblog",
        &SubblogNav {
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
    subblog: SubblogId,
    tag: &str,
    content_ids: &[(ContentId, &ContentData)],
    page: usize,
    per_page: usize,
) -> Result<String> {
    let theme = theme_for_subblog(graph, subblog);
    let sub_data = graph.subblog(subblog);

    let all_posts: Vec<PostView> = content_ids
        .iter()
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();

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
    ctx.insert("subblogs_nav", &subblog_nav(graph));
    ctx.insert(
        "subblog",
        &SubblogNav {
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
    let (sub_id, _) = graph.parent_subblog_of_content(content);
    let theme = theme_for_subblog(graph, sub_id);
    let sub_data = graph.subblog(sub_id);
    let (cat_id, cat_data) = graph.parent_category(content);

    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("subblogs_nav", &subblog_nav(graph));
    ctx.insert(
        "subblog",
        &SubblogNav {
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

pub fn render_404(engine: &TemplateEngine, graph: &ContentGraph) -> Result<String> {
    let theme = graph.config().theme();
    let mut ctx = Context::new();
    ctx.insert("site", &SiteView::from_graph(graph));
    ctx.insert("subblogs_nav", &subblog_nav(graph));
    engine.render(theme, "404.html", &ctx)
}
