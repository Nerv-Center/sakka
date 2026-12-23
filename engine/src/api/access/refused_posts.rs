//! Which file posts of a space their publication time does not publish.
//!
//! Lists made from the files under `content/` know a post's publication time
//! but not its author. [`RefusedPosts`] reads the space's refused addresses in
//! one query, by the rule the site build and `sakka_db::reach` use, so a post
//! of a disabled account or of an author without a write role stays out of
//! those lists from its publication time on, before the scheduler has made it
//! a draft.

use std::collections::BTreeSet;

use sakka_db::post_documents::PostLocation;

use crate::api::ApiError;

/// The posts of one space whose author may no longer publish them.
#[derive(Default)]
pub(crate) struct RefusedPosts {
    space: String,
    posts: BTreeSet<PostLocation>,
}

impl RefusedPosts {
    pub(crate) async fn in_space(
        pool: &sakka_db::Pool,
        space: &str,
    ) -> Result<RefusedPosts, ApiError> {
        Ok(RefusedPosts {
            space: space.to_owned(),
            posts: sakka_db::post_schedules::refused_authors_in_space(pool, space).await?,
        })
    }

    /// Whether `publish_at`, the publication time in the file of
    /// `category/slug`, keeps the post from being public.
    pub(crate) fn hold_back(&self, category: &str, slug: &str, publish_at: Option<&str>) -> bool {
        sakka_content::content::publish_at::hidden_by_publish_at(publish_at)
            || (publish_at.is_some_and(|time| !time.is_empty())
                && self.posts.contains(&PostLocation {
                    space: self.space.clone(),
                    category: category.to_owned(),
                    slug: slug.to_owned(),
                }))
    }
}
