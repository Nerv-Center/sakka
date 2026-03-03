use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;

use crate::serve::AppState;

pub mod build_handler;
pub mod bundles;
pub mod categories;
pub mod git_handler;
pub mod lib_handler;
pub mod lsp;
pub mod media;
pub mod media_config;
pub mod packages;
pub mod posts;
pub mod settings;
pub mod spaces;
pub mod tags;
pub mod themes;
pub mod trash;

type ApiState = Arc<AppState>;

async fn rate_limit_middleware(
    State(state): State<ApiState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> impl IntoResponse {
    let ip = req
        .extensions()
        .get::<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));

    // Skip rate limiting for loopback — local admin traffic is trusted
    if ip.is_loopback() {
        return next.run(req).await;
    }

    if !state.rate_limiter.check(ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            serde_json::json!({ "error": "too many requests, slow down" }).to_string(),
        )
            .into_response();
    }

    next.run(req).await
}

async fn auth_middleware(
    State(state): State<ApiState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> impl IntoResponse {
    let Some(ref hash) = state.api_token_hash else {
        // No token configured — allow all requests
        return next.run(req).await;
    };

    let authorized = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|token| bcrypt::verify(token, hash).unwrap_or(false));

    if authorized {
        next.run(req).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            serde_json::json!({ "error": "invalid or missing api token" }).to_string(),
        )
            .into_response()
    }
}

pub fn router(state: ApiState) -> Router {
    // Read-only routes don't require auth
    let public = Router::new()
        .route("/posts", get(posts::list_all))
        .route("/spaces", get(spaces::list))
        .route("/spaces/{space}", get(spaces::get_one))
        .route(
            "/spaces/{space}/categories",
            get(categories::list),
        )
        .route(
            "/spaces/{space}/{category}/posts",
            get(posts::list),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}",
            get(posts::get_one),
        )
        .route("/media", get(media::list))
        .route("/tags", get(tags::list))
        .route("/settings", get(settings::get_settings))
        .route("/themes", get(themes::list))
        .route("/themes/{name}/files", get(themes::list_files))
        .route("/themes/{name}/files/{*path}", get(themes::get_file))
        .route("/lib", get(lib_handler::list))
        .route("/lib/{name}", get(lib_handler::get_one))
        .route("/bundles", get(bundles::list_bundles))
        .route("/packages", get(packages::search_packages))
        // LSP WebSocket proxy — inline auth via ?token= query param because
        // WebSocket connections cannot carry the Authorization header
        .route("/lsp", get(lsp::lsp_ws_handler));

    // Write routes require auth
    let protected = Router::new()
        .route("/spaces", post(spaces::create))
        .route("/spaces/{space}", axum::routing::put(spaces::update))
        .route(
            "/spaces/{space}/categories",
            post(categories::create),
        )
        .route(
            "/spaces/{space}/categories/{slug}",
            axum::routing::put(categories::update).delete(categories::delete),
        )
        .route(
            "/spaces/{space}/{category}/posts",
            post(posts::create),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}",
            axum::routing::put(posts::update).delete(posts::delete),
        )
        .route(
            "/spaces/{space}/{category}/posts/{slug}/move",
            post(posts::move_post),
        )
        .route(
            "/media",
            post(media::upload).layer(DefaultBodyLimit::max(55 * 1024 * 1024)),
        )
        .route(
            "/media/{filename}",
            axum::routing::delete(media::delete),
        )
        .route("/settings", axum::routing::put(settings::update_settings))
        .route("/themes", post(themes::create))
        .route("/themes/{name}", axum::routing::delete(themes::delete))
        .route("/themes/{name}/files/{*path}", axum::routing::put(themes::update_file))
        .route(
            "/trash/{space}/{category}/{slug}",
            post(trash::restore).delete(trash::destroy),
        )
        .route("/trash", get(trash::list))
        .route("/git/status", get(git_handler::get_status))
        .route(
            "/git/history/{space}/{category}/{slug}",
            get(git_handler::get_history),
        )
        .route(
            "/git/version/{commit_id}/{space}/{category}/{slug}",
            get(git_handler::get_version),
        )
        .route(
            "/git/diff/{commit_id}/{space}/{category}/{slug}",
            get(git_handler::get_diff),
        )
        .route("/build", post(build_handler::trigger_build))
        .route("/preview", post(build_handler::preview))
        .route("/git/restore", post(git_handler::restore))
        .route("/git/sync", post(git_handler::trigger_sync))
        .route("/git/config", get(git_handler::get_config).put(git_handler::update_config))
        .route("/lib/{name}", axum::routing::put(lib_handler::update).delete(lib_handler::delete))
        .route("/bundles/{slug}/freeze", axum::routing::put(bundles::freeze_bundle))
        .route("/media/config", get(media_config::get_config).put(media_config::update_config))
        .layer(middleware::from_fn_with_state(state.clone(), auth_middleware));

    public
        .merge(protected)
        // 2 MB default body limit (media upload overrides to 55 MB above)
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        // Rate limit per IP (configured in serve.rs)
        .layer(middleware::from_fn_with_state(state.clone(), rate_limit_middleware))
        .with_state(state)
}

#[derive(Debug)]
pub struct ApiError(StatusCode, String);

impl ApiError {
    pub fn not_found(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::NOT_FOUND, msg.to_string())
    }

    pub fn conflict(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::CONFLICT, msg.to_string())
    }

    pub fn forbidden(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::FORBIDDEN, msg.to_string())
    }

    pub fn bad_request(msg: impl std::fmt::Display) -> Self {
        ApiError(StatusCode::BAD_REQUEST, msg.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (
            self.0,
            serde_json::json!({ "error": self.1 }).to_string(),
        )
            .into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(err: E) -> Self {
        let err = err.into();
        // Log full error (with paths) server-side for debugging
        eprintln!("API error: {:#}", err);
        // Return generic message — never leak internal paths to clients
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error".to_string(),
        )
    }
}

/// Reject path segments that could escape the content directory.
pub(crate) fn validate_slug(s: &str) -> Result<(), ApiError> {
    if s.is_empty()
        || s == "."
        || s == ".."
        || s.contains('/')
        || s.contains('\\')
        || s.contains('\0')
    {
        return Err(ApiError::bad_request(format!(
            "Invalid path segment: '{}'",
            s
        )));
    }
    Ok(())
}
