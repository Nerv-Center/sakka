//! The list editor, under `/admin/tag-lists/{list}` and
//! `/settings/space/{space}/tag-lists/{list}`. Each handler serves both
//! prefixes: the `{space}` parameter, when the route has one, makes the
//! space the owner the list must have, and its absence the instance.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};

use sakka_db::authorized::Authorized;
use sakka_db::content_references::Connection;
use sakka_db::tag_lists::{
    self as store, Cardinality, KindHue, KindId, KindPatch, ListId, ListRef, OtherSpaces, Owner,
    TagId, TagQuery,
};

use crate::api::ApiError;
use crate::api::access::{self, visible_spaces::visible_space_slugs};
use crate::api::auth::AuthUser;
use crate::api::pagination::clamp_page;
use crate::api::responses::OkResponse;
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;

use super::errors::{edit_error, missing};
use super::{LIST_NOT_FOUND, SpaceName, TagListCreatedId, VisibleSpaces};

/// Longest tag search, in characters.
const MAX_QUERY_CHARS: usize = 200;
/// Tags one page holds when the request names no limit, and at most.
const DEFAULT_PAGE: i64 = 50;
const MAX_PAGE: i64 = 100;
/// Alias and implication changes one tag update may carry, in all. Every
/// change is a statement inside the write transaction.
const MAX_TAG_CHANGES: usize = 100;

/// Whose lists an editor route reaches.
#[derive(Debug)]
pub(super) enum EditorScope {
    /// `/admin`: instance lists, Rating included.
    Instance,
    /// `/settings/space/{space}`: lists this space owns.
    Space(String),
}

impl EditorScope {
    fn of(space: Option<String>) -> Self {
        space.map_or(Self::Instance, Self::Space)
    }

    fn owns(&self, list: &ListRef) -> bool {
        match (self, &list.owner) {
            (Self::Instance, Owner::Instance) => true,
            (Self::Space(space), Owner::Space(owner)) => space == owner,
            _ => false,
        }
    }

    /// Whether a delete or merge may go ahead while other spaces use the
    /// list: always under `/admin`; under a space path only for an instance
    /// admin, read inside the write.
    async fn other_spaces(&self, write: &mut Authorized) -> Result<OtherSpaces, ApiError> {
        let allowed = match self {
            Self::Instance => true,
            Self::Space(_) => write.is_admin().await?,
        };
        Ok(if allowed {
            OtherSpaces::Allow
        } else {
            OtherSpaces::Refuse
        })
    }
}

/// `{list}`, under `/admin` or a space path.
#[derive(Debug, Deserialize)]
pub(super) struct ListPath {
    #[serde(default)]
    space: Option<String>,
    list: i64,
}

/// `{list}/kinds/{kind}`.
#[derive(Debug, Deserialize)]
pub(super) struct KindPath {
    #[serde(default)]
    space: Option<String>,
    list: i64,
    kind: i64,
}

/// `{list}/tags/{tag}`.
#[derive(Debug, Deserialize)]
pub(super) struct TagPath {
    #[serde(default)]
    space: Option<String>,
    list: i64,
    tag: i64,
}

/// `{list}/offers/{target}`.
#[derive(Debug, Deserialize)]
pub(super) struct OfferPath {
    #[serde(default)]
    space: Option<String>,
    list: i64,
    target: String,
}

/// The list `list` when `scope` owns it. Any other list, and a missing one,
/// answers 404 "Tag list not found".
pub(super) async fn owned_list(
    state: &AppState,
    scope: &EditorScope,
    list: i64,
) -> Result<ListRef, ApiError> {
    let mut conn = state.pool.acquire().await?;
    match store::find_list(&mut conn, ListId(list)).await? {
        Some(found) if scope.owns(&found) => Ok(found),
        _ => Err(ApiError::not_found(LIST_NOT_FOUND)),
    }
}

/// 404 "Kind not found" unless `kind` belongs to `list`.
async fn require_kind(conn: &mut Connection, list: ListId, kind: i64) -> Result<(), ApiError> {
    if store::kind_in_list(conn, list, store::KindId(kind)).await? {
        Ok(())
    } else {
        Err(ApiError::not_found(missing("kind")))
    }
}

/// 404 "Tag not found" unless every id in `tags` belongs to `list`.
async fn require_tags(conn: &mut Connection, list: ListId, tags: &[i64]) -> Result<(), ApiError> {
    let tags: Vec<store::TagId> = tags.iter().copied().map(store::TagId).collect();
    if store::tags_in_list(conn, list, &tags).await? {
        Ok(())
    } else {
        Err(ApiError::not_found(missing("tag")))
    }
}

