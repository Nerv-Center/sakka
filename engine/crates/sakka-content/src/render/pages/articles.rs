//! Blog and wiki article rendering, including navigation and public metadata.
//! Shared collection projections remain in the parent module.
use std::{cell::OnceCell, cmp::Reverse};

use crate::content::post_visibility::PostVisibility;
use crate::render::pages::*;
#[cfg(test)]
mod tests;

#[cfg(test)]
thread_local! {
    static SPACE_NAVIGATION_PREPARATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl TemplateEngine {
    /// Render articles from one graph and space with these templates.
    ///
    /// Create a callable for each space on each render attempt. The space and
    /// content IDs must come from `graph`. The first blog render fixes the
    /// eligible navigation for the callable. Native wiki pages skip preparation.
    pub fn articles_for_space<'a>(
        &'a self,
        graph: &'a ContentGraph,
        space: SpaceId,
    ) -> impl Fn(ContentId) -> Result<String> + 'a {
        let navigation = OnceCell::new();
        move |content| {
            anyhow::ensure!(
                graph.parent_space_of_content(content).0 == space,
                "Article {content:?} does not belong to space {space:?}"
            );
            if has_wiki_template(self, graph, space) {
                return render_wiki_page(self, graph, content);
            }
            let prepared = navigation.get_or_init(|| SpaceNavigation::new(graph, space));
            render_blog_post_page(self, graph, content, Some(prepared))
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Neighbors {
    older: Option<ContentId>,
    newer: Option<ContentId>,
}

impl Neighbors {
    fn at(entries: &[ContentId], position: usize) -> Self {
        Self {
            older: entries.get(position + 1).copied(),
            newer: position
                .checked_sub(1)
                .and_then(|index| entries.get(index))
                .copied(),
        }
    }

    fn for_content(entries: &[ContentId], content: ContentId) -> Self {
        entries
            .iter()
            .position(|id| *id == content)
            .map(|position| Self::at(entries, position))
            .unwrap_or_default()
    }
}

struct SpaceNavigation {
    category_counts: HashMap<CategoryId, usize>,
    category_neighbors: HashMap<ContentId, Neighbors>,
    space_neighbors: HashMap<ContentId, Neighbors>,
    recent_post_ids: Vec<ContentId>,
}

impl SpaceNavigation {
    fn new(graph: &ContentGraph, space: SpaceId) -> Self {
        #[cfg(test)]
        SPACE_NAVIGATION_PREPARATIONS.set(SPACE_NAVIGATION_PREPARATIONS.get() + 1);

        let mut category_counts = HashMap::new();
        let mut category_neighbors = HashMap::new();
        let mut space_entries = Vec::new();
        for (category, _) in graph.categories_of(space) {
            let contents = graph.contents_of(category);
            let listed_count = contents
                .iter()
                .filter(|(_, data)| data.frontmatter.visibility.is_listed())
                .count();
            category_counts.insert(category, listed_count);
            let entries: Vec<_> = contents.into_iter().filter_map(eligible_id).collect();
            category_neighbors.extend(neighbors_by_id(&entries));
            space_entries.extend(entries);
        }
        sort_by_publication_date(graph, &mut space_entries);
        let space_neighbors = neighbors_by_id(&space_entries).collect();
        // Keep one extra post to fill the gap when the current article is skipped.
        let recent_post_ids = post_ids(graph, &space_entries).take(6).collect();
        Self {
            category_counts,
            category_neighbors,
            space_neighbors,
            recent_post_ids,
        }
    }
}

fn eligible_id((id, data): (ContentId, &ContentData)) -> Option<ContentId> {
    public_navigation_entry(data).then_some(id)
}

fn post_ids<'a>(
    graph: &'a ContentGraph,
    entries: &'a [ContentId],
) -> impl Iterator<Item = ContentId> + 'a {
    entries
        .iter()
        .copied()
        .filter(|id| graph.content(*id).frontmatter.content_type == "post")
}

fn sort_by_publication_date(graph: &ContentGraph, entries: &mut [ContentId]) {
    entries.sort_by_cached_key(|id| {
        Reverse(crate::publication_date::sort_key(
            &graph.content(*id).frontmatter.date,
        ))
    });
}

