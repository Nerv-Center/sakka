//! Operator authority for trusted executable code and instance identity control.

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::serve::AppState;
use axum::extract::State;
use axum::{Extension, Json};
use serde::Serialize;
use std::sync::Arc;

/// Capability of the current account, separate from its site role.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct OperatorCapabilities {
    /// Whether this account currently holds an explicit operator assignment.
    pub operator: bool,
}

/// Enforce current operator assignment and current admin role.
pub(crate) async fn require(pool: &sakka_db::Pool, user: &AuthUser) -> Result<(), ApiError> {
    if user.role == "admin" && sakka_db::operators::has(pool, user.id).await? {
        #[cfg(test)]
        crate::api::write_after_revocation::check_point("operator_access::require", &user.username)
            .await;
        Ok(())
    } else {
        Err(ApiError::forbidden("Operator permission required"))
    }
}

/// Ordinary site administrators cannot take control of operator identities.
pub(crate) async fn protect_account(
    pool: &sakka_db::Pool,
    user: &AuthUser,
    target_id: i64,
) -> Result<(), ApiError> {
    if sakka_db::operators::assigned(pool, target_id).await? {
        require(pool, user).await?;
    }
    #[cfg(test)]
    crate::api::write_after_revocation::check_point(
        "operator_access::protect_account",
        &user.username,
    )
    .await;
    Ok(())
}

/// Report current capabilities without granting any additional permissions.
pub async fn capabilities(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<OperatorCapabilities>, ApiError> {
    Ok(Json(OperatorCapabilities {
        operator: user.role == "admin" && sakka_db::operators::has(&state.pool, user.id).await?,
    }))
}

#[cfg(test)]
mod tests;