/// [`owned_list`], then [`require_tags`] for `tags`.
async fn owned_list_with_tags(
    state: &AppState,
    scope: &EditorScope,
    list: i64,
    tags: &[i64],
) -> Result<ListRef, ApiError> {
    let found = owned_list(state, scope, list).await?;
    let mut conn = state.pool.acquire().await?;
    require_tags(&mut conn, found.id, tags).await?;
    Ok(found)
}

/// Who owns the list, as the editor shows it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditorOwner {
    Instance,
    Space,
}

/// One kind of the list.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct KindItem {
    pub id: i64,
    /// The key `kind:` searches use; it never changes.
    pub key: String,
    pub name: String,
    pub hue: String,
    /// `one` or `many`.
    pub cardinality: String,
    pub sort: i64,
    pub tags: u64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct EditorListResponse {
    pub id: i64,
    pub name: String,
    pub icon: String,
    /// The built-in list's identifier (`rating`); `None` for other lists.
    pub builtin: Option<String>,
    pub owner: EditorOwner,
    pub offered_to_all: bool,
    pub tags: u64,
    pub kinds: Vec<KindItem>,
    /// Spaces, and root files counted as one, that use the list.
    pub other_spaces_using: u64,
    /// Whether the caller may delete the list and delete or merge its tags.
    pub can_delete_or_merge: bool,
}

