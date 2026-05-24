use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

// ── Page templates ───────────────────────────────────────────────────

#[derive(Serialize)]
pub struct PageTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub mode: &'static str,
    pub layout: &'static str,
}

const TEMPLATES: &[PageTemplate] = &[
    PageTemplate { id: "blank-block", name: "Blank (block mode)", mode: "block", layout: "default" },
    PageTemplate { id: "blank-code",  name: "Blank (code mode)",  mode: "code",  layout: "blank" },
    PageTemplate { id: "contacts",    name: "Contacts",           mode: "block", layout: "default" },
];

fn template_by_id(id: &str) -> Option<&'static PageTemplate> {
    TEMPLATES.iter().find(|t| t.id == id)
}

/// Default body for a template.
fn template_body(id: &str) -> &'static str {
    match id {
        "contacts" => r#"[{"type":"text","heading":"","body":""},{"type":"links","items":[]}]"#,
        _ => "[]",
    }
}

// ── Reserved slugs ───────────────────────────────────────────────────

const RESERVED_SLUGS: &[&str] = &[
    "api", "media", "_kanri", "invite", "auth", "health",
    "robots.txt", "sitemap.xml", "feed.xml", "404",
    "blogs", "wikis", "notes", "static",
];

async fn validate_slug(pool: &sakka_db::Pool, slug: &str, existing_slug: Option<&str>) -> Result<(), ApiError> {
    if slug.is_empty() || slug.contains('/') || slug.contains('\\') || slug.contains('\0') || slug == "." || slug == ".." {
        return Err(ApiError::bad_request("Invalid page slug"));
    }
    if RESERVED_SLUGS.contains(&slug) {
        return Err(ApiError::bad_request(format!("The path '/{slug}' is reserved by the system")));
    }
    // Check against existing space slugs.
    let spaces = sakka_db::spaces::list(pool).await.map_err(|e| anyhow::anyhow!(e))?;
    if spaces.iter().any(|s| s.slug == slug) {
        return Err(ApiError::bad_request(format!("The path '/{slug}' conflicts with the space '{slug}'")));
    }
    // Check for duplicate page slug (skip self on update).
    if existing_slug != Some(slug) {
        if sakka_db::pages::get_by_slug(pool, slug).await.map_err(|e| anyhow::anyhow!(e))?.is_some() {
            return Err(ApiError::conflict(format!("A page with slug '{slug}' already exists")));
        }
    }
    Ok(())
}

// ── Handlers ─────────────────────────────────────────────────────────

pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<sakka_db::pages::PageSummary>>, ApiError> {
    require_admin(&auth_user)?;
    let pages = sakka_db::pages::list(&state.pool).await.map_err(|e| anyhow::anyhow!(e))?;
    Ok(Json(pages))
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
) -> Result<Json<sakka_db::pages::Page>, ApiError> {
    require_admin(&auth_user)?;
    let page = sakka_db::pages::get_by_slug(&state.pool, &slug)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Page '{slug}' not found")))?;
    Ok(Json(page))
}

pub async fn list_templates(
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<&'static [PageTemplate]>, ApiError> {
    require_admin(&auth_user)?;
    Ok(Json(TEMPLATES))
}

#[derive(Deserialize)]
pub struct CreatePageRequest {
    pub slug: String,
    pub title: String,
    pub template: String,
}

#[derive(Deserialize)]
pub struct UpdatePageRequest {
    pub title: String,
    pub mode: String,
    pub body: serde_json::Value,
    pub layout: String,
    pub in_nav: bool,
    #[serde(default)]
    pub nav_order: i32,
}

