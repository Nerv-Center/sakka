//! Reads and edits one media file's tags, and searches the tags a set of
//! files may be given.
//!
//! `GET` and `PUT /media-tags/{*path}` read and change one file's tags;
//! `POST /media-tag-options` searches the lists usable for the files the
//! caller may edit. Tags are read only by callers who may see the file in
//! the media list, and of those, for a file in a space, by members of the
//! space and instance admins; for a file outside any space, by instance
//! admins and its uploader. [`MediaTagReader`] is the one place that decides
//! this. The public site never shows tags, so no
//! change to them rebuilds it. Writes follow the media write path: the shared
//! lease, a filename claim, and the credential recheck under the write's
//! lock.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::api::access::{self, Need, SpaceScope};
use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_db::tag_lists::{EditError, ListRef, Owner, TagId};

use super::{ApiError, can_edit_media, listing};

/// Most ids `add` or `remove` may each carry.
const MAX_TAG_CHANGES: usize = 100;
/// Most filenames one tag search may name.
const MAX_OPTION_FILES: usize = 5_000;
/// Longest tag search, in characters.
const MAX_QUERY_CHARS: usize = 200;
/// Most tags one search answers.
const MAX_OPTIONS: u64 = 20;

/// Who may read a media file's tags. Caches the caller's role per space and
/// the media list's per-space visibility, so one reader can decide many rows.
pub struct MediaTagReader<'a> {
    state: &'a AppState,
    user: &'a AuthUser,
    is_admin: bool,
    roles: HashMap<String, bool>,
    scopes: HashMap<String, listing::ScopeRead>,
}

impl<'a> MediaTagReader<'a> {
    pub async fn new(state: &'a AppState, user: &'a AuthUser) -> Result<Self, ApiError> {
        Ok(Self {
            state,
            user,
            is_admin: access::is_system_admin(user),
            roles: HashMap::new(),
            scopes: HashMap::new(),
        })
    }

