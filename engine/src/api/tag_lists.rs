//! Tag list pages and the list editor: `/admin/tag-lists` for instance admins
//! and `/settings/space/{space}/tag-lists` for space admins.
//!
//! The list pages show the lists a place uses and the ones offered to it;
//! the attachment routes add and remove a list another owner offers. Every
//! editor route exists under both prefixes and reaches only the lists of its
//! owner: instance lists, Rating included, under `/admin`, and lists the
//! named space owns under the space path. Any other list, a missing one
//! included, answers 404 "Tag list not found"; a kind or tag of another list
//! answers 404 "Kind not found" or "Tag not found". Both checks run before
//! anything is written.
//!
//! No response names a space the caller cannot see (a listed space, or one
//! where the caller holds a role; instance admins get no other spaces).
//! Offers, attachments and owners in other spaces are counted, never named,
//! and an offer to a hidden space answers as one to a missing space.
//!
//! Each write is one transaction opened by
//! [`WriteAuthority`](crate::api::write_authority::WriteAuthority), which
//! rechecks the route's level; nothing runs after its commit, so a dropped
//! request leaves no change. Names are read and written in the site's
//! locale. No route writes audit rows.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::routing::{get, patch, post, put};
use serde::{Deserialize, Serialize};

use crate::api::ApiError;
use crate::api::access::visible_spaces::{is_visible, role_space_slugs};
use crate::api::auth::AuthUser;
use crate::serve::AppState;

mod editor;
mod errors;
mod instance;
mod space;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use editor::{
    EditorListResponse, ListSpacesResponse, TagImpactResponse, TagListDeleteImpactResponse,
    TagPageResponse,
};
#[cfg(test)]
pub use instance::InstanceTagListsResponse;
#[cfg(test)]
pub use space::{SpaceTagListsResponse, TagListAttachmentResponse};

/// The answer for a list the route cannot reach, and for a missing one.
const LIST_NOT_FOUND: &str = "Tag list not found";

/// The id of a created list, kind or tag.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagListCreatedId {
    pub id: i64,
}

/// A space the caller can see.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SpaceName {
    pub slug: String,
    pub name: String,
}

/// A request body that names a new list.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NameBody {
    name: String,
}

/// The spaces the caller can see, by slug with their names, read once per
/// request.
struct VisibleSpaces {
    names: HashMap<String, String>,
}

impl VisibleSpaces {
    async fn load(state: &AppState, user: &AuthUser) -> Result<Self, ApiError> {
        let with_role = role_space_slugs(&state.pool, user).await?;
        let names = sakka_db::spaces::list(&state.pool)
            .await?
            .into_iter()
            .filter(|space| is_visible(space, &with_role))
            .map(|space| (space.slug, space.name))
            .collect();
        Ok(Self { names })
    }

    fn sees(&self, slug: &str) -> bool {
        self.names.contains_key(slug)
    }

    /// `slug` with its name. Call only for a slug the caller [sees](Self::sees).
    fn named(&self, slug: String) -> SpaceName {
        let name = self
            .names
            .get(&slug)
            .cloned()
            .unwrap_or_else(|| slug.clone());
        SpaceName { slug, name }
    }
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/admin/tag-lists",
            get(instance::list).post(instance::create),
        )
        .route(
            "/admin/tag-lists/{list}",
            get(editor::show)
                .patch(editor::update_list)
                .delete(editor::delete_list),
        )
        .route(
            "/admin/tag-lists/{list}/delete-impact",
            get(editor::list_impact),
        )
        .route("/admin/tag-lists/{list}/kinds", post(editor::create_kind))
        .route(
            "/admin/tag-lists/{list}/kinds/{kind}",
            patch(editor::update_kind),
        )
        .route(
            "/admin/tag-lists/{list}/tags",
            get(editor::search).post(editor::create_tag),
        )
        .route(
            "/admin/tag-lists/{list}/tags/{tag}",
            patch(editor::update_tag).delete(editor::delete_tag),
        )
        .route(
            "/admin/tag-lists/{list}/tags/{tag}/impact",
            get(editor::tag_impact),
        )
        .route(
            "/admin/tag-lists/{list}/tags/{tag}/merge",
            post(editor::merge_tag),
        )
        .route("/admin/tag-lists/{list}/spaces", get(editor::spaces))
        .route(
            "/admin/tag-lists/{list}/offers/{target}",
            post(editor::offer).delete(editor::withdraw),
        )
        .route(
            "/admin/tag-lists/{list}/offered-to-all",
            put(instance::set_offered_to_all),
        )
        .route(
            "/settings/space/{space}/tag-lists",
            get(space::list).post(space::create),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/attachment",
            get(space::attachment)
                .post(space::attach)
                .delete(space::detach),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}",
            get(editor::show)
                .patch(editor::update_list)
                .delete(editor::delete_list),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/delete-impact",
            get(editor::list_impact),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/kinds",
            post(editor::create_kind),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/kinds/{kind}",
            patch(editor::update_kind),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/tags",
            get(editor::search).post(editor::create_tag),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/tags/{tag}",
            patch(editor::update_tag).delete(editor::delete_tag),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/tags/{tag}/impact",
            get(editor::tag_impact),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/tags/{tag}/merge",
            post(editor::merge_tag),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/spaces",
            get(editor::spaces),
        )
        .route(
            "/settings/space/{space}/tag-lists/{list}/offers/{target}",
            post(editor::offer).delete(editor::withdraw),
        )
}