fn neighbors_by_id(entries: &[ContentId]) -> impl Iterator<Item = (ContentId, Neighbors)> + '_ {
    entries
        .iter()
        .enumerate()
        .map(|(position, &id)| (id, Neighbors::at(entries, position)))
}

fn insert_article_navigation(
    ctx: &mut Context,
    graph: &ContentGraph,
    content: ContentId,
    category: Neighbors,
    space: Neighbors,
    post_ids: impl Iterator<Item = ContentId>,
) {
    for (field, id) in [
        ("prev_post", category.older),
        ("next_post", category.newer),
        (
            "prev_post_space",
            space.older.filter(|_| category.older.is_none()),
        ),
        (
            "next_post_space",
            space.newer.filter(|_| category.newer.is_none()),
        ),
    ] {
        if let Some(id) = id {
            ctx.insert(
                field,
                &PostLink {
                    title: graph.content(id).frontmatter.title.clone(),
                    url: graph.url_path(id, &graph.config().base_url),
                },
            );
        }
    }

    let recent_posts: Vec<_> = post_ids
        .filter(|id| *id != content)
        .take(5)
        .map(|id| post_card(graph, id))
        .collect();
    ctx.insert("recent_posts", &recent_posts);
}

fn has_wiki_template(engine: &TemplateEngine, graph: &ContentGraph, space: SpaceId) -> bool {
    graph.space(space).config.space_type == "wiki"
        && engine.has_template(theme_for_space(graph, space), "wiki_page.html")
}

pub fn render_post_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    if has_wiki_template(engine, graph, sub_id) {
        return render_wiki_page(engine, graph, content);
    }
    render_blog_post_page(engine, graph, content, None)
}

fn render_blog_post_page(
    engine: &TemplateEngine,
    graph: &ContentGraph,
    content: ContentId,
    prepared: Option<&SpaceNavigation>,
) -> Result<String> {
    let (sub_id, _) = graph.parent_space_of_content(content);
    let theme = theme_for_space(graph, sub_id);
    let sub_data = graph.space(sub_id);
    let (cat_id, cat_data) = graph.parent_category(content);

    let prefix = type_prefix(&sub_data.config.space_type);
    let mut ctx = Context::new();
    insert_site_scoped(&mut ctx, graph, theme, &space_scope(&sub_data.slug));
    insert_nav(&mut ctx, graph);
    navigation::insert(
        &mut ctx,
        engine,
        graph,
        sub_id,
        theme,
        &graph.url_path(content, &graph.config().base_url),
    )?;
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
            post_count: prepared.map_or_else(
                || graph.post_count_for_category(cat_id),
                |navigation| {
                    navigation
                        .category_counts
                        .get(&cat_id)
                        .copied()
                        .unwrap_or_default()
                },
            ),
        },
    );
    ctx.insert("post", &post_view_from_content(graph, content));

    if let Some(navigation) = prepared {
        insert_article_navigation(
            &mut ctx,
            graph,
            content,
            navigation
                .category_neighbors
                .get(&content)
                .copied()
                .unwrap_or_default(),
            navigation
                .space_neighbors
                .get(&content)
                .copied()
                .unwrap_or_default(),
            navigation.recent_post_ids.iter().copied(),
        );
    } else {
        let siblings: Vec<_> = graph
            .contents_of(cat_id)
            .into_iter()
            .filter_map(eligible_id)
            .collect();
        let category = Neighbors::for_content(&siblings, content);
        let mut space_entries: Vec<_> = graph
            .categories_of(sub_id)
            .into_iter()
            .flat_map(|(id, _)| graph.contents_of(id))
            .filter_map(eligible_id)
            .collect();
        sort_by_publication_date(graph, &mut space_entries);
        let space = if category.older.is_none() || category.newer.is_none() {
            Neighbors::for_content(&space_entries, content)
        } else {
            Neighbors::default()
        };
        insert_article_navigation(
            &mut ctx,
            graph,
            content,
            category,
            space,
            post_ids(graph, &space_entries),
        );
    }

    // Admin bar: edit path for this post
    let post_slug = &graph.content(content).slug;
    ctx.insert(
        "edit_path",
        &format!("{}/{}/{}", sub_data.slug, cat_data.slug, post_slug),
    );

    // Backlinks
    let backlinks: Vec<BacklinkView> = graph
        .backlinks_to(content)
        .iter()
        .filter(|(id, data)| {
            public_navigation_entry(data)
                && graph
                    .parent_space_of_content(*id)
                    .1
                    .config
                    .visibility
                    .is_listed()
        })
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
            .filter(|(_, data, _)| public_navigation_entry(data))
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

    sidebars::render(
        engine,
        graph,
        theme,
        "post.html",
        &ctx,
        SidebarRoute::Article(&sub_data.slug),
    )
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
    navigation::insert(
        &mut ctx,
        engine,
        graph,
        sub_id,
        theme,
        &graph.url_path(content, &graph.config().base_url),
    )?;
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
    ctx.insert(
        "edit_path",
        &format!("{}/{}/{}", sub_data.slug, cat_data.slug, content_slug),
    );

    // Parent page breadcrumb
    if let Some(ref parent_slug) = content_parent
        && let Some(parent_id) = graph.find_by_slug_in_space(sub_id, parent_slug)
    {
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
        .filter(|(_, data)| data.frontmatter.visibility.is_listed())
        .map(|(cid, _)| post_view_from_content(graph, *cid))
        .collect();
    ctx.insert("children", &children);

    // Backlinks
    let backlinks: Vec<BacklinkView> = graph
        .backlinks_to(content)
        .iter()
        .filter(|(id, data)| {
            public_navigation_entry(data)
                && graph
                    .parent_space_of_content(*id)
                    .1
                    .config
                    .visibility
                    .is_listed()
        })
        .map(|(cid, data)| BacklinkView {
            title: data.frontmatter.title.clone(),
            url: graph.url_path(*cid, &graph.config().base_url),
        })
        .collect();
    ctx.insert("backlinks", &backlinks);

    // Sidebar tree with current page highlighted
    ctx.insert("sidebar", &wiki_sidebar(graph, sub_id, Some(&content_slug)));

    sidebars::render(
        engine,
        graph,
        theme,
        "wiki_page.html",
        &ctx,
        SidebarRoute::Article(&sub_data.slug),
    )
}

