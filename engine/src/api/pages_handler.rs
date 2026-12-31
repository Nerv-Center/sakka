mod routes;
pub use routes::routes;

use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use sakka_content::navigation::routes::{PublicRouteRegistry, output_file};
use serde::{Deserialize, Serialize};

use super::ApiError;
use super::responses::DeletedName;
use crate::api::auth::AuthUser;
use crate::serve::AppState;
pub mod editor;
pub mod sidebars;

#[cfg(test)]
mod inflight_tests;

// ── Page templates ───────────────────────────────────────────────────

#[derive(Serialize, schemars::JsonSchema)]
pub struct PageTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub mode: &'static str,
    pub layout: &'static str,
}

pub(crate) const TEMPLATES: &[PageTemplate] = &[
    PageTemplate {
        id: "blank-sections",
        name: "Blank sections",
        mode: "sections",
        layout: "default",
    },
    PageTemplate {
        id: "game-release",
        name: "Game release",
        mode: "sections",
        layout: "default",
    },
    PageTemplate {
        id: "blank-block",
        name: "Blank (block mode)",
        mode: "block",
        layout: "default",
    },
    PageTemplate {
        id: "blank-code",
        name: "Blank (code mode)",
        mode: "code",
        layout: "blank",
    },
    PageTemplate {
        id: "contacts",
        name: "Contacts",
        mode: "block",
        layout: "default",
    },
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
    "api",
    "media",
    "_kanri",
    "invite",
    "auth",
    "health",
    "robots.txt",
    "404",
    "blogs",
    "wikis",
    "notes",
    "static",
];

/// The longest page address, in bytes: the site build makes a folder of it.
const LONGEST_SLUG: usize = 255;

/// Refuse an address the site build could not write a page to, one that is
/// reserved or is a file of the build, and one in use. Unlike the address of a
/// post, a page's may hold any letter.
async fn validate_slug(
    pool: &sakka_db::Pool,
    slug: &str,
    existing_slug: Option<&str>,
) -> Result<(), ApiError> {
    if sakka_content::identifier::is_device_name(slug) {
        return Err(ApiError::bad_request(
            sakka_content::identifier::RESERVED_NAME,
        ));
    }
    let path = format!("/{slug}/");
    if slug.is_empty()
        || slug.contains('/')
        || slug.len() > LONGEST_SLUG
        || output_file(&path).is_err()
    {
        return Err(ApiError::bad_request("Invalid page slug"));
    }
    let mut site_files = PublicRouteRegistry::with_site_files()?;
    if RESERVED_SLUGS.contains(&slug) || site_files.insert(&path, "page").is_err() {
        return Err(ApiError::bad_request(format!(
            "The path '/{slug}' is reserved by the system"
        )));
    }
    // Check against existing space slugs.
    let spaces = sakka_db::spaces::list(pool)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    if spaces.iter().any(|s| s.slug == slug) {
        return Err(ApiError::bad_request(format!(
            "The path '/{slug}' conflicts with the space '{slug}'"
        )));
    }
    // Check for duplicate page slug (skip self on update).
    if existing_slug != Some(slug)
        && sakka_db::pages::get_by_slug(pool, slug)
            .await
            .map_err(|e| anyhow::anyhow!(e))?
            .is_some()
    {
        return Err(ApiError::conflict(format!(
            "A page with slug '{slug}' already exists"
        )));
    }
    Ok(())
}

// ── Handlers ─────────────────────────────────────────────────────────

/// What a page write can change, which decides whether it takes the
/// publication queue.
enum PageChange {
    Draft,
    Public,
}

