//! Bridge HTTP credential presentation to Sakka's typed authentication adapter.
use crate::api::auth;
pub(super) use crate::api::errors::unauthorized_response;
use app_web::credentials::presented_credential;

pub(crate) fn bearer_token(req: &axum::http::Request<axum::body::Body>) -> Option<&str> {
    app_web::credentials::bearer_token(req.headers())
}

/// Fingerprint the same selected credential used for authentication.
pub(crate) fn presented_credential_hash(
    headers: &axum::http::HeaderMap,
    is_https: bool,
) -> Option<String> {
    presented_credential(headers, Some(auth::session_cookie_name(is_https)))
        .map(|credential| auth::sha256_hex(credential.expose_secret()))
}
