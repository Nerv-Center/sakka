use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::access::{
    can_read_post, readable_post_keys_in_space, require_space_read, PostMeta,
};
use crate::api::auth::{self, AuthUser};
use crate::api::pagination::clamp_page;
use sakka_content::config::SiteConfig;
use sakka_content::content::context_snippet::extract_context_snippet;
use sakka_content::content::frontmatter::{parse_frontmatter, Frontmatter};
use sakka_content::content::graph::{ContentGraph, ContentId};
use crate::serve::AppState;

use super::responses::DeletedName;
use super::{require_content_creator, require_owner_or_admin, require_space_write, validate_slug, ApiError};

/// Public-facing contributor projection used by `PostInfo.last_editor`
/// and the contributors endpoint.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Contributor {
    pub identity:     String,
    pub user_id:      Option<i64>,
    pub display_name: String,
    pub edit_count:   i64,
    pub last_seen:    i64,
    pub is_local:     bool,
}

impl Contributor {
    /// Project a DB-layer `ContributorRow` into the public-facing
    /// `Contributor` shape used by API responses.  Shared by both
    /// `populate_last_editor` (which picks the head) and the
    /// `post_contributors_handler` (which returns the full filtered list).
    pub fn from_row(row: sakka_db::post_contributors::ContributorRow) -> Self {
        Self {
            identity:     row.identity,
            user_id:      row.user_id,
            display_name: row.display_name.unwrap_or_default(),
            edit_count:   row.edit_count,
            last_seen:    row.last_seen,
            is_local:     row.user_id.is_some(),
        }
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PostInfo {
    slug: String,
    title: String,
    date: String,
    tags: Vec<String>,
    summary: Option<String>,
    draft: bool,
    content_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    publish_at: Option<String>,
    visibility: String,
    sticky: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover: Option<String>,
    /// Unix timestamp (seconds) of the last file modification. 0 = unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<i64>,
    /// Most recent contributor whose `public_contributions` is true (or a
    /// git-only contributor).  `None` when the post has no visible editors
    /// (no contributors yet, or all opted out).  Present on single-post
    /// reads; list endpoints omit it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_editor: Option<Contributor>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PostFull {
    #[serde(flatten)]
    info: PostInfo,
    body: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PostEntry {
    #[serde(flatten)]
    pub info: PostInfo,
    pub space: String,
    pub category: String,
}

#[derive(Deserialize, Default)]
pub struct CreatePost {
    title: String,
    slug: Option<String>,
    tags: Option<Vec<String>>,
    summary: Option<String>,
    draft: Option<bool>,
    body: String,
    publish_at: Option<String>,
    visibility: Option<String>,
    sticky: Option<bool>,
    parent_category: Option<String>,
    parent_slug: Option<String>,
    license: Option<String>,
    cover: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct UpdatePost {
    title: Option<String>,
    slug: Option<String>,
    tags: Option<Vec<String>>,
    summary: Option<String>,
    draft: Option<bool>,
    body: Option<String>,
    note: Option<String>,
    date: Option<String>,
    publish_at: Option<String>,
    visibility: Option<String>,
    sticky: Option<bool>,
    parent_category: Option<String>,
    parent_slug: Option<String>,
    license: Option<String>,
    cover: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct PostAccessQuery {
    /// Share token for anonymous access to private posts.
    pub token: Option<String>,
}

/// Wrapper around `Frontmatter::serialize_with_body` for convenience.
fn serialize_post(fm: &Frontmatter, body: &str) -> Result<String, toml::ser::Error> {
    fm.serialize_with_body(body)
}

/// Read a `.typ` file's mtime as a unix-seconds i64. Returns `None` when the
/// file is missing, the mtime is unreadable, or it predates the unix epoch.
/// Used by single-post handlers (get_one, create, update, etc.) to fill the
/// `modified` field on the response — the list endpoint pulls this from the
/// DB row's `file_mtime` column, but single-post reads parse straight from
/// disk and need to read the metadata themselves.
fn read_post_mtime(path: &std::path::Path) -> Option<i64> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
}

fn post_info(slug: String, fm: &Frontmatter) -> PostInfo {
    PostInfo {
        slug,
        title: fm.title.clone(),
        date: fm.date.clone(),
        tags: fm.tags.clone(),
        summary: fm.summary.clone(),
        draft: fm.draft,
        content_type: fm.content_type.clone(),
        publish_at: fm.publish_at.clone(),
        visibility: fm.visibility.clone(),
        sticky: fm.sticky,
        parent_category: fm.parent_category.clone(),
        parent_slug:     fm.parent_slug.clone(),
        license: fm.license.clone(),
        cover: fm.cover.clone(),
        modified: None,
        last_editor: None,
    }
}

impl From<sakka_db::posts::PostRow> for PostEntry {
    fn from(row: sakka_db::posts::PostRow) -> Self {
        let tags: Vec<String> = serde_json::from_str(&row.tags).unwrap_or_default();
        PostEntry {
            info: PostInfo {
                slug: row.slug,
                title: row.title,
                date: row.date,
                tags,
                summary: row.summary,
                draft: row.draft,
                content_type: row.content_type,
                publish_at: row.publish_at,
                visibility: row.visibility,
                sticky: row.sticky,
                parent_category: row.parent_category,
                parent_slug:     row.parent_slug,
                license: row.license,
                cover: row.cover,
                modified: if row.file_mtime > 0 { Some(row.file_mtime) } else { None },
                last_editor: None,
            },
            space: row.space,
            category: row.category,
        }
    }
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
    // Public feed: only non-draft, non-private posts in non-private spaces.
    // Anonymous callers must never receive drafts or content from private spaces.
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
///   2. `readable_post_keys_in_space` drops draft/private posts the caller can't
///      see (keeps own-authored + share-granted) in two batched queries rather
///      than a per-post N+1.
pub async fn list_in_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space_slug): Path<String>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    validate_slug(&space_slug)?;

    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);

    let rows = sakka_db::posts::list_in_space(&state.pool, &space_slug, limit, offset).await?;

    // Per-post RBAC in one batched pass: non-restricted posts pass through;
    // draft/private posts require authorship or an explicit share.
    let candidates: Vec<(String, String, String, bool)> = rows
        .iter()
        .map(|r| (r.category.clone(), r.slug.clone(), r.visibility.clone(), r.draft))
        .collect();
    let readable =
        readable_post_keys_in_space(&state, Some(&auth_user), &space_slug, &candidates).await?;

    let posts: Vec<PostEntry> = rows
        .into_iter()
        .filter(|r| readable.contains(&(r.category.clone(), r.slug.clone())))
        .map(PostEntry::from)
        .collect();

    Ok(Json(posts))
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
/// Access model (mirrors `list_in_space`, applied per space):
///   1. Readable spaces = public spaces ∪ spaces where the caller holds a role.
///      Unlisted/private spaces are URL-only and only appear to a member, exactly
///      as in the `/spaces` directory (see [`crate::api::spaces::list`]).
///      System-admin status grants no bypass.
///   2. Within each readable space, `readable_post_keys_in_space` keeps
///      non-restricted posts plus the caller's own drafts/shares and drops
///      everyone else's drafts/private posts.
pub async fn list_readable(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    let (limit, offset) = clamp_page(params.limit, params.offset, DEFAULT_PAGE_SIZE, 500);

    // Readable spaces for this caller: public ∪ spaces where they hold a role.
    // Mirrors the /spaces directory: unlisted/private are URL-only and only
    // appear to a member.
    let spaces = sakka_db::spaces::list(&state.pool).await?;
    let user_perms = sakka_db::permissions::list_for_user(&state.pool, auth_user.id)
        .await
        .unwrap_or_default();
    let user_spaces: std::collections::HashSet<String> =
        user_perms.into_iter().map(|p| p.space_slug).collect();
    let readable_spaces: Vec<String> = spaces
        .into_iter()
        .filter(|s| s.visibility == "public" || user_spaces.contains(&s.slug))
        .map(|s| s.slug)
        .collect();

    // Aggregate readable posts per space using the SAME per-post RBAC as the
    // per-space management list: readable_post_keys_in_space keeps non-restricted
    // posts + the caller's own drafts/shares, and drops everyone else's drafts.
    let mut all: Vec<PostEntry> = Vec::new();
    for space_slug in &readable_spaces {
        let rows = sakka_db::posts::list_in_space(&state.pool, space_slug, 500, 0).await?;
        let candidates: Vec<(String, String, String, bool)> = rows
            .iter()
            .map(|r| (r.category.clone(), r.slug.clone(), r.visibility.clone(), r.draft))
            .collect();
        let readable =
            readable_post_keys_in_space(&state, Some(&auth_user), space_slug, &candidates).await?;
        for r in rows {
            if readable.contains(&(r.category.clone(), r.slug.clone())) {
                all.push(PostEntry::from(r));
            }
        }
    }

    // Per-space queries are already date-sorted, but the cross-space merge needs
    // a global re-sort before paging.
    //
    // v1 perf caveat: this fetches up to 500 rows per readable space and then
    // pages in memory — fine at the current scale. A single cross-space query
    // (one SELECT spanning all readable spaces, paged in SQL) is the future
    // optimisation if the space/post count grows.
    all.sort_by(|a, b| b.info.date.cmp(&a.info.date));
    let paged: Vec<PostEntry> = all
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .collect();
    Ok(Json(paged))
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
    if !cat_dir.exists() {
        return Ok(Json(Vec::new()));
    }

    let mut posts = Vec::new();
    for entry in std::fs::read_dir(&cat_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }

        let raw = std::fs::read_to_string(&path)?;
        if let Ok((fm, _)) = parse_frontmatter(&raw) {
            // Filter: never expose drafts, private, or unlisted posts to this
            // listing. Unlisted = URL-only (reachable via get_one, omitted from
            // feeds). Space is already gated above; per-post visibility is the
            // second layer.
            if fm.draft || fm.visibility == "private" || fm.visibility == "unlisted" {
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

    posts.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(Json(posts))
}

/// Populate `info.last_editor` from `post_contributors`, filtering opted-out
/// local users.  Walks the contributor list in `last_seen DESC, edit_count
/// DESC` order; the first row that's either (a) a git-only contributor
/// (user_id IS NULL — visible by default) or (b) a local user with
/// `public_contributions = true` becomes `last_editor`.  When the chain is
/// exhausted with no visible entry, `last_editor` is left as `None`.
async fn populate_last_editor(
    state:    &AppState,
    space:    &str,
    category: &str,
    slug:     &str,
    info:     &mut PostInfo,
) {
    let rows = match sakka_db::post_contributors::list_for_post(
        &state.pool, space, category, slug,
    ).await {
        Ok(r)  => r,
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
        if !visible { continue; }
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

    if !path.exists() {
        return Err(ApiError::not_found(format!(
            "Post not found: {}/{}/{}",
            space, category, slug
        )));
    }

    let raw = std::fs::read_to_string(&path)?;
    let (fm, body) = parse_frontmatter(&raw)?;

    // Post-level access gate — two independent rules:
    //
    // 1. Draft posts (`fm.draft = true`):
    //    Author-only by default (or post_shares recipient). Admin role does NOT bypass.
    //    The old admin/editor bypass in `check_private_access` violated the locked model
    //    ("even system admins cannot see other users' drafts") and has been removed.
    //
    // 2. Published private posts (`fm.visibility = "private"`, `draft = false`):
    //    Checked via the existing post_access bitfield OR a share token.
    //    This is the pre-existing published-post gating system (separate from draft sharing).

    // --- Gate 1: Draft check (author-only, no role bypass) ---
    if fm.draft {
        let author_id = sakka_db::posts::find_author_id(
            &state.pool, &space, &category, &slug,
        ).await.ok().flatten();

        let meta = PostMeta {
            space_slug:    &space,
            category_slug: &category,
            slug:          &slug,
            author_id,
            visibility:    &fm.visibility,
            draft:         true,
        };

        if !can_read_post(&state, auth_user.as_ref(), &meta).await? {
            return Err(ApiError::not_found(format!(
                "Post not found: {}/{}/{}",
                space, category, slug
            )));
        }
    }
    // --- Gate 2: Published private post (bitfield + share token) ---
    else if fm.visibility == "private" {
        // Try share token first.
        let share_handled = if let Some(token) = query.token.as_deref() {
            let post_path = format!("{}/{}/{}", space, category, slug);
            check_share_token(&state, token, &post_path, &space, &category, &slug).await
        } else {
            None
        };

        match share_handled {
            Some(Ok(())) => {} // valid token — allow
            Some(Err(e)) => return Err(e), // invalid token — reject
            None => {
                // No share token: check bitfield (the published-private sharing mechanism).
                // Admin/editor role bypass is intentionally NOT present here — per the model,
                // even admins must have an explicit access grant.
                let mut allowed = false;
                if let Some(ref u) = auth_user {
                    if let Some(bit_idx) = sakka_db::post_access::get_bit_index(
                        &state.pool, &space, &category, &slug,
                    ).await? {
                        allowed = sakka_db::post_access::has_access(
                            &state.pool, u.id, bit_idx,
                        ).await?;
                    }
                    // Also check post_shares (unified with draft-share table).
                    if !allowed {
                        allowed = sakka_db::post_shares::is_shared_with(
                            &state.pool, &space, &category, &slug, u.id,
                        ).await.unwrap_or(false);
                    }
                }
                if !allowed {
                    return Err(ApiError::forbidden(
                        "This post requires access — sign in or use a share link"
                    ));
                }
            }
        }
    }

    let mut info = post_info(slug.clone(), &fm);
    info.modified = read_post_mtime(&path);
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
    let token = auth::extract_cookie_token(headers)
        .or_else(|| headers.get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|s| s.to_string()))?;

    let token_hash = auth::sha256_hex(&token);

    // Fast path: session cache (zero DB queries on hit)
    if let Some(user) = state.session_cache.get(&token_hash).await {
        return Some(user);
    }

    // Slow path: session token → DB lookup → cache
    if let Ok(Some(uid)) = sakka_db::sessions::find_for_user(&state.pool, &token).await
        && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, uid).await
    {
        let auth_user = AuthUser {
            id:       user.id,
            username: user.username,
            role:     user.role,
        };
        state.session_cache.insert(token_hash, auth_user.clone()).await;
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
                return Some(Err(ApiError::forbidden("Share token is for a different post")));
            }
            // Verify nonce matches (revocation check)
            let current_nonce = match sakka_db::post_access::get_share_nonce(
                &state.pool, space, category, slug,
            )
            .await
            .map_err(ApiError::from) {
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

/// Validate the `parent_category` / `parent_slug` pair before a post is
/// written.
///
/// Rules enforced:
///   1. Both fields must be supplied together or both omitted (mixed → 400).
///   2. Self-reference: a post cannot be its own parent (400).
///   3. Parent exists on disk — 404 if the parent `.typ` file is absent.
///   4. Cycle detection: walk the would-be parent's DB ancestry; if the chain
///      reaches `(category, slug)`, the assignment would create a cycle (409).
///      Comparison is always (category, slug) pair — not slug alone — because
///      two posts in different categories may share the same slug.
async fn validate_parent_assignment(
    state: &AppState,
    space: &str,
    category: &str,
    slug: &str,
    parent_category: Option<&str>,
    parent_slug: Option<&str>,
) -> Result<(), ApiError> {
    match (parent_category, parent_slug) {
        (Some(pc), Some(ps)) => {
            // 1. Self-reference (compare both category AND slug)
            if pc == category && ps == slug {
                return Err(ApiError::bad_request(
                    "A post cannot reference itself as parent",
                ));
            }
            // 2. Parent exists on disk
            let parent_path = state
                .project_dir
                .join("content")
                .join(space)
                .join(pc)
                .join(format!("{}.typ", ps));
            if !parent_path.exists() {
                return Err(ApiError::not_found(format!(
                    "Parent post not found: {}/{}/{}",
                    space, pc, ps
                )));
            }
            // 3. Cycle detection — walk would-be parent's ancestry; if the
            //    chain reaches (category, slug), reject. Compare BOTH fields.
            let chain =
                sakka_db::posts::walk_ancestors(&state.pool, space, pc, ps).await?;
            if chain.iter().any(|(c, s)| c == category && s == slug) {
                return Err(ApiError::conflict(format!(
                    "Parent assignment would create a cycle through '{}/{}'",
                    category, slug,
                )));
            }
            Ok(())
        }
        (None, None) => {
            // Top-level page — no parent, always valid.
            Ok(())
        }
        _ => Err(ApiError::bad_request(
            "parent_category and parent_slug must be set together (or both null)",
        )),
    }
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category)): Path<(String, String)>,
    Json(payload): Json<CreatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    require_content_creator(&auth_user)?;
    validate_slug(&space)?;
    validate_slug(&category)?;
    require_space_write(&state.pool, &auth_user, &space).await?;

    let slug = match &payload.slug {
        Some(s) if !s.is_empty() => {
            let s = slug::slugify(s);
            if s.is_empty() {
                return Err(ApiError::bad_request(
                    "Slug resolves to empty after sanitization",
                ));
            }
            s
        }
        _ => slug::slugify(&payload.title),
    };
    validate_slug(&slug)?;

    let cat_dir = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category);

    if !cat_dir.exists() {
        return Err(ApiError::not_found(format!(
            "Category '{}/{}' not found",
            space, category
        )));
    }

    let path = cat_dir.join(format!("{}.typ", slug));
    if path.exists() {
        return Err(ApiError::conflict(format!(
            "Post '{}' already exists",
            slug
        )));
    }

    // ── Wiki hierarchy validation ────────────────────────────────────────────
    validate_parent_assignment(
        &state,
        &space,
        &category,
        &slug,
        payload.parent_category.as_deref().filter(|s| !s.is_empty()),
        payload.parent_slug.as_deref().filter(|s| !s.is_empty()),
    ).await?;

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let tags = payload.tags.unwrap_or_default();
    let draft = payload.draft.unwrap_or(true);

    // Resolve visibility: payload > space default > instance default > "public".
    // The DB `spaces` row is authoritative; `_space.toml` is a generated/legacy
    // artifact that can drift, so the post-create default reads the DB row
    // to keep the create default aligned with everything that renders.
    let default_vis = {
        let space_row_vis = sakka_db::spaces::get(&state.pool, &space)
            .await
            .ok()
            .flatten()
            .and_then(|row| row.default_visibility);
        if let Some(v) = space_row_vis {
            v
        } else {
            sakka_db::settings::get(&state.pool, sakka_db::settings::SITE_DEFAULT_VISIBILITY)
                .await
                .ok()
                .flatten()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "public".to_string())
        }
    };

    // Use proper TOML serialization (prevents injection)
    let fm = Frontmatter {
        title: payload.title.clone(),
        date: today.clone(),
        tags: tags.clone(),
        summary: payload.summary.clone(),
        draft,
        content_type: "post".to_string(),
        refs: vec![],
        series: None,
        episode: None,
        deleted_at: None,
        publish_at: payload.publish_at,
        visibility: payload.visibility.unwrap_or(default_vis),
        sticky: payload.sticky.unwrap_or(false),
        parent_category: payload.parent_category.filter(|s| !s.is_empty()),
        parent_slug:     payload.parent_slug.filter(|s| !s.is_empty()),
        license: payload.license.filter(|s| !s.is_empty()),
        cover: payload.cover.filter(|s| !s.is_empty()),
    };
    let content = serialize_post(&fm, &payload.body)?;
    std::fs::write(&path, content)?;

    // author_id: treat id=0 as "no real author" (machine/dev admin, no DB record).
    let author_id = if auth_user.id != 0 { Some(auth_user.id) } else { None };
    if let Err(e) = sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &path, author_id),
    ).await {
        eprintln!("DB upsert after create failed: {}", e);
    }

