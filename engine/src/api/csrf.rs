//! Adapt Sakka's ambient credential and development rules to shared browser checks.
use crate::serve::AppState;
use app_web::{
    config::OriginPolicy,
    credentials::CredentialSource,
    csrf::{CsrfDecision, check_browser_metadata, check_browser_write},
};
use axum::{
    body::Body,
    http::{Method, Request, header},
};

pub(super) fn reject_unsafe_cookie_request(req: &Request<Body>, state: &AppState) -> bool {
    if matches!(
        *req.method(),
        Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE
    ) {
        return false;
    }
    if super::auth::extract_cookie_token(req.headers(), state.is_https).is_none()
        && state.api_token_hash.is_some()
    {
        return false;
    }
    if let Some(decision) =
        check_browser_metadata(req.method(), req.headers(), CredentialSource::Cookie)
    {
        return decision == CsrfDecision::Deny;
    }
    let expected = if state.public_base_url.is_empty() {
        let Some(host) = req
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
        else {
            return true;
        };
        let scheme = if state.is_https { "https" } else { "http" };
        format!("{scheme}://{host}")
    } else {
        state.public_base_url.clone()
    };
    // Sakka historically compares URL origins even when its base URL has a path.
    let Ok(expected) = url::Url::parse(&expected) else {
        return true;
    };
    let Ok(mut policy) = OriginPolicy::parse(&expected.origin().ascii_serialization()) else {
        return true;
    };
    if state.dev_mode && state.public_base_url.is_empty() {
        policy = policy
            .with_development_origin("http://localhost:5173")
            .expect("static Vite origin");
    }
    check_browser_write(
        req.method(),
        req.headers(),
        CredentialSource::Cookie,
        &policy,
    ) == CsrfDecision::Deny
}