#[derive(Serialize)]
pub struct CreatePageResponse {
    pub id: i64,
    pub slug: String,
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<CreatePageRequest>,
) -> Result<Json<CreatePageResponse>, ApiError> {
    require_admin(&auth_user)?;

    let slug = body.slug.trim().trim_matches('/').to_lowercase();
    validate_slug(&state.pool, &slug, None).await?;

    let tmpl = template_by_id(&body.template)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown template '{}'", body.template)))?;

    let default_body = template_body(&body.template);

    let id = sakka_db::pages::create(
        &state.pool,
        &slug,
        &body.title,
        tmpl.mode,
        default_body,
        tmpl.layout,
        false,
        0,
        Some(&body.template),
    )
    .await
    .map_err(|e| {
        // Map unique-constraint violation to 409 Conflict.
        if e.to_string().contains("UNIQUE") || e.to_string().contains("duplicate key") {
            return ApiError::conflict(format!("A page with slug '{slug}' already exists"));
        }
        anyhow::anyhow!(e).into()
    })?;

    Ok(Json(CreatePageResponse { id, slug }))
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
    Json(body): Json<UpdatePageRequest>,
) -> Result<Json<sakka_db::pages::Page>, ApiError> {
    require_admin(&auth_user)?;

    if body.mode != "block" && body.mode != "code" {
        return Err(ApiError::bad_request("mode must be 'block' or 'code'"));
    }
    if body.layout != "default" && body.layout != "blank" {
        return Err(ApiError::bad_request("layout must be 'default' or 'blank'"));
    }

    let body_str = if body.mode == "block" {
        if !body.body.is_array() {
            return Err(ApiError::bad_request("body must be a JSON array in block mode"));
        }
        serde_json::to_string(&body.body).unwrap()
    } else {
        body.body.as_str()
            .ok_or_else(|| ApiError::bad_request("body must be a string in code mode"))?
            .to_string()
    };

    let updated = sakka_db::pages::update(
        &state.pool,
        &slug,
        &body.title,
        &body.mode,
        &body_str,
        &body.layout,
        body.in_nav,
        body.nav_order,
    )
    .await
    .map_err(|e| anyhow::anyhow!(e))?;

    if !updated {
        return Err(ApiError::not_found(format!("Page '{slug}' not found")));
    }

    let page = sakka_db::pages::get_by_slug(&state.pool, &slug)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Page '{slug}' not found")))?;

    Ok(Json(page))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;

    let deleted = sakka_db::pages::delete(&state.pool, &slug)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    if !deleted {
        return Err(ApiError::not_found(format!("Page '{slug}' not found")));
    }

    Ok(Json(serde_json::json!({ "deleted": slug })))
}