    // Record this user as a contributor for the newly-created post.
    if auth_user.id != 0 {
        let host = state.instance_host.as_deref().unwrap_or("");
        let identity = super::local_identity(&auth_user.username, host);
        if let Err(e) = sakka_db::post_contributors::record_edit(
            &state.pool, &space, &category, &slug,
            &identity, Some(auth_user.id),
            Some(&auth_user.username),
            chrono::Utc::now().timestamp(),
        ).await {
            eprintln!("post_contributors write failed (create): {}", e);
        }
    }

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::POST_CREATE,
        Some("post"), Some(&format!("{}/{}/{}", space, category, slug)), None, None,
    ).await;

    let rel = format!("content/{}/{}/{}.typ", space, category, slug);
    super::commit_for_space(&state, &space, vec![rel], format!("Create {}/{}/{}", space, category, slug)).await;

    // Rebuild so the post is immediately live (serialized via BuildQueue)
    state.build_queue.build_background();

    let mut info = post_info(slug, &fm);
    info.modified = read_post_mtime(&path);
    Ok(Json(info))
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(payload): Json<UpdatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

    let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
    require_owner_or_admin(&auth_user, author_id)?;
    require_space_write(&state.pool, &auth_user, &space).await?;

    let path = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category)
        .join(format!("{}.typ", slug));

    if !path.exists() {
        return Err(ApiError::not_found(format!(
            "Post not found: {}/{}/{}",
            space, category, slug
        )));
    }

    let raw = std::fs::read_to_string(&path)?;
    let (mut fm, mut body) = parse_frontmatter(&raw)?;

    let mut changes: Vec<&str> = Vec::new();

    if let Some(ref title) = payload.title {
        if *title != fm.title {
            changes.push("title");
        }
        fm.title = title.clone();
    }
    if let Some(ref tags) = payload.tags {
        if *tags != fm.tags {
            changes.push("tags");
        }
        fm.tags = tags.clone();
    }
    if let Some(ref summary) = payload.summary {
        if fm.summary.as_deref() != Some(summary) {
            changes.push("summary");
        }
        fm.summary = Some(summary.clone());
    }
    if let Some(draft) = payload.draft {
        if draft != fm.draft {
            if draft { changes.push("unpublish") } else { changes.push("publish") };
        }
        fm.draft = draft;
    }
    if let Some(ref new_body) = payload.body {
        if *new_body != body {
            changes.push("body");
        }
        body = new_body.clone();
    }
    if let Some(ref date) = payload.date {
        if *date != fm.date {
            changes.push("date");
        }
        fm.date = date.clone();
    }
    if let Some(ref publish_at) = payload.publish_at {
        let new_val = if publish_at.is_empty() { None } else { Some(publish_at.clone()) };
        if new_val != fm.publish_at {
            if new_val.is_some() { changes.push("schedule") } else { changes.push("unschedule") };
        }
        fm.publish_at = new_val;
    }
    if let Some(ref visibility) = payload.visibility {
        if *visibility != fm.visibility {
            changes.push("visibility");
        }
        fm.visibility = visibility.clone();
    }
    if let Some(sticky) = payload.sticky {
        if sticky != fm.sticky {
            if sticky { changes.push("pin") } else { changes.push("unpin") };
        }
        fm.sticky = sticky;
    }
    let mut parent_changed = false;
    if let Some(ref parent_category) = payload.parent_category {
        let new_val = if parent_category.is_empty() { None } else { Some(parent_category.clone()) };
        if new_val != fm.parent_category {
            parent_changed = true;
        }
        fm.parent_category = new_val;
    }
    if let Some(ref parent_slug) = payload.parent_slug {
        let new_val = if parent_slug.is_empty() { None } else { Some(parent_slug.clone()) };
        if new_val != fm.parent_slug {
            parent_changed = true;
        }
        fm.parent_slug = new_val;
    }
    if parent_changed {
        changes.push("parent");
    }

    // Compute the would-be new slug BEFORE validating parent assignment, so
    // that `validate_parent_assignment` compares the would-be final identity.
    // Without this hoist, a request that renames `foo → bar` AND sets the
    // parent to `bar` in the same payload would slip past the self-reference
    // check (the check would compare new parent `bar` against the OLD slug
    // `foo`).  The computation itself is pure — `slug::slugify` + a length /
    // charset check — so moving it up has no FS or DB side effects.  The
    // actual filesystem + DB rename still happens after content serialization
    // below.
    let new_slug = if let Some(ref req) = payload.slug {
        let s = slug::slugify(req);
        if s.is_empty() {
            return Err(ApiError::bad_request(
                "Slug resolves to empty after sanitization",
            ));
        }
        validate_slug(&s)?;
        s
    } else {
        slug.clone()
    };

    // Validate the new parent assignment when it changed.  Uses the same
    // helper as `create` — self-reference / parent-exists / cycle / mixed.
    //
    // Cycle detection IS meaningful here (unlike create where the new post
    // has no DB row yet): the post being updated already has an existing row,
    // so walk_ancestors CAN find it if the new parent's chain reaches back.
    //
    // Pass `&new_slug` (not `&slug`) so the self-reference check sees the
    // would-be final slug — this catches "rename foo → bar AND set parent to
    // bar" as self-reference.
    if parent_changed {
        validate_parent_assignment(
            &state,
            &space,
            &category,
            &new_slug,
            fm.parent_category.as_deref(),
            fm.parent_slug.as_deref(),
        ).await?;
    }
    if let Some(ref license) = payload.license {
        let new_val = if license.is_empty() { None } else { Some(license.clone()) };
        if new_val != fm.license {
            changes.push("license");
        }
        fm.license = new_val;
    }
    if let Some(ref cover) = payload.cover {
        let new_val = if cover.is_empty() { None } else { Some(cover.clone()) };
        if new_val != fm.cover {
            changes.push("cover");
        }
        fm.cover = new_val;
    }

    // Publishing clears stale publish_at — but not if a new schedule was
    // explicitly set in the same request (draft → scheduled transition).
    if payload.draft == Some(false) && !fm.draft
        && fm.publish_at.is_some()
            && changes.contains(&"publish")
            && !changes.contains(&"schedule")
        {
            fm.publish_at = None;
        }

    // Use proper TOML serialization (prevents injection)
    let content = serialize_post(&fm, &body)?;

    // Slug rename — `new_slug` was computed above (hoisted to support the
    // parent-validation self-reference check).
    let cat_dir = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category);

    if new_slug != slug {
        let new_path = cat_dir.join(format!("{}.typ", new_slug));
        if new_path.exists() {
            return Err(ApiError::conflict(format!(
                "Post '{}' already exists",
                new_slug
            )));
        }
        std::fs::write(&new_path, &content)?;
        std::fs::remove_file(&path)?;
        changes.push("slug");

        // Remove old DB row, insert under new slug.
        let _ = sakka_db::posts::delete(&state.pool, &space, &category, &slug).await;
        if let Err(e) = sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::row_from_fm(&space, &category, &new_slug, &fm, &new_path, author_id),
        ).await {
            eprintln!("DB upsert after slug rename failed: {}", e);
        }

        // Phase-2: retarget any wiki children whose parent_slug points at the
        // old slug.  NOT in the same transaction as the rename itself — a crash
        // between the two would leave children with a dangling parent_slug
        // until sync_from_dir reconciles.  Acceptable narrow window.
        if let Err(e) = sakka_db::posts::cascade_slug_rename(
            &state.pool,
            &space,
            &category,
            &slug,     // old slug
            &new_slug, // new slug
        ).await {
            eprintln!("cascade_slug_rename failed after slug rename: {}", e);
        }
    } else {
        std::fs::write(&path, &content)?;

        if let Err(e) = sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &path, author_id),
        ).await {
            eprintln!("DB upsert after update failed: {}", e);
        }
    }

    // Record this user as a contributor for the updated post.
    // Use new_slug (post-rename) so the contributor row tracks where
    // the post lives now, not where it lived before.
    if auth_user.id != 0 {
        let host = state.instance_host.as_deref().unwrap_or("");
        let identity = super::local_identity(&auth_user.username, host);
        if let Err(e) = sakka_db::post_contributors::record_edit(
            &state.pool, &space, &category, &new_slug,
            &identity, Some(auth_user.id),
            Some(&auth_user.username),
            chrono::Utc::now().timestamp(),
        ).await {
            eprintln!("post_contributors write failed (update): {}", e);
        }
    }

    let is_publishing = changes.contains(&"publish");

    // Publishing a draft revokes its per-user shares: the post is no longer
    // author-only, so the explicit read grants are obsolete (and would
    // otherwise silently linger if the post were later unpublished).
    if is_publishing {
        if let Err(e) = sakka_db::post_shares::remove_all_for_post(
            &state.pool, &space, &category, &new_slug,
        ).await {
            eprintln!("post_shares revoke-on-publish failed: {}", e);
        }
    }

    let audit_action = if is_publishing {
        sakka_db::audit::actions::POST_PUBLISH
    } else {
        sakka_db::audit::actions::POST_UPDATE
    };
    let audit_id = format!("{}/{}/{}", space, category, new_slug);
    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        audit_action, Some("post"), Some(&audit_id), None, None,
    ).await;

    // Helper: append user note as commit body if present
    let append_note = |subject: String| -> String {
        match &payload.note {
            Some(n) if !n.trim().is_empty() => format!("{}\n\n{}", subject, n.trim()),
            _ => subject,
        }
    };

    {
        let rel_path = format!("content/{}/{}/{}.typ", space, category, new_slug);
        let msg = if is_publishing {
            append_note(format!("Publish {}", new_slug))
        } else {
            let subject = if changes.is_empty() {
                format!("Touch {}", new_slug)
            } else {
                format!("Update {}: {}", new_slug, changes.join(", "))
            };
            append_note(subject)
        };
        super::commit_for_space(&state, &space, vec![rel_path], msg).await;
    }

    state.build_queue.build_background();

    // The file's effective path may have changed due to slug rename — recompute
    // before reading mtime so we always look at the current location.
    let final_path = cat_dir.join(format!("{}.typ", new_slug));
    let mut info = post_info(new_slug, &fm);
    info.modified = read_post_mtime(&final_path);
    Ok(Json(info))
}

