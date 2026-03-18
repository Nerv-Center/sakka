use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use sakka_content::content::frontmatter::{parse_frontmatter, Frontmatter};
use crate::serve::AppState;

use super::{require_owner_or_editor, require_space_write, validate_slug, ApiError};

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
    /// ISO 8601 timestamp of the last file modification.
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<String>,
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
        let modified = if row.file_mtime > 0 {
            chrono::DateTime::from_timestamp(row.file_mtime, 0)
                .map(|dt| dt.to_rfc3339())
        } else {
            None
        };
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
                modified,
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

    Ok(Json(PostFull {
        info: post_info(slug, &fm),
        body,
    }))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category)): Path<(String, String)>,
    Json(payload): Json<CreatePost>,
) -> Result<Json<PostInfo>, ApiError> {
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

    sakka_git::try_commit_async(state.project_dir.clone(), format!("Create {}/{}/{}", space, category, slug)).await;

    // Rebuild so the post is immediately live
    crate::builder::build_async(state.project_dir.clone(), state.output_dir.clone(), false, state.pool.clone())
        .await
        .map_err(|e| anyhow::anyhow!("Post saved but rebuild failed: {}", e))?;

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
    if payload.draft == Some(false) && !fm.draft {
        if fm.publish_at.is_some()
            && changes.contains(&"publish")
            && !changes.contains(&"schedule")
        {
            fm.publish_at = None;
        }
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

    if is_publishing {
        let rel_path = format!("content/{}/{}/{}.typ", space, category, new_slug);
        let msg = append_note(format!("Publish {}", new_slug));
        sakka_git::try_squash_async(state.project_dir.clone(), rel_path, msg).await;
    } else {
        let subject = if changes.is_empty() {
            format!("Touch {}", new_slug)
        } else {
            format!("Update {}: {}", new_slug, changes.join(", "))
        };
        sakka_git::try_commit_async(state.project_dir.clone(), append_note(subject)).await;
    }

    // Rebuild so the changes are immediately live
    crate::builder::build_async(state.project_dir.clone(), state.output_dir.clone(), false, state.pool.clone())
        .await
        .map_err(|e| anyhow::anyhow!("Post saved but rebuild failed: {}", e))?;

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

    sakka_git::try_commit_async(
        state.project_dir.clone(),
        format!(
            "Move {}/{}/{} to {}/{}/{}",
            space, category, slug, payload.target_space, payload.target_category, slug
        ),
    ).await;

    crate::builder::build_async(state.project_dir.clone(), state.output_dir.clone(), false, state.pool.clone())
        .await
        .map_err(|e| anyhow::anyhow!("Post moved but rebuild failed: {}", e))?;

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

    sakka_git::try_commit_async(
        state.project_dir.clone(),
        format!("Trash {}/{}/{}", space, category, slug),
    ).await;

    // Rebuild so the deletion is reflected immediately
    crate::builder::build_async(state.project_dir.clone(), state.output_dir.clone(), false, state.pool.clone())
        .await
        .map_err(|e| anyhow::anyhow!("Post trashed but rebuild failed: {}", e))?;

    Ok(Json(serde_json::json!({ "deleted": slug })))
}