/// `GET /api/admin/tag-lists/{list}` and
/// `GET /api/settings/space/{space}/tag-lists/{list}`
///
/// The list with its kinds, for the editor.
pub(super) async fn show(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<AuthUser>,
    Path(path): Path<ListPath>,
) -> Result<Json<EditorListResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?;
    let locale = store::site_locale(&state.pool).await?;
    let mut conn = state.pool.acquire().await?;
    let tags = store::tag_count(&mut conn, list.id).await?;
    let kinds = store::kinds(&mut conn, list.id, &locale).await?;
    let other_spaces_using = store::other_spaces_using(&mut conn, list.id).await?;
    let can_delete_or_merge = list.builtin.is_none()
        && match scope {
            EditorScope::Instance => true,
            EditorScope::Space(_) => access::is_system_admin(&user) || other_spaces_using == 0,
        };
    Ok(Json(EditorListResponse {
        id: list.id.0,
        name: list.name,
        icon: list.icon,
        builtin: list.builtin,
        owner: match list.owner {
            Owner::Instance => EditorOwner::Instance,
            Owner::Space(_) => EditorOwner::Space,
        },
        offered_to_all: list.offered_to_all,
        tags,
        kinds: kinds
            .into_iter()
            .map(|kind| KindItem {
                id: kind.id.0,
                key: kind.key,
                name: kind.name,
                hue: kind.hue.as_str().to_owned(),
                cardinality: kind.cardinality.as_str().to_owned(),
                sort: kind.sort,
                tags: kind.tags,
            })
            .collect(),
        other_spaces_using,
        can_delete_or_merge,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ListPatch {
    name: Option<String>,
    icon: Option<String>,
}

/// `PATCH /api/admin/tag-lists/{list}` and the space path
///
/// Renames the list and changes its icon, in one transaction.
pub(super) async fn update_list(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<ListPath>,
    Json(body): Json<ListPatch>,
) -> Result<Json<OkResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    let mut write = authority.begin(&state).await?;
    if let Some(name) = &body.name {
        store::rename_list(&mut write, list, name)
            .await
            .map_err(edit_error)?;
    }
    if let Some(icon) = &body.icon {
        store::set_icon(&mut write, list, icon)
            .await
            .map_err(edit_error)?;
    }
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

/// `DELETE /api/admin/tag-lists/{list}` and the space path
///
/// Deletes the list with its tags, offers, attachments and every file's
/// tags from it. Under a space path, a list another space uses answers 403
/// unless the caller is an instance admin.
pub(super) async fn delete_list(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<ListPath>,
) -> Result<Json<OkResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    let mut write = authority.begin(&state).await?;
    let others = scope.other_spaces(&mut write).await?;
    store::delete_list(&mut write, list, others)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagListDeleteImpactResponse {
    pub tags: u64,
    /// Files in spaces the caller can see, and root files, that lose tags.
    pub visible_items: u64,
    /// Files in other spaces that lose tags.
    pub other_items: u64,
    /// Other spaces holding those files.
    pub other_spaces: u64,
}

/// `GET /api/admin/tag-lists/{list}/delete-impact` and the space path
///
/// What deleting the list removes, for its confirmation. Spaces the caller
/// cannot see are counted, not named.
pub(super) async fn list_impact(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<AuthUser>,
    Path(path): Path<ListPath>,
) -> Result<Json<TagListDeleteImpactResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    let visible = visible_space_slugs(&state.pool, &user).await?;
    let mut conn = state.pool.acquire().await?;
    let impact = store::list_impact(&mut conn, list, &visible).await?;
    Ok(Json(TagListDeleteImpactResponse {
        tags: impact.tags,
        visible_items: impact.visible_items,
        other_items: impact.other_items,
        other_spaces: impact.other_spaces,
    }))
}

/// How many tags of a kind one file may carry.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum KindCardinality {
    One,
    Many,
}

impl From<KindCardinality> for Cardinality {
    fn from(cardinality: KindCardinality) -> Self {
        match cardinality {
            KindCardinality::One => Cardinality::One,
            KindCardinality::Many => Cardinality::Many,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewKind {
    name: String,
    cardinality: KindCardinality,
}

/// `POST /api/admin/tag-lists/{list}/kinds` and the space path
///
/// Creates a kind with the first hue no other kind of the list has.
pub(super) async fn create_kind(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<ListPath>,
    Json(body): Json<NewKind>,
) -> Result<Json<TagListCreatedId>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    let locale = store::site_locale(&state.pool).await?;
    let mut write = authority.begin(&state).await?;
    let kind = store::create_kind(
        &mut write,
        list,
        &body.name,
        body.cardinality.into(),
        &locale,
    )
    .await
    .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(TagListCreatedId { id: kind.0 }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KindChange {
    name: Option<String>,
    cardinality: Option<KindCardinality>,
    hue: Option<String>,
}

/// `PATCH /api/admin/tag-lists/{list}/kinds/{kind}` and the space path
///
/// Renames a kind and changes its cardinality and hue, in one transaction.
/// Changing many to one while files carry two or more of its tags answers
/// 409 with the number of those files.
pub(super) async fn update_kind(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<KindPath>,
    Json(body): Json<KindChange>,
) -> Result<Json<OkResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    {
        let mut conn = state.pool.acquire().await?;
        require_kind(&mut conn, list, path.kind).await?;
    }
    let hue = body
        .hue
        .as_deref()
        .map(|hue| KindHue::parse(hue).ok_or_else(|| ApiError::bad_request("invalid hue")))
        .transpose()?;
    let locale = store::site_locale(&state.pool).await?;
    let mut write = authority.begin(&state).await?;
    let patch = KindPatch {
        name: body.name,
        cardinality: body.cardinality.map(Cardinality::from),
        hue,
    };
    store::update_kind(&mut write, list, KindId(path.kind), patch, &locale)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

#[derive(Debug, Deserialize)]
pub(super) struct TagSearch {
    #[serde(default)]
    q: String,
    kind: Option<i64>,
    offset: Option<i64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ImpliedTag {
    pub id: i64,
    pub kind: i64,
    pub name: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagItem {
    pub id: i64,
    pub kind: i64,
    pub name: String,
    pub canonical: String,
    /// Other names in the site's locale.
    pub aliases: Vec<String>,
    /// Tags this one adds when it is added.
    pub implies: Vec<ImpliedTag>,
    /// Files carrying the tag, in every space.
    pub media_items: u64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagPageResponse {
    /// Tags matching the search, before paging.
    pub total: u64,
    pub tags: Vec<TagItem>,
}

/// `GET /api/admin/tag-lists/{list}/tags?q=&kind=&offset=&limit=` and the
/// space path
///
/// A page of the list's tags whose name, canonical name or another name
/// contains `q`, of one kind when `kind` is given.
pub(super) async fn search(
    State(state): State<Arc<AppState>>,
    Path(path): Path<ListPath>,
    Query(query): Query<TagSearch>,
) -> Result<Json<TagPageResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    let locale = store::site_locale(&state.pool).await?;
    let mut conn = state.pool.acquire().await?;
    if let Some(kind) = query.kind {
        require_kind(&mut conn, list, kind).await?;
    }
    if query.q.chars().count() > MAX_QUERY_CHARS {
        return Err(ApiError::bad_request("invalid tag search"));
    }
    let (limit, offset) = clamp_page(query.limit, query.offset, DEFAULT_PAGE, MAX_PAGE);
    let page = store::search_tags(
        &mut conn,
        list,
        &locale,
        TagQuery {
            q: &query.q,
            kind: query.kind.map(KindId),
            offset: u64::try_from(offset).unwrap_or(0),
            limit: u64::try_from(limit).unwrap_or(1),
        },
    )
    .await?;
    Ok(Json(TagPageResponse {
        total: page.total,
        tags: page
            .tags
            .into_iter()
            .map(|tag| TagItem {
                id: tag.id.0,
                kind: tag.kind.0,
                name: tag.name,
                canonical: tag.canonical,
                aliases: tag.aliases,
                implies: tag
                    .implies
                    .into_iter()
                    .map(|implied| ImpliedTag {
                        id: implied.id.0,
                        kind: implied.kind.0,
                        name: implied.name,
                    })
                    .collect(),
                media_items: tag.media_items,
            })
            .collect(),
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewTag {
    name: String,
    kind: i64,
}

/// `POST /api/admin/tag-lists/{list}/tags` and the space path
///
/// Creates a tag of one of the list's kinds.
pub(super) async fn create_tag(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<ListPath>,
    Json(body): Json<NewTag>,
) -> Result<Json<TagListCreatedId>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    {
        let mut conn = state.pool.acquire().await?;
        require_kind(&mut conn, list, body.kind).await?;
    }
    let locale = store::site_locale(&state.pool).await?;
    let mut write = authority.begin(&state).await?;
    let tag = store::create_tag(&mut write, list, KindId(body.kind), &body.name, &locale)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(TagListCreatedId { id: tag.0 }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TagChange {
    name: Option<String>,
    #[serde(default)]
    add_aliases: Vec<String>,
    #[serde(default)]
    remove_aliases: Vec<String>,
    #[serde(default)]
    add_implications: Vec<i64>,
    #[serde(default)]
    remove_implications: Vec<i64>,
}

impl TagChange {
    fn change_count(&self) -> usize {
        self.add_aliases.len()
            + self.remove_aliases.len()
            + self.add_implications.len()
            + self.remove_implications.len()
    }
}

/// `PATCH /api/admin/tag-lists/{list}/tags/{tag}` and the space path
///
/// Removes aliases and implications, renames the tag, then adds aliases and
/// implications, in one transaction: a refused change leaves the tag as it
/// was. Removing first lets one request swap an alias for another spelling
/// or rename the tag to an alias it drops. An implication names a tag of the
/// same list. At most `MAX_TAG_CHANGES` alias and implication changes.
pub(super) async fn update_tag(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<TagPath>,
    Json(body): Json<TagChange>,
) -> Result<Json<OkResponse>, ApiError> {
    if body.change_count() > MAX_TAG_CHANGES {
        return Err(ApiError::bad_request("too many tag changes in one request"));
    }
    let scope = EditorScope::of(path.space);
    let named: Vec<i64> = std::iter::once(path.tag)
        .chain(body.add_implications.iter().copied())
        .chain(body.remove_implications.iter().copied())
        .collect();
    let list = owned_list_with_tags(&state, &scope, path.list, &named)
        .await?
        .id;
    let tag = TagId(path.tag);
    let locale = store::site_locale(&state.pool).await?;
    let remove_implications: Vec<TagId> = body
        .remove_implications
        .iter()
        .copied()
        .map(TagId)
        .collect();
    let add_implications: Vec<TagId> = body.add_implications.iter().copied().map(TagId).collect();
    let update = store::TagUpdate {
        remove_aliases: &body.remove_aliases,
        remove_implications: &remove_implications,
        name: body.name.as_deref(),
        add_aliases: &body.add_aliases,
        add_implications: &add_implications,
    };
    let mut write = authority.begin(&state).await?;
    store::update_tag(&mut write, list, tag, &update, &locale)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagImpactResponse {
    /// Files in spaces the caller can see, and root files, carrying the tag.
    pub visible_items: u64,
    /// Files in other spaces carrying the tag.
    pub other_items: u64,
    /// Implications that name the tag on either side.
    pub implications: u64,
}

/// `GET /api/admin/tag-lists/{list}/tags/{tag}/impact` and the space path
///
/// What deleting or merging the tag changes, for its confirmation. Spaces
/// the caller cannot see are counted, not named.
pub(super) async fn tag_impact(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<AuthUser>,
    Path(path): Path<TagPath>,
) -> Result<Json<TagImpactResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    owned_list_with_tags(&state, &scope, path.list, &[path.tag]).await?;
    let visible = visible_space_slugs(&state.pool, &user).await?;
    let mut conn = state.pool.acquire().await?;
    let impact = store::tag_impact(&mut conn, TagId(path.tag), &visible).await?;
    Ok(Json(TagImpactResponse {
        visible_items: impact.visible_items,
        other_items: impact.other_items,
        implications: impact.implications,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MergeInto {
    into: i64,
}

/// `POST /api/admin/tag-lists/{list}/tags/{tag}/merge` and the space path
///
/// Merges the tag into another tag of the list; files carrying it carry
/// `into` instead. Under a space path, a list another space uses answers
/// 403 unless the caller is an instance admin.
pub(super) async fn merge_tag(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<TagPath>,
    Json(body): Json<MergeInto>,
) -> Result<Json<OkResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list_with_tags(&state, &scope, path.list, &[path.tag, body.into])
        .await?
        .id;
    let locale = store::site_locale(&state.pool).await?;
    let mut write = authority.begin(&state).await?;
    let others = scope.other_spaces(&mut write).await?;
    store::merge_tag(
        &mut write,
        list,
        TagId(path.tag),
        TagId(body.into),
        others,
        &locale,
    )
    .await
    .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

/// `DELETE /api/admin/tag-lists/{list}/tags/{tag}` and the space path
///
/// Deletes the tag and removes it from every file. Under a space path, a
/// list another space uses answers 403 unless the caller is an instance
/// admin.
pub(super) async fn delete_tag(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<TagPath>,
) -> Result<Json<OkResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list_with_tags(&state, &scope, path.list, &[path.tag])
        .await?
        .id;
    let mut write = authority.begin(&state).await?;
    let others = scope.other_spaces(&mut write).await?;
    store::delete_tag(&mut write, list, TagId(path.tag), others)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

/// A space the list is offered to or that added it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ListSpace {
    pub slug: String,
    pub name: String,
    pub offered: bool,
    pub added: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ListSpacesResponse {
    pub offered_to_all: bool,
    /// Spaces the caller can see that the list is offered to or that added
    /// it, by slug.
    pub spaces: Vec<ListSpace>,
    /// Spaces the caller cannot see that added the list.
    pub hidden_added: u64,
}

/// `GET /api/admin/tag-lists/{list}/spaces` and the space path
///
/// The spaces the list is offered to and the ones that added it. Spaces the
/// caller cannot see that added it are counted, not named.
pub(super) async fn spaces(
    State(state): State<Arc<AppState>>,
    axum::Extension(user): axum::Extension<AuthUser>,
    Path(path): Path<ListPath>,
) -> Result<Json<ListSpacesResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?;
    let visible = VisibleSpaces::load(&state, &user).await?;
    let mut conn = state.pool.acquire().await?;
    // (offered, added) per slug, ordered by slug.
    let mut places: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    for slug in store::offers(&mut conn, list.id).await? {
        places.entry(slug).or_default().0 = true;
    }
    for slug in store::attachments(&mut conn, list.id).await? {
        places.entry(slug).or_default().1 = true;
    }
    let mut spaces = Vec::new();
    let mut hidden_added = 0;
    for (slug, (offered, added)) in places {
        if visible.sees(&slug) {
            let SpaceName { slug, name } = visible.named(slug);
            spaces.push(ListSpace {
                slug,
                name,
                offered,
                added,
            });
        } else if added {
            hidden_added += 1;
        }
    }
    Ok(Json(ListSpacesResponse {
        offered_to_all: list.offered_to_all,
        spaces,
        hidden_added,
    }))
}

/// The offer target when the caller can see it. A space the caller cannot
/// see answers as a missing one.
async fn visible_target(state: &AppState, user: &AuthUser, target: &str) -> Result<(), ApiError> {
    if visible_space_slugs(&state.pool, user)
        .await?
        .contains(target)
    {
        Ok(())
    } else {
        Err(ApiError::not_found("Space not found"))
    }
}

/// `POST /api/admin/tag-lists/{list}/offers/{target}` and the space path
///
/// Offers the list to one space the caller can see. The offer locks that space
/// besides the route's, so it takes the publication queue first; see
/// `sakka_db::media::rename::Recording`.
pub(super) async fn offer(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<OfferPath>,
) -> Result<Json<OkResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    visible_target(&state, authority.user(), &path.target).await?;
    let mut write = authority.begin_content(&state).await?;
    store::offer(&mut write, list, &path.target)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

/// `DELETE /api/admin/tag-lists/{list}/offers/{target}` and the space path
///
/// Withdraws the offer, which also removes the list from that space. It
/// stays allowed while other spaces use the list.
pub(super) async fn withdraw(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(path): Path<OfferPath>,
) -> Result<Json<OkResponse>, ApiError> {
    let scope = EditorScope::of(path.space);
    let list = owned_list(&state, &scope, path.list).await?.id;
    visible_target(&state, authority.user(), &path.target).await?;
    let mut write = authority.begin(&state).await?;
    store::withdraw(&mut write, list, &path.target)
        .await
        .map_err(edit_error)?;
    write.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}
