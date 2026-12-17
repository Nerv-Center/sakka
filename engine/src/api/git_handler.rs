use std::sync::Arc;

mod restore_source;

#[cfg(test)]
mod restore_tests;

#[cfg(test)]
mod restore_authority_tests;

#[cfg(test)]
mod config_revocation_tests;

#[cfg(test)]
#[cfg(target_os = "linux")]
mod held_git_tests;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_content::content::frontmatter::parse_frontmatter;
use sakka_git as git;
use sakka_git::AuthMethod;

use super::{ApiError, require_owner_or_admin, require_space_write, validate_slug};

// --- Response types ---

#[derive(Serialize, schemars::JsonSchema)]
pub struct GitStatusResponse {
    pub enabled: bool,
    pub initialized: bool,
    pub remote_configured: bool,
    pub remote_url: Option<String>,
    pub unpushed_count: u32,
    pub total_versions: u32,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct VersionContent {
    pub id: String,
    pub timestamp: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Deserialize)]
pub struct RestoreRequest {
    pub space: String,
    pub category: String,
    pub slug: String,
    pub version_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct RestoreResponse {
    pub restored: bool,
    pub version_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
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

#[derive(Serialize, schemars::JsonSchema)]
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

/// Default and ceiling for a post's version history page. The web client
/// asks for the default; the ceiling exists so a hand-written request
/// cannot pull an entire commit history in one response.
const HISTORY_DEFAULT_LIMIT: usize = 50;
const HISTORY_MAX_LIMIT: usize = 200;

fn clamp_history_limit(limit: Option<usize>) -> usize {
    limit
        .unwrap_or(HISTORY_DEFAULT_LIMIT)
        .clamp(1, HISTORY_MAX_LIMIT)
}

async fn require_history_read(
    state: &Arc<AppState>,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<String>, ApiError> {
    // A post without a current source, deleted or never written, has no
    // history to read; trash restore recovers deleted posts.
    // A source that no longer parses still has a history to recover from.
    let author_id =
        crate::api::access::require_post_visible(state, user, space, category, slug).await?;
    // A public revision does not make its earlier drafts public.
    require_owner_or_admin(user, author_id)?;
    Ok(sakka_db::posts::history_start_oid(&state.pool, space, category, slug).await?)
}

/// The post's readable revisions, read from Git off the runtime.
async fn history_entries(
    state: &AppState,
    user: &AuthUser,
    codename: Option<&str>,
    repo_rel: &str,
    history_start_oid: Option<&str>,
    limit: usize,
) -> Vec<git::VersionEntry> {
    let (project_dir, admin) = (state.project_dir.clone(), user.role == "admin");
    let (codename, repo_rel) = (codename.map(str::to_owned), repo_rel.to_owned());
    let history_start_oid = history_start_oid.map(str::to_owned);
    crate::blocking::run(move || {
        let (project_dir, repo_rel) = (project_dir.as_path(), repo_rel.as_str());
        let result = match (codename.as_deref(), admin) {
            (Some(codename), true) => {
                git::codename_file_history(project_dir, codename, repo_rel, limit)
            }
            (Some(codename), false) => history_start_oid.as_deref().map_or_else(
                || Ok(Vec::new()),
                |start| {
                    git::codename_file_history_since(project_dir, codename, repo_rel, start, limit)
                },
            ),
            (None, true) => git::file_history(project_dir, &format!("content/{repo_rel}"), limit),
            (None, false) => Ok(Vec::new()),
        };
        result.unwrap_or_default()
    })
    .await
}

fn require_history_version(
    user: &AuthUser,
    entries: &[git::VersionEntry],
    commit_id: &str,
) -> Result<(), ApiError> {
    if user.role == "admin"
        || entries
            .iter()
            .any(|entry| entry.full_id == commit_id || entry.id == commit_id)
    {
        Ok(())
    } else {
        Err(ApiError::not_found("Version not found"))
    }
}

// --- Handlers ---

pub async fn get_status(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<GitStatusResponse>, ApiError> {
    // Repository state and version counts are operational metadata. A user
    // without any editorial grant has no reason to inspect them.
    crate::api::require_any_space_writer(&state.pool, &auth_user).await?;
    let config = crate::site_config::load(&state.project_dir).await.ok();
    let enabled = config.as_ref().is_some_and(|c| c.git.enabled);

    let project_dir = state.project_dir.clone();
    let status = crate::blocking::run(move || git::repo_status(&project_dir));
    let status = status.await.unwrap_or(git::RepoStatus {
        initialized: false,
        has_remote: false,
        remote_url: None,
        unpushed_count: 0,
        total_versions: 0,
    });

    // Authors and editors get the boolean flags they may legitimately need
    // (build queue surface, version count for the SPA), but not the URL —
    // that belongs to the same admin-only namespace as `/git/config`.
    let remote_url = if auth_user.role == "admin" {
        status.remote_url
    } else {
        None
    };

    Ok(Json(GitStatusResponse {
        enabled,
        initialized: status.initialized,
        remote_configured: status.has_remote,
        remote_url,
        unpushed_count: status.unpushed_count,
        total_versions: status.total_versions,
    }))
}

pub async fn get_history(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<Vec<git::VersionEntry>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

    let history_start_oid =
        require_history_read(&state, &auth_user, &space, &category, &slug).await?;

    // Not routed through `api::pagination`: `limit` is a `usize`, so it
    // cannot arrive negative (deserialization rejects that) and it does
    // not reach a SQL `LIMIT`. The ceiling still matters — without it a
    // caller can ask for a post's entire commit history in one response —
    // and zero is floored for the same reason it is there: a page of
    // nothing is never what a caller wants.
    let limit = clamp_history_limit(query.limit);

    let codename = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .and_then(|s| s.git_remote);

    let repo_rel = format!("{space}/{category}/{slug}.typ");
    let entries = history_entries(
        &state,
        &auth_user,
        codename.as_deref(),
        &repo_rel,
        history_start_oid.as_deref(),
        limit,
    )
    .await;

    Ok(Json(entries))
}

pub async fn get_version(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((commit_id, space, category, slug)): Path<(String, String, String, String)>,
) -> Result<Json<VersionContent>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    validate_commit_id(&commit_id)?;

    let history_start_oid =
        require_history_read(&state, &auth_user, &space, &category, &slug).await?;

    let codename = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .and_then(|s| s.git_remote);
    let repo_rel = format!("{space}/{category}/{slug}.typ");
    let entries = history_entries(
        &state,
        &auth_user,
        codename.as_deref(),
        &repo_rel,
        history_start_oid.as_deref(),
        HISTORY_MAX_LIMIT,
    )
    .await;
    require_history_version(&auth_user, &entries, &commit_id)?;

    let (project_dir, commit) = (state.project_dir.clone(), commit_id.clone());
    let raw = crate::blocking::run(move || match codename {
        Some(cn) => git::codename_file_at_version(&project_dir, &cn, &commit, &repo_rel),
        None => git::file_at_version(&project_dir, &commit, &format!("content/{repo_rel}")),
    })
    .await?
    .ok_or_else(|| ApiError::not_found("File not found at this version"))?;

    let (fm, body) = parse_frontmatter(&raw)
        .map_err(|e| ApiError::bad_request(format!("Failed to parse version: {}", e)))?;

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
    Extension(auth_user): Extension<AuthUser>,
    Path((commit_id, space, category, slug)): Path<(String, String, String, String)>,
) -> Result<Json<Vec<git::DiffLine>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    validate_commit_id(&commit_id)?;

    let history_start_oid =
        require_history_read(&state, &auth_user, &space, &category, &slug).await?;

    let codename = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .and_then(|s| s.git_remote);
    let repo_rel = format!("{space}/{category}/{slug}.typ");
    if auth_user.role != "admin" {
        let entries = history_entries(
            &state,
            &auth_user,
            codename.as_deref(),
            &repo_rel,
            history_start_oid.as_deref(),
            HISTORY_MAX_LIMIT,
        )
        .await;
        require_history_version(&auth_user, &entries, &commit_id)?;
    }

    let project_dir = state.project_dir.clone();
    let lines = crate::blocking::run(move || match codename {
        Some(cn) => git::codename_file_diff(&project_dir, &cn, &commit_id, &repo_rel),
        None => git::file_diff(&project_dir, &commit_id, &format!("content/{repo_rel}")),
    })
    .await?;

    Ok(Json(lines))
}

pub async fn restore(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<RestoreRequest>,
) -> Result<Json<RestoreResponse>, ApiError> {
    validate_slug(&payload.space)?;
    validate_slug(&payload.category)?;
    validate_slug(&payload.slug)?;
    validate_commit_id(&payload.version_id)?;

    // Restoring a post to an earlier version is a content mutation: require
    // write access to the post's space plus ownership-or-admin authority,
    // mirroring posts::update / delete (the old admin-only shim locked out
    // the post's own authors).
    let author_id = sakka_db::posts::find_author_id(
        &state.pool,
        &payload.space,
        &payload.category,
        &payload.slug,
    )
    .await?;
    require_owner_or_admin(&auth_user, author_id)?;
    require_space_write(&state.pool, &auth_user, &payload.space).await?;

    let rel_path = format!(
        "content/{}/{}/{}.typ",
        payload.space, payload.category, payload.slug
    );

    let codename = sakka_db::spaces::get(&state.pool, &payload.space)
        .await?
        .and_then(|s| s.git_remote);

    if auth_user.role != "admin" {
        let repo_rel = format!(
            "{}/{}/{}.typ",
            payload.space, payload.category, payload.slug
        );
        let history_start_oid = sakka_db::posts::history_start_oid(
            &state.pool,
            &payload.space,
            &payload.category,
            &payload.slug,
        )
        .await?;
        let entries = history_entries(
            &state,
            &auth_user,
            codename.as_deref(),
            &repo_rel,
            history_start_oid.as_deref(),
            HISTORY_MAX_LIMIT,
        )
        .await;
        require_history_version(&auth_user, &entries, &payload.version_id)?;
    }

    restore_source::restore_snapshot(
        state,
        auth_user,
        headers,
        payload.clone(),
        codename,
        rel_path,
    )
    .await?;

    Ok(Json(RestoreResponse {
        restored: true,
        version_id: payload.version_id,
    }))
}

pub async fn trigger_sync(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
) -> Result<Json<SyncResponse>, ApiError> {
    let sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let authority =
        super::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, true)
            .await?;
    let config = crate::site_config::load(&state.project_dir).await?;
    drop(authority);
    drop(sources);
    let git_config = &config.git;

    let remote_url = git_config
        .remote_url
        .as_deref()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| ApiError::bad_request("No remote URL configured"))?;

