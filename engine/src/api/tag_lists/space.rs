//! `/settings/space/{space}/tag-lists`: the lists a space uses and the ones
//! offered to it, creating a list the space owns, and adding and removing
//! a list another owner offers.
//!
//! The attachment routes reach Rating, the space's own lists, the lists it
//! added and the ones offered to it; any other list answers 404 "Tag list
//! not found", as a missing one does.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use sakka_db::content_references::Connection;
use sakka_db::tag_lists::{self as store, ListId, ListRef, Owner};

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::responses::OkResponse;
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;

use super::errors::edit_error;
use super::{LIST_NOT_FOUND, NameBody, SpaceName, TagListCreatedId, VisibleSpaces};

/// Who owns a list, as a space's Tag lists page shows it. Another space is
/// named only when the caller can see it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ListOwner {
    Instance,
    ThisSpace,
    Space { slug: String, name: String },
    HiddenSpace,
}

/// One list on a space's Tag lists page.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SpaceListRow {
    pub id: i64,
    pub name: String,
    pub icon: String,
    /// The built-in list's identifier (`rating`); `None` for other lists.
    pub builtin: Option<String>,
    pub tags: u64,
    pub owner: ListOwner,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SpaceTagListsResponse {
    /// Lists the space uses: Rating, its own lists and the lists it added.
    pub lists: Vec<SpaceListRow>,
    /// Lists offered to the space that it has not added.
    pub offered: Vec<SpaceListRow>,
}

/// Files of the space that carry the list's tags.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagListAttachmentResponse {
    pub media_items: u64,
}

fn owner(list: &ListRef, space: &str, spaces: &VisibleSpaces) -> ListOwner {
    match &list.owner {
        Owner::Instance => ListOwner::Instance,
        Owner::Space(owner) if owner == space => ListOwner::ThisSpace,
        Owner::Space(owner) if spaces.sees(owner) => {
            let SpaceName { slug, name } = spaces.named(owner.clone());
            ListOwner::Space { slug, name }
        }
        Owner::Space(_) => ListOwner::HiddenSpace,
    }
}

async fn rows(
    conn: &mut Connection,
    lists: Vec<ListRef>,
    space: &str,
    spaces: &VisibleSpaces,
) -> Result<Vec<SpaceListRow>, ApiError> {
    let mut rows = Vec::with_capacity(lists.len());
    for list in lists {
        rows.push(SpaceListRow {
            id: list.id.0,
            tags: store::tag_count(conn, list.id).await?,
            owner: owner(&list, space, spaces),
            name: list.name,
            icon: list.icon,
            builtin: list.builtin,
        });
    }
    Ok(rows)
}

/// `GET /api/settings/space/{space}/tag-lists`
///
/// The lists the space uses and the lists offered to it.
pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<SpaceTagListsResponse>, ApiError> {
    let spaces = VisibleSpaces::load(&state, &user).await?;
    let mut conn = state.pool.acquire().await?;
    let used = store::lists_for_space(&mut conn, Some(&space)).await?;
    let offered = store::offered_lists(&mut conn, &space).await?;
    Ok(Json(SpaceTagListsResponse {
        lists: rows(&mut conn, used, &space, &spaces).await?,
        offered: rows(&mut conn, offered, &space, &spaces).await?,
    }))
}

/// `POST /api/settings/space/{space}/tag-lists`
///
/// Creates a list the space owns, with its General kind.
pub(super) async fn create(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(space): Path<String>,
    Json(body): Json<NameBody>,
) -> Result<Json<TagListCreatedId>, ApiError> {
    let locale = store::site_locale(&state.pool).await?;
    let mut write = authority.begin(&state).await?;
    let list = store::create_list(&mut write, &Owner::Space(space), &body.name, &locale)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(TagListCreatedId { id: list.0 }))
}

/// The list when `space` uses it or it is offered to `space`; any other
/// list, and a missing one, answers 404.
async fn reachable(state: &AppState, space: &str, list: i64) -> Result<ListId, ApiError> {
    let list = ListId(list);
    let mut conn = state.pool.acquire().await?;
    let used = store::lists_for_space(&mut conn, Some(space)).await?;
    if used.iter().any(|found| found.id == list) {
        return Ok(list);
    }
    let offered = store::offered_lists(&mut conn, space).await?;
    if offered.iter().any(|found| found.id == list) {
        return Ok(list);
    }
    Err(ApiError::not_found(LIST_NOT_FOUND))
}

/// `GET /api/settings/space/{space}/tag-lists/{list}/attachment`
///
/// How many of the space's files carry the list's tags, for the Remove
/// confirmation.
pub(super) async fn attachment(
    State(state): State<Arc<AppState>>,
    Path((space, list)): Path<(String, i64)>,
) -> Result<Json<TagListAttachmentResponse>, ApiError> {
    let list = reachable(&state, &space, list).await?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(TagListAttachmentResponse {
        media_items: store::items_in_space(&mut conn, list, &space).await?,
    }))
}

/// `POST /api/settings/space/{space}/tag-lists/{list}/attachment`
///
/// Adds a list offered to the space; the tags its files carry from the list
/// show again.
pub(super) async fn attach(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path((space, list)): Path<(String, i64)>,
) -> Result<Json<OkResponse>, ApiError> {
    let list = reachable(&state, &space, list).await?;
    let mut write = authority.begin(&state).await?;
    let user = write.user_id();
    store::add_to_space(&mut write, list, &space, user)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

/// `DELETE /api/settings/space/{space}/tag-lists/{list}/attachment`
///
/// Removes a list from the space. Its tags stay on the space's files,
/// hidden until the list is added again.
pub(super) async fn detach(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path((space, list)): Path<(String, i64)>,
) -> Result<Json<OkResponse>, ApiError> {
    let list = reachable(&state, &space, list).await?;
    let mut write = authority.begin(&state).await?;
    store::remove_from_space(&mut write, list, &space)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}
