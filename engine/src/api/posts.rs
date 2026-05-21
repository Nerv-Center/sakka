use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::{self, AuthUser};
use sakka_content::config::SiteConfig;
use sakka_content::content::context_snippet::extract_context_snippet;
use sakka_content::content::frontmatter::{parse_frontmatter, Frontmatter};
use sakka_content::content::graph::{ContentGraph, ContentId};
use crate::serve::AppState;

use super::{require_content_creator, require_owner_or_editor, require_space_write, validate_slug, ApiError};

#[derive(Serialize)]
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
    parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover: Option<String>,
    /// Unix timestamp (seconds) of the last file modification. 0 = unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<i64>,
}

#[derive(Serialize)]
pub struct PostFull {
    #[serde(flatten)]
    info: PostInfo,
    body: String,
}

#[derive(Serialize)]
pub struct PostEntry {
    #[serde(flatten)]
    pub info: PostInfo,
    pub space: String,
    pub category: String,
}

#[derive(Deserialize)]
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
    parent: Option<String>,
    license: Option<String>,
    cover: Option<String>,
}

#[derive(Deserialize)]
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
    parent: Option<String>,
    license: Option<String>,
    cover: Option<String>,
}

#[derive(Deserialize)]
pub struct PostAccessQuery {
    /// Share token for anonymous access to private posts.
    pub token: Option<String>,
}

/// Wrapper around `Frontmatter::serialize_with_body` for convenience.
fn serialize_post(fm: &Frontmatter, body: &str) -> Result<String, toml::ser::Error> {
    fm.serialize_with_body(body)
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
        parent: fm.parent.clone(),
        license: fm.license.clone(),
        cover: fm.cover.clone(),
        modified: None,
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
                parent: row.parent,
                license: row.license,
                cover: row.cover,
                modified: if row.file_mtime > 0 { Some(row.file_mtime) } else { None },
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
    let limit = params.limit.unwrap_or(DEFAULT_PAGE_SIZE).min(500);
    let offset = params.offset.unwrap_or(0);
    let rows = sakka_db::posts::list_all(&state.pool, limit, offset).await?;
    Ok(Json(rows.into_iter().map(PostEntry::from).collect()))
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path((space, category)): Path<(String, String)>,
) -> Result<Json<Vec<PostInfo>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;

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

    let mut posts = Vec::new();
    for entry in std::fs::read_dir(&cat_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }

        let raw = std::fs::read_to_string(&path)?;
        if let Ok((fm, _)) = parse_frontmatter(&raw) {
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

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
    Query(query): Query<PostAccessQuery>,
) -> Result<Json<PostFull>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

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

    // Enforce visibility for private posts
    if fm.visibility == "private" {
        let user = try_extract_auth(&state, &headers).await;
        let post_path = format!("{}/{}/{}", space, category, slug);
        check_private_access(
            &state, user, query.token.as_deref(),
            &space, &category, &slug, &post_path,
        ).await?;
    }

    Ok(Json(PostFull {
        info: post_info(slug, &fm),
        body,
    }))
}

