//! Static archive selection and navigation for a single paginated page collection.
//! Selection is restricted to currently public posts before counting or slicing.
use super::*;
use crate::page_document::PostsSource;

pub(super) fn collection_posts(graph: &ContentGraph, section: &PageSectionProps) -> Vec<ContentId> {
    select_collection_posts(graph, section, &all_public_posts(graph))
}

pub(super) fn select_collection_posts(
    graph: &ContentGraph,
    section: &PageSectionProps,
    public: &[ContentId],
) -> Vec<ContentId> {
    let PageSectionProps::Posts {
        source,
        space,
        category,
        tag,
        byline,
        slugs,
        ..
    } = section
    else {
        return vec![];
    };
    match source {
        PostsSource::Recent => public
            .iter()
            .copied()
            .filter(|id| {
                space
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .is_none_or(|slug| graph.parent_space_of_content(*id).1.slug == slug)
                    && category
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .is_none_or(|slug| graph.parent_category(*id).1.slug == slug)
                    && tag.as_deref().filter(|s| !s.is_empty()).is_none_or(|tag| {
                        graph.content(*id).frontmatter.tags.iter().any(|t| t == tag)
                    })
                    && byline
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .is_none_or(|byline| {
                            graph.content(*id).frontmatter.byline.as_deref() == Some(byline)
                        })
            })
            .collect(),
        PostsSource::Featured => {
            let allowed: std::collections::HashSet<_> = public.iter().copied().collect();
            slugs
                .iter()
                .filter_map(|path| find_post_by_path(graph, path))
                .filter(|id| allowed.contains(id))
                .collect()
        }
    }
}

/// Number of generated archive pages, including an empty collection's first page.
pub fn section_page_count(graph: &ContentGraph, document: &PageDocument) -> Result<usize> {
    for section in document.all_sections()? {
        if let PageSectionProps::Posts {
            pagination: true,
            count,
            ..
        } = section.props
        {
            let Some(count) = count.filter(|n| *n > 0) else {
                bail!("Posts per page must be positive");
            };
            return Ok(collection_posts(graph, &section.props)
                .len()
                .div_ceil(count as usize)
                .max(1));
        }
    }
    Ok(1)
}

pub(super) fn url(public_base: &str, page: usize) -> String {
    if page <= 1 {
        format!("{public_base}/")
    } else {
        format!("{public_base}/page/{page}/")
    }
}

pub(super) fn navigation(public_base: &str, page: usize, total: usize) -> PaginationView {
    PaginationView {
        current_page: page,
        total_pages: total,
        has_prev: page > 1,
        has_next: page < total,
        prev_url: url(public_base, page.saturating_sub(1)),
        next_url: url(public_base, page + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn select(value: serde_json::Value) -> Vec<String> {
        let graph = crate::content::graph::build_test_graph();
        let section: crate::page_document::PageSection = serde_json::from_value(value).unwrap();
        collection_posts(&graph, &section.props)
            .into_iter()
            .map(|id| graph.content(id).slug.clone())
            .collect()
    }
    #[test]
    fn recent_filters_use_exact_category_ids_and_tags_together() {
        let section = serde_json::json!({"id":"feed","name":"Feed","type":"posts","space":"anime","category":"dragonball","tag":"dbz"});
        assert_eq!(select(section.clone()), vec!["ep-002", "ep-001"]);
        let mut label = section.clone();
        label["category"] = "Dragon Ball".into();
        assert!(
            select(label).is_empty(),
            "category display names must not be mistaken for IDs"
        );
        let mut tag = section;
        tag["tag"] = "DBZ".into();
        assert!(select(tag).is_empty(), "tag matching is exact");
    }
    #[test]
    fn featured_order_ignores_retained_automatic_filters() {
        let section = serde_json::json!({"id":"feed","name":"Feed","type":"posts","source":"featured","space":"missing","category":"missing","tag":"missing","byline":"missing","slugs":["anime/dragonball/ep-001","anime/dragonball/ep-002"]});
        assert_eq!(select(section), vec!["ep-001", "ep-002"]);
    }

    #[test]
    fn recent_byline_filter_does_not_include_posts_without_that_byline() {
        let section = serde_json::json!({"id":"feed","name":"Feed","type":"posts","space":"anime","tag":"dbz","byline":"ZUN"});
        assert!(select(section.clone()).is_empty());
        let mut all = section;
        all["byline"] = "".into();
        assert_eq!(select(all), vec!["ep-002", "ep-001"]);
    }

    #[test]
    fn byline_collection_matches_exactly_and_counts_only_public_matches() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"\"\n",
        )
        .unwrap();
        let category = tmp.path().join("content/news/official");
        std::fs::create_dir_all(&category).unwrap();
        for (slug, byline, visibility, tags) in [
            ("one", "ZUN", "public", "ZUN"),
            ("two", "ZUN", "public", "ZUN"),
            ("topic", "Committee", "public", "ZUN"),
            ("case", "Zun", "public", "ZUN"),
            ("private", "Private credit", "private", "ZUN"),
            ("other-tag", "ZUN", "public", "Other"),
        ] {
            std::fs::write(category.join(format!("{slug}.typ")), format!("---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\nbyline = \"{byline}\"\nvisibility = \"{visibility}\"\ntags = [\"{tags}\"]\n---\nBody")).unwrap();
        }
        let config = crate::config::SiteConfig::load(tmp.path()).unwrap();
        let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();
        let document: PageDocument = serde_json::from_value(serde_json::json!({"version":1,"sections":[{"id":"blog","name":"Blog","type":"posts","space":"news","category":"official","tag":"ZUN","byline":"ZUN","pagination":true,"count":1}]})).unwrap();
        let mut slugs = collection_posts(&graph, &document.sections[0].props)
            .into_iter()
            .map(|id| graph.content(id).slug.clone())
            .collect::<Vec<_>>();
        slugs.sort();
        assert_eq!(slugs, vec!["one", "two"]);
        assert_eq!(section_page_count(&graph, &document).unwrap(), 2);
        assert_eq!(
            collection_bylines(&graph),
            vec![
                ("news".into(), "Committee".into()),
                ("news".into(), "ZUN".into()),
                ("news".into(), "Zun".into())
            ]
        );
    }
}
