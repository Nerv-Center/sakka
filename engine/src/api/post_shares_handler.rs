//! Author-driven draft sharing.
//!
//! An author grants named users read-only visibility of their draft post via
//! `post_shares`. Only the post's **author** may manage its shares — drafts are
//! author-only even from system admins (per the locked RBAC model), so there is
//! deliberately no admin bypass here. Shares are revoked automatically when the
//! post is published (see `posts::update`).
//!
//! Routes (all authenticated; the author check is enforced per-handler):
//! - `GET    /spaces/{space}/{category}/posts/{slug}/shares`            — list
//! - `POST   /spaces/{space}/{category}/posts/{slug}/shares`            — add
//! - `DELETE /spaces/{space}/{category}/posts/{slug}/shares/{username}` — remove

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use super::{ApiError, validate_slug};
use crate::api::auth::AuthUser;
use crate::serve::AppState;

#[derive(Deserialize)]
pub struct ShareUserRequest {
    pub username: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct SharedUser {
    pub user_id: i64,
    pub username: String,
}

/// Reject any caller who is not the post's author.
///
/// Returns 404 (not 403) when the post is missing OR the caller is not the
/// author — a draft's existence must not leak to a non-author. There is no
/// admin bypass: per the model, a draft is invisible even to system admins.
async fn require_post_author(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<(), ApiError> {
    crate::api::access::require_space_read(state, Some(auth_user), space).await?;
    let author_id = sakka_db::posts::find_author_id(&state.pool, space, category, slug)
        .await
        .map_err(|e| ApiError::internal_fault(format!("author lookup failed: {e}")))?;
    if author_id == Some(auth_user.id) {
        Ok(())
    } else {
        Err(ApiError::not_found("Post not found"))
    }
}

/// `GET /spaces/{space}/{category}/posts/{slug}/shares` — list shared users.
pub async fn list_shares(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<Vec<SharedUser>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    require_post_author(&state, &auth_user, &space, &category, &slug).await?;

    let users = sakka_db::post_shares::list_users_for_post(&state.pool, &space, &category, &slug)
        .await
        .map_err(|e| ApiError::internal_fault(format!("list shares failed: {e}")))?;
    Ok(Json(
        users
            .into_iter()
            .map(|(user_id, username)| SharedUser { user_id, username })
            .collect(),
    ))
}

/// `POST /spaces/{space}/{category}/posts/{slug}/shares` — share with a user.
/// Returns the updated share list.
pub async fn add_share(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
    Json(body): Json<ShareUserRequest>,
) -> Result<Json<Vec<SharedUser>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    require_post_author(&state, &auth_user, &space, &category, &slug).await?;

    let target = sakka_db::users::find_by_username(&state.pool, &body.username)
        .await
        .map_err(|e| ApiError::internal_fault(format!("user lookup failed: {e}")))?
        .ok_or_else(|| ApiError::not_found(format!("User '{}' not found", body.username)))?;

    if target.id == auth_user.id {
        return Err(ApiError::bad_request(
            "You already have access to your own draft",
        ));
    }

    let presenting_hash = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError::from_auth(super::auth_core::AuthError::InvalidCredentials))?;
    let outcome = sakka_db::post_shares::add_if_current_author(
        &state.pool,
        auth_user.id,
        &presenting_hash,
        &space,
        &category,
        &slug,
        target.id,
    )
    .await
    .map_err(|e| ApiError::internal_fault(format!("add share failed: {e}")))?;
    match outcome {
        sakka_db::post_shares::AuthorShareOutcome::Granted => {}
        sakka_db::post_shares::AuthorShareOutcome::CredentialRevoked => {
            return Err(ApiError::from_auth(
                super::auth_core::AuthError::InvalidCredentials,
            ));
        }
        sakka_db::post_shares::AuthorShareOutcome::PostUnavailable => {
            return Err(ApiError::not_found("Post not found"));
        }
    }

    list_shares(
        State(state),
        Extension(auth_user),
        Path((space, category, slug)),
    )
    .await
}

/// `DELETE /spaces/{space}/{category}/posts/{slug}/shares/{username}` — revoke a
/// user's share. Returns the updated share list.
pub async fn remove_share(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path((space, category, slug, username)): Path<(String, String, String, String)>,
) -> Result<Json<Vec<SharedUser>>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    require_post_author(&state, &auth_user, &space, &category, &slug).await?;

    let target = sakka_db::users::find_by_username(&state.pool, &username)
        .await
        .map_err(|e| ApiError::internal_fault(format!("user lookup failed: {e}")))?;
    if target.is_some() {
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause("draft-share-remove", &auth_user.username)
            .await;
    }
    let presenting_hash = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError::from_auth(super::auth_core::AuthError::InvalidCredentials))?;
    let outcome = sakka_db::post_shares::remove_if_current_author(
        &state.pool,
        auth_user.id,
        &presenting_hash,
        &space,
        &category,
        &slug,
        target.map(|row| row.id),
    )
    .await
    .map_err(|e| ApiError::internal_fault(format!("remove share failed: {e}")))?;
    match outcome {
        sakka_db::post_shares::AuthorShareOutcome::Granted => {}
        sakka_db::post_shares::AuthorShareOutcome::CredentialRevoked => {
            return Err(ApiError::from_auth(
                super::auth_core::AuthError::InvalidCredentials,
            ));
        }
        sakka_db::post_shares::AuthorShareOutcome::PostUnavailable => {
            return Err(ApiError::not_found("Post not found"));
        }
    }

    list_shares(
        State(state),
        Extension(auth_user),
        Path((space, category, slug)),
    )
    .await
}

#[cfg(test)]
mod tests;
