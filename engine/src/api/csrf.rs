//! Rejects browser writes made with ambient session authority from another origin.
//!
//! Bearer clients are not ambiently authenticated, and originless scripts can
//! continue to use sessions. Browser Origin and Fetch Metadata must agree with
//! the configured site origin before a cookie-authenticated write is admitted.

use axum::body::Body;
use axum::http::{Method, Request, header};

use crate::serve::AppState;

pub(super) fn reject_unsafe_cookie_request(req: &Request<Body>, state: &AppState) -> bool {
    if matches!(
        *req.method(),
        Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE
    ) {
        return false;
    }

    // With no global token, the local development fallback acts as admin even
    // without a cookie. The same browser-origin boundary applies there.
    if super::auth::extract_cookie_token(req.headers(), state.is_https).is_none()
        && state.api_token_hash.is_some()
    {
        return false;
    }

    let origin = match req.headers().get(header::ORIGIN) {
        Some(value) => match value.to_str().ok().and_then(|s| url::Url::parse(s).ok()) {
            Some(origin) => Some(origin),
            None => return true,
        },
        None => None,
    };
    let vite_origin = state.dev_mode
        && state.public_base_url.is_empty()
        && origin.as_ref().is_some_and(|origin| {
            origin.scheme() == "http"
                && origin.host_str() == Some("localhost")
                && origin.port() == Some(5173)
        });
    if let Some(site) = req
        .headers()
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
        && site != "same-origin"
        && site != "none"
        && !vite_origin
    {
        return true;
    }
    let Some(origin) = origin else {
        // Scripts using a cookie without browser headers remain supported.
        return false;
    };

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
    let Ok(expected) = url::Url::parse(&expected) else {
        return true;
    };
    if origin.origin() == expected.origin() {
        return false;
    }

    // Vite's separate origin is an explicit development-only exception and
    // matches the existing credentialed CORS policy for an unset base_url.
    !vite_origin
}
