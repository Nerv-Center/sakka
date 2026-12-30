use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::access::{
    EditorPost, PostAccess, PostFacts, Purpose, RefusedPosts, access_to,
    discoverable_post_keys_in_space, post_hidden, require_post_in_view, require_space_read,
};
use crate::api::auth::{self, AuthUser};
use crate::api::pagination::clamp_page;
use crate::serve::AppState;
use sakka_content::content::context_snippet::extract_context_snippet;
use sakka_content::content::frontmatter::{Frontmatter, parse_frontmatter};
use sakka_content::content::graph::{ContentGraph, ContentId};
use sakka_content::content::post_visibility::PostVisibility;

use super::responses::DeletedName;
use super::{
    ApiError, require_content_creator, require_owner_or_admin, require_space_write,
    validate_new_slug, validate_slug,
};

pub(crate) mod managed;
mod metadata;
pub(crate) use metadata::post_info;
pub use metadata::{
    Contributor, CreatePost, PostAccessQuery, PostCount, PostEntry, PostFull, PostInfo, UpdatePost,
};
mod management;
pub(crate) use management::private_inventory_response;
mod mutations;
pub(crate) use mutations::record_contributor;
mod publish_time;
pub(crate) use publish_time::sets_time;
mod record_edits;
pub use mutations::{create, update};
pub(crate) mod expected_state;
pub use expected_state::{ExpectedState, SaveAnswer};
mod lifecycle;
pub(crate) use lifecycle::move_post_core;
mod mirror_head;
#[cfg(test)]
use lifecycle::MovePost;
pub use lifecycle::{delete, move_post};
#[cfg(test)]
use mutations::validate_parent_assignment;

/// Wrapper around `Frontmatter::serialize_with_body` for convenience.
fn serialize_post(fm: &Frontmatter, body: &str) -> Result<String, toml::ser::Error> {
    fm.serialize_with_body(body)
}

/// Read a `.typ` file's mtime as Unix milliseconds. Returns `None` when the
/// file is missing, the mtime is unreadable, or it predates the unix epoch.
/// Used by single-post handlers (get_one, create, update, etc.) to fill the
/// `modified` field on the response — the list endpoint pulls this from the
/// DB row's `file_mtime` column, but single-post reads parse straight from
/// disk and need to read the metadata themselves.
fn read_post_mtime(path: &std::path::Path) -> Option<i64> {
    sakka_db::posts::file_mtime_ms(path)
        .ok()
        .filter(|mtime| *mtime > 0)
}

/// Whether public lists show the post at `category/slug`, whose source has the
/// settings `fm`.
pub(crate) fn is_publicly_listed(
    fm: &Frontmatter,
    refused: &RefusedPosts,
    category: &str,
    slug: &str,
) -> bool {
    !fm.draft
        && fm.visibility.is_listed()
        && !refused.hold_back(category, slug, fm.publish_at.as_deref())
}

/// Default page size for paginated list endpoints.
const DEFAULT_PAGE_SIZE: i64 = 100;

#[derive(Deserialize)]
pub struct PaginationParams {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// The status the management lists can be narrowed to on the server.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusFilter {
    ScheduleBlocked,
}

#[derive(Default, Deserialize)]
pub struct InventoryFilter {
    pub status: Option<StatusFilter>,
}

#[derive(Deserialize)]
pub struct CountQuery {
    pub status: StatusFilter,
}

pub async fn list_all(
    State(state): State<Arc<AppState>>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);
    // Public feed: published public posts in public spaces only, as the built
    // site lists them. An unlisted space's posts are read by its address, not
    // listed here. Anonymous callers must never receive drafts or content from
    // private spaces.
    let rows = sakka_db::posts::list_public(&state.pool, limit, offset).await?;
    // The feed leaves out a post whose time does not publish it.
    Ok(Json(
        rows.into_iter()
            .map(|row| PostEntry::from_row(row, false))
            .collect(),
    ))
}

