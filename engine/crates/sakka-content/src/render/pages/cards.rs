//! Lightweight public post projections for homepage and section collections.
//! Body and table-of-contents rendering stays in the article renderer.
use crate::render::pages::*;

/// Lightweight post card for home page sections (no body/toc).
#[derive(Serialize, Clone)]
pub(super) struct PostCard {
    pub(super) title: String,
    pub(super) byline: String,
    #[serde(serialize_with = "crate::publication_date::serialize_calendar")]
    pub(super) date: String,
    pub(super) summary: String,
    pub(super) url: String,
    pub(super) cover: String,
    pub(super) read_time: usize,
    pub(super) space_name: String,
    pub(super) space_type: String,
    pub(super) tags: Vec<String>,
}

pub(super) fn post_card(graph: &ContentGraph, cid: ContentId) -> PostCard {
    let data = graph.content(cid);
    let url = graph.url_path(cid, &graph.config().base_url);
    let (cat_id, _) = graph.parent_category(cid);
    let (_, space) = graph.parent_space_of_category(cat_id);
    let raw_html = data.compiled_html.as_deref().unwrap_or_default();
    PostCard {
        title: data.frontmatter.title.clone(),
        byline: data.frontmatter.byline.clone().unwrap_or_default(),
        date: data.frontmatter.date.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        url,
        cover: data
            .frontmatter
            .cover
            .as_deref()
            .map(|c| format!("/media/{}", c))
            .unwrap_or_default(),
        read_time: read_time(raw_html),
        space_name: space.config.name.clone(),
        space_type: space.config.space_type.clone(),
        tags: data.frontmatter.tags.clone(),
    }
}

/// Collect all public posts across all spaces, sorted by date descending.
pub(super) fn all_public_posts(graph: &ContentGraph) -> Vec<ContentId> {
    let mut posts: Vec<(ContentId, &str, String)> = graph
        .all_content()
        .into_iter()
        .filter_map(|(cid, space_id, _)| {
            let space = graph.space(space_id);
            if !space.config.visibility.is_listed() {
                return None;
            }
            let data = graph.content(cid);
            if articles::public_navigation_entry(data) {
                Some((cid, data.frontmatter.date.as_str(), graph.cache_key(cid)))
            } else {
                None
            }
        })
        .collect();
    posts.sort_by_cached_key(|post| {
        (
            std::cmp::Reverse(crate::publication_date::sort_key(post.1)),
            post.2.clone(),
        )
    });
    posts.into_iter().map(|(cid, _, _)| cid).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_time_orders_instants_and_keeps_calendar_dates_in_cards() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("sakka.toml"), "title='Test'\nbase_url=''\n").unwrap();
        let category = tmp.path().join("content/news/general");
        std::fs::create_dir_all(&category).unwrap();
        for (slug, date) in [
            ("early", "2026-01-02T02:00:00+09:00"),
            ("late", "2026-01-01T23:00:53-01:00"),
            ("day", "2026-01-01"),
        ] {
            std::fs::write(
                category.join(format!("{slug}.typ")),
                format!("---\ntitle='{slug}'\ndate='{date}'\n---\nBody"),
            )
            .unwrap();
        }
        let config = crate::config::SiteConfig::load(tmp.path()).unwrap();
        let graph = ContentGraph::load(&tmp.path().join("content"), config, false, None).unwrap();
        let ids = all_public_posts(&graph);
        assert_eq!(
            ids.iter()
                .map(|id| graph.content(*id).slug.as_str())
                .collect::<Vec<_>>(),
            ["late", "early", "day"]
        );
        assert_eq!(
            serde_json::to_value(post_card(&graph, ids[0])).unwrap()["date"],
            "2026-01-01"
        );
        let article =
            serde_json::to_value(articles::post_view_from_content(&graph, ids[0])).unwrap();
        assert_eq!(article["date"], "2026-01-01");
        assert_eq!(article["date_iso"], "2026-01-01T23:00:53-01:00");
    }
    #[test]
    fn cards_expose_authored_credit_without_account_information() {
        let graph = crate::content::graph::build_test_graph();
        let id = all_public_posts(&graph)[0];
        let card = serde_json::to_value(post_card(&graph, id)).unwrap();
        assert_eq!(
            card["byline"],
            graph
                .content(id)
                .frontmatter
                .byline
                .as_deref()
                .unwrap_or_default()
        );
        assert!(card.get("author_id").is_none());
    }
}
