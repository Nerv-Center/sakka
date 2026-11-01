//! Apply space authority to the generic invitation controls.
use crate::api::{ApiError, auth::AuthUser, require_space_admin};
use crate::serve::AppState;

pub(super) async fn require_scope(
    state: &AppState,
    user: &AuthUser,
    scope: &str,
    value: Option<&str>,
) -> Result<(), ApiError> {
    if scope != "site" {
        let space = value
            .and_then(|value| value.split('/').next())
            .filter(|space| !space.is_empty())
            .ok_or_else(|| {
                ApiError::bad_request(
                    "Choose which space, category or post this invitation covers.",
                )
            })?;
        require_space_admin(&state.pool, user, space).await?;
    }
    Ok(())
}

pub(super) async fn require_invitation(
    state: &AppState,
    user: &AuthUser,
    token: &str,
) -> Result<sakka_db::invitations::InvitationRow, ApiError> {
    let row = sakka_db::invitations::find_by_token_hash(&state.pool, token)
        .await?
        .ok_or_else(|| ApiError::not_found("Invitation not found"))?;
    require_scope(state, user, &row.scope_type, row.scope_value.as_deref()).await?;
    Ok(row)
}