/// GET /api/spaces/:space_slug/posts
///
/// Authenticated per-space management list. Returns every post in the space the
/// caller is allowed to read — including the caller's own drafts and (for
/// members of a private space) private/unlisted posts — as full [`PostEntry`]
/// rows. This is the management counterpart to the public `GET /posts` feed,
/// which is anonymous and only ever exposes published, public content; a
/// management surface needs to see drafts and private content, so it cannot use
/// that feed.
///
/// Access model mirrors `list_lightweight`:
///   1. The whole space is gated centrally, not in this function: this route's
///      `SpaceRead` entry in `policy.rs` makes the `enforce_policy` middleware
///      call `require_space_read` before the handler ever runs (404 for a
///      private space the caller has no role in — no existence disclosure).
///   2. The SQL query applies per-post discovery before pagination, keeping
///      own-authored and share-granted posts without exposing hidden row
///      positions through offsets. A site administrator who may write in the
///      space also gets its posts whose schedule is blocked.
pub async fn list_in_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space_slug): Path<String>,
    Query(params): Query<PaginationParams>,
    Query(filter): Query<InventoryFilter>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    validate_slug(&space_slug)?;

    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);

    list_inventory(
        &state,
        &auth_user,
        Some(&space_slug),
        filter,
        (limit, offset),
    )
    .await
}

/// GET /api/posts/readable
///
/// Authenticated cross-space management list. Returns every post the caller is
/// allowed to read across *all* spaces they can read — including the caller's
/// own drafts and (for members of a private/unlisted space) private content —
/// as full [`PostEntry`] rows. This is the house-level counterpart to the
/// per-space [`list_in_space`]: where that scopes to one space, this aggregates
/// the same per-post RBAC over every readable space.
///
/// Access model (mirrors `list_in_space`, applied before SQL pagination):
///   1. Readable spaces = public spaces ∪ spaces where the caller holds a role.
///      Unlisted/private spaces are URL-only and only appear to a member, exactly
///      as in the `/spaces` directory (see [`crate::api::spaces::list`]).
///      System-admin status alone grants no space access. With a writing role
///      in a space it adds the posts there whose schedule is blocked.
///   2. Legacy discovery and shares retain their existing policy. Managed current
///      metadata follows fresh document write membership and owner/admin policy.
///      The authorized union receives the global date order and requested page.
pub async fn list_readable(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(params): Query<PaginationParams>,
    Query(filter): Query<InventoryFilter>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);

    list_inventory(&state, &auth_user, None, filter, (limit, offset)).await
}

/// GET /api/posts/readable/count
///
/// How many posts [`list_readable`] gives the caller for the same `status`.
pub async fn count_readable(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<CountQuery>,
) -> Result<Json<PostCount>, ApiError> {
    let reader = sakka_db::post_documents::DocumentReader::new(auth_user.id);
    let count = match query.status {
        StatusFilter::ScheduleBlocked => {
            sakka_db::post_documents::count_blocked_posts(&state.pool, &reader).await?
        }
    };
    Ok(Json(PostCount { count }))
}

/// One page of the management list of `user`, in `space` or in all spaces.
async fn list_inventory(
    state: &AppState,
    user: &AuthUser,
    space: Option<&str>,
    filter: InventoryFilter,
    (limit, offset): (i64, i64),
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    use sakka_db::post_documents::{DocumentReader, list_blocked_posts, list_management_posts};
    let (pool, reader) = (&state.pool, DocumentReader::new(user.id));
    let rows = match filter.status {
        None => list_management_posts(pool, &reader, space, limit, offset).await?,
        Some(StatusFilter::ScheduleBlocked) => {
            list_blocked_posts(pool, &reader, space, limit, offset).await?
        }
    };
    Ok(Json(rows.into_iter().map(PostEntry::from).collect()))
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path((space, category)): Path<(String, String)>,
    headers: HeaderMap,
    origin: crate::api::RequestOrigin,
) -> Result<Json<Vec<PostInfo>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;

    // Space visibility gate: private spaces return 404 to anonymous/unprivileged callers.
    let auth_user = try_extract_auth(&state, origin.0, &headers).await;
    require_space_read(&state, auth_user.as_ref(), &space).await?;

    let cat_dir = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category);
    // A category that doesn't exist simply has no posts in this readable space —
    // return an empty list rather than 404. Optional features (e.g. note
    // `_templates`) probe per-space categories that often don't exist; a 404
    // there is handled client-side but noisy in the console.
    let frozen = managed::overlay(&state, &space, &category, None).await?;
    let suppressed_slugs = managed::suppressed_slugs(&frozen);
    let refused = RefusedPosts::in_space(&state.pool, &space).await?;
    let mut posts = Vec::new();
    for input in &frozen.posts {
        if input.location.space == space && input.location.category == category {
            let (fm, _) = parse_frontmatter(input.envelope.raw())?;
            if is_publicly_listed(&fm, &refused, &category, &input.location.slug) {
                posts.push(post_info(input.location.slug.clone(), &fm));
            }
        }
    }
    posts.extend(
        tokio::task::spawn_blocking(move || {
            listed_legacy_posts(&cat_dir, &category, &suppressed_slugs, &refused)
        })
        .await??,
    );

    posts.sort_by_cached_key(|post| {
        std::cmp::Reverse(sakka_content::publication_date::sort_key(&post.date))
    });
    Ok(Json(posts))
}