#[cfg(test)]
mod tests {
    use super::*;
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
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "about", "title": "About Us", "template": "blank-block" }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["slug"], "about");

        // List
        let resp = app.clone().oneshot(get_request("/admin/pages", &token)).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body.as_array().unwrap().len(), 1);

        // Get
        let resp = app.clone().oneshot(get_request("/admin/pages/about", &token)).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["title"], "About Us");
        assert_eq!(body["mode"], "block");

        // Update
        let resp = app.clone().oneshot(json_request(
            "PUT", "/admin/pages/about", &token,
            serde_json::json!({
                "title": "About Our Bakery",
                "mode": "block",
                "body": [{ "type": "text", "heading": "Welcome", "body": "<p>Hi</p>" }],
                "layout": "default",
                "in_nav": true,
                "nav_order": 1
            }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["title"], "About Our Bakery");
        assert!(body["in_nav"].as_bool().unwrap());

        // Delete
        let resp = app.clone().oneshot(json_request(
            "DELETE", "/admin/pages/about", &token,
            serde_json::json!({}),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);

        // Verify deleted
        let resp = app.clone().oneshot(get_request("/admin/pages/about", &token)).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn create_rejects_reserved_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "api", "title": "API", "template": "blank-block" }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_duplicate_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "about", "title": "About", "template": "blank-block" }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "about", "title": "About 2", "template": "blank-block" }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn templates_endpoint_returns_all() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(get_request("/admin/pages/templates", &token)).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        let arr = body.as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert!(arr.iter().any(|t| t["id"] == "contacts"));
    }

    #[tokio::test]
    async fn create_rejects_unknown_template() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "test", "title": "Test", "template": "nonexistent" }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_rejects_invalid_mode() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        // Create a page first
        app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "test", "title": "Test", "template": "blank-block" }),
        )).await.unwrap();

        let resp = app.clone().oneshot(json_request(
            "PUT", "/admin/pages/test", &token,
            serde_json::json!({
                "title": "Test", "mode": "invalid", "body": [],
                "layout": "default", "in_nav": false, "nav_order": 0,
            }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_rejects_invalid_layout() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "test", "title": "Test", "template": "blank-block" }),
        )).await.unwrap();

        let resp = app.clone().oneshot(json_request(
            "PUT", "/admin/pages/test", &token,
            serde_json::json!({
                "title": "Test", "mode": "block", "body": [],
                "layout": "fullscreen", "in_nav": false, "nav_order": 0,
            }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_rejects_string_body_in_block_mode() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "test", "title": "Test", "template": "blank-block" }),
        )).await.unwrap();

        let resp = app.clone().oneshot(json_request(
            "PUT", "/admin/pages/test", &token,
            serde_json::json!({
                "title": "Test", "mode": "block", "body": "not an array",
                "layout": "default", "in_nav": false, "nav_order": 0,
            }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "PUT", "/admin/pages/ghost", &token,
            serde_json::json!({
                "title": "Ghost", "mode": "block", "body": [],
                "layout": "default", "in_nav": false, "nav_order": 0,
            }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "DELETE", "/admin/pages/ghost", &token,
            serde_json::json!({}),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn get_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(get_request("/admin/pages/ghost", &token)).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn contacts_template_creates_page_with_blocks() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "contact", "title": "Contact", "template": "contacts" }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);

        // Verify the page has block content from the contacts template
        let resp = app.clone().oneshot(get_request("/admin/pages/contact", &token)).await.unwrap();
        let body = response_json(resp).await;
        assert_eq!(body["mode"], "block");
        assert_eq!(body["template"], "contacts");
        // Body should contain text and links blocks
        let blocks: Vec<serde_json::Value> = serde_json::from_str(body["body"].as_str().unwrap()).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["type"], "text");
        assert_eq!(blocks[1]["type"], "links");
    }

    #[tokio::test]
    async fn code_mode_accepts_string_body() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "custom", "title": "Custom", "template": "blank-code" }),
        )).await.unwrap();

        let resp = app.clone().oneshot(json_request(
            "PUT", "/admin/pages/custom", &token,
            serde_json::json!({
                "title": "Custom App",
                "mode": "code",
                "body": "<!DOCTYPE html><html><body>Hello</body></html>",
                "layout": "blank",
                "in_nav": false,
                "nav_order": 0,
            }),
        )).await.unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["mode"], "code");
        assert_eq!(body["layout"], "blank");
    }

    // Regression: reserved slugs must include builder-generated paths.
    // Previously missing: blogs, wikis, notes, static, feed.xml.
    #[tokio::test]
    async fn regression_reserved_slugs_include_builder_paths() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        for slug in ["blogs", "wikis", "notes", "static", "feed.xml"] {
            let resp = app.clone().oneshot(json_request(
                "POST", "/admin/pages", &token,
                serde_json::json!({ "slug": slug, "title": "Bad", "template": "blank-block" }),
            )).await.unwrap();
            assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST,
                "slug '{slug}' should be reserved");
        }
    }

    // Regression: concurrent page create with same slug must return 409,
    // not an unformatted DB error. The UNIQUE constraint is the real guard.
    #[tokio::test]
    async fn regression_duplicate_slug_race_returns_409() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;

        // Bypass the validate_slug check by creating directly in DB first.
        sakka_db::pages::create(&state.pool, "race", "First", "block", "[]", "default", false, 0, None)
            .await.unwrap();

        // Now try to create via API — should get 409, not 500.
        let app = crate::api::router(state);
        let resp = app.clone().oneshot(json_request(
            "POST", "/admin/pages", &token,
            serde_json::json!({ "slug": "race", "title": "Second", "template": "blank-block" }),
        )).await.unwrap();
        assert!(
            resp.status() == axum::http::StatusCode::CONFLICT
            || resp.status() == axum::http::StatusCode::BAD_REQUEST,
            "duplicate slug must return 409 or 400, got {}",
            resp.status()
        );
    }
}