/// Attempt to extract an `AuthUser` from the request headers without
/// rejecting unauthenticated requests. This mirrors the auth middleware
/// logic (session cache → DB session lookup) but returns `None` instead
/// of a 401 when no valid credentials are present.
///
/// Used by public routes that need *optional* auth (e.g. `get_one` for
/// private-post visibility checks).
async fn try_extract_auth(state: &AppState, headers: &HeaderMap) -> Option<AuthUser> {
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

/// Verify the caller has access to a private post.
///
/// Access is granted if any of the following hold:
/// 1. Authenticated user with admin/editor/moderator role
/// 2. Authenticated user whose `post_access` bitfield includes this post
/// 3. Valid, non-revoked share token in the `?token=` query param
async fn check_private_access(
    state: &AppState,
    user: Option<AuthUser>,
    share_token: Option<&str>,
    space: &str,
    category: &str,
    slug: &str,
    post_path: &str,
) -> Result<(), ApiError> {
    // Admin/editor/moderator bypasses all checks
    if let Some(ref u) = user {
        if u.role == "admin" || u.role == "editor" || u.role == "moderator" {
            return Ok(());
        }
    }

    // Check bitfield access for authenticated users
    if let Some(ref u) = user {
        if let Some(bit_idx) = sakka_db::post_access::get_bit_index(&state.pool, space, category, slug).await? {
            if sakka_db::post_access::has_access(&state.pool, u.id, bit_idx).await? {
                return Ok(());
            }
        }
    }

    // Check share token for anonymous access
    if let Some(token) = share_token {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let secret = state.share_secret.as_bytes();

        match sakka_auth::share_token::validate_share_token(secret, token, now) {
            Ok(payload) => {
                if payload.post_path != post_path {
                    return Err(ApiError::forbidden("Share token is for a different post"));
                }
                // Verify nonce matches (revocation check)
                let current_nonce = sakka_db::post_access::get_share_nonce(
                    &state.pool, space, category, slug,
                )
                .await
                .map_err(ApiError::from)?
                .unwrap_or_default();
                if payload.nonce != current_nonce {
                    return Err(ApiError::forbidden("Share link has been revoked"));
                }
                return Ok(());
            }
            Err(_) => {
                return Err(ApiError::forbidden("Invalid or expired share token"));
            }
        }
    }

    Err(ApiError::forbidden("This post requires access — sign in or use a share link"))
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

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let tags = payload.tags.unwrap_or_default();
    let draft = payload.draft.unwrap_or(true);

    // Resolve visibility: payload > space default > "public"
    let default_vis = {
        let space_toml = state.project_dir.join("content").join(&space).join("_space.toml");
        if let Ok(content) = std::fs::read_to_string(&space_toml) {
            toml::from_str::<sakka_content::content::space::SpaceConfig>(&content)
                .ok()
                .and_then(|c| c.default_visibility)
                .unwrap_or_else(|| "public".to_string())
        } else {
            "public".to_string()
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
        parent: payload.parent.filter(|s| !s.is_empty()),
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

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::POST_CREATE,
        Some("post"), Some(&format!("{}/{}/{}", space, category, slug)), None, None,
    ).await;

    let rel = format!("content/{}/{}/{}.typ", space, category, slug);
    super::commit_for_space(&state, &space, vec![rel], format!("Create {}/{}/{}", space, category, slug)).await;

    // Rebuild so the post is immediately live (serialized via BuildQueue)
    state.build_queue.build_background();

    Ok(Json(post_info(slug, &fm)))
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
    require_owner_or_editor(&auth_user, author_id)?;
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
    if let Some(ref parent) = payload.parent {
        let new_val = if parent.is_empty() { None } else { Some(parent.clone()) };
        if new_val != fm.parent {
            changes.push("parent");
        }
        fm.parent = new_val;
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

    // Slug rename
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
    } else {
        std::fs::write(&path, &content)?;

        if let Err(e) = sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &path, author_id),
        ).await {
            eprintln!("DB upsert after update failed: {}", e);
        }
    }

    let is_publishing = changes.contains(&"publish");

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

    Ok(Json(post_info(new_slug, &fm)))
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
    require_owner_or_editor(&auth_user, author_id)?;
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
) -> Result<Json<serde_json::Value>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

    let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
    require_owner_or_editor(&auth_user, author_id)?;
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

    Ok(Json(serde_json::json!({ "deleted": slug })))
}

