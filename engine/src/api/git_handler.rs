use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use sakka_content::config::SiteConfig;
use sakka_content::content::frontmatter::parse_frontmatter;
use sakka_git as git;
use sakka_git::AuthMethod;
use crate::serve::AppState;

use super::{require_admin, require_editor_or_admin, validate_slug, ApiError};

// --- Response types ---

#[derive(Serialize)]
pub struct GitStatusResponse {
    pub enabled: bool,
    pub initialized: bool,
    pub remote_configured: bool,
    pub remote_url: Option<String>,
    pub unpushed_count: u32,
    pub total_versions: u32,
}

#[derive(Serialize)]
pub struct VersionContent {
    pub id: String,
    pub timestamp: String,
    pub title: String,
    pub body: String,
}

#[derive(Deserialize)]
pub struct RestoreRequest {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub version_id: String,
}

#[derive(Serialize)]
pub struct RestoreResponse {
    pub restored: bool,
    pub version_id: String,
}

#[derive(Serialize)]
pub struct SyncResponse {
    pub success: bool,
    pub message: String,
}

#[derive(Deserialize)]
pub struct UpdateGitConfig {
    pub enabled: Option<bool>,
    pub remote_url: Option<String>,
    pub auth_method: Option<String>,
    pub username: Option<String>,
    pub token: Option<String>,
    pub ssh_key_path: Option<String>,
}

#[derive(Serialize)]
pub struct GitConfigResponse {
    pub enabled: bool,
    pub remote_url: Option<String>,
    pub auth_method: Option<String>,
    pub username: Option<String>,
    pub has_token: bool,
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    pub limit: Option<usize>,
}

// --- Handlers ---

pub async fn get_status(
    State(state): State<Arc<AppState>>,
) -> Result<Json<GitStatusResponse>, ApiError> {
    let config = SiteConfig::load(&state.project_dir).ok();
    let enabled = config.as_ref().is_some_and(|c| c.git.enabled);

    let status = git::repo_status(&state.project_dir).unwrap_or(git::RepoStatus {
        initialized: false,
        has_remote: false,
        remote_url: None,
        unpushed_count: 0,
        total_versions: 0,
    });

    Ok(Json(GitStatusResponse {
        enabled,
        initialized: status.initialized,
        remote_configured: status.has_remote,
        remote_url: status.remote_url,
        unpushed_count: status.unpushed_count,
        total_versions: status.total_versions,
    }))
}

pub async fn get_history(
    State(state): State<Arc<AppState>>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<Vec<git::VersionEntry>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

    let rel_path = format!("content/{}/{}/{}.typ", space, category, slug);
    let limit = query.limit.unwrap_or(50);

    let entries = git::file_history(&state.project_dir, &rel_path, limit)
        .unwrap_or_default();

    Ok(Json(entries))
}

pub async fn get_version(
    State(state): State<Arc<AppState>>,
    Path((commit_id, space, category, slug)): Path<(String, String, String, String)>,
) -> Result<Json<VersionContent>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    validate_commit_id(&commit_id)?;

    let rel_path = format!("content/{}/{}/{}.typ", space, category, slug);

    let raw = git::file_at_version(&state.project_dir, &commit_id, &rel_path)?
        .ok_or_else(|| ApiError::not_found("File not found at this version"))?;

    let (fm, body) = parse_frontmatter(&raw)
        .map_err(|e| ApiError::bad_request(format!("Failed to parse version: {}", e)))?;

    // Find the timestamp from the commit
    let entries = git::file_history(&state.project_dir, &rel_path, 100)
        .unwrap_or_default();
    let timestamp = entries
        .iter()
        .find(|e| e.full_id == commit_id || e.id == commit_id)
        .map(|e| e.timestamp.clone())
        .unwrap_or_default();

    Ok(Json(VersionContent {
        id: commit_id,
        timestamp,
        title: fm.title,
        body,
    }))
}

pub async fn get_diff(
    State(state): State<Arc<AppState>>,
    Path((commit_id, space, category, slug)): Path<(String, String, String, String)>,
) -> Result<Json<Vec<git::DiffLine>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    validate_commit_id(&commit_id)?;

    let rel_path = format!("content/{}/{}/{}.typ", space, category, slug);
    let lines = git::file_diff(&state.project_dir, &commit_id, &rel_path)?;

    Ok(Json(lines))
}