/// Publicly listed posts stored as files in `cat_dir`, the directory of
/// `category`, minus suppressed slugs.
fn listed_legacy_posts(
    cat_dir: &std::path::Path,
    category: &str,
    suppressed_slugs: &std::collections::HashSet<String>,
    refused: &RefusedPosts,
) -> std::io::Result<Vec<PostInfo>> {
    let mut posts = Vec::new();
    let entries = if cat_dir.exists() {
        Some(std::fs::read_dir(cat_dir)?)
    } else {
        None
    };
    for entry in entries.into_iter().flatten() {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }

        let slug = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if suppressed_slugs.contains(&sakka_content::navigation::routes::portable_key(slug)) {
            continue;
        }
        let raw = std::fs::read_to_string(&path)?;
        if let Ok((fm, _)) = parse_frontmatter(&raw) {
            // Filter: only listed (public) posts, never drafts. Unlisted =
            // URL-only (reachable via get_one, omitted from feeds). Space is
            // already gated above; per-post visibility is the second layer.
            if !is_publicly_listed(&fm, refused, category, slug) {
                continue;
            }
            posts.push(post_info(slug.to_string(), &fm));
        }
    }
    Ok(posts)
}

/// Populate `info.last_editor` from `post_contributors`, filtering opted-out
/// local users.  Walks the contributor list in `last_seen DESC, edit_count
/// DESC` order; the first row that's either (a) a git-only contributor
/// (user_id IS NULL — visible by default) or (b) a local user with
/// `public_contributions = true` becomes `last_editor`.  When the chain is
/// exhausted with no visible entry, `last_editor` is left as `None`.
async fn populate_last_editor(
    state: &AppState,
    space: &str,
    category: &str,
    slug: &str,
    info: &mut PostInfo,
) {
    let Ok(rows) =
        sakka_db::post_contributors::list_for_post(&state.pool, space, category, slug).await
    else {
        return;
    };
    // Resolve opt-in status for every local contributor in one query, then walk
    // the rows in their existing order and take the first visible entry.
    let uids: Vec<i64> = rows.iter().filter_map(|r| r.user_id).collect();
    let public_ids = sakka_db::users::public_contributor_ids(&state.pool, &uids)
        .await
        .unwrap_or_default();
    for r in rows {
        let visible = match r.user_id {
            Some(uid) => public_ids.contains(&uid),
            None => true,
        };
        if !visible {
            continue;
        }
        info.last_editor = Some(Contributor::from_row(r));
        return;
    }
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
    EditorPost(post): EditorPost,
) -> Result<Json<PostFull>, ApiError> {
    let mut info = post_info(slug.clone(), post.frontmatter());
    info.modified = match post.source() {
        PostSource::Published => None,
        PostSource::File(path) => read_post_mtime(path),
    };
    let limited_editing = post.access() == PostAccess::Blocked;
    if !limited_editing {
        populate_last_editor(&state, &space, &category, &slug, &mut info).await;
    }
    Ok(Json(PostFull {
        info,
        schedule_blocked: post.schedule_blocked(),
        limited_editing,
        body: post.into_body(),
    }))
}

/// [`get_one`] with its post resolved the way the extractor resolves it.
#[cfg(test)]
pub(crate) async fn read_one(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
    origin: crate::api::RequestOrigin,
    Query(query): Query<PostAccessQuery>,
) -> Result<Json<PostFull>, ApiError> {
    let user = try_extract_auth(&state, origin.0, &headers).await;
    let post = crate::api::access::VisiblePost::resolve(
        &state,
        user.as_ref(),
        &space,
        &category,
        &slug,
        query.token.as_deref(),
    )
    .await?;
    get_one(
        State(state),
        Path((space, category, slug)),
        EditorPost(post),
    )
    .await
}

