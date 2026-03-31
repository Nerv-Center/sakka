use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Serialize)]
pub struct UserEntry {
    pub id:           i64,
    pub username:     String,
    pub role:         String,
    pub display_name: Option<String>,
    pub email:        Option<String>,
    pub created_at:   i64,
    pub updated_at:   i64,
    /// OIDC provider names linked to this user (empty = local-only).
    pub providers:    Vec<String>,
}

impl UserEntry {
    fn from_row(r: sakka_db::users::UserRow, providers: Vec<String>) -> Self {
        UserEntry {
            id:           r.id,
            username:     r.username,
            role:         r.role,
            display_name: r.display_name,
            email:        r.email,
            created_at:   r.created_at,
            updated_at:   r.updated_at,
            providers,
        }
    }
}

#[derive(Deserialize)]
pub struct PaginationQuery {
    pub limit:  Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Serialize)]
pub struct UserListResponse {
    pub users: Vec<UserEntry>,
    pub total: i64,
}

/// `GET /api/admin/users[?limit=100&offset=0]`
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<UserListResponse>, ApiError> {
    require_admin(&auth_user)?;
    let limit = query.limit.unwrap_or(100).min(500);
    let offset = query.offset.unwrap_or(0);
    let rows = sakka_db::users::list_paginated(&state.pool, limit, offset).await?;
    let total = sakka_db::users::count(&state.pool).await?;
    let user_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let mut providers_map = sakka_db::oidc::providers_for_users(&state.pool, &user_ids).await?;
    Ok(Json(UserListResponse {
        users: rows.into_iter().map(|r| {
            let providers = providers_map.remove(&r.id).unwrap_or_default();
            UserEntry::from_row(r, providers)
        }).collect(),
        total,
    }))
}

#[derive(Deserialize)]
pub struct UpdateRole {
    pub role: String,
}

/// `PATCH /api/admin/users/:id/role`
pub async fn update_role(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateRole>,
) -> Result<Json<UserEntry>, ApiError> {
    require_admin(&auth_user)?;

    let role = match payload.role.as_str() {
        "admin"     => sakka_db::users::Role::Admin,
        "moderator" => sakka_db::users::Role::Moderator,
        "editor"    => sakka_db::users::Role::Editor,
        "author"    => sakka_db::users::Role::Author,
        "viewer"    => sakka_db::users::Role::Viewer,
        other       => return Err(ApiError::bad_request(format!("Invalid role: '{}'", other))),
    };

    // Prevent demoting the last admin
    if role != sakka_db::users::Role::Admin {
        let target = sakka_db::users::find_by_id(&state.pool, id)
            .await?
            .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;
        if target.role == "admin" {
            let admin_count = sakka_db::users::count_admins(&state.pool).await?;
            if admin_count <= 1 {
                return Err(ApiError::bad_request("Cannot demote the last admin"));
            }
        }
    }

    sakka_db::users::update_role(&state.pool, id, role).await?;
    // Invalidate all cached sessions for this user so the stale role
    // doesn't persist until TTL expiry.
    state.session_cache.invalidate_user(id).await;

    let detail = format!("role changed to {}", payload.role);
    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id),
        sakka_db::audit::actions::ROLE_CHANGE,
        Some("user"), Some(&id.to_string()), Some(&detail), None,
    ).await;

    let user = sakka_db::users::find_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;
    let providers = sakka_db::oidc::list_for_user(&state.pool, id)
        .await?
        .into_iter()
        .map(|r| r.provider)
        .collect();

    Ok(Json(UserEntry::from_row(user, providers)))
}

/// `DELETE /api/admin/users/:id`
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;

    if id == auth_user.id {
        return Err(ApiError::bad_request("Cannot delete your own account"));
    }

    let target = sakka_db::users::find_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User {} not found", id)))?;

    // Prevent deleting the last admin
    if target.role == "admin" {
        let admin_count = sakka_db::users::count_admins(&state.pool).await?;
        if admin_count <= 1 {
            return Err(ApiError::bad_request("Cannot delete the last admin"));
        }
    }

    sakka_db::users::delete(&state.pool, id).await?;
    // Cascade: remove any space-level permissions for the deleted user.
    let _ = sakka_db::permissions::delete_all_for_user(&state.pool, id).await;

    let _ = sakka_db::audit::log(
        &state.pool, Some(auth_user.id).filter(|&i| i != 0),
        sakka_db::audit::actions::USER_DELETE,
        Some("user"), Some(&id.to_string()), None, None,
    ).await;

    Ok(Json(serde_json::json!({ "deleted": id })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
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

    fn admin_user(id: i64) -> AuthUser {
        AuthUser { id, role: "admin".into(), username: "admin".into() }
    }

    fn author_user(id: i64) -> AuthUser {
        AuthUser { id, role: "author".into(), username: "author".into() }
    }

    #[tokio::test]
    async fn test_update_role_changes_user_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let user_id = sakka_db::users::create(
            &state.pool, "testuser", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();

        let Json(resp) = update_role(
            State(state.clone()),
            Extension(admin_user(1)),
            Path(user_id),
            Json(UpdateRole { role: "editor".into() }),
        ).await.unwrap();

        assert_eq!(resp.role, "editor");

        // Verify persisted
        let user = sakka_db::users::find_by_id(&state.pool, user_id).await.unwrap().unwrap();
        assert_eq!(user.role, "editor");
    }

    #[tokio::test]
    async fn test_update_role_requires_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = update_role(
            State(state),
            Extension(author_user(2)),
            Path(1),
            Json(UpdateRole { role: "editor".into() }),
        ).await.err().expect("should be rejected");

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_update_role_rejects_invalid_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = update_role(
            State(state),
            Extension(admin_user(1)),
            Path(1),
            Json(UpdateRole { role: "superuser".into() }),
        ).await.err().expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_update_role_prevents_demoting_last_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool, "sole_admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let err = update_role(
            State(state),
            Extension(admin_user(admin_id)),
            Path(admin_id),
            Json(UpdateRole { role: "author".into() }),
        ).await.err().expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_delete_user_removes_from_db() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        let user_id = sakka_db::users::create(
            &state.pool, "doomed", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();

        let Json(resp) = delete(
            State(state.clone()),
            Extension(admin_user(admin_id)),
            Path(user_id),
        ).await.unwrap();

        assert_eq!(resp["deleted"], user_id);
        assert!(sakka_db::users::find_by_id(&state.pool, user_id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_prevents_self_deletion() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool, "admin", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        let err = delete(
            State(state),
            Extension(admin_user(admin_id)),
            Path(admin_id),
        ).await.err().expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_delete_prevents_deleting_last_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let admin_id = sakka_db::users::create(
            &state.pool, "admin1", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        // Use a different admin id as the caller so self-delete check passes
        let err = delete(
            State(state),
            Extension(admin_user(999)),
            Path(admin_id),
        ).await.err().expect("should be rejected");

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_delete_requires_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = delete(
            State(state),
            Extension(author_user(2)),
            Path(1),
        ).await.err().expect("should be rejected");

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_list_returns_users_with_providers() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        sakka_db::users::create(
            &state.pool, "alice", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Author,
        ).await.unwrap();
        sakka_db::users::create(
            &state.pool, "bob", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Editor,
        ).await.unwrap();

        let Json(resp) = list(
            State(state),
            Extension(admin_user(1)),
            Query(PaginationQuery { limit: None, offset: None }),
        ).await.unwrap();

        assert_eq!(resp.users.len(), 2);
        assert_eq!(resp.total, 2);
    }
}
