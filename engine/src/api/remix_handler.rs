use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

// ── Handlers ─────────────────────────────────────────────────────────

/// GET /api/admin/remixes/{id} — get a single remix.
pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    require_admin(&auth_user)?;
    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Remix {id} not found")))?;
    Ok(Json(remix))
}

/// GET /api/admin/remixes/by-file/{filename} — list remixes for an image.
pub async fn list_for_file(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(filename): Path<String>,
) -> Result<Json<Vec<sakka_db::media_remixes::Remix>>, ApiError> {
    require_admin(&auth_user)?;
    let remixes = sakka_db::media_remixes::list_for_file(&state.pool, &filename)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(Json(remixes))
}

#[derive(Deserialize)]
pub struct CreateRemixRequest {
    pub filename: String,
    pub label: String,
    pub transforms: serde_json::Value,
}

/// POST /api/admin/remixes — create a remix.
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<CreateRemixRequest>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    require_admin(&auth_user)?;

    if body.filename.is_empty() {
        return Err(ApiError::bad_request("filename is required"));
    }
    if !body.transforms.is_object() {
        return Err(ApiError::bad_request("transforms must be a JSON object"));
    }
    validate_transforms(&body.transforms)?;

    let transforms_str = serde_json::to_string(&body.transforms).unwrap();
    let id = sakka_db::media_remixes::create(
        &state.pool,
        &body.filename,
        &body.label,
        &transforms_str,
    )
    .await
    .map_err(|e| anyhow::anyhow!(e))?;

    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::internal("Failed to read created remix"))?;

    Ok(Json(remix))
}

#[derive(Deserialize)]
pub struct UpdateRemixRequest {
    pub label: String,
    pub transforms: serde_json::Value,
}

