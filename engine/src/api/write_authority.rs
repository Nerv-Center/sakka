//! The write a mutating handler commits, opened with the authority its route
//! declares.
//!
//! The request gate checked the route's [`AuthLevel`] when the request
//! arrived. A handler that writes after awaiting anything (its body, a file,
//! another query) takes [`WriteAuthority`] and does its database writes
//! through [`WriteAuthority::begin`], which rechecks the presented credential
//! and the same level inside the write transaction. The route picks the scope,
//! not the handler, so a recheck cannot be weaker than its gate.
//!
//! Routes at `Public`, `SpaceRead` or a handler-gated level have no write
//! scope; taking the extractor there is a programming error (500).

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::policy::{self, AuthLevel};
use crate::serve::AppState;
use axum::extract::{FromRequestParts, MatchedPath, RawPathParams};
use axum::http::StatusCode;
use axum::http::request::Parts;
use sakka_db::authorized::{Authorized, Begin, Scope};
use sakka_db::grant_authority::GrantActor;
use std::sync::Arc;

/// The caller, what it presented, and the route level a write rechecks.
pub(crate) struct WriteAuthority {
    user: AuthUser,
    /// `None` for the global token (user id 0).
    presenting_hash: Option<String>,
    level: AuthLevel,
    /// The `{space}` path parameter.
    space: Option<String>,
}

impl FromRequestParts<Arc<AppState>> for WriteAuthority {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let user =
            parts.extensions.get::<AuthUser>().cloned().ok_or_else(|| {
                ApiError(StatusCode::UNAUTHORIZED, "Authentication required".into())
            })?;
        let presenting_hash = if user.id == 0 {
            None
        } else {
            Some(
                crate::api::presented_credential_hash(&parts.headers, state.is_https).ok_or_else(
                    || ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()),
                )?,
            )
        };
        let route = parts
            .extensions
            .get::<MatchedPath>()
            .map(|path| path.as_str().to_owned())
            .ok_or_else(|| ApiError::internal("route has no matched path"))?;
        let level = policy::lookup(&parts.method, &route)
            .ok_or_else(|| ApiError::internal("route has no policy"))?;
        let space = RawPathParams::from_request_parts(parts, state)
            .await
            .ok()
            .and_then(|params| {
                params
                    .iter()
                    .find(|(key, _)| *key == "space")
                    .map(|(_, value)| value.to_owned())
            });
        Ok(Self {
            user,
            presenting_hash,
            level,
            space,
        })
    }
}

impl WriteAuthority {
    /// The authority a request at `level` would carry, for handler tests
    /// that call a handler without the router.
    #[cfg(test)]
    pub(crate) fn for_test(
        user: AuthUser,
        presenting_hash: Option<String>,
        level: AuthLevel,
        space: Option<String>,
    ) -> Self {
        Self {
            user,
            presenting_hash,
            level,
            space,
        }
    }

    /// The authority of `user` presenting the credential in `headers` (an
    /// HTTP test request) on a route at `level` in `space`.
    #[cfg(test)]
    pub(crate) fn for_test_headers(
        user: AuthUser,
        headers: &axum::http::HeaderMap,
        level: AuthLevel,
        space: Option<&str>,
    ) -> Self {
        let presenting_hash = (user.id != 0).then(|| {
            crate::api::presented_credential_hash(headers, false)
                .expect("test request presents a credential")
        });
        Self::for_test(user, presenting_hash, level, space.map(str::to_owned))
    }

    pub(crate) fn user(&self) -> &AuthUser {
        &self.user
    }

    pub(crate) fn actor(&self) -> GrantActor<'_> {
        match self.presenting_hash.as_deref() {
            Some(presenting_hash) => GrantActor::Personal {
                user_id: self.user.id,
                presenting_hash,
            },
            None => GrantActor::GlobalToken,
        }
    }

    pub(crate) fn scope(&self) -> Result<Scope<'_>, ApiError> {
        scope_for(self.level, self.space.as_deref())
    }

    /// Open the write transaction with the route's authority rechecked in it.
    pub(crate) async fn begin(&self, state: &AppState) -> Result<Authorized, ApiError> {
        self.open(state, Opener::Plain).await
    }

    /// [`Self::begin`] for a write to posts or their access, or one that locks
    /// a space besides the route's. It takes the publication queue lock before
    /// the authority check.
    pub(crate) async fn begin_content(&self, state: &AppState) -> Result<Authorized, ApiError> {
        self.open(state, Opener::Content).await
    }

    async fn open(&self, state: &AppState, opener: Opener) -> Result<Authorized, ApiError> {
        let scope = self.scope()?;
        #[cfg(test)]
        crate::api::write_after_revocation::check_point(
            "write_authority::begin",
            &self.user.username,
        )
        .await;
        let began = match opener {
            Opener::Plain => sakka_db::authorized::begin(&state.pool, self.actor(), scope).await?,
            Opener::Content => {
                sakka_db::authorized::begin_content(&state.pool, self.actor(), scope).await?
            }
        };
        match began {
            Begin::Granted(write) => {
                // PostgreSQL only: on SQLite the paused request would hold the
                // single write queue the harness's revocation waits in.
                #[cfg(all(test, feature = "postgres"))]
                let write = held_check_point(write, &self.user.username).await?;
                Ok(write)
            }
            Begin::CredentialRevoked => Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            )),
            Begin::AuthorityRevoked => Err(ApiError::forbidden(denial(self.level))),
            Begin::Hidden => Err(ApiError::not_found("Space not found")),
        }
    }
}

/// Record the write transaction's backend and pass the
/// `write_authority::held` check point inside the transaction.
#[cfg(all(test, feature = "postgres"))]
async fn held_check_point(mut write: Authorized, username: &str) -> Result<Authorized, ApiError> {
    let backend = write.backend_pid().await?;
    crate::api::write_after_revocation::check_point_in_transaction(
        "write_authority::held",
        username,
        backend,
    )
    .await;
    Ok(write)
}

#[derive(Clone, Copy)]
enum Opener {
    Plain,
    Content,
}

/// The scope a write on a route at `level` rechecks. `space` is the route's
/// `{space}` parameter.
fn scope_for(level: AuthLevel, space: Option<&str>) -> Result<Scope<'_>, ApiError> {
    match (level, space) {
        (AuthLevel::Auth, _) => Ok(Scope::Credential),
        (AuthLevel::Admin, Some(space)) => Ok(Scope::AdminOfSpace(space)),
        (AuthLevel::Admin, None) => Ok(Scope::Admin),
        (AuthLevel::Operator, _) => Ok(Scope::Operator),
        (AuthLevel::SpaceAdmin, Some(space)) => Ok(Scope::SpaceAdmin(space)),
        (AuthLevel::SpaceWrite, Some(space)) => Ok(Scope::SpaceWriter(space)),
        (AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite, None) => {
            Err(ApiError::internal("space route has no {space} parameter"))
        }
        (AuthLevel::Public | AuthLevel::SpaceRead | AuthLevel::HandlerGated(_), _) => {
            Err(ApiError::internal("route has no write scope"))
        }
    }
}

fn denial(level: AuthLevel) -> &'static str {
    match level {
        AuthLevel::Operator => "Operator permission required",
        AuthLevel::SpaceAdmin | AuthLevel::SpaceWrite => "Space permission required",
        AuthLevel::Auth => "Personal credential required",
        _ => "Administrator permission required",
    }
}

#[cfg(test)]
mod tests;
