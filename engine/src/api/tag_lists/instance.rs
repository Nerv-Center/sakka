//! `/admin/tag-lists`: the instance's lists, creating one, and offering one
//! to every space.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};

use sakka_db::tag_lists::{self as store, Owner};

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::responses::OkResponse;
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;

use super::editor::{EditorScope, owned_list};
use super::errors::edit_error;
use super::{NameBody, SpaceName, TagListCreatedId, VisibleSpaces};

/// One instance list on the Tag lists page.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct InstanceListRow {
    pub id: i64,
    pub name: String,
    pub icon: String,
    /// The built-in list's identifier (`rating`); `None` for other lists.
    pub builtin: Option<String>,
    pub tags: u64,
    /// Spaces that added the list or whose files carry its tags.
    pub spaces_using: u64,
    pub offered_to_all: bool,
    /// Spaces the list is offered to that the caller can see.
    pub offered_to: Vec<SpaceName>,
    /// Spaces the list is offered to that the caller cannot see.
    pub hidden_offers: u64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct InstanceTagListsResponse {
    pub lists: Vec<InstanceListRow>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OfferedToAllBody {
    on: bool,
}

/// `GET /api/admin/tag-lists`
///
/// Lists the instance's lists, Rating included. Offers to spaces the caller
/// cannot see are counted, not named.
pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<AuthUser>,
) -> Result<Json<InstanceTagListsResponse>, ApiError> {
    let spaces = VisibleSpaces::load(&state, &user).await?;
    let mut conn = state.pool.acquire().await?;
    let lists = store::lists_for_space(&mut conn, None).await?;
    let mut rows = Vec::with_capacity(lists.len());
    for list in lists {
        let (seen, hidden): (Vec<String>, Vec<String>) = store::offers(&mut conn, list.id)
            .await?
            .into_iter()
            .partition(|slug| spaces.sees(slug));
        rows.push(InstanceListRow {
            id: list.id.0,
            tags: store::tag_count(&mut conn, list.id).await?,
            spaces_using: store::other_spaces_using(&mut conn, list.id).await?,
            name: list.name,
            icon: list.icon,
            builtin: list.builtin,
            offered_to_all: list.offered_to_all,
            offered_to: seen.into_iter().map(|slug| spaces.named(slug)).collect(),
            hidden_offers: hidden.len() as u64,
        });
    }
    Ok(Json(InstanceTagListsResponse { lists: rows }))
}

/// `POST /api/admin/tag-lists`
///
/// Creates an instance list with its General kind.
pub(super) async fn create(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Json(body): Json<NameBody>,
) -> Result<Json<TagListCreatedId>, ApiError> {
    let locale = store::site_locale(&state.pool).await?;
    let mut write = authority.begin(&state).await?;
    let list = store::create_list(&mut write, &Owner::Instance, &body.name, &locale)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(TagListCreatedId { id: list.0 }))
}

/// `PUT /api/admin/tag-lists/{list}/offered-to-all`
///
/// Offers an instance list to every space, or stops that; turning it off
/// removes the list from spaces without their own offer. A space's list
/// answers 404.
pub(super) async fn set_offered_to_all(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(list): Path<i64>,
    Json(body): Json<OfferedToAllBody>,
) -> Result<Json<OkResponse>, ApiError> {
    let list = owned_list(&state, &EditorScope::Instance, list).await?.id;
    let mut write = authority.begin(&state).await?;
    store::set_offered_to_all(&mut write, list, body.on)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}
