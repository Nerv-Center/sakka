//! Bridge HTTP credential presentation to Sakka's typed authentication adapter.
use crate::api::auth;
pub(super) use crate::api::errors::unauthorized_response;
#[cfg(test)]
use crate::api::{ApiState, web_host::SakkaWebHost};
use app_web::credentials::presented_credential;
#[cfg(test)]
use app_web::{
    host::{AuthenticationInput, RequestHost},
    policy::RequestTarget,
};
#[cfg(test)]
use axum::{
    extract::{ConnectInfo, MatchedPath, State},
    middleware::Next,
    response::IntoResponse,
};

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

#[cfg(test)]
pub(super) async fn auth_middleware(
    State(state): State<ApiState>,
    mut req: axum::http::Request<axum::body::Body>,
    next: Next,
) -> impl IntoResponse {
    let credential = presented_credential(
        req.headers(),
        Some(auth::session_cookie_name(state.is_https)),
    );
    let target = RequestTarget {
        method: req.method().clone(),
        pattern: req
            .extensions()
            .get::<MatchedPath>()
            .map(|path| path.as_str().to_owned())
            .unwrap_or_default(),
        params: None,
    };
    let peer = req
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|peer| peer.0);
    let input = AuthenticationInput {
        credential: credential.as_ref(),
        headers: req.headers(),
        peer,
        target: &target,
    };
    let host = SakkaWebHost::new(state);
    if let Err(error) = host.check_browser_request(&input) {
        return error.into_response();
    }
    match host.authenticate(input).await {
        Ok(authentication) => {
            req.extensions_mut().insert(authentication.principal);
            next.run(req).await
        }
        Err(error) => error.into_response(),
    }
}