pub async fn restore(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<RestoreRequest>,
) -> Result<Json<RestoreResponse>, ApiError> {
    require_editor_or_admin(&auth_user)?;
    validate_slug(&payload.space)?;
    validate_slug(&payload.category)?;
    validate_slug(&payload.slug)?;
    validate_commit_id(&payload.version_id)?;

    let rel_path = format!(
        "content/{}/{}/{}.typ",
        payload.space, payload.category, payload.slug
    );

    git::restore_file(&state.project_dir, &payload.version_id, &rel_path)?;

    // Sync restored file into the DB index so metadata (title, tags, etc.)
    // reflects the restored version immediately — not only after server restart.
    let abs_path = state.project_dir.join(&rel_path);
    if let Ok(raw) = std::fs::read_to_string(&abs_path) {
        if let Ok((fm, _)) = parse_frontmatter(&raw) {
            let row = sakka_db::posts::row_from_fm(
                &payload.space,
                &payload.category,
                &payload.slug,
                &fm,
                &abs_path,
                None, // preserve original author via ON CONFLICT
            );
            if let Err(e) = sakka_db::posts::upsert(&state.pool, &row).await {
                eprintln!("DB upsert after restore failed: {}", e);
            }
        }
    }

    // Commit the restore
    let msg = format!("Restore {} to earlier version", payload.slug);
    git::try_commit_async(state.project_dir.clone(), msg).await;

    // Rebuild
    crate::builder::build_async(state.project_dir.clone(), state.output_dir.clone(), false, state.pool.clone())
        .await
        .map_err(|e| anyhow::anyhow!("Restored but rebuild failed: {}", e))?;

    Ok(Json(RestoreResponse {
        restored: true,
        version_id: payload.version_id,
    }))
}

pub async fn trigger_sync(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<SyncResponse>, ApiError> {
    require_admin(&auth_user)?;
    let config = SiteConfig::load(&state.project_dir)?;
    let git_config = &config.git;

    let remote_url = git_config
        .remote_url
        .as_deref()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| ApiError::bad_request("No remote URL configured"))?;

    // Ensure remote is configured
    git::configure_remote(&state.project_dir, remote_url)?;

    let auth = build_auth_method(git_config);

    git::push_to_remote(&state.project_dir, &auth)?;

    Ok(Json(SyncResponse {
        success: true,
        message: "Synced to remote".to_string(),
    }))
}

pub async fn get_config(
    State(state): State<Arc<AppState>>,
) -> Result<Json<GitConfigResponse>, ApiError> {
    let config = SiteConfig::load(&state.project_dir)?;

    Ok(Json(GitConfigResponse {
        enabled: config.git.enabled,
        remote_url: config.git.remote_url,
        auth_method: config.git.auth_method,
        username: config.git.username,
        has_token: config.git.token.is_some(),
    }))
}

pub async fn update_config(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<UpdateGitConfig>,
) -> Result<Json<GitConfigResponse>, ApiError> {
    require_admin(&auth_user)?;
    let mut config = SiteConfig::load(&state.project_dir)?;

    if let Some(enabled) = payload.enabled {
        config.git.enabled = enabled;
    }
    if let Some(remote_url) = payload.remote_url {
        config.git.remote_url = if remote_url.is_empty() {
            None
        } else {
            Some(remote_url)
        };
    }
    if let Some(auth_method) = payload.auth_method {
        config.git.auth_method = if auth_method.is_empty() {
            None
        } else {
            Some(auth_method)
        };
    }
    if let Some(username) = payload.username {
        config.git.username = if username.is_empty() {
            None
        } else {
            Some(username)
        };
    }
    if let Some(token) = payload.token {
        config.git.token = if token.is_empty() {
            None
        } else {
            Some(token)
        };
    }
    if let Some(ssh_key_path) = payload.ssh_key_path {
        config.git.ssh_key_path = if ssh_key_path.is_empty() {
            None
        } else {
            Some(ssh_key_path)
        };
    }

    // If remote URL changed, update the git remote too
    if let Some(ref url) = config.git.remote_url {
        if let Err(e) = git::configure_remote(&state.project_dir, url) {
            eprintln!("Warning: failed to configure git remote: {}", e);
        }
    }

    config.save(&state.project_dir)?;

    Ok(Json(GitConfigResponse {
        enabled: config.git.enabled,
        remote_url: config.git.remote_url,
        auth_method: config.git.auth_method,
        username: config.git.username,
        has_token: config.git.token.is_some(),
    }))
}

// --- Helpers ---

fn validate_commit_id(id: &str) -> Result<(), ApiError> {
    if id.is_empty() || id.len() > 40 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request(format!(
            "Invalid commit ID: '{}'",
            id
        )));
    }
    Ok(())
}

fn build_auth_method(config: &sakka_content::config::GitConfig) -> AuthMethod {
    match config.auth_method.as_deref() {
        Some("token") => AuthMethod::Token {
            username: config.username.clone().unwrap_or_default(),
            token: config.token.clone().unwrap_or_default(),
        },
        Some("ssh") => AuthMethod::Ssh {
            key_path: config.ssh_key_path.clone(),
        },
        _ => AuthMethod::None,
    }
}
