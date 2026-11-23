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
    host::RequestHost,
    policy::{AccessRequirement, RequestTarget},
};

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
        let current = if self.legacy_without_global_token {
            self.session_user(token).await
        } else {
            self.personal_user(token, false).await
        };
        let authenticated = current
            .map_err(|_| denied())?
            .filter(|user| user.id == previous.id)
            .ok_or_else(denied)?;
        let user = sakka_db::users::find_by_id(&self.state.pool, authenticated.id)
            .await
            .map_err(|_| denied())?
            .ok_or_else(denied)?;
        Ok(auth::AuthUser {
            id: user.id,
            username: user.username,
            role: user.role,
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
        self.authorize(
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
