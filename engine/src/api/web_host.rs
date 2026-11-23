//! Sakka account, credential and space policy for the shared HTTP boundary.
//! CMS roles and database decisions stay here; the shared default grants none.
use crate::api::{
    ApiError, ApiState, access, auth, client_ip, csrf, errors::unauthorized_response,
    operator_access, policy, require_admin,
};
use axum::response::IntoResponse;
use kiban::{
    credentials::CredentialSource,
    host::{
        AccessFailure, AuthFailure, Authentication, AuthenticationInput, NetworkInput, RequestHost,
    },
    policy::{AccessRequirement, RequestTarget},
};
use std::net::{IpAddr, Ipv4Addr};
mod expected_user;
mod source_reads;

pub(crate) struct SakkaWebHost {
    state: ApiState,
    legacy_without_global_token: bool,
}
impl SakkaWebHost {
    pub(crate) fn new(state: ApiState) -> Self {
        let legacy_without_global_token = state.api_token_hash.is_none();
        Self {
            state,
            legacy_without_global_token,
        }
    }
    fn accepted(
        &self,
        user: auth::AuthUser,
        input: &AuthenticationInput<'_>,
    ) -> Authentication<auth::AuthUser> {
        let source = if self.legacy_without_global_token {
            CredentialSource::Cookie
        } else {
            input
                .credential
                .map(|credential| credential.source())
                .unwrap_or(CredentialSource::Cookie)
        };
        Authentication {
            principal: user,
            source,
        }
    }
    async fn session_user(&self, token: &str) -> Result<Option<auth::AuthUser>, AuthFailure> {
        let state = &self.state;
        let hash = auth::sha256_hex(token);
        let (cached, generation) = state
            .session_cache
            .get_verified_with_generation(&state.pool, token, &hash)
            .await;
        if let Some(user) = cached {
            return Ok(Some(user));
        }
        if let Ok(Some(session)) =
            sakka_db::sessions::find_active_for_user(&state.pool, token).await
            && let Ok(Some(user)) = sakka_db::users::find_by_id(&state.pool, session.user_id).await
        {
            let user = auth::AuthUser {
                id: user.id,
                username: user.username,
                role: user.role,
            };
            if !state
                .session_cache
                .insert_session_if_current(hash, user.clone(), generation, session.expires_at)
                .await
            {
                return Err(AuthFailure::new(unauthorized_response()));
            }
            return Ok(Some(user));
        }
        Ok(None)
    }

    async fn personal_user(
        &self,
        token: &str,
        touch: bool,
    ) -> Result<Option<auth::AuthUser>, AuthFailure> {
        if let Some(user) = self.session_user(token).await? {
            return Ok(Some(user));
        }
        let hash = auth::sha256_hex(token);
        if let Ok(Some(api_token)) =
            sakka_db::api_tokens::find_by_hash(&self.state.pool, &hash).await
            && token_authenticates_user_routes(&api_token.scope)
            && let Ok(Some(user)) =
                sakka_db::users::find_by_id(&self.state.pool, api_token.user_id).await
        {
            if touch {
                let pool = self.state.pool.clone();
                tokio::spawn(async move {
                    let _ = sakka_db::api_tokens::touch_last_used(&pool, api_token.id).await;
                });
            }
            return Ok(Some(auth::AuthUser {
                id: user.id,
                username: user.username,
                role: user.role,
            }));
        }
        Ok(None)
    }

    /// Resolves the request's credential to a principal; `authenticate`
    /// adds the expected-user check on top.
    async fn authenticate_credential(
        &self,
        input: AuthenticationInput<'_>,
    ) -> Result<Authentication<auth::AuthUser>, AuthFailure> {
        let state = &self.state;
        let token = input
            .credential
            .map(|credential| credential.expose_secret());
        // This is Sakka's explicit legacy local fallback, not a shared default.
        if self.legacy_without_global_token {
            if let Some(token) = token
                && let Some(user) = self.session_user(token).await?
            {
                return Ok(self.accepted(user, &input));
            }
            return Ok(self.accepted(
                auth::AuthUser {
                    id: 0,
                    username: "__dev__".into(),
                    role: "admin".into(),
                },
                &input,
            ));
        }
        let Some(token) = token else {
            return Err(AuthFailure::new(unauthorized_response()));
        };
        if let Some(user) = self.personal_user(token, true).await? {
            return Ok(self.accepted(user, &input));
        }
        if let Some(hash) = &state.api_token_hash {
            let browser = input
                .headers
                .get("user-agent")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .starts_with("Mozilla/");
            if !browser {
                let peer = input
                    .peer
                    .map(|peer| peer.ip())
                    .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
                let ip = client_ip::resolve(peer, input.headers, &state.trusted_proxies);
                if !state.auth_rate_limiter.check(ip) {
                    return Err(AuthFailure::new(unauthorized_response()));
                }
                let token = zeroize::Zeroizing::new(token.to_owned());
                let hash = zeroize::Zeroizing::new(hash.clone());
                let valid =
                    tokio::task::spawn_blocking(move || auth::verify_password(&token, &hash))
                        .await
                        .unwrap_or(false);
                if valid {
                    return Ok(self.accepted(
                        auth::AuthUser {
                            id: 0,
                            username: "__machine__".into(),
                            role: "admin".into(),
                        },
                        &input,
                    ));
                }
            }
        }
        Err(AuthFailure::new(unauthorized_response()))
    }
}