    /// The caller must see the file in the media list (so a reader never
    /// reaches a private file's tags), and then: for a file in a space, hold
    /// a role in that space or be an instance admin; for a file outside any
    /// space, be an instance admin or its uploader.
    pub async fn can_read(&mut self, row: &sakka_db::media::MediaRow) -> Result<bool, ApiError> {
        let visible =
            listing::admin_media_visibility(self.state, self.user, row, &mut self.scopes).await?;
        if visible.is_none() {
            return Ok(false);
        }
        let Some(space) = sakka_media::scoped_prefix(&row.filename) else {
            return Ok(self.is_admin || row.uploaded_by == Some(self.user.id));
        };
        if self.is_admin {
            return Ok(true);
        }
        let has_role = match self.roles.get(space) {
            Some(&has_role) => has_role,
            None => {
                let has_role = sakka_db::permissions::has_any_role_in_space(
                    &self.state.pool,
                    self.user.id,
                    space,
                )
                .await?;
                self.roles.insert(space.to_owned(), has_role);
                has_role
            }
        };
        Ok(has_role)
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MediaTagItem {
    pub id: i64,
    pub list: i64,
    pub kind: i64,
    pub name: String,
    pub hue: String,
    pub list_icon: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RatingOptionItem {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct EditableList {
    pub id: i64,
    pub name: String,
    pub icon: String,
    /// The owning space's slug; `None` for an instance list.
    pub space: Option<String>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MediaTagsResponse {
    /// The file's tags, without its Rating.
    pub tags: Vec<MediaTagItem>,
    /// The file's Rating tag.
    pub rating: Option<i64>,
    pub rating_options: Vec<RatingOptionItem>,
    pub can_edit: bool,
    /// Lists usable for the file that the caller may add tags to.
    pub editable_lists: Vec<EditableList>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagOptionItem {
    pub tag: i64,
    pub list: i64,
    pub list_name: String,
    pub list_icon: String,
    pub kind: i64,
    pub hue: String,
    pub name: String,
    /// The other name that matched, when the name did not.
    pub alias: Option<String>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct MediaTagOptionsResponse {
    pub options: Vec<TagOptionItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaTagsPatch {
    #[serde(default)]
    pub add: Vec<i64>,
    #[serde(default)]
    pub remove: Vec<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaTagOptionsRequest {
    pub filenames: Vec<String>,
    pub q: String,
}

fn require_signed_in(user: &AuthUser) -> Result<(), ApiError> {
    if user.id == 0 {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "authentication required".to_string(),
        ));
    }
    Ok(())
}

/// The file at `path` when the caller may read its tags. A missing file and
/// a hidden one get the same answer.
async fn readable_row(
    state: &AppState,
    user: &AuthUser,
    path: &str,
) -> Result<sakka_db::media::MediaRow, ApiError> {
    let hidden = || ApiError::not_found("Media file not found");
    let Some(row) = sakka_db::media::find(&state.pool, path).await? else {
        return Err(hidden());
    };
    if !MediaTagReader::new(state, user)
        .await?
        .can_read(&row)
        .await?
    {
        return Err(hidden());
    }
    Ok(row)
}

/// The tag change in `body`, or 400.
fn tag_change(body: &MediaTagsPatch) -> Result<(Vec<TagId>, Vec<TagId>), ApiError> {
    let invalid = body.add.len() > MAX_TAG_CHANGES
        || body.remove.len() > MAX_TAG_CHANGES
        || body.add.iter().chain(&body.remove).any(|id| *id <= 0)
        || body.add.iter().any(|id| body.remove.contains(id));
    if invalid {
        return Err(ApiError::bad_request("invalid tag change"));
    }
    Ok((
        body.add.iter().copied().map(TagId).collect(),
        body.remove.iter().copied().map(TagId).collect(),
    ))
}

/// The answer for a store refusal. A tag the file's space cannot use reads
/// as a missing tag, so the answer never names another space's list.
fn media_tag_error(error: EditError) -> ApiError {
    match error {
        EditError::NotInList { .. } | EditError::ListNotUsed { .. } => {
            ApiError::not_found("Tag not found")
        }
        EditError::UnknownMedia => ApiError::not_found("Media file not found"),
        EditError::OneTagPerKind { .. } => {
            ApiError::bad_request("only one tag of this kind fits a media item")
        }
        other => ApiError::internal_fault(other),
    }
}

/// Whether the caller may add tags to `list`: a space list when the caller
/// administers its owner space, an instance list when the caller is an
/// instance admin. `admins` caches the answer per owner space.
async fn may_add_to(
    state: &AppState,
    user: &AuthUser,
    list: &ListRef,
    admins: &mut HashMap<String, bool>,
) -> Result<bool, ApiError> {
    match &list.owner {
        Owner::Instance => Ok(access::is_system_admin(user)),
        Owner::Space(space) => {
            if let Some(&allowed) = admins.get(space) {
                return Ok(allowed);
            }
            let allowed = SpaceScope::lookup(&state.pool, Some(user), space)
                .await?
                .is_some_and(|scope| scope.require(Need::Admin).is_ok());
            admins.insert(space.clone(), allowed);
            Ok(allowed)
        }
    }
}

/// Everything a tags answer holds besides the file's tags. A tag change does
/// not alter any of it, so a `PUT` reads it before the write and reads only
/// the tags inside the write's transaction.
struct TagAnswer {
    locale: String,
    rating_list: sakka_db::tag_lists::ListId,
    rating_options: Vec<RatingOptionItem>,
    can_edit: bool,
    editable_lists: Vec<EditableList>,
}

impl TagAnswer {
    async fn load(
        state: &AppState,
        user: &AuthUser,
        row: &sakka_db::media::MediaRow,
    ) -> Result<Self, ApiError> {
        let can_edit = can_edit_media(&state.pool, user, row).await;
        let locale = sakka_db::tag_lists::site_locale(&state.pool).await?;
        // The connection goes back to the pool before the per-list checks
        // below take their own.
        let (rating_list, rating_options, lists) = {
            let mut conn = state.pool.acquire().await?;
            (
                sakka_db::tag_lists::rating_list(&mut conn).await?,
                sakka_db::tag_lists::rating_options(&mut conn, &locale).await?,
                sakka_db::tag_lists::lists_for_space(
                    &mut conn,
                    sakka_media::scoped_prefix(&row.filename),
                )
                .await?,
            )
        };

        // Lists the caller may add from, when the caller may edit the file.
        // A list owned by a space the caller cannot see by name is left out,
        // so the answer never names that space.
        let mut admins = HashMap::new();
        let mut visible: Option<HashSet<String>> = None;
        let mut editable_lists = Vec::new();
        let lists = if can_edit { lists } else { Vec::new() };
        for list in lists {
            if list.builtin.is_some() || !may_add_to(state, user, &list, &mut admins).await? {
                continue;
            }
            let space = match list.owner {
                Owner::Instance => None,
                Owner::Space(space) => {
                    if visible.is_none() {
                        visible = Some(
                            access::visible_spaces::visible_space_slugs(&state.pool, user).await?,
                        );
                    }
                    if !visible.as_ref().is_some_and(|slugs| slugs.contains(&space)) {
                        continue;
                    }
                    Some(space)
                }
            };
            editable_lists.push(EditableList {
                id: list.id.0,
                name: list.name,
                icon: list.icon,
                space,
            });
        }

        Ok(Self {
            locale,
            rating_list,
            rating_options: rating_options
                .into_iter()
                .map(|option| RatingOptionItem {
                    id: option.tag.0,
                    name: option.name,
                })
                .collect(),
            can_edit,
            editable_lists,
        })
    }

    /// The answer with the file's `stored` tags; the Rating tag goes to
    /// `rating`.
    fn response(self, stored: Vec<sakka_db::tag_lists::MediaTag>) -> MediaTagsResponse {
        let mut tags = Vec::new();
        let mut rating = None;
        for tag in stored {
            if tag.list == self.rating_list {
                rating = Some(tag.tag.0);
                continue;
            }
            tags.push(MediaTagItem {
                id: tag.tag.0,
                list: tag.list.0,
                kind: tag.kind.0,
                name: tag.name,
                hue: tag.hue.as_str().to_owned(),
                list_icon: tag.list_icon,
            });
        }
        MediaTagsResponse {
            tags,
            rating,
            rating_options: self.rating_options,
            can_edit: self.can_edit,
            editable_lists: self.editable_lists,
        }
    }
}

/// The `GET /media-tags` body for `row`, read in the site's locale.
async fn media_tags_response(
    state: &AppState,
    user: &AuthUser,
    row: &sakka_db::media::MediaRow,
) -> Result<MediaTagsResponse, ApiError> {
    let answer = TagAnswer::load(state, user, row).await?;
    let mut conn = state.pool.acquire().await?;
    let stored =
        sakka_db::tag_lists::media_tags_for(&mut conn, &row.filename, &answer.locale).await?;
    Ok(answer.response(stored))
}

/// `GET /api/media-tags/{*path}`
///
/// Returns the file's tags, its Rating, the Rating choices, whether the
/// caller can edit the tags and the lists the caller may create tags in.
/// Unauthenticated callers get 401; missing files and files whose tags the
/// caller may not read get 404.
pub async fn get_media_tags(
    State(state): State<Arc<AppState>>,
    axum::Extension(auth_user): axum::Extension<AuthUser>,
    Path(path): Path<String>,
) -> Result<Json<MediaTagsResponse>, ApiError> {
    require_signed_in(&auth_user)?;
    let row = readable_row(&state, &auth_user, &path).await?;
    Ok(Json(media_tags_response(&state, &auth_user, &row).await?))
}

/// `PUT /api/media-tags/{*path}`
///
/// Adds and removes tags on one file and answers with the `GET` body.
/// Unauthenticated callers get 401; hidden files get 404; callers without
/// the edit right get 403; an invalid change gets 400; a tag the file's
/// space does not use gets 404.
pub async fn set_media_tags(
    State(state): State<Arc<AppState>>,
    axum::Extension(auth_user): axum::Extension<AuthUser>,
    headers: HeaderMap,
    Path(path): Path<String>,
    Json(body): Json<MediaTagsPatch>,
) -> Result<Json<MediaTagsResponse>, ApiError> {
    let lease = super::operations::lease(&state).await?;
    crate::api::mutation::run_owned(set_media_tags_owned(
        state, auth_user, headers, path, body, lease,
    ))
    .await
}

/// [`set_media_tags`], under `_lease` from its first check to the claim's
/// resolution. It runs in a task the request does not own, so a dropped
/// request cannot leave the filename claim unresolved.
async fn set_media_tags_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    path: String,
    body: MediaTagsPatch,
    _lease: crate::mutation_store::ReadGate,
) -> Result<Json<MediaTagsResponse>, ApiError> {
    require_signed_in(&auth_user)?;
    let row = readable_row(&state, &auth_user, &path).await?;
    if !can_edit_media(&state.pool, &auth_user, &row).await {
        return Err(ApiError::forbidden(
            "insufficient permission to edit this file's tags",
        ));
    }
    let (add, remove) = tag_change(&body)?;
    if add.is_empty() && remove.is_empty() {
        return Ok(Json(media_tags_response(&state, &auth_user, &row).await?));
    }
    let answer = TagAnswer::load(&state, &auth_user, &row).await?;
    let presenting_hash = crate::api::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?;
    let mut claim = super::operations::claim_current(
        &state,
        &auth_user,
        &headers,
        std::slice::from_ref(&path),
        false,
        sakka_db::media::uploads::MutationPurpose::Metadata,
    )
    .await?;
    claim.storage_confirmed();
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-tags-final", &auth_user.username).await;
    let (mut tx, _) = claim.begin_naming(Some(auth_user.id)).await?;
    let rejection = super::operations::refusal(
        sakka_db::media::uploads::authorize_mutation(
            &mut tx,
            sakka_db::grant_authority::GrantActor::Personal {
                user_id: auth_user.id,
                presenting_hash: &presenting_hash,
            },
            sakka_db::media::uploads::MutationPurpose::Metadata,
            std::slice::from_ref(&path),
        )
        .await?,
    );
    if let Some(error) = rejection {
        drop(tx);
        claim.finish_unchanged().await?;
        return Err(error);
    }
    claim.verify(&mut tx).await?;
    let tagged =
        sakka_db::tag_lists::set_media_tags_in(&mut tx, &path, &add, &remove, Some(auth_user.id))
            .await;
    let stored = match tagged {
        Ok(()) => sakka_db::tag_lists::media_tags_for(&mut tx, &path, &answer.locale)
            .await
            .map_err(ApiError::from),
        Err(edit) => Err(media_tag_error(edit)),
    };
    let stored = match stored {
        Ok(stored) => stored,
        Err(error) => {
            drop(tx);
            claim.finish_unchanged().await?;
            return Err(error);
        }
    };
    claim.keep_encodes(&mut tx).await?;
    claim.release(&mut tx, true).await?;
    tx.commit().await?;
    claim.committed();
    Ok(Json(answer.response(stored)))
}

/// `POST /api/media-tag-options`
///
/// Searches the tags of every list usable for the named files the caller may
/// edit, Rating left out. Files that do not exist or that the caller may not
/// edit add no lists. Unauthenticated callers get 401; no filenames, more
/// than 5,000, or a search longer than 200 characters get 400.
pub async fn media_tag_options(
    State(state): State<Arc<AppState>>,
    axum::Extension(auth_user): axum::Extension<AuthUser>,
    Json(body): Json<MediaTagOptionsRequest>,
) -> Result<Json<MediaTagOptionsResponse>, ApiError> {
    require_signed_in(&auth_user)?;
    if body.filenames.is_empty()
        || body.filenames.len() > MAX_OPTION_FILES
        || body.q.chars().count() > MAX_QUERY_CHARS
    {
        return Err(ApiError::bad_request("invalid tag search"));
    }
    if body.q.trim().is_empty() {
        return Ok(Json(MediaTagOptionsResponse {
            options: Vec::new(),
        }));
    }

    let names: Vec<String> = body
        .filenames
        .iter()
        .collect::<HashSet<_>>()
        .into_iter()
        .cloned()
        .collect();
    let rows = sakka_db::media::find_many(&state.pool, &names).await?;
    let mut editable_spaces: HashMap<String, bool> = HashMap::new();
    let mut places: HashSet<Option<String>> = HashSet::new();
    let mut editable_files: Vec<String> = Vec::new();
    for row in rows.values() {
        let place = sakka_media::scoped_prefix(&row.filename);
        let editable = match place {
            Some(space) => match editable_spaces.get(space) {
                Some(&editable) => editable,
                None => {
                    let editable = can_edit_media(&state.pool, &auth_user, row).await;
                    editable_spaces.insert(space.to_owned(), editable);
                    editable
                }
            },
            None => can_edit_media(&state.pool, &auth_user, row).await,
        };
        if editable {
            places.insert(place.map(str::to_owned));
            editable_files.push(row.filename.clone());
        }
    }

    let locale = sakka_db::tag_lists::site_locale(&state.pool).await?;
    let mut conn = state.pool.acquire().await?;
    let mut lists: BTreeMap<i64, ListRef> = BTreeMap::new();
    for place in &places {
        for list in sakka_db::tag_lists::lists_for_space(&mut conn, place.as_deref()).await? {
            if list.builtin.is_none() {
                lists.insert(list.id.0, list);
            }
        }
    }
    let ids: Vec<_> = lists.values().map(|list| list.id).collect();
    // Only files the caller can edit count: a tag missing from the options
    // must not tell them what a file they cannot edit carries.
    let found = sakka_db::tag_lists::tag_options(
        &mut conn,
        &ids,
        &locale,
        &body.q,
        MAX_OPTIONS,
        &editable_files,
    )
    .await?;
    let options = found
        .into_iter()
        .filter_map(|option| {
            let list = lists.get(&option.list.0)?;
            Some(TagOptionItem {
                tag: option.tag.0,
                list: option.list.0,
                list_name: list.name.clone(),
                list_icon: list.icon.clone(),
                kind: option.kind.0,
                hue: option.hue.as_str().to_owned(),
                name: option.name,
                alias: option.alias,
            })
        })
        .collect();
    Ok(Json(MediaTagOptionsResponse { options }))
}

#[cfg(test)]
mod tests;