/// Where the reader takes a post's source from.
pub(crate) enum PostSource {
    /// The frozen copy a managed publication made public.
    Published,
    /// The source file under `content/`.
    File(std::path::PathBuf),
}

/// The source the reader serves for `space/category/slug`, or `None` when
/// there is none: no file, or a managed post whose publication withdrew it.
pub(crate) async fn read_public_source(
    state: &AppState,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<(String, PostSource)>, ApiError> {
    let frozen = managed::overlay(state, space, category, Some(slug)).await?;
    match managed::public_source(&frozen, space, category, slug) {
        Some(Some(raw)) => Ok(Some((raw, PostSource::Published))),
        Some(None) => Ok(None),
        None => {
            let path = state
                .project_dir
                .join("content")
                .join(space)
                .join(category)
                .join(format!("{slug}.typ"));
            match tokio::fs::read_to_string(&path).await {
                Ok(raw) => Ok(Some((raw, PostSource::File(path)))),
                // A name the file system cannot hold has no file.
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidFilename
                    ) =>
                {
                    Ok(None)
                }
                Err(error) => Err(error.into()),
            }
        }
    }
}

/// Attempt to extract an `AuthUser` from the request headers without
/// rejecting unauthenticated requests. This mirrors the auth middleware
/// logic (session cache → DB session lookup) but returns `None` instead
/// of a 401 when no valid credentials are present.
///
/// Used by public routes that need *optional* auth (e.g. `get_one` for
/// private-post visibility checks).
pub(crate) async fn try_extract_auth(
    state: &AppState,
    origin: sakka_db::admission::Origin,
    headers: &HeaderMap,
) -> Option<AuthUser> {
    // Try cookie first (browser sessions), then Bearer token (API clients).
    // Without the cookie path, logged-in browser users would be treated as
    // unauthenticated when viewing private posts.
    let token = auth::extract_cookie_token(headers, state.is_https).or_else(|| {
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|s| s.to_string())
    })?;

    let token_hash = auth::sha256_hex(&token);
    let generation = state.session_cache.generation(&token_hash).await;
    // A session the network policy refuses in this zone reads as anonymous
    // here, as it would be refused on an authenticated route.
    let Ok(sakka_db::admission::Access::Granted(principal)) = sakka_db::admission::access(
        &state.pool,
        origin,
        sakka_db::admission::Presented::Session(&token),
    )
    .await
    else {
        return None;
    };
    let auth_user = AuthUser {
        id: principal.user_id,
        username: principal.username,
        role: principal.role,
    };
    if !state
        .session_cache
        .insert_session_if_current(
            token_hash,
            auth_user.clone(),
            generation,
            principal.expires_at.unwrap_or(i64::MAX),
        )
        .await
    {
        return None;
    }
    Some(auth_user)
}

/// Response item for the backlinks endpoint.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct BacklinkRef {
    pub slug: String,
    pub title: String,
    pub category_slug: String,
    pub context_snippet: Option<String>,
}

const SNIPPET_RADIUS: usize = 80;

