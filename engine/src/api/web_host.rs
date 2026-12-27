//! Sakka account, credential and space policy for the shared HTTP boundary.
//! CMS roles and database decisions stay here; the shared default grants none.
use crate::api::{
    ApiError, ApiState, ROUTE_TIMEOUT, access, auth, client_ip, csrf,
    errors::unauthorized_response, operator_access, policy, require_admin,
};
use axum::response::IntoResponse;
use kiban::{
    credentials::CredentialSource,
    host::{
        AccessFailure, AuthFailure, Authentication, AuthenticationInput, NetworkInput, RequestHost,
    },
    policy::{AccessRequirement, RequestTarget},
};
use sakka_db::admission::{Access, Origin, Presented};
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
    /// The origin the network boundary resolves for this connection.
    pub(super) fn origin(
        &self,
        peer: Option<std::net::SocketAddr>,
        headers: &axum::http::HeaderMap,
    ) -> Origin {
        let peer = peer
            .map(|peer| peer.ip())
            .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        Origin::network(
            peer,
            client_ip::resolve(peer, headers, &self.state.trusted_proxies),
        )
    }

    fn refused(refusal: sakka_db::admission::Refusal) -> AuthFailure {
        AuthFailure::new(auth::access_refusal(refusal).into_response())
    }

    /// Refuse a request whose credential the database could not check, and
    /// log the cause.
    fn lookup_failed(error: anyhow::Error) -> AuthFailure {
        AuthFailure::new(
            ApiError::credential_check_unavailable(format!("{error:#}")).into_response(),
        )
    }

    async fn session_user(
        &self,
        origin: Origin,
        token: &str,
    ) -> Result<Option<auth::AuthUser>, AuthFailure> {
        let state = &self.state;
        let hash = auth::sha256_hex(token);
        let generation = state.session_cache.generation(&hash).await;
        let principal =
            match sakka_db::admission::access(&state.pool, origin, Presented::Session(token)).await
            {
                Ok(Access::Granted(principal)) => principal,
                Ok(Access::Refused(refusal)) => return Err(Self::refused(refusal)),
                Ok(Access::Unknown) => return Ok(None),
                Err(error) => return Err(Self::lookup_failed(error)),
            };
        let user = auth::AuthUser {
            id: principal.user_id,
            username: principal.username,
            role: principal.role,
        };
        if !state
            .session_cache
            .insert_session_if_current(
                hash,
                user.clone(),
                generation,
                principal.expires_at.unwrap_or(i64::MAX),
            )
            .await
        {
            return Err(AuthFailure::new(unauthorized_response()));
        }
        Ok(Some(user))
    }

    async fn personal_user(
        &self,
        origin: Origin,
        token: &str,
        touch: bool,
    ) -> Result<Option<auth::AuthUser>, AuthFailure> {
        if let Some(user) = self.session_user(origin, token).await? {
            return Ok(Some(user));
        }
        let principal = match sakka_db::admission::access(
            &self.state.pool,
            origin,
            Presented::PersonalToken(token),
        )
        .await
        {
            Ok(Access::Granted(principal)) => principal,
            Ok(Access::Refused(refusal)) => return Err(Self::refused(refusal)),
            Ok(Access::Unknown) => return Ok(None),
            Err(error) => return Err(Self::lookup_failed(error)),
        };
        if touch && let Some(id) = principal.token_id {
            let pool = self.state.pool.clone();
            tokio::spawn(async move {
                let _ = sakka_db::api_tokens::touch_last_used(&pool, id).await;
            });
        }
        Ok(Some(auth::AuthUser {
            id: principal.user_id,
            username: principal.username,
            role: principal.role,
        }))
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
        let origin = self.origin(input.peer, input.headers);
        // This is Sakka's explicit legacy local fallback, not a shared default.
        if self.legacy_without_global_token {
            if let Some(token) = token
                && let Some(user) = self.session_user(origin, token).await?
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
        if let Some(user) = self.personal_user(origin, token, true).await? {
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
                let ip = origin.client().unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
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
                    // The instance token acts as an administrator with no
                    // second factor, under the same network policy.
                    match sakka_db::admission::access(&state.pool, origin, Presented::Instance)
                        .await
                    {
                        Ok(Access::Granted(_)) => {}
                        Ok(Access::Refused(refusal)) => return Err(Self::refused(refusal)),
                        Ok(Access::Unknown) => {
                            return Err(AuthFailure::new(unauthorized_response()));
                        }
                        Err(error) => return Err(Self::lookup_failed(error)),
                    }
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

/// Ends an access check after [`ROUTE_TIMEOUT`]. Some routes have a limit that
/// leaves room for a whole upload or batch, so their access checks need a
/// shorter one. The network check runs outside the limit of every route.
async fn within_route_timeout<T, E>(
    check: impl Future<Output = Result<T, E>>,
    refuse: impl FnOnce(axum::response::Response) -> E,
) -> Result<T, E> {
    tokio::time::timeout(ROUTE_TIMEOUT, check)
        .await
        .unwrap_or_else(|_| {
            Err(refuse(
                axum::http::StatusCode::GATEWAY_TIMEOUT.into_response(),
            ))
        })
}

/// The message of the 403 that refuses a session write from another origin.
pub(crate) const CROSS_ORIGIN_REFUSAL: &str = "Cross-origin session write is forbidden";

impl RequestHost for SakkaWebHost {
    type Principal = auth::AuthUser;
    fn check_browser_request(&self, input: &AuthenticationInput<'_>) -> Result<(), AccessFailure> {
        if csrf::reject_unsafe_cookie_request(&input.target.method, input.headers, &self.state) {
            Err(AccessFailure::new(
                ApiError::forbidden(CROSS_ORIGIN_REFUSAL).into_response(),
            ))
        } else {
            Ok(())
        }
    }
    async fn check_network(
        &self,
        input: NetworkInput<'_>,
    ) -> Result<axum::http::Extensions, AccessFailure> {
        let check = crate::api::network_boundary::check(&self.state, input);
        within_route_timeout(check, AccessFailure::new).await
    }
    fn unclassified(&self) -> AuthFailure {
        AuthFailure::new(unauthorized_response())
    }
    async fn authenticate(
        &self,
        input: AuthenticationInput<'_>,
    ) -> Result<Authentication<Self::Principal>, AuthFailure> {
        let headers = input.headers;
        let check = self.authenticate_credential(input);
        let authentication = within_route_timeout(check, AuthFailure::new).await?;
        expected_user::check(headers, &authentication.principal)?;
        Ok(authentication)
    }
    async fn authorize(
        &self,
        user: &Self::Principal,
        requirement: &AccessRequirement,
        target: &RequestTarget,
    ) -> Result<(), AccessFailure> {
        let check = async {
            self.authorize_route(user, requirement, target).await?;
            #[cfg(test)]
            crate::api::write_after_revocation::check_point("after-gate", &user.username).await;
            Ok::<_, AccessFailure>(())
        };
        within_route_timeout(check, AccessFailure::new).await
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
                let purpose = if policy::saves_post(&target.method, &target.pattern) {
                    access::Purpose::Edit
                } else {
                    access::Purpose::Read
                };
                access::require_post_in_view(&self.state, user, space, category, slug, purpose)
                    .await?;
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
