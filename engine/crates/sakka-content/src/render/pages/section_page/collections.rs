//! Prepare public feed selections once per document, including legacy ordered
//! consumption. Listing preparation never renders or compiles article bodies.

use super::*;
use crate::page_document::{PostsAllocation, PostsSource};
use std::collections::{HashMap, HashSet};

pub(super) fn public_posts(graph: &ContentGraph, owner: owner::Owner<'_>) -> Vec<ContentId> {
    let mut posts = all_public_posts(graph);
    // An unlisted space has a public URL, but its posts must not enter another
    // owner's global feeds. Its own Portal may show its public articles.
    if let Some(id) = owner.space()
        && graph.space(id).config.visibility
            == crate::content::space_visibility::SpaceVisibility::Unlisted
    {
        posts.extend(
            graph
                .categories_of(id)
                .iter()
                .flat_map(|(id, _)| graph.contents_of(*id))
                .filter_map(|(id, data)| articles::public_navigation_entry(data).then_some(id)),
        );
    }
    posts.sort_by_cached_key(|id| {
        (
            std::cmp::Reverse(crate::publication_date::sort_key(
                &graph.content(*id).frontmatter.date,
            )),
            graph.cache_key(*id),
        )
    });
    posts
}

pub(super) fn prepare(
    graph: &ContentGraph,
    document: &PageDocument,
    public: &[ContentId],
    owner: owner::Owner<'_>,
) -> Result<(HashMap<String, Vec<ContentId>>, usize)> {
    let space_slug = owner.space().map(|id| graph.space(id).slug.as_str());
    let mut remaining = public.to_vec();
    remaining.sort_by_key(|id| std::cmp::Reverse(graph.content(*id).frontmatter.sticky));
    let mut collections = HashMap::new();
    let mut page_count = 1;
    for section in document.all_sections()? {
        let (mut selected, count, consumes, paginated) = match &section.props {
            PageSectionProps::Posts {
                allocation,
                count,
                pagination,
                space,
                source,
                ..
            } => {
                let mut selected =
                    pagination::select_collection_posts(graph, &section.props, public);
                if !matches!(source, PostsSource::Featured)
                    && space.as_deref().is_none_or(str::is_empty)
                {
                    selected.retain(|id| {
                        space_slug
                            .is_none_or(|slug| graph.parent_space_of_content(*id).1.slug == slug)
                    });
                }
                if *allocation == PostsAllocation::Remaining {
                    if matches!(source, PostsSource::Featured) {
                        let available: HashSet<_> = remaining.iter().copied().collect();
                        selected.retain(|id| available.contains(id));
                    } else {
                        let wanted: HashSet<_> = selected.into_iter().collect();
                        selected = remaining
                            .iter()
                            .copied()
                            .filter(|id| wanted.contains(id))
                            .collect();
                    }
                }
                (
                    selected,
                    count.map(|n| n as usize),
                    *allocation == PostsAllocation::Remaining,
                    *pagination,
                )
            }
            PageSectionProps::FeaturedPosts { feature } => {
                let selected = match feature.source.as_str() {
                    "picked" => {
                        let allowed: HashSet<_> = remaining.iter().copied().collect();
                        feature
                            .slugs
                            .iter()
                            .filter_map(|path| find_post_by_path(graph, path))
                            .filter(|id| allowed.contains(id))
                            .collect()
                    }
                    "spaces" => vec![],
                    _ => remaining
                        .iter()
                        .copied()
                        .filter(|id| {
                            space_slug.is_none_or(|slug| {
                                graph.parent_space_of_content(*id).1.slug == slug
                            })
                        })
                        .collect(),
                };
                (selected, Some(feature.limit as usize), true, false)
            }
            _ => continue,
        };
        if consumes {
            let mut unique = HashSet::new();
            selected.retain(|id| unique.insert(*id));
        }
        if paginated {
            page_count = selected
                .len()
                .div_ceil(count.expect("validated paginated count"))
                .max(1);
        } else {
            selected = home::take_posts(&mut selected, count);
        }
        if consumes {
            let used: HashSet<_> = selected.iter().copied().collect();
            remaining.retain(|id| !used.contains(id));
        }
        collections.insert(section.id.clone(), selected);
    }
    Ok((collections, page_count))
}
