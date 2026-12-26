//! Opens an administrator's settings write for the credential a request
//! presents, and turns a lost credential or role into the API error.

use axum::http::{HeaderMap, StatusCode};
use sakka_db::grant_authority::GrantActor;
use sakka_db::settings::admin_write::{AdminWrite, BeginAdminWrite, begin, begin_publication};

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::serve::AppState;

pub(crate) async fn begin_current_admin_write(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
    require_operator: bool,
) -> Result<AdminWrite, ApiError> {
    let hash = presenting_hash(state, auth_user, headers)?;
    let actor = grant_actor(auth_user, hash.as_deref());
    match begin(&state.pool, actor, require_operator).await? {
        BeginAdminWrite::Granted(writer) => Ok(writer),
        BeginAdminWrite::CredentialRevoked => Err(credential_revoked()),
        BeginAdminWrite::AuthorityRevoked => Err(ApiError::forbidden(if require_operator {
            "Operator permission required"
        } else {
            "Administrator permission required"
        })),
    }
}

/// [`begin_current_admin_write`] for publishing the home Portal, which holds
/// the publication queue from the start.
pub(crate) async fn begin_home_portal_publication(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
) -> Result<AdminWrite, ApiError> {
    let hash = presenting_hash(state, auth_user, headers)?;
    let actor = grant_actor(auth_user, hash.as_deref());
    match begin_publication(&state.pool, actor).await? {
        BeginAdminWrite::Granted(writer) => Ok(writer),
        BeginAdminWrite::CredentialRevoked => Err(credential_revoked()),
        BeginAdminWrite::AuthorityRevoked => {
            Err(ApiError::forbidden("Administrator permission required"))
        }
    }
}

/// The hash of the presented credential; `None` for the instance token.
fn presenting_hash(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
) -> Result<Option<String>, ApiError> {
    if auth_user.id == 0 {
        return Ok(None);
    }
    crate::api::presented_credential_hash(headers, state.is_https)
        .map(Some)
        .ok_or_else(credential_revoked)
}

fn grant_actor<'a>(auth_user: &AuthUser, hash: Option<&'a str>) -> GrantActor<'a> {
    match hash {
        Some(presenting_hash) => GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash,
        },
        None => GrantActor::GlobalToken,
    }
}

fn credential_revoked() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into())
}