    let auth = build_auth_method(git_config);
    let (project_dir, remote_url) = (state.project_dir.clone(), remote_url.to_owned());
    let (pool, actor) = (state.pool.clone(), auth_user.account_id());
    // The push cannot be undone, so its row is written after it and before
    // the response; a failed insert answers 500. Both run in a task the
    // request does not own, so a dropped request cannot push without the row.
    crate::api::mutation::run_owned(async move {
        // Configure the remote and push in one task off the runtime.
        crate::blocking::run(move || {
            git::configure_remote(&project_dir, &remote_url)?;
            git::push_to_remote(&project_dir, &auth)
        })
        .await?;
        sakka_db::audit::log(
            &pool,
            actor,
            sakka_db::audit::actions::GIT_SYNC,
            Some("git"),
            None,
            None,
            None,
        )
        .await?;
        Ok::<_, ApiError>(())
    })
    .await?;

    Ok(Json(SyncResponse {
        success: true,
        message: "Synced to remote".to_string(),
    }))
}

pub async fn get_config(
    State(state): State<Arc<AppState>>,
) -> Result<Json<GitConfigResponse>, ApiError> {
    let config = crate::site_config::load(&state.project_dir).await?;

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
    headers: HeaderMap,
    Json(payload): Json<UpdateGitConfig>,
) -> Result<Json<GitConfigResponse>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut config = crate::site_config::load(&state.project_dir).await?;

        if let Some(enabled) = payload.enabled {
            config.git.enabled = enabled;
        }
        if let Some(remote_url) = payload.remote_url {
            config.git.remote_url = if remote_url.is_empty() {
                None
            } else {
                validate_remote_url(&remote_url)?;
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
            config.git.token = if token.is_empty() { None } else { Some(token) };
        }
        if let Some(ssh_key_path) = payload.ssh_key_path {
            config.git.ssh_key_path = if ssh_key_path.is_empty() {
                None
            } else {
                validate_ssh_key_path(&ssh_key_path)?;
                Some(ssh_key_path)
            };
        }

        let mut writer =
            super::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, true)
                .await?;

        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        crate::site_config::save_journaled(&config, &state.project_dir, &operation).await?;
        writer
            .audit(
                sakka_db::audit::actions::GIT_CONFIG,
                Some("git"),
                Some("config"),
                None,
            )
            .await?;
        operation.finish(writer.commit().await).await?;

        // If remote URL changed, update the git remote too, off the runtime.
        if let Some(url) = config.git.remote_url.clone() {
            let project_dir = state.project_dir.clone();
            if let Err(e) =
                crate::blocking::run(move || git::configure_remote(&project_dir, &url)).await
            {
                eprintln!("Warning: failed to configure git remote: {}", e);
            }
        }

        Ok(Json(GitConfigResponse {
            enabled: config.git.enabled,
            remote_url: config.git.remote_url,
            auth_method: config.git.auth_method,
            username: config.git.username,
            has_token: config.git.token.is_some(),
        }))
    })
    .await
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

