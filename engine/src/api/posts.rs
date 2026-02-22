use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::content::frontmatter::{parse_frontmatter, Frontmatter};
use crate::serve::AppState;

use super::{validate_slug, ApiError};

#[derive(Serialize)]
pub struct PostInfo {
    slug: String,
    title: String,
    date: String,
    tags: Vec<String>,
    summary: Option<String>,
    draft: bool,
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
    tags: Option<Vec<String>>,
    summary: Option<String>,
    draft: Option<bool>,
    body: String,
}

#[derive(Deserialize)]
pub struct UpdatePost {
    title: Option<String>,
    tags: Option<Vec<String>>,
    summary: Option<String>,
    draft: Option<bool>,
    body: Option<String>,
}

/// Serialize a Frontmatter struct into a `---\n...\n---\n\n` delimited string
/// followed by the body. Uses toml::to_string_pretty to prevent injection.
fn serialize_post(fm: &Frontmatter, body: &str) -> Result<String, toml::ser::Error> {
    let fm_toml = toml::to_string_pretty(fm)?;
    Ok(format!("---\n{}---\n\n{}", fm_toml, body))
}

pub async fn list_all(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    let content_dir = state.project_dir.join("content");
    let mut entries = Vec::new();

    if !content_dir.exists() {
        return Ok(Json(entries));
    }

    for sp_entry in std::fs::read_dir(&content_dir)? {
        let sp_entry = sp_entry?;
        let sp_path = sp_entry.path();
        if !sp_path.is_dir() {
            continue;
        }
        let space = sp_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if space.starts_with('.') {
            continue;
        }

        for cat_entry in std::fs::read_dir(&sp_path)? {
            let cat_entry = cat_entry?;
            let cat_path = cat_entry.path();
            if !cat_path.is_dir() {
                continue;
            }
            let category = cat_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if category.starts_with('.') || category.starts_with('_') {
                continue;
            }

            for file_entry in std::fs::read_dir(&cat_path)? {
                let file_entry = file_entry?;
                let path = file_entry.path();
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
                    entries.push(PostEntry {
                        info: PostInfo {
                            slug,
                            title: fm.title,
                            date: fm.date,
                            tags: fm.tags,
                            summary: fm.summary,
                            draft: fm.draft,
                        },
                        space: space.clone(),
                        category: category.clone(),
                    });
                }
            }
        }
    }

    entries.sort_by(|a, b| b.info.date.cmp(&a.info.date));
    Ok(Json(entries))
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
            posts.push(PostInfo {
                slug,
                title: fm.title,
                date: fm.date,
                tags: fm.tags,
                summary: fm.summary,
                draft: fm.draft,
            });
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
        info: PostInfo {
            slug,
            title: fm.title,
            date: fm.date,
            tags: fm.tags,
            summary: fm.summary,
            draft: fm.draft,
        },
        body,
    }))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Path((space, category)): Path<(String, String)>,
    Json(payload): Json<CreatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;

    let slug = slug::slugify(&payload.title);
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
    };
    let content = serialize_post(&fm, &payload.body)?;
    std::fs::write(&path, content)?;

    crate::git::try_commit(&state.project_dir, &format!("Create {}/{}/{}", space, category, slug));

    // Rebuild so the post is immediately live
    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("Post saved but rebuild failed: {}", e))?;

    Ok(Json(PostInfo {
        slug,
        title: payload.title,
        date: today,
        tags,
        summary: payload.summary,
        draft,
    }))
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Json(payload): Json<UpdatePost>,
) -> Result<Json<PostInfo>, ApiError> {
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
    let (mut fm, mut body) = parse_frontmatter(&raw)?;

    if let Some(title) = payload.title {
        fm.title = title;
    }
    if let Some(tags) = payload.tags {
        fm.tags = tags;
    }
    if let Some(summary) = payload.summary {
        fm.summary = Some(summary);
    }
    if let Some(draft) = payload.draft {
        fm.draft = draft;
    }
    if let Some(new_body) = payload.body {
        body = new_body;
    }

    // Use proper TOML serialization (prevents injection)
    let content = serialize_post(&fm, &body)?;
    std::fs::write(&path, content)?;

    crate::git::try_commit(&state.project_dir, &format!("Update {}/{}/{}", space, category, slug));

    // Rebuild so the changes are immediately live
    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("Post saved but rebuild failed: {}", e))?;

    Ok(Json(PostInfo {
        slug,
        title: fm.title,
        date: fm.date,
        tags: fm.tags,
        summary: fm.summary,
        draft: fm.draft,
    }))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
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

    std::fs::remove_file(&path)?;

    crate::git::try_commit(&state.project_dir, &format!("Delete {}/{}/{}", space, category, slug));

    // Rebuild so the deletion is reflected immediately
    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("Post deleted but rebuild failed: {}", e))?;

    Ok(Json(serde_json::json!({ "deleted": slug })))
}
