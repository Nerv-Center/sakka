use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Debug, Serialize)]
pub struct PermissionEntry {
    pub user_id:    i64,
    pub space_slug: String,
    pub role:       String,
}

impl From<sakka_db::permissions::SpacePermission> for PermissionEntry {
    fn from(p: sakka_db::permissions::SpacePermission) -> Self {
        PermissionEntry {
            user_id:    p.user_id,
            space_slug: p.space_slug,
            role:       p.role,
        }
    }
}

#[derive(Deserialize)]
pub struct SetPermission {
    pub role: String,
}

/// `GET /api/admin/spaces/:space/permissions`
///
/// List all users who have an explicit permission entry for this space.
pub async fn list_for_space(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<Vec<PermissionEntry>>, ApiError> {
    require_admin(&auth_user)?;
    let rows = sakka_db::permissions::list_for_space(&state.pool, &space).await?;
    Ok(Json(rows.into_iter().map(PermissionEntry::from).collect()))
}

/// `PUT /api/admin/spaces/:space/permissions/:user_id`
///
/// Set (or replace) a user's role in a space. Role must be "editor" or "author".
pub async fn set(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, user_id)): Path<(String, i64)>,
    Json(payload): Json<SetPermission>,
) -> Result<Json<PermissionEntry>, ApiError> {
    require_admin(&auth_user)?;

    // Per the locked RBAC model: reader < author < editor < space-admin.
    // Old values 'editor'/'author' kept; new model adds 'reader' and 'space-admin'.
    if !matches!(payload.role.as_str(), "reader" | "author" | "editor" | "space-admin") {
        return Err(ApiError::bad_request(
            "space permission role must be one of: reader, author, editor, space-admin",
        ));
    }

    sakka_db::permissions::set(&state.pool, user_id, &space, &payload.role).await?;

    let perm = sakka_db::permissions::get(&state.pool, user_id, &space)
        .await?
        .ok_or_else(|| ApiError::not_found("permission not found after set"))?;

    Ok(Json(PermissionEntry::from(perm)))
}

/// `DELETE /api/admin/spaces/:space/permissions/:user_id`
///
/// Remove a user's explicit permission for a space.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, user_id)): Path<(String, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    sakka_db::permissions::delete(&state.pool, user_id, &space).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