/// Validate a git remote URL. Accepts https://, http://, ssh://, and git@host:path
/// SCP-style URLs. Rejects embedded credentials in HTTPS URLs.
pub(crate) fn validate_remote_url(url: &str) -> Result<(), ApiError> {
    let trimmed = url.trim();

    // SCP-style: git@host:org/repo.git
    if trimmed.starts_with("git@") {
        // Must have exactly one ':' separating host from path
        if trimmed.matches(':').count() != 1 {
            return Err(ApiError::bad_request(
                "Enter the remote as user@host:path, or as an https:// or ssh:// URL.",
            ));
        }
        return Ok(());
    }

    // Standard URL schemes
    if !(trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("ssh://"))
    {
        return Err(ApiError::bad_request(
            "Remote URL must use https://, http://, ssh://, or git@ scheme",
        ));
    }

    // Parse as URL for further validation
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| ApiError::bad_request("Remote URL is not a valid URL"))?;

    // Reject embedded credentials in HTTP(S) URLs (https://user:pass@host).
    // SSH URLs legitimately use usernames (ssh://git@host), so skip this check for ssh://.
    let is_http = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    if is_http && (!parsed.username().is_empty() || parsed.password().is_some()) {
        return Err(ApiError::bad_request(
            "Remote URL must not contain embedded credentials. Use the token field instead.",
        ));
    }

    // Must have a host
    if parsed.host().is_none() {
        return Err(ApiError::bad_request("Remote URL must include a hostname"));
    }

    Ok(())
}

