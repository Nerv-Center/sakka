//! Lightweight public post projections for homepage and section collections.
//! Body and table-of-contents rendering stays in the article renderer.
use crate::render::pages::*;

/// Lightweight post card for home page sections (no body/toc).
#[derive(Serialize, Clone)]
pub(super) struct PostCard {
    pub(super) title: String,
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
        date: data.frontmatter.date.clone(),
        summary: data.frontmatter.summary.clone().unwrap_or_default(),
        url,
        cover: data.frontmatter.cover.as_deref()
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
    let mut posts: Vec<(ContentId, &str)> = graph
        .all_content()
        .into_iter()
        .filter_map(|(cid, space_id, _)| {
            let space = graph.space(space_id);
            if !space.config.is_public() {
                return None;
            }
            let data = graph.content(cid);
            if data.frontmatter.visibility == "public" {
                Some((cid, data.frontmatter.date.as_str()))
            } else {
                None
            }
        })
        .collect();
    posts.sort_by(|a, b| b.1.cmp(a.1));
    posts.into_iter().map(|(cid, _)| cid).collect()
}

