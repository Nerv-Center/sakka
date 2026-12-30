//! Ways an account loses access, each carried out through the real route,
//! for checks that keep a request or a response open across the loss.
//!
//! These checks hold no request at an authority check point, so they do not
//! go through `revocation::revoke`, which needs a route fixture.

use crate::api::write_after_revocation::world::{Account, Credential, send_json};
use axum::Router;
use serde_json::json;

/// One way to take away what an open request or stream was admitted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccessLoss {
    /// `PATCH /admin/users/{id}/access` with `disabled: true`, by the revoker.
    AccountDisabled,
    /// `PATCH /admin/users/{id}/role` to `user`, by the revoker.
    AdminRoleRemoved,
    /// `POST /auth/logout` with the actor's session.
    SignedOut,
    /// `DELETE /auth/tokens/{id}` of the actor's personal token, by the actor.
    TokenRevoked,
    /// `DELETE /admin/spaces/{space}/permissions/{id}`, by the revoker.
    SpaceRoleRemoved(&'static str),
}

impl AccessLoss {
    pub(super) fn name(self) -> &'static str {
        match self {
            AccessLoss::AccountDisabled => "account disabled",
            AccessLoss::AdminRoleRemoved => "admin role removed",
            AccessLoss::SignedOut => "signed out",
            AccessLoss::TokenRevoked => "personal token revoked",
            AccessLoss::SpaceRoleRemoved(_) => "space role removed",
        }
    }

    /// The credential the actor presents on the request that loses access:
    /// the personal token when the loss revokes it, the session otherwise.
    pub(super) fn credential(self) -> Credential {
        match self {
            AccessLoss::TokenRevoked => Credential::Token,
            _ => Credential::Session,
        }
    }
}

/// Take `actor`'s access away through the real route on `app`. The revoker
/// presents `revoker_session`. Returns the request sent, or the request
/// with the status and body it answered when that was not a 2xx.
pub(super) async fn lose_access(
    app: &Router,
    loss: AccessLoss,
    actor: &Account,
    revoker_session: &str,
) -> Result<String, String> {
    let (session, method, uri, body) = match loss {
        AccessLoss::AccountDisabled => (
            revoker_session,
            "PATCH",
            format!("/admin/users/{}/access", actor.id),
            Some(json!({"disabled": true})),
        ),
        AccessLoss::AdminRoleRemoved => (
            revoker_session,
            "PATCH",
            format!("/admin/users/{}/role", actor.id),
            Some(json!({"role": "user"})),
        ),
        AccessLoss::SignedOut => (
            actor.session.as_str(),
            "POST",
            "/auth/logout".to_owned(),
            None,
        ),
        AccessLoss::TokenRevoked => (
            actor.session.as_str(),
            "DELETE",
            format!("/auth/tokens/{}", actor.token_id),
            None,
        ),
        AccessLoss::SpaceRoleRemoved(space) => (
            revoker_session,
            "DELETE",
            format!("/admin/spaces/{space}/permissions/{}", actor.id),
            None,
        ),
    };
    let description = format!("{method} {uri}");
    let (status, answer) = send_json(app, session, method, &uri, body).await;
    if status.is_success() {
        Ok(description)
    } else {
        Err(format!("{description}: {status} {answer}"))
    }
}