async fn begin_page_write(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
    change: PageChange,
) -> Result<sakka_db::pages::PageWrite, ApiError> {
    use sakka_db::grant_authority::GrantActor;
    use sakka_db::pages::BeginOperatorWrite;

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
    let begun = match change {
        PageChange::Draft => sakka_db::pages::begin_draft_write(&state.pool, actor).await?,
        PageChange::Public => sakka_db::pages::begin_operator_write(&state.pool, actor).await?,
    };
    match begun {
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
) -> Result<Json<Vec<sakka_db::pages::PageSummary>>, ApiError> {
    let pages = sakka_db::pages::list(&state.pool)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(Json(pages))
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Json<sakka_db::pages::Page>, ApiError> {
    let page = sakka_db::pages::get_by_slug(&state.pool, &slug)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Page '{slug}' not found")))?;
    Ok(Json(page))
}

pub async fn list_templates() -> Result<Json<&'static [PageTemplate]>, ApiError> {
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

#[derive(Serialize, schemars::JsonSchema)]
pub struct CreatePageResponse {
    pub id: i64,
    pub slug: String,
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<CreatePageRequest>,
) -> Result<Json<CreatePageResponse>, ApiError> {
    let slug = body.slug.trim().trim_matches('/').to_lowercase();
    validate_slug(&state.pool, &slug, None).await?;

    let tmpl = template_by_id(&body.template)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown template '{}'", body.template)))?;

    let default_body = template_body(&body.template);

    if tmpl.mode == "sections" {
        let draft = editor::initial_draft(&body.title, &body.template);
        draft.validate(&slug).map_err(ApiError::bad_request)?;
        let mut writer = begin_page_write(&state, &auth_user, &headers, PageChange::Draft).await?;
        let id = writer
            .create_section(&slug, &draft, &body.template)
            .await
            .map_err(|e| {
                if sakka_db::is_unique_violation(&e) {
                    ApiError::conflict(format!("A page with slug '{slug}' already exists"))
                } else {
                    e.into()
                }
            })?;
        writer.commit().await?;
        return Ok(Json(CreatePageResponse { id, slug }));
    }

    let mut writer = begin_page_write(&state, &auth_user, &headers, PageChange::Public).await?;
    let id = writer
        .create(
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
    writer.commit().await?;

    Ok(Json(CreatePageResponse { id, slug }))
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    Json(body): Json<UpdatePageRequest>,
) -> Result<Json<sakka_db::pages::Page>, ApiError> {
    if sakka_db::pages::get_by_slug(&state.pool, &slug)
        .await?
        .is_some_and(|page| page.mode == "sections")
    {
        return Err(ApiError::bad_request(
            "Use the sections editor to update this page",
        ));
    }
    if body.mode != "block" && body.mode != "code" {
        return Err(ApiError::bad_request("mode must be 'block' or 'code'"));
    }
    if body.layout != "default" && body.layout != "blank" {
        return Err(ApiError::bad_request("layout must be 'default' or 'blank'"));
    }

    let body_str = if body.mode == "block" {
        if !body.body.is_array() {
            return Err(ApiError::bad_request(
                "body must be a JSON array in block mode",
            ));
        }
        serde_json::to_string(&body.body)?
    } else {
        body.body
            .as_str()
            .ok_or_else(|| ApiError::bad_request("body must be a string in code mode"))?
            .to_string()
    };

    let mut writer = begin_page_write(&state, &auth_user, &headers, PageChange::Public).await?;
    let updated = writer
        .update(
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
    writer.commit().await?;

    let page = sakka_db::pages::get_by_slug(&state.pool, &slug)
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .ok_or_else(|| ApiError::not_found(format!("Page '{slug}' not found")))?;

    Ok(Json(page))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("page-delete", &auth_user.username).await;
    let _guard = editor::publication_guard().await;
    if sakka_db::publications::latest_page(&state.pool, &slug)
        .await?
        .is_some_and(|op| matches!(op.status.as_str(), "queued" | "building"))
    {
        return Err(ApiError::conflict(
            "Wait for publication to finish before deleting this page",
        ));
    }
    let mut writer = begin_page_write(&state, &auth_user, &headers, PageChange::Public).await?;
    let deleted = writer.delete(&slug).await?;

    if !deleted {
        return Err(ApiError::not_found(format!("Page '{slug}' not found")));
    }
    // The delete closes the publication gate; only a build opens it again.
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);
    rebuild.changed();
    writer.commit().await?;
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("page-delete-committed", &auth_user.username)
        .await;

    drop(rebuild);

    Ok(Json(DeletedName { deleted: slug }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        let token_hash = crate::api::auth::hash_password("test-token").expect("hash");
        Arc::new(AppState {
            api_token_hash: Some(token_hash),
            ..crate::serve::test_app_state(tmp, pool.clone()).await
        })
    }

    async fn admin_session(pool: &sakka_db::Pool) -> String {
        let hash = crate::api::auth::hash_password("password123").expect("hash");
        let id = sakka_db::users::create(pool, "admin1", &hash, sakka_db::users::Role::Admin)
            .await
            .expect("create user");
        sakka_db::operators::grant(pool, id).await.unwrap();
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(pool, &token, id, 604800)
            .await
            .expect("create session");
        token
    }

    fn json_request(
        method: &str,
        uri: &str,
        token: &str,
        body: serde_json::Value,
    ) -> axum::http::Request<axum::body::Body> {
        axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("cookie", format!("sakka_session={token}"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::to_string(&body).unwrap(),
            ))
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
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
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
        let resp = app
            .clone()
            .oneshot(get_request("/admin/pages", &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body.as_array().unwrap().len(), 1);

        // Get
        let resp = app
            .clone()
            .oneshot(get_request("/admin/pages/about", &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["title"], "About Us");
        assert_eq!(body["mode"], "block");

        // Update
        let resp = app
            .clone()
            .oneshot(json_request(
                "PUT",
                "/admin/pages/about",
                &token,
                serde_json::json!({
                    "title": "About Our Bakery",
                    "mode": "block",
                    "body": [{ "type": "text", "heading": "Welcome", "body": "<p>Hi</p>" }],
                    "layout": "default",
                    "in_nav": true,
                    "nav_order": 1
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        assert_eq!(body["title"], "About Our Bakery");
        assert!(body["in_nav"].as_bool().unwrap());

        // Delete
        let resp = app
            .clone()
            .oneshot(json_request(
                "DELETE",
                "/admin/pages/about",
                &token,
                serde_json::json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);

        // Verify deleted
        let resp = app
            .clone()
            .oneshot(get_request("/admin/pages/about", &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn deleting_a_published_page_closes_old_public_output() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state.clone());
        let created = app
            .clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({
                    "slug": "ctf-page",
                    "title": "Synthetic page",
                    "template": "blank-code"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), axum::http::StatusCode::OK);

        let revision = sakka_db::build_revision::read(&state.pool).await.unwrap();
        let mut published = sakka_db::build_revision::guard(&state.pool, revision)
            .await
            .unwrap();
        sakka_db::build_revision::mark_published_in(&mut published, revision)
            .await
            .unwrap();
        published.commit().await.unwrap();
        assert!(
            sakka_db::build_revision::public_pages_ready(&state.pool)
                .await
                .unwrap()
        );

        let _writer = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
        let deleted = app
            .oneshot(json_request(
                "DELETE",
                "/admin/pages/ctf-page",
                &token,
                serde_json::json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(deleted.status(), axum::http::StatusCode::OK);
        assert!(
            !sakka_db::build_revision::public_pages_ready(&state.pool)
                .await
                .unwrap(),
            "a deleted published page must close the old public generation"
        );
    }

    #[tokio::test]
    async fn create_rejects_reserved_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({ "slug": "api", "title": "API", "template": "blank-block" }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_rejects_duplicate_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({ "slug": "about", "title": "About", "template": "blank-block" }),
            ))
            .await
            .unwrap();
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

        let resp = app
            .clone()
            .oneshot(get_request("/admin/pages/templates", &token))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = response_json(resp).await;
        let arr = body.as_array().unwrap();
        assert_eq!(arr.len(), 5);
        assert!(arr.iter().any(|t| t["id"] == "contacts"));
    }

    #[tokio::test]
    async fn create_rejects_unknown_template() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({ "slug": "test", "title": "Test", "template": "nonexistent" }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_rejects_invalid_mode() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        // Create a page first
        app.clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({ "slug": "test", "title": "Test", "template": "blank-block" }),
            ))
            .await
            .unwrap();

        let resp = app
            .clone()
            .oneshot(json_request(
                "PUT",
                "/admin/pages/test",
                &token,
                serde_json::json!({
                    "title": "Test", "mode": "invalid", "body": [],
                    "layout": "default", "in_nav": false, "nav_order": 0,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_rejects_invalid_layout() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        app.clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({ "slug": "test", "title": "Test", "template": "blank-block" }),
            ))
            .await
            .unwrap();

        let resp = app
            .clone()
            .oneshot(json_request(
                "PUT",
                "/admin/pages/test",
                &token,
                serde_json::json!({
                    "title": "Test", "mode": "block", "body": [],
                    "layout": "fullscreen", "in_nav": false, "nav_order": 0,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_rejects_string_body_in_block_mode() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        app.clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({ "slug": "test", "title": "Test", "template": "blank-block" }),
            ))
            .await
            .unwrap();

        let resp = app
            .clone()
            .oneshot(json_request(
                "PUT",
                "/admin/pages/test",
                &token,
                serde_json::json!({
                    "title": "Test", "mode": "block", "body": "not an array",
                    "layout": "default", "in_nav": false, "nav_order": 0,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn update_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "PUT",
                "/admin/pages/ghost",
                &token,
                serde_json::json!({
                    "title": "Ghost", "mode": "block", "body": [],
                    "layout": "default", "in_nav": false, "nav_order": 0,
                }),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn delete_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(json_request(
                "DELETE",
                "/admin/pages/ghost",
                &token,
                serde_json::json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn get_nonexistent_returns_404() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let token = admin_session(&state.pool).await;
        let app = crate::api::router(state);

        let resp = app
            .clone()
            .oneshot(get_request("/admin/pages/ghost", &token))
            .await
            .unwrap();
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
        let resp = app
            .clone()
            .oneshot(get_request("/admin/pages/contact", &token))
            .await
            .unwrap();
        let body = response_json(resp).await;
        assert_eq!(body["mode"], "block");
        assert_eq!(body["template"], "contacts");
        // Body should contain text and links blocks
        let blocks: Vec<serde_json::Value> =
            serde_json::from_str(body["body"].as_str().unwrap()).unwrap();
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

        let resp = app
            .clone()
            .oneshot(json_request(
                "PUT",
                "/admin/pages/custom",
                &token,
                serde_json::json!({
                    "title": "Custom App",
                    "mode": "code",
                    "body": "<!DOCTYPE html><html><body>Hello</body></html>",
                    "layout": "blank",
                    "in_nav": false,
                    "nav_order": 0,
                }),
            ))
            .await
            .unwrap();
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
            let resp = app
                .clone()
                .oneshot(json_request(
                    "POST",
                    "/admin/pages",
                    &token,
                    serde_json::json!({ "slug": slug, "title": "Bad", "template": "blank-block" }),
                ))
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                axum::http::StatusCode::BAD_REQUEST,
                "slug '{slug}' should be reserved"
            );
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
        sakka_db::pages::create(
            &state.pool,
            "race",
            "First",
            "block",
            "[]",
            "default",
            false,
            0,
            None,
        )
        .await
        .unwrap();

        // Now try to create via API — should get 409, not 500.
        let app = crate::api::router(state);
        let resp = app
            .clone()
            .oneshot(json_request(
                "POST",
                "/admin/pages",
                &token,
                serde_json::json!({ "slug": "race", "title": "Second", "template": "blank-block" }),
            ))
            .await
            .unwrap();
        assert!(
            resp.status() == axum::http::StatusCode::CONFLICT
                || resp.status() == axum::http::StatusCode::BAD_REQUEST,
            "duplicate slug must return 409 or 400, got {}",
            resp.status()
        );
    }
}