/// Only personal user tokens authenticate the human/session route family.
pub(super) fn token_authenticates_user_routes(scope: &str) -> bool {
    scope == "user"
}

impl RequestHost for SakkaWebHost {
    type Principal = auth::AuthUser;
    fn check_browser_request(&self, input: &AuthenticationInput<'_>) -> Result<(), AccessFailure> {
        if csrf::reject_unsafe_cookie_request(&input.target.method, input.headers, &self.state) {
            Err(AccessFailure::new(
                ApiError::forbidden("Cross-origin session write is forbidden").into_response(),
            ))
        } else {
            Ok(())
        }
    }
    async fn check_network(
        &self,
        input: NetworkInput<'_>,
    ) -> Result<axum::http::Extensions, AccessFailure> {
        crate::api::network_boundary::check(&self.state, input).await
    }
    fn unclassified(&self) -> AuthFailure {
        AuthFailure::new(unauthorized_response())
    }
    async fn authenticate(
        &self,
        input: AuthenticationInput<'_>,
    ) -> Result<Authentication<Self::Principal>, AuthFailure> {
        let headers = input.headers;
        let authentication = self.authenticate_credential(input).await?;
        expected_user::check(headers, &authentication.principal)?;
        Ok(authentication)
    }
    async fn authorize(
        &self,
        user: &Self::Principal,
        requirement: &AccessRequirement,
        target: &RequestTarget,
    ) -> Result<(), AccessFailure> {
        self.authorize_route(user, requirement, target).await?;
        #[cfg(test)]
        crate::api::write_after_revocation::check_point("after-gate", &user.username).await;
        Ok(())
    }
}

impl SakkaWebHost {
    /// Apply the route's `AuthLevel` to `user`.
    pub(crate) async fn authorize_route(
        &self,
        user: &auth::AuthUser,
        requirement: &AccessRequirement,
        target: &RequestTarget,
    ) -> Result<(), AccessFailure> {
        if !matches!(requirement, AccessRequirement::HostPolicy(name) if name == "sakka-route") {
            return Err(AccessFailure::new(
                ApiError::forbidden("unknown host policy").into_response(),
            ));
        }
        let result: Result<(), ApiError> = async {
            let Some(level) = policy::lookup(&target.method, &target.pattern) else {
                tracing::warn!(
                    method = %target.method,
                    pattern = %target.pattern,
                    "route has no access policy"
                );
                return Err(ApiError::forbidden(
                    "You do not have access to this. If you should, ask a site admin.",
                ));
            };
            use access::Need;
            use policy::AuthLevel;
            // A route naming a space resolves it first, at every level, so a
            // space the caller cannot see answers like a missing one before
            // any role decides. A route naming a post resolves the post too.
            let named = |class: policy::ScopeParam| {
                target.params.as_ref().and_then(|params| {
                    params
                        .iter()
                        .find(|(name, _)| policy::scope_param(name) == Some(class))
                        .map(|(_, value)| value.as_str())
                })
            };
            let param = |name: &str| {
                target
                    .params
                    .as_ref()
                    .and_then(|params| params.get(name))
                    .map(String::as_str)
            };
            let scope = match named(policy::ScopeParam::Space) {
                Some(space) => {
                    Some(access::SpaceScope::resolve(&self.state.pool, Some(user), space).await?)
                }
                None => None,
            };
            if let (Some(space), Some(category), Some(slug)) = (
                named(policy::ScopeParam::Space),
                param("category"),
                param("slug"),
            ) {
                access::require_post_in_view(&self.state, user, space, category, slug).await?;
            }
            match level {
                AuthLevel::Public | AuthLevel::Auth | AuthLevel::HandlerGated(_) => Ok(()),
                level @ (AuthLevel::Admin | AuthLevel::Operator) => {
                    if let Some(scope) = &scope {
                        scope.require(Need::Admin)?;
                    }
                    if level == AuthLevel::Operator {
                        operator_access::require(&self.state.pool, user).await
                    } else {
                        require_admin(user)
                    }
                }
                level @ (AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite | AuthLevel::SpaceRead) => {
                    let scope = scope.ok_or_else(|| {
                        ApiError::forbidden(
                            "You do not have access to this. If you should, ask a site admin.",
                        )
                    })?;
                    scope.require(match level {
                        AuthLevel::SpaceAdmin => Need::Admin,
                        AuthLevel::SpaceWrite => Need::Write,
                        _ => Need::Read,
                    })
                }
            }
        }
        .await;
        result.map_err(|error| AccessFailure::new(error.into_response()))
    }
}