/// GET /api/spaces/:space/posts/:slug/backlinks
///
/// Returns the list of notes/posts that contain a `[[slug]]` wikilink
/// pointing at the requested post. Each item includes a short context
/// snippet extracted from the source body.
///
/// Requires authentication — anonymous callers must not enumerate draft
/// or private note titles/snippets via the backlinks graph.
/// Draft and private posts are always filtered from the response.
///
/// The content graph is rebuilt on every request (v1 — cache if profiling
/// shows it's a hot path).
pub async fn list_backlinks(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space_slug, post_slug)): Path<(String, String)>,
) -> Result<Json<Vec<BacklinkRef>>, ApiError> {
    validate_slug(&space_slug)?;
    validate_slug(&post_slug)?;

    let content_dir = state.project_dir.join("content");
    let config = crate::site_config::load(&state.project_dir)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to load site config: {e}")))?;

    // Build the graph on a blocking thread (filesystem I/O), then wire
    // References edges from `[[slug]]` patterns in the raw `typst_body`.
    // ContentGraph::load doesn't wire wikilink References edges — the
    // full build pipeline does that after Typst compilation.  For this
    // read-only endpoint we parse the raw source directly, which is both
    // faster and correct.
    let mut graph = tokio::task::spawn_blocking(move || {
        ContentGraph::load(&content_dir, config, /*include_drafts=*/ true, None)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Graph load task panicked: {e}")))?
    .map_err(|e| ApiError::internal(format!("Failed to load content graph: {e}")))?;

    // Wire References edges from `[[slug]]` wikilinks in raw source bodies.
    let wikilink_refs: Vec<(ContentId, ContentId)> = {
        let all = graph.all_content();
        let mut refs = Vec::new();
        for (from_id, _, _) in all {
            let body = graph.content(from_id).typst_body.clone();
            for (src_slug, _display) in parse_wikilink_slugs(&body) {
                if let Some(to_id) = graph.resolve_wikilink(&src_slug) {
                    refs.push((from_id, to_id));
                }
            }
        }
        refs
    };
    for (from_id, to_id) in wikilink_refs {
        graph.add_reference(from_id, to_id);
    }

    // Find the requested space.
    let space_id = graph
        .spaces()
        .into_iter()
        .find(|(_, data)| data.slug == space_slug)
        .map(|(id, _)| id)
        .ok_or_else(|| ApiError::not_found(format!("Space '{space_slug}' not found")))?;

    // Resolve the post within the space.
    let content_id = graph
        .find_by_slug_in_space(space_id, &post_slug)
        .ok_or_else(post_hidden)?;

    let (_, target_category) = graph.parent_category(content_id);
    let target = graph.content(content_id);
    let author_id = sakka_db::posts::find_author_id(
        &state.pool,
        &space_slug,
        &target_category.slug,
        &post_slug,
    )
    .await?;
    let refused = RefusedPosts::in_space(&state.pool, &space_slug).await?;
    let target_facts = PostFacts {
        space: &space_slug,
        category: &target_category.slug,
        slug: &post_slug,
        author_id,
        visibility: target.frontmatter.visibility,
        draft: target.frontmatter.draft,
        scheduled: !target.frontmatter.draft
            && refused.hold_back(
                &target_category.slug,
                &post_slug,
                target.frontmatter.publish_at.as_deref(),
            ),
    };
    // The editor asks for the links of each page it opens, also of a blocked one.
    if access_to(&state, Some(&auth_user), &target_facts, None)
        .await?
        .is_none()
        && require_post_in_view(
            &state,
            &auth_user,
            &space_slug,
            &target_category.slug,
            &post_slug,
            Purpose::Edit,
        )
        .await?
            != Some(PostAccess::Blocked)
    {
        return Err(post_hidden());
    }

    // Collect backlinks.
    // Apply per-post access rules: for each backlink, check whether the
    // caller can read it. Drafts are author-only unless shared via post_shares.
    // Resolve each backlink's parent category once, up front (in-memory graph
    // lookup), so both the access pass and the response build can reuse it.
    let raw_backlinks: Vec<(String, sakka_content::content::graph::ContentData)> = graph
        .backlinks_to(content_id)
        .into_iter()
        // Backlink URLs in the editor use the current space. Keep the same
        // boundary for authorization before checking per-post visibility.
        .filter(|(id, _)| graph.parent_space_of_content(*id).0 == space_id)
        .map(|(id, data)| {
            let (_, cat_data) = graph.parent_category(id);
            (cat_data.slug.clone(), data.clone())
        })
        .collect();

    // Resolve read access for all backlinks in one batched pass rather than an
    // author + post_shares lookup per restricted backlink.
    let candidates: Vec<(String, String, PostVisibility, bool)> = raw_backlinks
        .iter()
        .map(|(category_slug, src_data)| {
            (
                category_slug.clone(),
                src_data.slug.clone(),
                src_data.frontmatter.visibility,
                src_data.frontmatter.draft
                    || refused.hold_back(
                        category_slug,
                        &src_data.slug,
                        src_data.frontmatter.publish_at.as_deref(),
                    ),
            )
        })
        .collect();
    let readable =
        discoverable_post_keys_in_space(&state, Some(&auth_user), &space_slug, &candidates).await?;

    let mut backlinks: Vec<BacklinkRef> = Vec::new();
    for (category_slug, src_data) in raw_backlinks {
        if !readable.contains(&(category_slug.clone(), src_data.slug.clone())) {
            continue;
        }

        let snippet = extract_context_snippet(&src_data.typst_body, &post_slug, SNIPPET_RADIUS);
        backlinks.push(BacklinkRef {
            slug: src_data.slug.clone(),
            title: src_data.frontmatter.title.clone(),
            category_slug,
            context_snippet: snippet,
        });
    }

    // Stable ordering: sort by slug ascending.
    backlinks.sort_by(|a, b| a.slug.cmp(&b.slug));

    Ok(Json(backlinks))
}

// ---------------------------------------------------------------------------
// Lightweight posts list — autocomplete + NavigatorPanel
// ---------------------------------------------------------------------------

/// Slim representation of a post for autocomplete and navigation UIs.
/// Contains only the fields needed; deliberately excludes body, cover,
/// tags, summary, draft, and other publishing metadata.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct PostLight {
    pub slug: String,
    pub title: String,
    pub category_slug: String,
    /// Unix timestamp (seconds) of last file modification.
    /// Derived from filesystem mtime when available; falls back to parsing
    /// the frontmatter `date` field (date-only -> midnight UTC), so it is an
    /// approximation when only the frontmatter date is available.
    pub updated_at: i64,
    /// Tags from frontmatter. Kept in PostLight so the navigator can derive
    /// per-space tag counts client-side without a separate endpoint. Tag
    /// namespace itself is global; this is just the per-post projection.
    pub tags: Vec<String>,
    /// Wiki hierarchy: parent's category within this space.
    /// `None` = top-level page.
    pub parent_category: Option<String>,
    /// Wiki hierarchy: parent's slug.
    /// `None` = top-level page.
    pub parent_slug: Option<String>,
}

#[derive(Deserialize)]
pub struct ListLightParams {
    pub limit: Option<usize>,
}

/// Maximum entries the client may request.
const LIST_LIGHT_MAX: usize = 500;
/// Default entries returned when no limit is specified.
const LIST_LIGHT_DEFAULT: usize = 200;

/// GET /api/spaces/:space_slug/posts/light?limit=200
///
/// Returns a slim list of all published, non-private posts in a space,
/// ordered by `updated_at` DESC. Requires authentication — this endpoint
/// is for authenticated editor tooling (autocomplete, NavigatorPanel).
/// Draft and private posts are filtered from the response.
///
/// The content graph is rebuilt on every request (v1 — cache if
/// profiling shows it's a hot path).
pub async fn list_lightweight(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space_slug): Path<String>,
    Query(params): Query<ListLightParams>,
) -> Result<Json<Vec<PostLight>>, ApiError> {
    validate_slug(&space_slug)?;

    // Not routed through `api::pagination`: `limit` is a `usize` (a negative
    // value is rejected during deserialization) and it truncates an
    // in-memory Vec rather than feeding a SQL `LIMIT`, so the floor the
    // shared helper enforces has nothing to protect against here.
    let limit = params
        .limit
        .unwrap_or(LIST_LIGHT_DEFAULT)
        .min(LIST_LIGHT_MAX);

    let content_dir = state.project_dir.join("content");
    let config = crate::site_config::load(&state.project_dir)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to load site config: {e}")))?;

    // Build the graph on a blocking thread (filesystem I/O).
    // include_drafts=true so the author's own drafts are visible to them.
    let graph = tokio::task::spawn_blocking(move || {
        ContentGraph::load(&content_dir, config, /*include_drafts=*/ true, None)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Graph load task panicked: {e}")))?
    .map_err(|e| ApiError::internal(format!("Failed to load content graph: {e}")))?;

    // Resolve the requested space.
    let space_id = graph
        .spaces()
        .into_iter()
        .find(|(_, data)| data.slug == space_slug)
        .map(|(id, _)| id)
        .ok_or_else(|| ApiError::not_found(format!("Space '{space_slug}' not found")))?;

    // Collect PostLight items across all categories in the space.
    // Apply per-post discovery: unlisted posts require membership or a grant;
    // unpublished posts require authorship or a share.
    let mut all_content: Vec<(String, sakka_content::content::graph::ContentData)> = Vec::new();
    for (cat_id, cat_data) in graph.categories_of(space_id) {
        for (_, content_data) in graph.contents_of(cat_id) {
            all_content.push((cat_data.slug.clone(), content_data.clone()));
        }
    }

    // Resolve per-post read access in a single batched pass (three queries
    // total for the whole space) rather than an author + post_shares lookup per
    // restricted post — the former per-post N+1 on this editor hot path.
    let refused = RefusedPosts::in_space(&state.pool, &space_slug).await?;
    let candidates: Vec<(String, String, PostVisibility, bool)> = all_content
        .iter()
        .map(|(cat_slug, cd)| {
            (
                cat_slug.clone(),
                cd.slug.clone(),
                cd.frontmatter.visibility,
                cd.frontmatter.draft
                    || refused.hold_back(cat_slug, &cd.slug, cd.frontmatter.publish_at.as_deref()),
            )
        })
        .collect();
    let readable =
        discoverable_post_keys_in_space(&state, Some(&auth_user), &space_slug, &candidates).await?;

    let project_dir = state.project_dir.clone();
    // File times come from one stat per post, made off the runtime worker.
    let mut posts = tokio::task::spawn_blocking(move || {
        let mut posts: Vec<PostLight> = Vec::new();
        for (cat_slug, content_data) in all_content {
            if !readable.contains(&(cat_slug.clone(), content_data.slug.clone())) {
                continue;
            }

            let updated_at = file_mtime_or_date_fallback(
                &project_dir,
                &space_slug,
                &cat_slug,
                &content_data.slug,
                &content_data.frontmatter.date,
            );
            posts.push(PostLight {
                slug: content_data.slug.clone(),
                title: content_data.frontmatter.title.clone(),
                category_slug: cat_slug,
                updated_at,
                tags: content_data.frontmatter.tags.clone(),
                parent_category: content_data.frontmatter.parent_category.clone(),
                parent_slug: content_data.frontmatter.parent_slug.clone(),
            });
        }
        posts
    })
    .await?;

    // Sort by updated_at DESC (most-recently-edited first).
    posts.sort_by_key(|post| std::cmp::Reverse(post.updated_at));
    posts.truncate(limit);

    Ok(Json(posts))
}

/// Return the filesystem mtime of a `.typ` file as Unix epoch seconds.
/// Falls back to parsing the frontmatter `date` string ("YYYY-MM-DD") as
/// midnight UTC if the mtime is unavailable or zero.
fn file_mtime_or_date_fallback(
    project_dir: &std::path::Path,
    space: &str,
    category: &str,
    slug: &str,
    date_str: &str,
) -> i64 {
    let path = project_dir
        .join("content")
        .join(space)
        .join(category)
        .join(format!("{slug}.typ"));

    if let Ok(meta) = std::fs::metadata(&path)
        && let Ok(modified) = meta.modified()
    {
        let secs = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if secs > 0 {
            return secs;
        }
    }

    // Fallback: parse "YYYY-MM-DD" from frontmatter date as midnight UTC.
    // TODO: replace with a real `updated_at` DB column once the schema
    // migration lands.
    sakka_content::dates::midnight_utc_lenient(date_str).unwrap_or(0)
}

/// Parse `[[slug]]` and `[[slug|Display]]` wikilinks from raw Typst source.
/// Returns `(slug, display_text)` pairs. Does not skip code blocks (mirrors
/// the existing `preprocess_wikilinks` preprocessor behaviour).
fn parse_wikilink_slugs(source: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut rest = source;
    while let Some(open) = rest.find("[[") {
        rest = &rest[open + 2..];
        let Some(close) = rest.find("]]") else {
            break;
        };
        let inner = &rest[..close];
        rest = &rest[close + 2..];
        let (slug, display) = match inner.find('|') {
            Some(pipe) => {
                let s = inner[..pipe].trim();
                let d = inner[pipe + 1..].trim();
                (s, if d.is_empty() { s } else { d })
            }
            None => {
                let s = inner.trim();
                (s, s)
            }
        };
        if !slug.is_empty() {
            result.push((slug.to_string(), display.to_string()));
        }
    }
    result
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod byline_tests;
#[cfg(test)]
#[cfg(unix)]
mod held_read_tests;
#[cfg(test)]
mod modified_tests;
#[cfg(test)]
mod publication_time_tests;
