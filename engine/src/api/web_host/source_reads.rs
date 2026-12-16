//! Refresh an already admitted principal and route after source admission.
//! Network admission and request quotas remain in the shared outer boundary.

use crate::api::{
    ApiError, auth,
    errors::unauthorized_response,
    policy::{self, AuthLevel},
    web_host::SakkaWebHost,
};
use axum::{
    RequestExt,
    extract::{MatchedPath, RawPathParams, Request},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use kiban::{
    credentials::presented_credential,
    policy::{AccessRequirement, RequestTarget},
};
use sakka_db::admission::Presented;

impl SakkaWebHost {
    /// Refresh personal identity without spending a second machine-password
    /// quota or repeating the request's token usage write.
    pub(crate) async fn source_principal(
        &self,
        previous: auth::AuthUser,
        headers: &HeaderMap,
    ) -> Result<auth::AuthUser, ApiError> {
        if previous.id == 0 {
            return Ok(previous);
        }
        let denied = || ApiError(StatusCode::UNAUTHORIZED, "invalid or missing token".into());
        let credential = presented_credential(
            headers,
            Some(auth::session_cookie_name(self.state.is_https)),
        )
        .ok_or_else(denied)?;
        let token = credential.expose_secret();
        // `admission::access` decided the network zone for this same request
        // when it was authenticated; this confirms only that the credential
        // is still current.
        let pool = &self.state.pool;
        let unavailable =
            |error: anyhow::Error| ApiError::credential_check_unavailable(format!("{error:#}"));
        let mut principal = sakka_db::admission::current(pool, Presented::Session(token))
            .await
            .map_err(unavailable)?;
        if principal.is_none() && !self.legacy_without_global_token {
            principal = sakka_db::admission::current(pool, Presented::PersonalToken(token))
                .await
                .map_err(unavailable)?;
        }
        let principal = principal
            .filter(|principal| principal.user_id == previous.id)
            .ok_or_else(denied)?;
        Ok(auth::AuthUser {
            id: principal.user_id,
            username: principal.username,
            role: principal.role,
        })
    }
    /// The caller holds its source lease through this check and response construction.
    #[allow(
        clippy::result_large_err,
        reason = "the error is the response the source middleware returns unchanged, once per request"
    )]
    pub(crate) async fn revalidate_source_request(
        &self,
        request: &mut Request,
    ) -> Result<(), Response> {
        let Some(previous) = request.extensions().get::<auth::AuthUser>().cloned() else {
            return Ok(());
        };
        let pattern = request
            .extensions()
            .get::<MatchedPath>()
            .map(|path| path.as_str().to_owned())
            .ok_or_else(unauthorized_response)?;
        let pattern = pattern.strip_prefix("/api").unwrap_or(&pattern).to_owned();
        match policy::lookup(request.method(), &pattern) {
            Some(AuthLevel::Public) => return Ok(()),
            None => return Err(unauthorized_response()),
            _ => {}
        }
        let params = request
            .extract_parts::<RawPathParams>()
            .await
            .ok()
            .map(|params| {
                params
                    .iter()
                    .map(|(key, value)| (key.to_owned(), value.to_owned()))
                    .collect()
            });
        let target = RequestTarget {
            method: request.method().clone(),
            pattern,
            params,
        };
        let user = self
            .source_principal(previous, request.headers())
            .await
            .map_err(|error| error.into_response())?;
        self.authorize_route(
            &user,
            &AccessRequirement::HostPolicy("sakka-route".into()),
            &target,
        )
        .await
        .map_err(|error| error.into_response())?;
        request.extensions_mut().insert(user);
        Ok(())
    }
}
