use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::content::frontmatter::parse_frontmatter;
use crate::serve::AppState;

use super::ApiError;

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
    pub subblog: String,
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

pub async fn list_all(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PostEntry>>, ApiError> {
    let content_dir = state.project_dir.join("content");
    let mut entries = Vec::new();

    if !content_dir.exists() {
        return Ok(Json(entries));
    }

    for sb_entry in std::fs::read_dir(&content_dir)? {
        let sb_entry = sb_entry?;
        let sb_path = sb_entry.path();
        if !sb_path.is_dir() {
            continue;
        }
        let subblog = sb_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if subblog.starts_with('.') {
            continue;
        }

        for cat_entry in std::fs::read_dir(&sb_path)? {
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
                        subblog: subblog.clone(),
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
    Path((subblog, category)): Path<(String, String)>,
) -> Result<Json<Vec<PostInfo>>, ApiError> {
    let cat_dir = state
        .project_dir
        .join("content")
        .join(&subblog)
        .join(&category);
    if !cat_dir.exists() {
        return Err(anyhow::anyhow!("Category '{}/{}' not found", subblog, category).into());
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
    Path((subblog, category, slug)): Path<(String, String, String)>,
) -> Result<Json<PostFull>, ApiError> {
    let path = state
        .project_dir
        .join("content")
        .join(&subblog)
        .join(&category)
        .join(format!("{}.typ", slug));

    if !path.exists() {
        return Err(anyhow::anyhow!("Post not found: {}/{}/{}", subblog, category, slug).into());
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
    Path((subblog, category)): Path<(String, String)>,
    Json(payload): Json<CreatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    let slug = slug::slugify(&payload.title);
    let cat_dir = state
        .project_dir
        .join("content")
        .join(&subblog)
        .join(&category);

    if !cat_dir.exists() {
        return Err(anyhow::anyhow!("Category '{}/{}' not found", subblog, category).into());
    }

    let path = cat_dir.join(format!("{}.typ", slug));
    if path.exists() {
        return Err(anyhow::anyhow!("Post '{}' already exists", slug).into());
    }

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let tags = payload.tags.unwrap_or_default();
    let draft = payload.draft.unwrap_or(true);

    let tags_str = tags
        .iter()
        .map(|t| format!("\"{}\"", t))
        .collect::<Vec<_>>()
        .join(", ");

    let mut frontmatter = format!(
        "---\ntitle = \"{}\"\ndate = \"{}\"\ntags = [{}]\ndraft = {}\n",
        payload.title, today, tags_str, draft
    );
    if let Some(ref summary) = payload.summary {
        frontmatter.push_str(&format!("summary = \"{}\"\n", summary));
    }
    frontmatter.push_str("---\n\n");
    frontmatter.push_str(&payload.body);

    std::fs::write(&path, frontmatter)?;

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
    Path((subblog, category, slug)): Path<(String, String, String)>,
    Json(payload): Json<UpdatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    let path = state
        .project_dir
        .join("content")
        .join(&subblog)
        .join(&category)
        .join(format!("{}.typ", slug));

    if !path.exists() {
        return Err(anyhow::anyhow!("Post not found: {}/{}/{}", subblog, category, slug).into());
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

    let tags_str = fm
        .tags
        .iter()
        .map(|t| format!("\"{}\"", t))
        .collect::<Vec<_>>()
        .join(", ");

    let mut content = format!(
        "---\ntitle = \"{}\"\ndate = \"{}\"\ntags = [{}]\ndraft = {}\n",
        fm.title, fm.date, tags_str, fm.draft
    );
    if let Some(ref summary) = fm.summary {
        content.push_str(&format!("summary = \"{}\"\n", summary));
    }
    content.push_str("---\n\n");
    content.push_str(&body);

    std::fs::write(&path, content)?;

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
    Path((subblog, category, slug)): Path<(String, String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let path = state
        .project_dir
        .join("content")
        .join(&subblog)
        .join(&category)
        .join(format!("{}.typ", slug));

    if !path.exists() {
        return Err(anyhow::anyhow!("Post not found: {}/{}/{}", subblog, category, slug).into());
    }

    std::fs::remove_file(&path)?;

    // Rebuild so the deletion is reflected immediately
    crate::builder::build(&state.project_dir, &state.output_dir, false)
        .map_err(|e| anyhow::anyhow!("Post deleted but rebuild failed: {}", e))?;

    Ok(Json(serde_json::json!({ "deleted": slug })))
}