/// PUT /api/admin/remixes/{id} — update a remix.
pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateRemixRequest>,
) -> Result<Json<sakka_db::media_remixes::Remix>, ApiError> {
    require_admin(&auth_user)?;

    if !body.transforms.is_object() {
        return Err(ApiError::bad_request("transforms must be a JSON object"));
    }
    validate_transforms(&body.transforms)?;

    let transforms_str = serde_json::to_string(&body.transforms).unwrap();
    let updated = sakka_db::media_remixes::update(
        &state.pool,
        id,
        &body.label,
        &transforms_str,
    )
    .await
    .map_err(|e| anyhow::anyhow!(e))?;

    if !updated {
        return Err(ApiError::not_found(format!("Remix {id} not found")));
    }

    let remix = sakka_db::media_remixes::get(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Remix {id} not found")))?;

    Ok(Json(remix))
}

/// DELETE /api/admin/remixes/{id} — delete a remix.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;

    let deleted = sakka_db::media_remixes::delete(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    if !deleted {
        return Err(ApiError::not_found(format!("Remix {id} not found")));
    }

    Ok(Json(serde_json::json!({ "deleted": id })))
}

/// GET /api/admin/remixes/{id}/usage — which spaces use this remix.
#[derive(Serialize)]
pub struct RemixUsage {
    pub spaces: Vec<String>,
}

pub async fn usage(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<RemixUsage>, ApiError> {
    require_admin(&auth_user)?;

    let spaces = sakka_db::media_remixes::spaces_using_remix(&state.pool, id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    Ok(Json(RemixUsage { spaces }))
}

// ── Validation ───────────────────────────────────────────────────────

/// Validate the transforms JSON. v1 only allows `focal`.
fn validate_transforms(transforms: &serde_json::Value) -> Result<(), ApiError> {
    if let Some(focal) = transforms.get("focal") {
        let s = focal.as_str()
            .ok_or_else(|| ApiError::bad_request("focal must be a string like '50% 50%'"))?;
        // Validate format: "N% N%" where N is 0-100
        let parts: Vec<&str> = s.split_whitespace().collect();
        if parts.len() != 2
            || !parts.iter().all(|p| {
                p.ends_with('%')
                    && p[..p.len() - 1].parse::<f32>().map_or(false, |n| (0.0..=100.0).contains(&n))
            })
        {
            return Err(ApiError::bad_request(
                "focal must be 'X% Y%' where X and Y are 0-100",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use sakka_security::rate_limit::RateLimiter;
    use std::time::Duration;
    use tower::ServiceExt;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        let media_backends = sakka_media::create_backends(
            &sakka_content::config::MediaConfig::default(),
            tmp,
        )
        .unwrap();
        let token_hash = crate::api::auth::hash_password("test-token").expect("hash");
        Arc::new(AppState {
            project_dir:          tmp.to_path_buf(),
            output_dir:           tmp.join("public"),
            api_token_hash:       Some(token_hash),
            instance_host:        None,
            share_secret:         "test-share-secret".into(),
            is_https:             false,
            media_backends,
            default_backend:      "local".to_string(),
            rate_limiter:         RateLimiter::new(500, Duration::from_secs(60)),
            auth_rate_limiter:    RateLimiter::new(500, Duration::from_secs(60)),
            write_rate_limiter:   RateLimiter::new(500, Duration::from_secs(60)),
            login_backoff:        Arc::new(sakka_security::login_backoff::LoginBackoff::new(
                Duration::from_secs(60), Duration::from_secs(1800), 500,
            )),
            package_cache:        Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:        Arc::new(crate::serve::SessionCache::new()),
            pool:                 pool.clone(),
            lsp_semaphore:        Arc::new(tokio::sync::Semaphore::new(5)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:          Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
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
            oidc_providers:       Vec::new(),
            oidc_states:          Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:          Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:        None,
            firewall_pool:        sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:        Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:       Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.to_path_buf(), Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.to_path_buf(), tmp.join("public"), pool.clone()),
        })
    }

    async fn admin_session(pool: &sakka_db::Pool) -> String {
        let hash = crate::api::auth::hash_password("password123").expect("hash");
        let id = sakka_db::users::create(pool, "admin1", &hash, sakka_db::users::Role::Admin)
            .await.expect("create user");
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(pool, &token, id, 604800).await.expect("create session");
        token
    }

    fn json_request(method: &str, uri: &str, token: &str, body: serde_json::Value) -> axum::http::Request<axum::body::Body> {
        axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("cookie", format!("sakka_session={token}"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(serde_json::to_string(&body).unwrap()))
            .unwrap()
    }

    fn get_request(uri: &str, token: &str) -> axum::http::Request<axum::body::Body> {
        axum::http::Request::builder()
            .uri(uri)
            .header("cookie", format!("sakka_session={token}"))
            .body(axum::body::Body::empty())
            .unwrap()
    }

    async fn response_json(resp: axum::response::Response) -> serde_json::Value {
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null)
    }

    #[tokio::test]
    async fn crud_lifecycle() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        // Create
        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "face crop", "transforms": { "focal": "30% 20%" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["filename"], "photo.jpg");
        assert_eq!(body["label"], "face crop");
        let id = body["id"].as_i64().unwrap();

        // Get
        let resp = app.clone().oneshot(get_request(&format!("/admin/remixes/{id}"), &token)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["label"], "face crop");

        // List by file
        let resp = app.clone().oneshot(get_request("/admin/remixes/by-file/photo.jpg", &token)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body.as_array().unwrap().len(), 1);

        // Update
        let resp = app.clone().oneshot(json_request(
            "PUT", &format!("/admin/remixes/{id}"), &token,
            serde_json::json!({ "label": "updated crop", "transforms": { "focal": "70% 80%" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["label"], "updated crop");

        // Usage (empty)
        let resp = app.clone().oneshot(get_request(&format!("/admin/remixes/{id}/usage"), &token)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert!(body["spaces"].as_array().unwrap().is_empty());

        // Delete
        let resp = app.clone().oneshot(json_request(
            "DELETE", &format!("/admin/remixes/{id}"), &token,
            serde_json::json!({}),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Verify gone
        let resp = app.clone().oneshot(get_request(&format!("/admin/remixes/{id}"), &token)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn create_rejects_invalid_focal() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "bad", "transforms": { "focal": "invalid" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_out_of_range_focal() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "bad", "transforms": { "focal": "150% 50%" } }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_non_object_transforms() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "bad", "transforms": "not an object" }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_empty_filename() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "", "label": "bad", "transforms": {} }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "PUT", "/admin/remixes/999", &token,
            serde_json::json!({ "label": "ghost", "transforms": {} }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "DELETE", "/admin/remixes/999", &token,
            serde_json::json!({}),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn list_by_file_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(get_request("/admin/remixes/by-file/nothing.jpg", &token)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = response_json(resp).await;
        assert!(body.as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn create_with_empty_transforms_succeeds() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/remixes", &token,
            serde_json::json!({ "filename": "photo.jpg", "label": "placeholder", "transforms": {} }),
        )).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
