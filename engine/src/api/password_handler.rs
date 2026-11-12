use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use crate::api::auth::{AuthUser, hash_password, verify_password};
use crate::serve::AppState;

use super::ApiError;

// ---------------------------------------------------------------------------
// Request types
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub current: String,
    pub new: String,
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `PUT /api/auth/password`
///
/// Authenticated user changes their own password. Requires the correct current
/// password for verification. Revokes all sessions and personal API tokens in
/// the same transaction, so every device and integration must sign in or mint
/// a new token after the password changes.
pub async fn change_password_handler(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<ChangePasswordRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Guard: __dev__ and __machine__ tokens (id == 0) are not real user accounts.
    if auth_user.id == 0 {
        return Err(ApiError(
            axum::http::StatusCode::UNAUTHORIZED,
            "password change requires a real user session".to_string(),
        ));
    }

    // Load current user record to get the stored hash.
    let user = sakka_db::users::find_by_id(&state.pool, auth_user.id)
        .await?
        .ok_or_else(|| {
            ApiError(
                axum::http::StatusCode::UNAUTHORIZED,
                "user not found".to_string(),
            )
        })?;

    // Verify current password — CPU-bound, offload to blocking thread.
    let current = zeroize::Zeroizing::new(body.current.clone());
    let stored_hash = user.password_hash.clone();
    let ok = tokio::task::spawn_blocking(move || verify_password(&current, &stored_hash))
        .await
        .unwrap_or(false);

    if !ok {
        return Err(ApiError::bad_request("current password is incorrect"));
    }

    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("change", &user.username).await;

    // Validate the new password using the same rules as registration.
    super::auth_core::validate_password(&body.new).map_err(ApiError::from_auth)?;

    // Hash and persist the new password.
    let new_pw = zeroize::Zeroizing::new(body.new.clone());
    let new_hash = tokio::task::spawn_blocking(move || hash_password(&new_pw))
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking join error: {e}"))?
        .map_err(|e| anyhow::anyhow!("argon2 error: {e}"))?;

    let pool = state.pool.clone();
    let id = auth_user.id;
    let expected_hash = user.password_hash;
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let replaced = state
        .session_cache
        .revoke_user_after(id, async move {
            sakka_db::users::update_password_if_current(&pool, id, &expected_hash, &new_hash).await
        })
        .await?;
    if !replaced {
        return Err(ApiError(
            axum::http::StatusCode::UNAUTHORIZED,
            "Password changed; sign in again.".into(),
        ));
    }

    // Audit: fire-and-forget so a log failure never blocks the response.
    let pool = state.pool.clone();
    let uid = auth_user.id;
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::PASSWORD_CHANGE,
            Some("user"),
            Some(&uid.to_string()),
            None,
            None,
        )
        .await;
    });

    Ok(Json(serde_json::json!({})))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::{AuthUser, hash_password};
    use axum::http::StatusCode;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    /// Create a user with the given password, return (id, raw_password).
    async fn make_user(
        state: &Arc<AppState>,
        username: &str,
        password: &str,
        role: sakka_db::users::Role,
    ) -> i64 {
        let hash = hash_password(password).unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role)
            .await
            .unwrap()
    }

    fn auth_user(id: i64, role: &str) -> AuthUser {
        AuthUser {
            id,
            role: role.into(),
            username: "test".into(),
        }
    }

    // ── change_password tests ─────────────────────────────────────────────

    #[tokio::test]
    async fn change_password_succeeds_with_correct_current() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let id = make_user(
            &state,
            "alice",
            "old_password123",
            sakka_db::users::Role::User,
        )
        .await;

        // Create a session so we can verify it gets invalidated later
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &token, id, 86400)
            .await
            .unwrap();

        let _ = change_password_handler(
            State(state.clone()),
            Extension(auth_user(id, "user")),
            Json(ChangePasswordRequest {
                current: "old_password123".into(),
                new: "new_password456".into(),
            }),
        )
        .await
        .unwrap();

        // Verify new password works by checking the stored hash
        let user = sakka_db::users::find_by_id(&state.pool, id)
            .await
            .unwrap()
            .unwrap();
        let new_hash = user.password_hash.clone();
        let ok = tokio::task::spawn_blocking(move || verify_password("new_password456", &new_hash))
            .await
            .unwrap();
        assert!(ok, "new password must verify against stored hash");

        // Old password must no longer work
        let old_hash = sakka_db::users::find_by_id(&state.pool, id)
            .await
            .unwrap()
            .unwrap()
            .password_hash
            .clone();
        let old_ok =
            tokio::task::spawn_blocking(move || verify_password("old_password123", &old_hash))
                .await
                .unwrap();
        assert!(!old_ok, "old password must not verify after change");
    }

    #[tokio::test]
    async fn change_password_rejects_wrong_current() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let id = make_user(
            &state,
            "bob",
            "correct_password123",
            sakka_db::users::Role::User,
        )
        .await;

        let err = change_password_handler(
            State(state.clone()),
            Extension(auth_user(id, "user")),
            Json(ChangePasswordRequest {
                current: "wrong_password!!".into(),
                new: "new_password456".into(),
            }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(
            err.1.contains("incorrect"),
            "error must mention incorrect password"
        );
    }

    #[tokio::test]
    async fn change_password_rejects_invalid_new_too_short() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let id = make_user(
            &state,
            "carol",
            "correct_password123",
            sakka_db::users::Role::User,
        )
        .await;

        let err = change_password_handler(
            State(state.clone()),
            Extension(auth_user(id, "user")),
            Json(ChangePasswordRequest {
                current: "correct_password123".into(),
                new: "short".into(), // < 8 chars
            }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn change_password_rejects_unauthenticated() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        // id == 0 means __dev__ / __machine__ — not a real session
        let err = change_password_handler(
            State(state.clone()),
            Extension(AuthUser {
                id: 0,
                role: "admin".into(),
                username: "__dev__".into(),
            }),
            Json(ChangePasswordRequest {
                current: "anything".into(),
                new: "anything123".into(),
            }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn change_password_revokes_all_db_sessions() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let id = make_user(
            &state,
            "dave",
            "old_password123",
            sakka_db::users::Role::User,
        )
        .await;

        let t1 = sakka_auth::generate_token();
        let t2 = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &t1, id, 86400)
            .await
            .unwrap();
        sakka_db::sessions::create(&state.pool, &t2, id, 86400)
            .await
            .unwrap();
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &t1)
                .await
                .unwrap()
                .is_some(),
            "sanity: session exists before the change"
        );

        let _ = change_password_handler(
            State(state.clone()),
            Extension(auth_user(id, "user")),
            Json(ChangePasswordRequest {
                current: "old_password123".into(),
                new: "new_password456".into(),
            }),
        )
        .await
        .unwrap();

        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &t1)
                .await
                .unwrap()
                .is_none(),
            "session 1 must be revoked from the DB after a password change"
        );
        assert!(
            sakka_db::sessions::find_for_user(&state.pool, &t2)
                .await
                .unwrap()
                .is_none(),
            "session 2 must be revoked from the DB after a password change"
        );
    }
}
