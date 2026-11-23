use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;
use sakka_git::AuthMethod;

use super::ApiError;

// --- Types ---

#[derive(Serialize, schemars::JsonSchema)]
pub struct GitRemoteInfo {
    pub codename: String,
    pub remote_url: String,
    pub auth_method: String,
    pub username: String,
    pub has_token: bool,
    pub assigned_spaces: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct GitRemoteStatus {
    pub codename: String,
    pub initialized: bool,
    pub has_remote: bool,
    pub unpushed_count: u32,
    pub total_versions: u32,
}

#[derive(Deserialize)]
pub struct CreateGitRemote {
    pub codename: String,
    pub remote_url: String,
    pub auth_method: Option<String>,
    pub username: Option<String>,
    pub token: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateGitRemote {
    pub remote_url: Option<String>,
    pub auth_method: Option<String>,
    pub username: Option<String>,
    pub token: Option<String>,
}

// Named distinctly from `git_handler::SyncResponse` (same shape, different
// endpoint) so both can be generated schema roots without a barrel export
// collision.
#[derive(Serialize, schemars::JsonSchema)]
pub struct GitRemoteSyncResponse {
    pub success: bool,
    pub message: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct RemoteDeleteResponse {
    pub deleted: String,
    pub spaces_unassigned: u64,
}

// --- Validation ---

fn validate_codename(name: &str) -> Result<(), ApiError> {
    if name.is_empty() || name.len() > 64 {
        return Err(ApiError::bad_request("Name must be 1-64 characters"));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::bad_request(
            "Name must contain only alphanumeric characters, hyphens, and underscores",
        ));
    }
    if name.starts_with('.') {
        return Err(ApiError::bad_request("Name must not start with a dot"));
    }
    Ok(())
}

// --- Handlers ---

async fn begin_remote_write(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
) -> Result<sakka_db::git_remotes::GitRemoteWrite, ApiError> {
    use sakka_db::git_remotes::BeginOperatorWrite;
    use sakka_db::grant_authority::GrantActor;

    let hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match hash.as_deref() {
        Some(presenting_hash) => GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash,
        },
        None => GrantActor::GlobalToken,
    };
    match sakka_db::git_remotes::begin_operator_write(&state.pool, actor).await? {
        BeginOperatorWrite::Granted(writer) => Ok(writer),
        BeginOperatorWrite::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        BeginOperatorWrite::AuthorityRevoked => {
            Err(ApiError::forbidden("Operator permission required"))
        }
    }
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<GitRemoteInfo>>, ApiError> {
    let rows = sakka_db::git_remotes::list_with_counts(&state.pool).await?;

    let result = rows
        .into_iter()
        .map(|(row, count)| GitRemoteInfo {
            codename: row.codename,
            remote_url: row.remote_url,
            auth_method: row.auth_method,
            username: row.username,
            has_token: !row.token.is_empty(),
            assigned_spaces: count,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect();

    Ok(Json(result))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<CreateGitRemote>,
) -> Result<Json<GitRemoteInfo>, ApiError> {
    validate_codename(&payload.codename)?;
    super::git_handler::validate_remote_url(&payload.remote_url)?;

    if sakka_db::git_remotes::get(&state.pool, &payload.codename)
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(format!(
            "Name '{}' already exists",
            payload.codename
        )));
    }

    let now = sakka_content::dates::now_seconds();
    let row = sakka_db::git_remotes::GitRemoteRow {
        codename: payload.codename.clone(),
        remote_url: payload.remote_url,
        auth_method: payload.auth_method.unwrap_or_else(|| "none".into()),
        username: payload.username.unwrap_or_default(),
        token: payload.token.unwrap_or_default(),
        created_at: now,
        updated_at: now,
    };
    let mut writer = begin_remote_write(&state, &auth_user, &headers).await?;
    writer.insert(&row).await?;
    writer.commit().await?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let cn = row.codename.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            "git_remote.create",
            Some("git_remote"),
            Some(&cn),
            None,
            None,
        )
        .await;
    });

    Ok(Json(GitRemoteInfo {
        codename: row.codename,
        remote_url: row.remote_url,
        auth_method: row.auth_method,
        username: row.username,
        has_token: !row.token.is_empty(),
        assigned_spaces: 0,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(codename): Path<String>,
    headers: HeaderMap,
    Json(payload): Json<UpdateGitRemote>,
) -> Result<Json<GitRemoteInfo>, ApiError> {
    let mut row = sakka_db::git_remotes::get(&state.pool, &codename)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Name '{}' not found", codename)))?;

    if let Some(url) = payload.remote_url {
        super::git_handler::validate_remote_url(&url)?;
        row.remote_url = url;
    }
    if let Some(method) = payload.auth_method {
        row.auth_method = if method.is_empty() {
            "none".into()
        } else {
            method
        };
    }
    if let Some(username) = payload.username {
        row.username = username;
    }
    if let Some(token) = payload.token {
        row.token = token;
    }
    row.updated_at = sakka_content::dates::now_seconds();

    let mut writer = begin_remote_write(&state, &auth_user, &headers).await?;
    writer.update(&codename, &row).await?;
    writer.commit().await?;

    let count = sakka_db::git_remotes::assigned_space_count(&state.pool, &codename).await?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let cn = codename.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            "git_remote.update",
            Some("git_remote"),
            Some(&cn),
            None,
            None,
        )
        .await;
    });

    Ok(Json(GitRemoteInfo {
        codename: row.codename,
        remote_url: row.remote_url,
        auth_method: row.auth_method,
        username: row.username,
        has_token: !row.token.is_empty(),
        assigned_spaces: count,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(codename): Path<String>,
) -> Result<Json<RemoteDeleteResponse>, ApiError> {
    if sakka_db::git_remotes::get(&state.pool, &codename)
        .await?
        .is_none()
    {
        return Err(ApiError::not_found(format!(
            "Name '{}' not found",
            codename
        )));
    }

    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("git-remote-delete", &auth_user.username).await;
    let mut writer = begin_remote_write(&state, &auth_user, &headers).await?;
    let cleared = writer.delete_and_unassign(&codename).await?;
    writer.commit().await?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let cn = codename.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            "git_remote.delete",
            Some("git_remote"),
            Some(&cn),
            None,
            None,
        )
        .await;
    });

    Ok(Json(RemoteDeleteResponse {
        deleted: codename,
        spaces_unassigned: cleared,
    }))
}