pub(super) fn public_navigation_entry(data: &ContentData) -> bool {
    !data.frontmatter.draft
        && data.frontmatter.visibility.is_listed()
        && data.frontmatter.deleted_at.is_none()
        && !crate::content::publish_at::hidden_by_publish_at(data.frontmatter.publish_at.as_deref())
}

#[derive(Serialize)]
pub(super) struct PostView {
    pub(super) title: String,
    pub(super) byline: String,
    #[serde(serialize_with = "crate::publication_date::serialize_calendar")]
    pub(super) date: String,
    pub(super) date_iso: String,
    pub(super) tags: Vec<String>,
    pub(super) summary: String,
    pub(super) slug: String,
    pub(super) body: String,
    pub(super) url: String,
    pub(super) sticky: bool,
    pub(super) visibility: PostVisibility,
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
    let og_image = format!(
        "{}/{}/{}/{}/og-image.png",
        prefix, sub.slug, cat.slug, data.slug
    );
    let raw_html = data.compiled_html.clone().unwrap_or_default();
    let rt = read_time(&raw_html);
    let (body, toc) = extract_toc(&raw_html);

    PostView {
        title: data.frontmatter.title.clone(),
        byline: data.frontmatter.byline.clone().unwrap_or_default(),
        date: data.frontmatter.date.clone(),
        date_iso: crate::publication_date::parse(&data.frontmatter.date)
            .map(|_| data.frontmatter.date.clone())
            .unwrap_or_default(),
        tags: data.frontmatter.tags.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        slug: data.slug.clone(),
        body,
        url,
        sticky: data.frontmatter.sticky,
        visibility: data.frontmatter.visibility,
        parent: data.frontmatter.parent_slug.clone().unwrap_or_default(),
        license: effective_license,
        license_name: lic_name.to_string(),
        license_badge: lic_badge.to_string(),
        license_url: lic_url.to_string(),
        cover: data
            .frontmatter
            .cover
            .as_deref()
            .map(|c| format!("{}/media/{}", graph.config().base_url, c))
            .unwrap_or_default(),
        og_image,
        read_time: rt,
        toc,
    }
}
