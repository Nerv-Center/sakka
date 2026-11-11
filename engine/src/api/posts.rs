use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::access::{
    PostMeta, can_read_post, discoverable_post_keys_in_space, require_space_read,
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
    ApiError, require_content_creator, require_owner_or_admin, require_space_write, validate_slug,
};

pub(crate) mod managed;
mod metadata;
pub(crate) use metadata::post_info;
pub use metadata::{
    Contributor, CreatePost, PostAccessQuery, PostEntry, PostFull, PostInfo, UpdatePost,
};
mod management;
pub(crate) use management::private_inventory_response;
mod mutations;
pub(crate) use mutations::write_new_source;
pub use mutations::{create, update};
mod lifecycle;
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

/// Match the builder's publication-time rule for indexed API reads.
pub(crate) fn is_future_publish_at(publish_at: Option<&str>) -> bool {
    publish_at
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .is_some_and(|time| time > chrono::Utc::now())
}

pub(crate) fn is_publicly_listed(fm: &Frontmatter) -> bool {
    !fm.draft
        && fm.visibility.is_listed()
        && !sakka_content::content::graph::is_future_publish_at(fm)
}

/// Default page size for paginated list endpoints.
const DEFAULT_PAGE_SIZE: i64 = 100;

#[derive(Deserialize)]
pub struct PaginationParams {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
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
    Ok(Json(rows.into_iter().map(PostEntry::from).collect()))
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
///      positions through offsets.
pub async fn list_in_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space_slug): Path<String>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    validate_slug(&space_slug)?;

    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);

    let rows = sakka_db::post_documents::list_management_posts(
        &state.pool,
        &sakka_db::post_documents::DocumentReader::new(auth_user.id),
        Some(&space_slug),
        limit,
        offset,
    )
    .await?;
    Ok(Json(rows.into_iter().map(PostEntry::from).collect()))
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
///      System-admin status alone grants no space access.
///   2. Legacy discovery and shares retain their existing policy. Managed current
///      metadata follows fresh document write membership and owner/admin policy.
///      The authorized union receives the global date order and requested page.
pub async fn list_readable(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);

    let rows = sakka_db::post_documents::list_management_posts(
        &state.pool,
        &sakka_db::post_documents::DocumentReader::new(auth_user.id),
        None,
        limit,
        offset,
    )
    .await?;
    Ok(Json(rows.into_iter().map(PostEntry::from).collect()))
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path((space, category)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<Vec<PostInfo>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;

    // Space visibility gate: private spaces return 404 to anonymous/unprivileged callers.
    let auth_user = try_extract_auth(&state, &headers).await;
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
    let mut posts = Vec::new();
    for input in &frozen.posts {
        if input.location.space == space && input.location.category == category {
            let (fm, _) = parse_frontmatter(input.envelope.raw())?;
            if is_publicly_listed(&fm) {
                posts.push(post_info(input.location.slug.clone(), &fm));
            }
        }
    }
    posts.extend(
        tokio::task::spawn_blocking(move || listed_legacy_posts(&cat_dir, &suppressed_slugs))
            .await??,
    );

    posts.sort_by_cached_key(|post| {
        std::cmp::Reverse(sakka_content::publication_date::sort_key(&post.date))
    });
    Ok(Json(posts))
}