/// Response item for the backlinks endpoint.
#[derive(Serialize)]
pub struct BacklinkOut {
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
    Extension(_auth_user): Extension<AuthUser>,
    Path((space_slug, post_slug)): Path<(String, String)>,
) -> Result<Json<Vec<BacklinkOut>>, ApiError> {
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

    // Collect backlinks and build response items.
    // Filter out draft and private posts — they must not leak metadata to callers.
    let mut backlinks: Vec<BacklinkOut> = graph
        .backlinks_to(content_id)
        .into_iter()
        .filter(|(_, src_data)| {
            !src_data.frontmatter.draft && src_data.frontmatter.visibility != "private"
        })
        .map(|(src_id, src_data)| {
            let (cat_id, cat_data) = graph.parent_category(src_id);
            let _ = cat_id;
            let snippet =
                extract_context_snippet(&src_data.typst_body, &post_slug, SNIPPET_RADIUS);
            BacklinkOut {
                slug: src_data.slug.clone(),
                title: src_data.frontmatter.title.clone(),
                category_slug: cat_data.slug.clone(),
                context_snippet: snippet,
            }
        })
        .collect();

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
#[derive(Serialize)]
pub struct PostLight {
    pub slug: String,
    pub title: String,
    pub category_slug: String,
    /// Unix timestamp (seconds) of last file modification.
    /// Derived from filesystem mtime when available; falls back to parsing
    /// the frontmatter `date` field (date-only → midnight UTC).
    /// TODO: wire a proper `updated_at` column in the DB so this is always
    /// authoritative rather than a filesystem/frontmatter approximation.
    pub updated_at: i64,
    /// Tags from frontmatter. Kept in PostLight so the navigator can derive
    /// per-space tag counts client-side without a separate endpoint. Tag
    /// namespace itself is global; this is just the per-post projection.
    pub tags: Vec<String>,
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
    Extension(_auth_user): Extension<AuthUser>,
    Path(space_slug): Path<String>,
    Query(params): Query<ListLightParams>,
) -> Result<Json<Vec<PostLight>>, ApiError> {
    validate_slug(&space_slug)?;

    let limit = params.limit.unwrap_or(LIST_LIGHT_DEFAULT).min(LIST_LIGHT_MAX);

    let content_dir = state.project_dir.join("content");
    let config = SiteConfig::load(&state.project_dir)
        .map_err(|e| ApiError::internal(format!("Failed to load site config: {e}")))?;

    // Build the graph on a blocking thread (filesystem I/O).
    // include_drafts=true so editor autocomplete sees all posts.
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
    // Filter out draft and private posts — they must not be enumerated by callers.
    let project_dir = state.project_dir.clone();
    let mut posts: Vec<PostLight> = graph
        .categories_of(space_id)
        .into_iter()
        .flat_map(|(cat_id, cat_data)| {
            let cat_slug = cat_data.slug.clone();
            // Clone per-category so the inner move closure owns its own copies.
            let proj = project_dir.clone();
            let spc = space_slug.clone();
            graph
                .contents_of(cat_id)
                .into_iter()
                .filter(|(_, content_data)| {
                    !content_data.frontmatter.draft
                        && content_data.frontmatter.visibility != "private"
                })
                .map(move |(_, content_data)| {
                    let updated_at = file_mtime_or_date_fallback(
                        &proj,
                        &spc,
                        &cat_slug,
                        &content_data.slug,
                        &content_data.frontmatter.date,
                    );
                    PostLight {
                        slug: content_data.slug.clone(),
                        title: content_data.frontmatter.title.clone(),
                        category_slug: cat_slug.clone(),
                        updated_at,
                        tags: content_data.frontmatter.tags.clone(),
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect();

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
mod tests {
    use super::*;
    use crate::api::auth::AuthUser;
    use sakka_media as media;
    use sakka_security::rate_limit::RateLimiter;
    use std::time::Duration;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(), tmp,
        ).unwrap();
        Arc::new(AppState {
            project_dir:       tmp.to_path_buf(),
            output_dir:        tmp.join("public"),
            api_token_hash:    None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend:   "local".into(),
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(1)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap().rp_name("Test").build().unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:      Vec::new(),
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       None,
            firewall_pool:       sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:       Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:      Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.to_path_buf(), std::time::Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.to_path_buf(), tmp.to_path_buf(), pool.clone()),
        })
    }

    /// Create a .typ file on disk and a matching DB record owned by `user_id`.
    fn create_post_on_disk(
        project_dir: &std::path::Path,
        space: &str, category: &str, slug: &str,
    ) {
        let dir = project_dir.join("content").join(space).join(category);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            "---\ntitle = \"Test Post\"\ndate = \"2026-01-01\"\n---\n= Test",
        ).unwrap();
    }

    async fn create_post_in_db(pool: &sakka_db::Pool, space: &str, category: &str, slug: &str, user_id: i64) {
        sakka_db::posts::upsert(pool, &sakka_db::posts::PostRow {
            space: space.into(), category: category.into(), slug: slug.into(),
            title: "Test Post".into(), date: "2026-01-01".into(),
            summary: None, draft: false, sticky: false,
            visibility: "public".into(), publish_at: None,
            content_type: "post".into(), parent: None,
            tags: "[]".into(), file_mtime: 0,
            author_id: Some(user_id), license: None, cover: None,
        }).await.unwrap();
    }

    /// Prove that `update` does NOT enforce space write permissions.
    ///
    /// An author restricted to space "allowed" calls the update handler
    /// on their own post in space "restricted". The handler should return
    /// 403 Forbidden but instead proceeds past the auth check (it fails
    /// later on rebuild, not on authorization).
    #[tokio::test]
    async fn update_bypasses_space_write_permission() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "author1", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();

        // Restrict user to "allowed" space only
        sakka_db::permissions::set(&state.pool, user_id, "allowed", "author").await.unwrap();

        // Create the post on disk + DB, owned by this user
        create_post_on_disk(tmp.path(), "restricted", "general", "my-post");
        create_post_in_db(&state.pool, "restricted", "general", "my-post", user_id).await;

        let user = AuthUser { id: user_id, username: "author1".into(), role: "author".into() };

        // Call the actual update handler
        let result = update(
            State(state),
            Extension(user),
            Path(("restricted".into(), "general".into(), "my-post".into())),
            Json(UpdatePost {
                title: Some("Hacked Title".into()),
                slug: None, tags: None, summary: None, draft: None,
                body: None, note: None, date: None, publish_at: None,
                visibility: None, sticky: None, parent: None,
                license: None, cover: None,
            }),
        ).await;

        #[allow(clippy::err_expect)] // Ok type doesn't impl Debug
        let err = result.err().expect("should be rejected");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN,
            "update must return 403 for restricted space, got {}", err.0);
    }

    /// Prove that `move_post` does NOT enforce space write permissions
    /// on the target space.
    ///
    /// An author moves their own post from "allowed" to "restricted".
    /// The handler should return 403 for the target space but doesn't.
    #[tokio::test]
    async fn move_post_bypasses_target_space_write_permission() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "author2", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();

        sakka_db::permissions::set(&state.pool, user_id, "allowed", "author").await.unwrap();

        // Post in "allowed" (source) — user has permission here
        create_post_on_disk(tmp.path(), "allowed", "general", "moveme");
        create_post_in_db(&state.pool, "allowed", "general", "moveme", user_id).await;

        // Target space "restricted" exists on disk but user has no permission
        let target_dir = tmp.path().join("content").join("restricted").join("general");
        std::fs::create_dir_all(&target_dir).unwrap();

        let user = AuthUser { id: user_id, username: "author2".into(), role: "author".into() };

        let result = move_post(
            State(state),
            Extension(user),
            Path(("allowed".into(), "general".into(), "moveme".into())),
            Json(MovePost {
                target_space: "restricted".into(),
                target_category: "general".into(),
            }),
        ).await;

        #[allow(clippy::err_expect)] // Ok type doesn't impl Debug
        let err = result.err().expect("should be rejected");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN,
            "move_post must return 403 for restricted target space, got {}", err.0);
    }

    /// Prove that `delete` does NOT enforce space write permissions.
    ///
    /// An author deletes their own post in a space they're denied
    /// access to. Handler should return 403 but doesn't.
    #[tokio::test]
    async fn delete_bypasses_space_write_permission() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "author3", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();

        sakka_db::permissions::set(&state.pool, user_id, "allowed", "author").await.unwrap();

        create_post_on_disk(tmp.path(), "restricted", "general", "doomed");
        create_post_in_db(&state.pool, "restricted", "general", "doomed", user_id).await;

        // Create .trash dir (delete handler moves files there)
        std::fs::create_dir_all(tmp.path().join(".trash")).unwrap();

        let user = AuthUser { id: user_id, username: "author3".into(), role: "author".into() };

        let result = delete(
            State(state),
            Extension(user),
            Path(("restricted".into(), "general".into(), "doomed".into())),
        ).await;

        #[allow(clippy::err_expect)] // Ok type doesn't impl Debug
        let err = result.err().expect("should be rejected");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN,
            "delete must return 403 for restricted space, got {}", err.0);
    }

    // -----------------------------------------------------------------------
    // Per-post access control integration tests
    // -----------------------------------------------------------------------

    /// Insert a DB record for a post without an author (no FK constraint).
    async fn create_post_in_db_no_author(
        pool: &sakka_db::Pool, space: &str, category: &str, slug: &str,
    ) {
        sakka_db::posts::upsert(pool, &sakka_db::posts::PostRow {
            space: space.into(), category: category.into(), slug: slug.into(),
            title: "Test Post".into(), date: "2026-01-01".into(),
            summary: None, draft: false, sticky: false,
            visibility: "private".into(), publish_at: None,
            content_type: "post".into(), parent: None,
            tags: "[]".into(), file_mtime: 0,
            author_id: None, license: None, cover: None,
        }).await.unwrap();
    }

    fn create_private_post_on_disk(
        project_dir: &std::path::Path,
        space: &str, category: &str, slug: &str,
    ) {
        let dir = project_dir.join("content").join(space).join(category);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            "---\ntitle = \"Private Post\"\ndate = \"2026-01-01\"\nvisibility = \"private\"\n---\n= Secret Content",
        ).unwrap();
    }

    #[tokio::test]
    async fn public_post_serves_without_auth() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_post_on_disk(tmp.path(), "blog", "general", "hello");

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "hello".into())),
            HeaderMap::new(),
            Query(PostAccessQuery { token: None }),
        ).await;

        assert!(result.is_ok(), "public post should serve without auth");
        assert_eq!(result.unwrap().info.slug, "hello");
    }

    #[tokio::test]
    async fn private_post_denied_without_auth() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_private_post_on_disk(tmp.path(), "blog", "general", "secret");

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "secret".into())),
            HeaderMap::new(),
            Query(PostAccessQuery { token: None }),
        ).await;

        #[allow(clippy::err_expect)]
        let err = result.err().expect("private post without auth should be rejected");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn admin_bypasses_private_post_check() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_private_post_on_disk(tmp.path(), "blog", "general", "secret");

        // Create admin user
        let user_id = sakka_db::users::create(
            &state.pool, "admin1",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        // Set up session in cache
        let raw_token = "test-admin-session-token";
        let token_hash = auth::sha256_hex(raw_token);
        state.session_cache.insert(
            token_hash,
            AuthUser { id: user_id, username: "admin1".into(), role: "admin".into() },
        ).await;

        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {raw_token}").parse().unwrap());

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "secret".into())),
            headers,
            Query(PostAccessQuery { token: None }),
        ).await;

        assert!(result.is_ok(), "admin should bypass private post check");
    }

    #[tokio::test]
    async fn bitfield_grant_allows_private_access() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_private_post_on_disk(tmp.path(), "blog", "general", "secret");

        // Create DB record for the post (needed for bit_index)
        create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

        // Create viewer user (author role, no admin bypass)
        let user_id = sakka_db::users::create(
            &state.pool, "viewer1",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();

        // Assign bit_index to post and grant user access
        let bit_idx = sakka_db::post_access::ensure_bit_index(
            &state.pool, "blog", "general", "secret",
        ).await.unwrap();
        sakka_db::post_access::grant(&state.pool, user_id, bit_idx).await.unwrap();

        // Set up session in cache
        let raw_token = "test-viewer-session-token";
        let token_hash = auth::sha256_hex(raw_token);
        state.session_cache.insert(
            token_hash,
            AuthUser { id: user_id, username: "viewer1".into(), role: "author".into() },
        ).await;

        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {raw_token}").parse().unwrap());

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "secret".into())),
            headers,
            Query(PostAccessQuery { token: None }),
        ).await;

        assert!(result.is_ok(), "bitfield grant should allow private post access");
    }

    #[tokio::test]
    async fn bitfield_revoke_denies_access() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
        create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

        let user_id = sakka_db::users::create(
            &state.pool, "viewer2",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();

        // Grant then revoke
        let bit_idx = sakka_db::post_access::ensure_bit_index(
            &state.pool, "blog", "general", "secret",
        ).await.unwrap();
        sakka_db::post_access::grant(&state.pool, user_id, bit_idx).await.unwrap();
        sakka_db::post_access::revoke(&state.pool, user_id, bit_idx).await.unwrap();

        // Set up session
        let raw_token = "test-viewer2-session-token";
        let token_hash = auth::sha256_hex(raw_token);
        state.session_cache.insert(
            token_hash,
            AuthUser { id: user_id, username: "viewer2".into(), role: "author".into() },
        ).await;

        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {raw_token}").parse().unwrap());

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "secret".into())),
            headers,
            Query(PostAccessQuery { token: None }),
        ).await;

        #[allow(clippy::err_expect)]
        let err = result.err().expect("revoked bitfield should deny access");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn share_token_allows_private_access() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
        create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

        // Ensure a share nonce exists
        let nonce = sakka_db::post_access::ensure_share_nonce(
            &state.pool, "blog", "general", "secret",
        ).await.unwrap();

        // api_token_hash is None, so the secret falls back to default
        let secret = b"test-share-secret";
        let post_path = "blog/general/secret";
        // Far-future expiry
        let expires_at = u64::MAX;
        let token = sakka_auth::share_token::create_share_token(
            secret, post_path, &nonce, expires_at,
        );

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "secret".into())),
            HeaderMap::new(),
            Query(PostAccessQuery { token: Some(token) }),
        ).await;

        assert!(result.is_ok(), "valid share token should allow private post access");
    }

    #[tokio::test]
    async fn expired_share_token_denied() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
        create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

        let nonce = sakka_db::post_access::ensure_share_nonce(
            &state.pool, "blog", "general", "secret",
        ).await.unwrap();

        let secret = b"test-share-secret";
        let post_path = "blog/general/secret";
        // Already expired (Unix epoch)
        let token = sakka_auth::share_token::create_share_token(
            secret, post_path, &nonce, 0,
        );

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "secret".into())),
            HeaderMap::new(),
            Query(PostAccessQuery { token: Some(token) }),
        ).await;

        #[allow(clippy::err_expect)]
        let err = result.err().expect("expired share token should be denied");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn rotated_nonce_revokes_share_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_private_post_on_disk(tmp.path(), "blog", "general", "secret");
        create_post_in_db_no_author(&state.pool, "blog", "general", "secret").await;

        // Create a token with the original nonce
        let nonce = sakka_db::post_access::ensure_share_nonce(
            &state.pool, "blog", "general", "secret",
        ).await.unwrap();

        let secret = b"test-share-secret";
        let post_path = "blog/general/secret";
        let token = sakka_auth::share_token::create_share_token(
            secret, post_path, &nonce, u64::MAX,
        );

        // Rotate the nonce (invalidates the token)
        sakka_db::post_access::rotate_share_nonce(
            &state.pool, "blog", "general", "secret",
        ).await.unwrap();

        let result = get_one(
            State(state),
            Path(("blog".into(), "general".into(), "secret".into())),
            HeaderMap::new(),
            Query(PostAccessQuery { token: Some(token) }),
        ).await;

        #[allow(clippy::err_expect)]
        let err = result.err().expect("rotated nonce should revoke share token");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
    }

    // -----------------------------------------------------------------------
    // Backlinks endpoint integration tests
    // -----------------------------------------------------------------------

    /// Write a minimal `sakka.toml` so `SiteConfig::load` succeeds.
    fn create_minimal_site_config(project_dir: &std::path::Path) {
        std::fs::write(
            project_dir.join("sakka.toml"),
            "title = \"Test Site\"\nbase_url = \"http://localhost\"\n",
        ).unwrap();
    }

    /// Write a .typ file with a custom body (for wikilink testing).
    fn create_note_on_disk(
        project_dir: &std::path::Path,
        space: &str, category: &str, slug: &str, title: &str, body: &str,
    ) {
        let dir = project_dir.join("content").join(space).join(category);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\n---\n{body}"),
        ).unwrap();
    }

    /// GET /spaces/:space/posts/:slug/backlinks with three notes: A, B→A, C→A+B.
    /// Verifies that B and C appear as backlinks of A, with correct snippets,
    /// sorted by slug, and that querying a non-existent post returns 404.
    #[tokio::test]
    async fn backlinks_returns_correct_results() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        // Note A — the target
        create_note_on_disk(
            tmp.path(), "notes", "general", "a",
            "Note A",
            "This is note A, the target note.",
        );
        // Note B — links to A with plain wikilink
        create_note_on_disk(
            tmp.path(), "notes", "general", "b",
            "Note B",
            "B refers to [[a]] in this line.",
        );
        // Note C — links to A with display text AND to B
        create_note_on_disk(
            tmp.path(), "notes", "general", "c",
            "Note C",
            "C links to [[a|see A]] and also to [[b]].",
        );

        // Query backlinks for A
        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let result = list_backlinks(
            State(state.clone()),
            Extension(auth),
            Path(("notes".into(), "a".into())),
        ).await;
        let Json(backlinks) = result.expect("should succeed");

        // Expect B and C (sorted by slug: b, c)
        assert_eq!(backlinks.len(), 2, "A should have 2 backlinks: {:?}",
            backlinks.iter().map(|b| &b.slug).collect::<Vec<_>>());
        assert_eq!(backlinks[0].slug, "b");
        assert_eq!(backlinks[1].slug, "c");

        // B's snippet should contain the wikilink reference
        let b_snippet = backlinks[0].context_snippet.as_deref().unwrap_or("");
        assert!(
            b_snippet.contains("[[a]]"),
            "B's snippet should contain [[a]]: {b_snippet}"
        );

        // C's snippet should contain the wikilink reference (with display text)
        let c_snippet = backlinks[1].context_snippet.as_deref().unwrap_or("");
        assert!(
            c_snippet.contains("[[a|see A]]"),
            "C's snippet should contain [[a|see A]]: {c_snippet}"
        );

        // Verify category_slug is populated
        assert_eq!(backlinks[0].category_slug, "general");
        assert_eq!(backlinks[1].category_slug, "general");
    }

    /// Querying backlinks for a post that doesn't exist returns 404.
    #[tokio::test]
    async fn backlinks_404_for_nonexistent_post() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        // Create the space + another post so the graph loads, but don't
        // create the "ghost" post.
        create_note_on_disk(
            tmp.path(), "notes", "general", "other",
            "Other", "Some content here.",
        );

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let result = list_backlinks(
            State(state),
            Extension(auth),
            Path(("notes".into(), "ghost".into())),
        ).await;

        let err = result.err().expect("should return an error for missing post");
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    /// Verify backlinks ordering is stable (sorted by slug ascending).
    #[tokio::test]
    async fn backlinks_ordering_is_stable() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        create_note_on_disk(tmp.path(), "notes", "general", "target",
            "Target", "The target note.");
        // Create backlinks with slugs out of alphabetical order as directories
        create_note_on_disk(tmp.path(), "notes", "general", "zzz-last",
            "ZZZ Last", "Links to [[target]].");
        create_note_on_disk(tmp.path(), "notes", "general", "aaa-first",
            "AAA First", "Also links to [[target]].");
        create_note_on_disk(tmp.path(), "notes", "general", "mmm-mid",
            "MMM Mid", "Middle reference to [[target]].");

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let Json(backlinks) = list_backlinks(
            State(state),
            Extension(auth),
            Path(("notes".into(), "target".into())),
        ).await.expect("should succeed");

        assert_eq!(backlinks.len(), 3);
        let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
        assert_eq!(slugs, vec!["aaa-first", "mmm-mid", "zzz-last"],
            "backlinks must be sorted by slug ascending: {:?}", slugs);
    }

    // -----------------------------------------------------------------------
    // list_lightweight endpoint integration tests
    // -----------------------------------------------------------------------

    /// Create a .typ file on disk with a specific date for ordering tests.
    fn create_note_with_date(
        project_dir: &std::path::Path,
        space: &str, category: &str, slug: &str, title: &str, date: &str,
    ) {
        let dir = project_dir.join("content").join(space).join(category);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            format!("---\ntitle = \"{title}\"\ndate = \"{date}\"\ncontent_type = \"note\"\n---\nBody of {title}."),
        ).unwrap();
    }

    /// Basic listing: 3 posts in a space → all 3 returned with correct fields,
    /// ordered by updated_at DESC (which for fresh files is fs mtime; for this
    /// test we write files sequentially and accept any valid ordering of fields).
    #[tokio::test]
    async fn list_lightweight_returns_all_posts() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        create_note_with_date(tmp.path(), "notes", "general", "alpha",  "Alpha Note",  "2026-01-01");
        create_note_with_date(tmp.path(), "notes", "general", "beta",   "Beta Note",   "2026-02-01");
        create_note_with_date(tmp.path(), "notes", "general", "gamma",  "Gamma Note",  "2026-03-01");

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let Json(posts) = list_lightweight(
            State(state),
            Extension(auth),
            Path("notes".into()),
            Query(ListLightParams { limit: None }),
        ).await.expect("should succeed");

        assert_eq!(posts.len(), 3, "should return all 3 posts, got: {:?}",
            posts.iter().map(|p| &p.slug).collect::<Vec<_>>());

        // Every entry must have the required fields populated.
        for p in &posts {
            assert!(!p.slug.is_empty(), "slug must not be empty");
            assert!(!p.title.is_empty(), "title must not be empty");
            assert!(!p.category_slug.is_empty(), "category_slug must not be empty");
            assert!(p.updated_at > 0, "updated_at must be a positive epoch value");
        }

        // category_slug must equal "general" for all entries.
        assert!(posts.iter().all(|p| p.category_slug == "general"),
            "all posts are in category 'general'");

        // Must be sorted by updated_at DESC.
        let timestamps: Vec<i64> = posts.iter().map(|p| p.updated_at).collect();
        for i in 0..timestamps.len() - 1 {
            assert!(
                timestamps[i] >= timestamps[i + 1],
                "posts must be ordered updated_at DESC: {:?}", timestamps
            );
        }
    }

    /// Limit is honoured: create 4 posts, request limit=2 → 2 most-recent returned.
    #[tokio::test]
    async fn list_lightweight_limit_honoured() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        // Write files with small sleeps between them so mtime differs and the
        // ordering is deterministic even on fast filesystems.  Fallback: if the
        // fs has 1-second mtime granularity the dates differ, which is fine.
        create_note_with_date(tmp.path(), "notes", "gen", "p1", "Post 1", "2026-01-01");
        create_note_with_date(tmp.path(), "notes", "gen", "p2", "Post 2", "2026-02-01");
        create_note_with_date(tmp.path(), "notes", "gen", "p3", "Post 3", "2026-03-01");
        create_note_with_date(tmp.path(), "notes", "gen", "p4", "Post 4", "2026-04-01");

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let Json(posts) = list_lightweight(
            State(state),
            Extension(auth),
            Path("notes".into()),
            Query(ListLightParams { limit: Some(2) }),
        ).await.expect("should succeed");

        assert_eq!(posts.len(), 2,
            "limit=2 should return exactly 2 posts, got {}", posts.len());
    }

    /// Limit clamping: a limit larger than LIST_LIGHT_MAX is silently clamped.
    /// With fewer than 500 posts the cap doesn't truncate the actual results,
    /// but we verify the handler doesn't reject the request.
    #[tokio::test]
    async fn list_lightweight_limit_clamped() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        // 3 posts — well below the 500-entry cap.
        create_note_with_date(tmp.path(), "notes", "gen", "x1", "X1", "2026-01-10");
        create_note_with_date(tmp.path(), "notes", "gen", "x2", "X2", "2026-01-20");
        create_note_with_date(tmp.path(), "notes", "gen", "x3", "X3", "2026-01-30");

        // Request limit=10000 — must be clamped to 500 without error.
        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let result = list_lightweight(
            State(state),
            Extension(auth),
            Path("notes".into()),
            Query(ListLightParams { limit: Some(10_000) }),
        ).await;
        let Json(posts) = result.expect("oversized limit should not return an error");

        // We only have 3 posts, so all 3 are returned (below the 500 cap).
        assert!(posts.len() <= LIST_LIGHT_MAX,
            "response must not exceed LIST_LIGHT_MAX={LIST_LIGHT_MAX}");
        assert_eq!(posts.len(), 3,
            "all 3 posts should be returned when count < cap");
    }

    /// A request for a space that doesn't exist returns 404.
    #[tokio::test]
    async fn list_lightweight_404_for_unknown_space() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let result = list_lightweight(
            State(state),
            Extension(auth),
            Path("nonexistent-space".into()),
            Query(ListLightParams { limit: None }),
        ).await;

        let err = result.err().expect("unknown space should return an error");
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
    }

    // -----------------------------------------------------------------------
    // Security: auth required + draft/private filtering
    // -----------------------------------------------------------------------

    /// Helper: write a .typ file with `draft = true` in the frontmatter.
    fn create_draft_note_on_disk(
        project_dir: &std::path::Path,
        space: &str, category: &str, slug: &str, title: &str, body: &str,
    ) {
        let dir = project_dir.join("content").join(space).join(category);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\ndraft = true\n---\n{body}"),
        ).unwrap();
    }

    /// Helper: write a .typ file with `visibility = "private"`.
    fn create_private_note_on_disk(
        project_dir: &std::path::Path,
        space: &str, category: &str, slug: &str, title: &str, body: &str,
    ) {
        let dir = project_dir.join("content").join(space).join(category);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\ncontent_type = \"note\"\nvisibility = \"private\"\n---\n{body}"),
        ).unwrap();
    }

    /// A draft note linking to a published note must NOT appear in backlinks.
    ///
    /// This prevents leaking the existence/title/snippet of an unpublished note
    /// to callers who query the target's backlinks.
    #[tokio::test]
    async fn list_backlinks_omits_drafts() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        // Published target note
        create_note_on_disk(tmp.path(), "notes", "general", "target",
            "Target Note", "The target.");
        // Draft note that links to the target — must be filtered from backlinks
        create_draft_note_on_disk(tmp.path(), "notes", "general", "draft-linker",
            "Draft Linker", "Draft links to [[target]] here.");
        // Published note that also links — should appear normally
        create_note_on_disk(tmp.path(), "notes", "general", "pub-linker",
            "Published Linker", "Also links to [[target]].");

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let Json(backlinks) = list_backlinks(
            State(state),
            Extension(auth),
            Path(("notes".into(), "target".into())),
        ).await.expect("should succeed");

        let slugs: Vec<&str> = backlinks.iter().map(|b| b.slug.as_str()).collect();
        assert!(
            !slugs.contains(&"draft-linker"),
            "draft note must not appear in backlinks, got: {slugs:?}"
        );
        assert!(
            slugs.contains(&"pub-linker"),
            "published linker must appear in backlinks, got: {slugs:?}"
        );
        assert_eq!(backlinks.len(), 1,
            "only 1 published backlink expected, got {}: {slugs:?}", backlinks.len());
    }

    /// Private notes must not appear in backlinks or the light listing.
    ///
    /// A private note linking to a published note must be excluded from
    /// the backlinks response, same as drafts.
    #[tokio::test]
    async fn list_backlinks_omits_private() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        create_note_on_disk(tmp.path(), "notes", "general", "target2",
            "Target 2", "Another target note.");
        create_private_note_on_disk(tmp.path(), "notes", "general", "priv-linker",
            "Private Linker", "Private note links to [[target2]].");

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let Json(backlinks) = list_backlinks(
            State(state),
            Extension(auth),
            Path(("notes".into(), "target2".into())),
        ).await.expect("should succeed");

        assert!(
            backlinks.is_empty(),
            "private linker must not appear in backlinks, got: {:?}",
            backlinks.iter().map(|b| &b.slug).collect::<Vec<_>>()
        );
    }

    /// list_lightweight must not return draft posts.
    ///
    /// Space with 2 published notes + 1 draft → only 2 returned.
    #[tokio::test]
    async fn list_lightweight_omits_drafts() {
        let tmp = TempDir::new().unwrap();
        create_minimal_site_config(tmp.path());
        let state = make_state(tmp.path()).await;

        create_note_with_date(tmp.path(), "notes", "general", "pub1", "Published 1", "2026-01-01");
        create_note_with_date(tmp.path(), "notes", "general", "pub2", "Published 2", "2026-02-01");
        // Draft note — must not appear in response
        create_draft_note_on_disk(tmp.path(), "notes", "general", "draft-note",
            "Draft Note", "This is a draft.");

        let auth = AuthUser { id: 1, username: "editor".into(), role: "editor".into() };
        let Json(posts) = list_lightweight(
            State(state),
            Extension(auth),
            Path("notes".into()),
            Query(ListLightParams { limit: None }),
        ).await.expect("should succeed");

        let slugs: Vec<&str> = posts.iter().map(|p| p.slug.as_str()).collect();
        assert_eq!(posts.len(), 2,
            "only 2 published posts expected, draft must be filtered, got {}: {slugs:?}",
            posts.len());
        assert!(!slugs.contains(&"draft-note"),
            "draft-note must not appear in light listing: {slugs:?}");
    }
}