/// `GET /api/admin/users/:id/permissions`
///
/// List all space permissions for a user.
pub async fn list_for_user(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(user_id): Path<i64>,
) -> Result<Json<Vec<PermissionEntry>>, ApiError> {
    require_admin(&auth_user)?;
    let rows = sakka_db::permissions::list_for_user(&state.pool, user_id).await?;
    Ok(Json(rows.into_iter().map(PermissionEntry::from).collect()))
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
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(),
            tmp,
        )
        .unwrap();
        let default_backend = "local".to_string();
        Arc::new(AppState {
            project_dir:       tmp.to_path_buf(),
            output_dir:        tmp.join("public"),
            api_token_hash:    None,
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend,
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(5)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap()
                        .rp_name("Sakka Test")
                        .build()
                        .unwrap(),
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

    fn make_auth_user(id: i64) -> AuthUser {
        AuthUser { id, username: "testuser".to_string(), role: "admin".to_string() }
    }

    fn make_non_admin(id: i64) -> AuthUser {
        AuthUser { id, username: "regular".to_string(), role: "author".to_string() }
    }

    async fn create_user(state: &AppState, username: &str, role: sakka_db::users::Role) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role).await.unwrap()
    }

    // ---------------------------------------------------------------
    // 1. list_for_space on a space with no permissions → empty vec
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_list_for_space_empty() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "admin", sakka_db::users::Role::Admin).await;

        let resp = list_for_space(
            State(state),
            Extension(make_auth_user(uid)),
            Path("nonexistent-space".to_string()),
        )
        .await
        .unwrap();

        assert!(resp.0.is_empty());
    }

    // ---------------------------------------------------------------
    // 2. set creates a permission, list confirms it
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_creates_permission() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "alice", sakka_db::users::Role::User).await;

        let entry = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap();

        assert_eq!(entry.0.user_id, target_id);
        assert_eq!(entry.0.space_slug, "tech");
        assert_eq!(entry.0.role, "editor");

        // Confirm via list_for_space
        let list = list_for_space(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path("tech".to_string()),
        )
        .await
        .unwrap();

        assert_eq!(list.0.len(), 1);
        assert_eq!(list.0[0].user_id, target_id);
        assert_eq!(list.0[0].role, "editor");
    }

    // ---------------------------------------------------------------
    // 2b. set accepts all four locked-model roles
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_accepts_locked_model_roles() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;

        for role in &["reader", "author", "editor", "space-admin"] {
            // Fresh target user per iteration — `set` UPSERTs so we'd see only
            // the final role otherwise, but we want each accepted independently.
            let target_id = create_user(
                &state,
                &format!("u-{role}"),
                sakka_db::users::Role::User,
            ).await;

            let entry = set(
                State(state.clone()),
                Extension(make_auth_user(admin_id)),
                Path(("tech".to_string(), target_id)),
                Json(SetPermission { role: role.to_string() }),
            )
            .await
            .unwrap_or_else(|e| panic!("role '{role}' should be accepted; got {:?}", e));

            assert_eq!(entry.0.role, *role, "role '{role}' should be stored as-is");
        }
    }

    // ---------------------------------------------------------------
    // 3. set with invalid role → 400 Bad Request
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_invalid_role_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "bob", sakka_db::users::Role::User).await;

        for bad_role in &["viewer", "admin", "moderator", "superuser", ""] {
            let err = set(
                State(state.clone()),
                Extension(make_auth_user(admin_id)),
                Path(("tech".to_string(), target_id)),
                Json(SetPermission { role: bad_role.to_string() }),
            )
            .await
            .unwrap_err();

            assert_eq!(err.0, StatusCode::BAD_REQUEST, "role '{bad_role}' should be rejected");
        }
    }

    // ---------------------------------------------------------------
    // 4. set upserts — "author" then "editor", latest wins
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_set_upserts_role() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "carol", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "author".to_string() }),
        )
        .await
        .unwrap();

        let updated = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap();

        assert_eq!(updated.0.role, "editor");

        // Confirm only one entry exists
        let list = list_for_space(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path("tech".to_string()),
        )
        .await
        .unwrap();

        assert_eq!(list.0.len(), 1);
        assert_eq!(list.0[0].role, "editor");
    }

    // ---------------------------------------------------------------
    // 5. delete removes the permission, list is empty after
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_delete_removes_permission() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "dave", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "author".to_string() }),
        )
        .await
        .unwrap();

        let resp = delete(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
        )
        .await
        .unwrap();

        assert_eq!(resp.0["deleted"], serde_json::json!(true));

        let list = list_for_space(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path("tech".to_string()),
        )
        .await
        .unwrap();

        assert!(list.0.is_empty());
    }

    // ---------------------------------------------------------------
    // 6. list_for_user shows permissions across multiple spaces
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_list_for_user_shows_all_spaces() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "admin", sakka_db::users::Role::Admin).await;
        let target_id = create_user(&state, "eve", sakka_db::users::Role::User).await;

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("tech".to_string(), target_id)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap();

        let _ = set(
            State(state.clone()),
            Extension(make_auth_user(admin_id)),
            Path(("cooking".to_string(), target_id)),
            Json(SetPermission { role: "author".to_string() }),
        )
        .await
        .unwrap();

        let list = list_for_user(
            State(state),
            Extension(make_auth_user(admin_id)),
            Path(target_id),
        )
        .await
        .unwrap();

        assert_eq!(list.0.len(), 2);
        // DB orders by space_slug ASC
        assert_eq!(list.0[0].space_slug, "cooking");
        assert_eq!(list.0[0].role, "author");
        assert_eq!(list.0[1].space_slug, "tech");
        assert_eq!(list.0[1].role, "editor");
    }

    // ---------------------------------------------------------------
    // 7–10. Non-admin callers are rejected with 403 on all endpoints
    // ---------------------------------------------------------------
    #[tokio::test]
    async fn test_non_admin_rejected_list_for_space() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = list_for_space(
            State(state),
            Extension(make_non_admin(uid)),
            Path("tech".to_string()),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_non_admin_rejected_set() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = set(
            State(state),
            Extension(make_non_admin(uid)),
            Path(("tech".to_string(), uid)),
            Json(SetPermission { role: "editor".to_string() }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_non_admin_rejected_delete() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = delete(
            State(state),
            Extension(make_non_admin(uid)),
            Path(("tech".to_string(), uid)),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_non_admin_rejected_list_for_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "regular", sakka_db::users::Role::User).await;

        let err = list_for_user(
            State(state),
            Extension(make_non_admin(uid)),
            Path(uid),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }
}