/// Push a codename's repository. The operator's authority is rechecked and
/// the sync audited in one write that commits before the push starts, so no
/// push begins after the operator is revoked.
pub async fn sync(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(codename): Path<String>,
) -> Result<Json<GitRemoteSyncResponse>, ApiError> {
    let mut write = authority.begin(&state).await?;
    let row = sakka_db::git_remotes::get_in(&mut write, &codename)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Name '{}' not found", codename)))?;
    write
        .audit("git_remote.sync", Some("git_remote"), Some(&codename), None)
        .await?;
    write.commit().await?;

    let auth = match row.auth_method.as_str() {
        "token" => AuthMethod::Token {
            username: row.username,
            token: row.token,
        },
        _ => AuthMethod::None,
    };

    let dir = state.project_dir.clone();
    let cn = codename.clone();
    let url = row.remote_url.clone();
    tokio::task::spawn_blocking(move || sakka_git::push_codename(&dir, &cn, &url, &auth))
        .await
        .map_err(|e| ApiError::bad_request(format!("Push task failed: {}", e)))?
        .map_err(|e| ApiError::bad_request(format!("Push failed: {}", e)))?;

    Ok(Json(GitRemoteSyncResponse {
        success: true,
        message: format!("Synced '{}' to remote", codename),
    }))
}

pub async fn status(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<GitRemoteStatus>>, ApiError> {
    let rows = sakka_db::git_remotes::list(&state.pool).await?;
    let codenames: Vec<String> = rows.iter().map(|r| r.codename.clone()).collect();

    let dir = state.project_dir.clone();
    let result = tokio::task::spawn_blocking(move || {
        codenames
            .iter()
            .map(|cn| {
                let s =
                    sakka_git::codename_repo_status(&dir, cn).unwrap_or(sakka_git::RepoStatus {
                        initialized: false,
                        has_remote: false,
                        remote_url: None,
                        unpushed_count: 0,
                        total_versions: 0,
                    });
                GitRemoteStatus {
                    codename: cn.clone(),
                    initialized: s.initialized,
                    has_remote: s.has_remote,
                    unpushed_count: s.unpushed_count,
                    total_versions: s.total_versions,
                }
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|e| ApiError::bad_request(format!("Status check failed: {}", e)))?;

    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_codenames() {
        assert!(validate_codename("public").is_ok());
        assert!(validate_codename("my-private").is_ok());
        assert!(validate_codename("repo_123").is_ok());
    }

    #[test]
    fn invalid_codenames() {
        assert!(validate_codename("").is_err());
        assert!(validate_codename(".hidden").is_err());
        assert!(validate_codename("has space").is_err());
        assert!(validate_codename("has/slash").is_err());
        assert!(validate_codename(&"a".repeat(65)).is_err());
    }
}

#[cfg(test)]
mod inflight_tests;
