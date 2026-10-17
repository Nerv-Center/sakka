//! Checks the complete generated page namespace before any page is written.
use super::*;
use sakka_content::{navigation::routes::PublicRouteRegistry, page_document::ManagedSnippet};

pub(super) fn check(
    templates: &TemplateEngine,
    graph: &ContentGraph,
    themes: &Path,
    standalone: &[PageData],
    snippets: &[ManagedSnippet],
) -> Result<()> {
    let mut routes = PublicRouteRegistry::default();
    for path in [
        "/",
        "/404.html",
        "/feed.xml",
        "/sitemap.xml",
        "/search-index.json",
    ] {
        routes.insert(path, "site output")?;
    }
    for page in standalone {
        let path = format!("/{}/", page.slug.trim_matches('/'));
        let count = if page.mode == "sections" {
            let document = serde_json::from_str(&page.body)?;
            pages::SectionPageRenderer::new(
                templates,
                graph,
                themes,
                &page.title,
                &page.slug,
                &document,
                &page.snippets,
                graph.config().security.allow_custom_js,
                false,
            )?
            .page_count()
        } else {
            1
        };
        archive(&mut routes, &path, count, "global page")?;
    }
    for prefix in ["blogs", "wikis", "notes"] {
        if graph
            .public_spaces()
            .iter()
            .any(|(_, s)| type_prefix(&s.config.space_type) == prefix)
        {
            routes.insert(&format!("/{prefix}/"), "space directory")?;
        }
    }
    let per_page = graph.config().per_page().max(1);
    for (space, data) in graph.spaces() {
        let base = format!("/{}/{}/", type_prefix(&data.config.space_type), data.slug);
        let count = if let Some(document) = graph.portal(space) {
            pages::SectionPageRenderer::for_portal(
                templates,
                graph,
                themes,
                space,
                document,
                snippets,
                graph.config().security.allow_custom_js,
                false,
            )?
            .page_count()
        } else {
            1
        };
        archive(&mut routes, &base, count, "space Portal")?;
        routes.insert(&format!("{base}feed.xml"), "space feed")?;
        for (category, data) in graph.categories_of(space) {
            let path = format!("{base}{}/", data.slug);
            archive(
                &mut routes,
                &path,
                graph
                    .post_count_for_category(category)
                    .div_ceil(per_page)
                    .max(1),
                "category",
            )?;
            for (_, post) in graph.contents_of(category) {
                routes.insert(&format!("{path}{}/", post.slug), "article")?;
            }
        }
        for (tag, posts) in graph.tags_for_space(space) {
            let segment = sakka_content::navigation::tags::path_segment(&tag);
            archive(
                &mut routes,
                &format!("{base}tags/{segment}/"),
                posts.len().div_ceil(per_page).max(1),
                "tag archive",
            )?;
        }
    }
    let owners: std::collections::HashMap<_, _> = graph
        .spaces()
        .into_iter()
        .map(|(id, s)| (s.slug.as_str(), id))
        .collect();
    for page in graph
        .owned_pages()
        .iter()
        .filter(|p| graph.published_destinations().get(&p.key).is_some())
    {
        let space = *owners
            .get(page.space.as_str())
            .context("Page owner is missing")?;
        let renderer = pages::SectionPageRenderer::for_space_page(
            templates,
            graph,
            themes,
            space,
            page,
            snippets,
            graph.config().security.allow_custom_js,
            false,
        )?;
        archive(
            &mut routes,
            &format!("/blogs/{}/{}/", page.space, page.draft.slug),
            renderer.page_count(),
            "supporting page",
        )?;
    }
    Ok(())
}

fn archive(routes: &mut PublicRouteRegistry, path: &str, count: usize, source: &str) -> Result<()> {
    routes.insert(path, source)?;
    for number in 2..=count {
        routes.insert(&format!("{path}page/{number}/"), source)?;
    }
    Ok(())
}