/// Validate an SSH key path. Must be an absolute path to an existing regular file.
fn validate_ssh_key_path(path: &str) -> Result<(), ApiError> {
    let p = std::path::Path::new(path);

    if !p.is_absolute() {
        return Err(ApiError::bad_request("SSH key path must be absolute"));
    }

    // Reject path traversal components
    for component in p.components() {
        if let std::path::Component::ParentDir = component {
            return Err(ApiError::bad_request(
                "SSH key path must not contain '..' components",
            ));
        }
    }

    if !p.exists() {
        return Err(ApiError::bad_request("SSH key path does not exist"));
    }

    if !p.is_file() {
        return Err(ApiError::bad_request(
            "SSH key path must point to a regular file",
        ));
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The handler loads sakka.toml without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn git_config_loads_off_the_runtime_thread() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
        let response = crate::test_fifo::assert_reads_off_runtime(
            &tmp.path().join("sakka.toml"),
            b"title = \"Held\"\nbase_url = \"https://example.com\"\n",
            get_config(State(state)),
        )
        .await;
        assert!(response.is_ok());
    }

    #[tokio::test]
    async fn user_without_editorial_grant_cannot_read_git_version_metadata() {
        use axum::body::{Body, to_bytes};
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
        )
        .unwrap();
        sakka_git::configure_remote(tmp.path(), "https://example.invalid/ctf.git").unwrap();
        let pool = sakka_db::test_support::pool().await;
        let id = sakka_db::users::create(
            &pool,
            "git-status-attacker",
            "fake-password-hash",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let session = sakka_auth::generate_token();
        sakka_db::sessions::create(&pool, &session, id, 3600)
            .await
            .unwrap();
        let mut state = crate::serve::test_app_state(tmp.path(), pool).await;
        state.api_token_hash =
            Some(crate::api::auth::hash_password("synthetic-api-token").unwrap());
        let app = crate::api::router(Arc::new(state));
        let request = Request::builder()
            .uri("/git/status")
            .header("cookie", format!("sakka_session={session}"))
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        println!(
            "no-role Git status: {status} {}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(!String::from_utf8_lossy(&body).contains("total_versions"));
    }

    // --- History page window ---

    #[test]
    fn history_limit_defaults_when_absent() {
        assert_eq!(clamp_history_limit(None), HISTORY_DEFAULT_LIMIT);
    }

    #[test]
    fn history_limit_is_capped() {
        assert_eq!(
            clamp_history_limit(Some(10_000)),
            HISTORY_MAX_LIMIT,
            "an oversized request must not return a post's whole commit history",
        );
    }

    #[test]
    fn history_limit_passes_through_in_range() {
        assert_eq!(clamp_history_limit(Some(120)), 120);
    }

    #[test]
    fn history_limit_floors_zero_to_one() {
        assert_eq!(clamp_history_limit(Some(0)), 1);
    }

    // --- Remote URL validation ---

    #[test]
    fn valid_https_url() {
        assert!(validate_remote_url("https://github.com/user/repo.git").is_ok());
    }

    #[test]
    fn valid_http_url() {
        assert!(validate_remote_url("http://git.example.com/repo.git").is_ok());
    }

    #[test]
    fn valid_ssh_url() {
        assert!(validate_remote_url("ssh://git@github.com/user/repo.git").is_ok());
    }

    #[test]
    fn valid_scp_style() {
        assert!(validate_remote_url("git@github.com:user/repo.git").is_ok());
    }

    #[test]
    fn rejects_ftp_scheme() {
        assert!(validate_remote_url("ftp://example.com/repo").is_err());
    }

    #[test]
    fn rejects_file_scheme() {
        assert!(validate_remote_url("file:///tmp/repo").is_err());
    }

    #[test]
    fn rejects_embedded_credentials() {
        assert!(validate_remote_url("https://admin:secret@github.com/repo.git").is_err());
    }

    #[test]
    fn rejects_embedded_username() {
        assert!(validate_remote_url("https://admin@github.com/repo.git").is_err());
    }

    #[test]
    fn rejects_no_host() {
        assert!(validate_remote_url("https://").is_err());
    }

    #[test]
    fn rejects_garbage() {
        assert!(validate_remote_url("not a url").is_err());
    }

    // --- SSH key path validation ---

    #[test]
    fn ssh_rejects_relative_path() {
        assert!(validate_ssh_key_path("id_rsa").is_err());
        assert!(validate_ssh_key_path("./ssh/key").is_err());
    }

    #[test]
    fn ssh_rejects_parent_traversal() {
        #[cfg(windows)]
        assert!(validate_ssh_key_path("C:\\Users\\..\\admin\\.ssh\\id_rsa").is_err());
        #[cfg(not(windows))]
        assert!(validate_ssh_key_path("/home/../root/.ssh/id_rsa").is_err());
    }

    #[test]
    fn ssh_rejects_nonexistent() {
        #[cfg(windows)]
        assert!(validate_ssh_key_path("C:\\nonexistent\\id_rsa").is_err());
        #[cfg(not(windows))]
        assert!(validate_ssh_key_path("/nonexistent/id_rsa").is_err());
    }

    #[test]
    fn ssh_rejects_directory() {
        // Use a directory that always exists
        #[cfg(windows)]
        assert!(validate_ssh_key_path("C:\\Windows").is_err());
        #[cfg(not(windows))]
        assert!(validate_ssh_key_path("/tmp").is_err());
    }

    // --- Commit ID validation ---

    #[test]
    fn valid_commit_ids() {
        assert!(validate_commit_id("abc123").is_ok());
        assert!(validate_commit_id("a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2").is_ok());
    }

    #[test]
    fn invalid_commit_ids() {
        assert!(validate_commit_id("").is_err());
        assert!(validate_commit_id("xyz!@#").is_err());
        assert!(validate_commit_id(&"a".repeat(41)).is_err());
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn validate_commit_id_never_panics(s in "\\PC*") {
                let _ = validate_commit_id(&s);
            }

            #[test]
            fn valid_hex_ids_accepted(s in "[0-9a-f]{1,40}") {
                prop_assert!(validate_commit_id(&s).is_ok());
            }

            #[test]
            fn too_long_hex_rejected(s in "[0-9a-f]{41,80}") {
                prop_assert!(validate_commit_id(&s).is_err());
            }

            #[test]
            fn validate_remote_url_never_panics(s in "\\PC*") {
                let _ = validate_remote_url(&s);
            }

            #[test]
            fn https_urls_accepted(host in "[a-z]{3,10}\\.[a-z]{2,3}", path in "[a-z]{1,10}/[a-z]{1,10}") {
                let url = format!("https://{}/{}.git", host, path);
                prop_assert!(validate_remote_url(&url).is_ok());
            }

            #[test]
            fn scp_urls_accepted(host in "[a-z]{3,10}\\.[a-z]{2,3}", path in "[a-z]{1,10}/[a-z]{1,10}") {
                let url = format!("git@{}:{}.git", host, path);
                prop_assert!(validate_remote_url(&url).is_ok());
            }

            #[test]
            fn http_with_credentials_rejected(
                user in "[a-z]{3,8}",
                pass in "[a-z]{3,8}",
                host in "[a-z]{3,10}\\.[a-z]{2,3}"
            ) {
                let url = format!("https://{}:{}@{}/repo.git", user, pass, host);
                prop_assert!(validate_remote_url(&url).is_err());
            }
        }
    }

    // --- Secrets isolation: GitConfigResponse never exposes raw token ---

    #[test]
    fn git_config_response_has_no_token_field() {
        let resp = GitConfigResponse {
            enabled: true,
            remote_url: Some("https://example.com/repo.git".into()),
            auth_method: Some("token".into()),
            username: Some("deploy".into()),
            has_token: true,
        };
        let json = serde_json::to_value(&resp).unwrap();
        assert!(
            json.get("has_token").is_some(),
            "must expose has_token boolean"
        );
        assert!(json.get("token").is_none(), "must NOT expose raw token");
        assert!(
            json.get("ssh_key_path").is_none(),
            "must NOT expose SSH key path"
        );
    }
}