/// Publicly listed posts stored as files in `cat_dir`, minus suppressed slugs.
fn listed_legacy_posts(
    cat_dir: &std::path::Path,
    suppressed_slugs: &std::collections::HashSet<String>,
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
            if !is_publicly_listed(&fm) {
                continue;
            }
            let slug = path
                .file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            posts.push(post_info(slug, &fm));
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
    let rows = match sakka_db::post_contributors::list_for_post(&state.pool, space, category, slug)
        .await
    {
        Ok(r) => r,
        Err(_) => return,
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
    headers: HeaderMap,
    Query(query): Query<PostAccessQuery>,
) -> Result<Json<PostFull>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

    // Optional auth — present for logged-in callers, None for anonymous.
    let auth_user = try_extract_auth(&state, &headers).await;

    // Space visibility gate first (404 for private+unprivileged, per model).
    require_space_read(&state, auth_user.as_ref(), &space).await?;

    let path = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category)
        .join(format!("{}.typ", slug));

    let frozen = managed::overlay(&state, &space, &category, Some(&slug)).await?;
    let raw = match managed::public_source(&frozen, &space, &category, &slug) {
        Some(Some(raw)) => raw,
        Some(None) => return Err(ApiError::not_found("Post not found")),
        None => tokio::fs::read_to_string(&path).await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ApiError::not_found("Post not found")
            } else {
                e.into()
            }
        })?,
    };
    let (fm, body) = parse_frontmatter(&raw)?;

    // Post-level access gate — two independent rules:
    //
    // 1. Draft posts (`fm.draft = true`):
    //    Author-only by default (or post_shares recipient). Admin role does NOT bypass.
    //    The old admin/editor bypass in `check_private_access` violated the locked model
    //    ("even system admins cannot see other users' drafts") and has been removed.
    //
    // 2. Published posts that are not public or unlisted (`draft = false`):
    //    Checked via the existing post_access bitfield OR a share token.
    //    This is the pre-existing published-post gating system (separate from draft sharing).

    // --- Gate 1: Draft check (author-only, no role bypass) ---
    if fm.draft || sakka_content::content::graph::is_future_publish_at(&fm) {
        let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug)
            .await
            .ok()
            .flatten();

        let meta = PostMeta {
            space_slug: &space,
            category_slug: &category,
            slug: &slug,
            author_id,
            visibility: fm.visibility,
            draft: true,
        };

        if !can_read_post(&state, auth_user.as_ref(), &meta).await? {
            return Err(ApiError::not_found(format!(
                "Post not found: {}/{}/{}",
                space, category, slug
            )));
        }
    }
    // --- Gate 2: Published private post (bitfield + share token) ---
    else if !fm.visibility.is_readable_without_grant() {
        // Try share token first.
        let share_handled = if let Some(token) = query.token.as_deref() {
            let post_path = format!("{}/{}/{}", space, category, slug);
            check_share_token(&state, token, &post_path, &space, &category, &slug).await
        } else {
            None
        };

        match share_handled {
            Some(Ok(())) => {}             // valid token — allow
            Some(Err(e)) => return Err(e), // invalid token — reject
            None => {
                // No share token: check bitfield (the published-private sharing mechanism).
                // Admin/editor role bypass is intentionally NOT present here — per the model,
                // even admins must have an explicit access grant.
                let mut allowed = false;
                if let Some(ref u) = auth_user {
                    if let Some(bit_idx) =
                        sakka_db::post_access::get_bit_index(&state.pool, &space, &category, &slug)
                            .await?
                    {
                        allowed =
                            sakka_db::post_access::has_access(&state.pool, u.id, bit_idx).await?;
                    }
                    // Also check post_shares (unified with draft-share table).
                    if !allowed {
                        allowed = sakka_db::post_shares::is_shared_with(
                            &state.pool,
                            &space,
                            &category,
                            &slug,
                            u.id,
                        )
                        .await
                        .unwrap_or(false);
                    }
                }
                if !allowed {
                    return Err(ApiError::forbidden(
                        "This post requires access — sign in or use a share link",
                    ));
                }
            }
        }
    }

    let mut info = post_info(slug.clone(), &fm);
    info.modified = if managed::public_source(&frozen, &space, &category, &slug).is_some() {
        None
    } else {
        read_post_mtime(&path)
    };
    populate_last_editor(&state, &space, &category, &slug, &mut info).await;
    Ok(Json(PostFull { info, body }))
}

/// Attempt to extract an `AuthUser` from the request headers without
/// rejecting unauthenticated requests. This mirrors the auth middleware
/// logic (session cache → DB session lookup) but returns `None` instead
/// of a 401 when no valid credentials are present.
///
/// Used by public routes that need *optional* auth (e.g. `get_one` for
/// private-post visibility checks).
pub(crate) async fn try_extract_auth(state: &AppState, headers: &HeaderMap) -> Option<AuthUser> {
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

    // Cached identity still requires a live session in the shared database.
    let (cached_user, generation) = state
        .session_cache
        .get_verified_with_generation(&state.pool, &token, &token_hash)
        .await;
    if let Some(user) = cached_user {
        return Some(user);
    }

    // Slow path: session token → DB lookup → cache
    if let Ok(Some(session)) = sakka_db::sessions::find_active_for_user(&state.pool, &token).await
        && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, session.user_id).await
    {
        let auth_user = AuthUser {
            id: user.id,
            username: user.username,
            role: user.role,
        };
        if !state
            .session_cache
            .insert_session_if_current(
                token_hash,
                auth_user.clone(),
                generation,
                session.expires_at,
            )
            .await
        {
            return None;
        }
        return Some(auth_user);
    }

    None
}