#[derive(Deserialize)]
pub struct MovePost {
    target_space: String,
    target_category: String,
}

pub async fn move_post(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(payload): Json<MovePost>,
) -> Result<Json<PostEntry>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    validate_slug(&payload.target_space)?;
    validate_slug(&payload.target_category)?;

    let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
    require_owner_or_admin(&auth_user, author_id)?;
    require_space_write(&state.pool, &auth_user, &space).await?;
    require_space_write(&state.pool, &auth_user, &payload.target_space).await?;

    let content_dir = state.project_dir.join("content");
    let src_path = content_dir
        .join(&space)
        .join(&category)
        .join(format!("{}.typ", slug));

    if !src_path.exists() {
        return Err(ApiError::not_found(format!(
            "Post not found: {}/{}/{}",
            space, category, slug
        )));
    }

    let target_dir = content_dir
        .join(&payload.target_space)
        .join(&payload.target_category);
    if !target_dir.exists() {
        return Err(ApiError::not_found(format!(
            "Target category '{}/{}' not found",
            payload.target_space, payload.target_category
        )));
    }

    let dest_path = target_dir.join(format!("{}.typ", slug));
    if dest_path.exists() {
        return Err(ApiError::conflict(format!(
            "Post '{}' already exists in {}/{}",
            slug, payload.target_space, payload.target_category
        )));
    }

    // Read frontmatter before moving (we need it for the response)
    let raw = std::fs::read_to_string(&src_path)?;
    let (fm, _) = parse_frontmatter(&raw)?;

    std::fs::rename(&src_path, &dest_path)?;

    let _ = sakka_db::posts::delete(&state.pool, &space, &category, &slug).await;
    if let Err(e) = sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::row_from_fm(
            &payload.target_space,
            &payload.target_category,
            &slug,
            &fm,
            &dest_path,
            author_id,
        ),
    ).await {
        eprintln!("DB upsert after move failed: {}", e);
    }

    // Commit removal from source space and addition to target space
    let old_rel = format!("content/{}/{}/{}.typ", space, category, slug);
    let new_rel = format!("content/{}/{}/{}.typ", payload.target_space, payload.target_category, slug);
    let msg = format!("Move {}/{}/{} to {}/{}/{}", space, category, slug, payload.target_space, payload.target_category, slug);
    super::commit_for_space(&state, &space, vec![old_rel], msg.clone()).await;
    super::commit_for_space(&state, &payload.target_space, vec![new_rel], msg).await;

    state.build_queue.build_background();

    Ok(Json(PostEntry {
        info: post_info(slug, &fm),
        space: payload.target_space,
        category: payload.target_category,
    }))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<DeletedName>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

    let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
    require_owner_or_admin(&auth_user, author_id)?;
    require_space_write(&state.pool, &auth_user, &space).await?;

    let path = state
        .project_dir
        .join("content")
        .join(&space)
        .join(&category)
        .join(format!("{}.typ", slug));

    if !path.exists() {
        return Err(ApiError::not_found(format!(
            "Post not found: {}/{}/{}",
            space, category, slug
        )));
    }

    // Soft delete: move to .trash/ with deleted_at timestamp
    let raw = std::fs::read_to_string(&path)?;
    let (mut fm, body) = sakka_content::content::frontmatter::parse_frontmatter(&raw)?;
    fm.deleted_at = Some(chrono::Utc::now().to_rfc3339());

    let trash_dir = state
        .project_dir
        .join(".trash")
        .join(&space)
        .join(&category);
    std::fs::create_dir_all(&trash_dir)?;

    let trash_path = trash_dir.join(format!("{}.typ", slug));
    std::fs::write(&trash_path, serialize_post(&fm, &body)?)?;
    std::fs::remove_file(&path)?;

    if let Err(e) = sakka_db::posts::delete(&state.pool, &space, &category, &slug).await {
        eprintln!("DB delete after trash failed: {}", e);
    }

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::POST_DELETE,
        Some("post"), Some(&format!("{}/{}/{}", space, category, slug)), None, None,
    ).await;

    let rel = format!("content/{}/{}/{}.typ", space, category, slug);
    super::commit_for_space(&state, &space, vec![rel], format!("Trash {}/{}/{}", space, category, slug)).await;

    state.build_queue.build_background();

    Ok(Json(DeletedName { deleted: slug }))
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
    let config = SiteConfig::load(&state.project_dir)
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
            ApiError::not_found(format!("Post '{post_slug}' not found in space '{space_slug}'"))
        })?;

    // Collect backlinks.
    // Apply per-post access rules: for each backlink, check whether the
    // caller can read it. Drafts are author-only unless shared via post_shares.
    // Resolve each backlink's parent category once, up front (in-memory graph
    // lookup), so both the access pass and the response build can reuse it.
    let raw_backlinks: Vec<(String, sakka_content::content::graph::ContentData)> =
        graph.backlinks_to(content_id).into_iter()
            .map(|(id, data)| {
                let (_, cat_data) = graph.parent_category(id);
                (cat_data.slug.clone(), data.clone())
            })
            .collect();

    // Resolve read access for all backlinks in one batched pass rather than an
    // author + post_shares lookup per restricted backlink.
    let candidates: Vec<(String, String, String, bool)> = raw_backlinks
        .iter()
        .map(|(category_slug, src_data)| {
            (
                category_slug.clone(),
                src_data.slug.clone(),
                src_data.frontmatter.visibility.clone(),
                src_data.frontmatter.draft,
            )
        })
        .collect();
    let readable =
        readable_post_keys_in_space(&state, Some(&auth_user), &space_slug, &candidates).await?;

    let mut backlinks: Vec<BacklinkRef> = Vec::new();
    for (category_slug, src_data) in raw_backlinks {
        if !readable.contains(&(category_slug.clone(), src_data.slug.clone())) {
            continue;
        }

        let snippet = extract_context_snippet(&src_data.typst_body, &post_slug, SNIPPET_RADIUS);
        backlinks.push(BacklinkRef {
            slug:           src_data.slug.clone(),
            title:          src_data.frontmatter.title.clone(),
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
    let limit = params.limit.unwrap_or(LIST_LIGHT_DEFAULT).min(LIST_LIGHT_MAX);

    let content_dir = state.project_dir.join("content");
    let config = SiteConfig::load(&state.project_dir)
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
    // Apply per-post RBAC: non-draft public/unlisted posts are always included;
    // draft or private posts are checked against author_id + post_shares.
    let mut all_content: Vec<(String, sakka_content::content::graph::ContentData)> = Vec::new();
    for (cat_id, cat_data) in graph.categories_of(space_id) {
        for (_, content_data) in graph.contents_of(cat_id) {
            all_content.push((cat_data.slug.clone(), content_data.clone()));
        }
    }

    // Resolve per-post read access in a single batched pass (two queries total
    // for the whole space) rather than an author + post_shares lookup per
    // restricted post — the former per-post N+1 on this editor hot path.
    let candidates: Vec<(String, String, String, bool)> = all_content
        .iter()
        .map(|(cat_slug, cd)| {
            (
                cat_slug.clone(),
                cd.slug.clone(),
                cd.frontmatter.visibility.clone(),
                cd.frontmatter.draft,
            )
        })
        .collect();
    let readable =
        readable_post_keys_in_space(&state, Some(&auth_user), &space_slug, &candidates).await?;

    let project_dir = state.project_dir.clone();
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
            slug:         content_data.slug.clone(),
            title:        content_data.frontmatter.title.clone(),
            category_slug: cat_slug,
            updated_at,
            tags:         content_data.frontmatter.tags.clone(),
            parent_category: content_data.frontmatter.parent_category.clone(),
            parent_slug:     content_data.frontmatter.parent_slug.clone(),
        });
    }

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

    if let Ok(meta) = std::fs::metadata(&path) {
        if let Ok(modified) = meta.modified() {
            let secs = modified
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            if secs > 0 {
                return secs;
            }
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
