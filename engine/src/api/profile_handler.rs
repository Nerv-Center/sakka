//! Handler for PATCH /api/profile
//!
//! Updates the calling user's own profile preferences.  Currently exposes
//! a single field: `public_contributions` (the wiki phase 3 opt-in flag).
//!
//! Auth: requires a logged-in user (`auth_user.id != 0`).  An anonymous
//! caller gets 401.  Admin role does NOT bypass — admins can only toggle
//! their own flag, not other users'.

use axum::{Extension, Json, extract::State, http::StatusCode};
use std::sync::Arc;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;
use super::auth::AuthUser;
use super::ApiError;

#[derive(Debug, Deserialize)]
pub struct UpdateProfileRequest {
    /// When `Some(value)`, sets the caller's `public_contributions` flag.
    /// When `None`, leaves it unchanged.
    pub public_contributions: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct UpdateProfileResponse {
    pub public_contributions: bool,
}

pub async fn update_profile(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<UpdateProfileRequest>,
) -> Result<Json<UpdateProfileResponse>, ApiError> {
    // Auth gate — anon (id=0) cannot have a profile.
    if auth_user.id == 0 {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "Login required".to_string()));
    }

    // Apply public_contributions if provided.
    if let Some(opted_in) = payload.public_contributions {
        sakka_db::users::set_public_contributions(&state.pool, auth_user.id, opted_in)
            .await
            .map_err(|e| ApiError::internal(format!("set_public_contributions: {}", e)))?;
    }

    // Read back the current state so the client knows what's stored.
    let current = sakka_db::users::is_public_contributor(&state.pool, auth_user.id)
        .await
        .unwrap_or(false);
    Ok(Json(UpdateProfileResponse { public_contributions: current }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::posts::tests::make_state;
    use tempfile::TempDir;

    #[tokio::test]
    async fn patch_toggles_public_contributions_on() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool, "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        let auth = AuthUser { id: uid, username: "alice".into(), role: "admin".into() };

        // Default is false.
        assert!(!sakka_db::users::is_public_contributor(&state.pool, uid).await.unwrap());

        let res = update_profile(
            State(state.clone()),
            Extension(auth),
            Json(UpdateProfileRequest { public_contributions: Some(true) }),
        ).await.expect("toggle on should succeed");

        assert!(res.0.public_contributions);
        assert!(sakka_db::users::is_public_contributor(&state.pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn patch_toggles_public_contributions_off() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool, "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true).await.unwrap();
        let auth = AuthUser { id: uid, username: "alice".into(), role: "admin".into() };

        let res = update_profile(
            State(state.clone()),
            Extension(auth),
            Json(UpdateProfileRequest { public_contributions: Some(false) }),
        ).await.expect("toggle off should succeed");

        assert!(!res.0.public_contributions);
        assert!(!sakka_db::users::is_public_contributor(&state.pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn patch_rejects_unauthenticated_caller() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = AuthUser { id: 0, username: "".into(), role: "".into() };
        let err = update_profile(
            State(state.clone()),
            Extension(auth),
            Json(UpdateProfileRequest { public_contributions: Some(true) }),
        ).await.unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn patch_with_no_fields_is_a_noop_returning_current_state() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool, "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true).await.unwrap();
        let auth = AuthUser { id: uid, username: "alice".into(), role: "admin".into() };

        let res = update_profile(
            State(state.clone()),
            Extension(auth),
            Json(UpdateProfileRequest { public_contributions: None }),
        ).await.expect("empty PATCH should be a noop");

        // Still true — unchanged.
        assert!(res.0.public_contributions);
    }
}