/// Validate a share token for anonymous access to a private/visibility=private post.
///
/// Returns `Some(Ok(()))` when the token is valid and matches the post.
/// Returns `Some(Err(_))` when the token is present but invalid/revoked.
/// Returns `None` when no token was supplied (caller should fall back to auth checks).
///
/// Note: The old `check_private_access` function contained an admin/editor/moderator
/// bypass that violated the locked RBAC model ("even system admins cannot see other
/// users' drafts"). That bypass has been removed. Draft and private-post access is
/// now enforced exclusively via `can_read_post` (author-id check + post_shares).
pub(super) async fn check_share_token(
    state: &AppState,
    share_token: &str,
    post_path: &str,
    space: &str,
    category: &str,
    slug: &str,
) -> Option<Result<(), ApiError>> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    let secret = state.share_secret.as_bytes();

    match sakka_auth::share_token::validate_share_token(secret, share_token, now) {
        Ok(payload) => {
            if payload.post_path != post_path {
                return Some(Err(ApiError::forbidden(
                    "Share token is for a different post",
                )));
            }
            // Verify nonce matches (revocation check)
            let current_nonce =
                match sakka_db::post_access::get_share_nonce(&state.pool, space, category, slug)
                    .await
                    .map_err(ApiError::from)
                {
                    Ok(n) => n.unwrap_or_default(),
                    Err(e) => return Some(Err(e)),
                };
            if payload.nonce != current_nonce {
                return Some(Err(ApiError::forbidden("Share link has been revoked")));
            }
            Some(Ok(()))
        }
        Err(_) => Some(Err(ApiError::forbidden("Invalid or expired share token"))),
    }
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
        .ok_or_else(|| {
            ApiError::not_found(format!(
                "Post '{post_slug}' not found in space '{space_slug}'"
            ))
        })?;

    let (_, target_category) = graph.parent_category(content_id);
    let target = graph.content(content_id);
    let author_id = sakka_db::posts::find_author_id(
        &state.pool,
        &space_slug,
        &target_category.slug,
        &post_slug,
    )
    .await?;
    let target_meta = PostMeta {
        space_slug: &space_slug,
        category_slug: &target_category.slug,
        slug: &post_slug,
        author_id,
        visibility: target.frontmatter.visibility,
        draft: target.frontmatter.draft
            || sakka_content::content::graph::is_future_publish_at(&target.frontmatter),
    };
    if !can_read_post(&state, Some(&auth_user), &target_meta).await? {
        return Err(ApiError::not_found("Post not found"));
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
                    || sakka_content::content::graph::is_future_publish_at(&src_data.frontmatter),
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

    // Resolve per-post read access in a single batched pass (two queries total
    // for the whole space) rather than an author + post_shares lookup per
    // restricted post — the former per-post N+1 on this editor hot path.
    let candidates: Vec<(String, String, PostVisibility, bool)> = all_content
        .iter()
        .map(|(cat_slug, cd)| {
            (
                cat_slug.clone(),
                cd.slug.clone(),
                cd.frontmatter.visibility,
                cd.frontmatter.draft
                    || sakka_content::content::graph::is_future_publish_at(&cd.frontmatter),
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
    posts.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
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
    if let Ok(naive) = chrono::NaiveDate::parse_from_str(date_str, "%Y-%m-%d") {
        use chrono::TimeZone;
        if let chrono::LocalResult::Single(dt) =
            chrono::Utc.from_local_datetime(&naive.and_hms_opt(0, 0, 0).unwrap_or_default())
        {
            return dt.timestamp();
        }
    }

    0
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
#[cfg(all(test, unix))]
mod held_read_tests;
#[cfg(test)]
mod modified_tests;
#[cfg(test)]
mod publication_time_tests;
