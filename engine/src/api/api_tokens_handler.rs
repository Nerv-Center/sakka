use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::access;
use crate::api::auth::AuthUser;
use crate::api::responses::DeletedId;
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;

use super::ApiError;

#[derive(Debug, Serialize)]
pub struct ApiTokenEntry {
    pub id: i64,
    pub name: String,
    pub token_hash: String,
    pub scope: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub expires_at: Option<i64>,
}

impl From<sakka_db::api_tokens::ApiTokenRow> for ApiTokenEntry {
    fn from(r: sakka_db::api_tokens::ApiTokenRow) -> Self {
        ApiTokenEntry {
            id: r.id,
            name: r.name,
            token_hash: r.token_hash,
            scope: r.scope,
            created_at: r.created_at,
            last_used_at: r.last_used_at,
            expires_at: r.expires_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct CreateTokenResponse {
    pub token: String, // raw token — shown once
    pub id: i64,
    pub name: String,
    pub scope: String,
    pub created_at: i64,
    pub expires_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct CreateTokenRequest {
    pub name: String,
    pub expires_in_days: Option<u32>,
    /// "user" (default) or "baitai". Non-"user" scopes require admin.
    pub scope: Option<String>,
}

/// `GET /api/auth/tokens`
///
/// Lists the current user's personal API tokens (metadata only — no raw tokens).
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<ApiTokenEntry>>, ApiError> {
    let rows = sakka_db::api_tokens::list_for_user(&state.pool, auth_user.id).await?;
    Ok(Json(rows.into_iter().map(ApiTokenEntry::from).collect()))
}

/// `POST /api/auth/tokens`
///
/// Creates a new personal API token. Returns the raw token (shown once — store it).
pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Extension(origin): Extension<sakka_db::admission::Origin>,
    headers: HeaderMap,
    Json(payload): Json<CreateTokenRequest>,
) -> Result<Json<CreateTokenResponse>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("token name must not be empty"));
    }
    if name.len() > 64 {
        return Err(ApiError::bad_request(
            "token name must be at most 64 characters",
        ));
    }

    let scope = payload.scope.as_deref().unwrap_or("user");
    if scope != "user" && scope != "baitai" {
        return Err(ApiError::bad_request("scope must be 'user' or 'baitai'"));
    }
    // Minting a machine (non-user) token is an admin-only capability.
    if scope != "user" && !access::is_system_admin(&auth_user) {
        return Err(ApiError::forbidden("only admins can mint non-user tokens"));
    }

    let now = sakka_content::dates::now_seconds();
    let expires_at = payload
        .expires_in_days
        .map(|days| now + i64::from(days) * 86400);

    let presenting_hash =
        super::presented_credential_hash(&headers, state.is_https).ok_or_else(|| {
            ApiError(
                axum::http::StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            )
        })?;
    let admission = sakka_db::admission::admit(
        &state.pool,
        state.firewall_gate(),
        origin,
        sakka_db::admission::Grant::Token {
            user_id: auth_user.id,
            presenting_hash: &presenting_hash,
            name: &name,
            scope,
            expires_at,
        },
    )
    .await?;
    let token = match admission.token() {
        Ok(token) => token,
        Err(sakka_db::admission::Refusal::CredentialsChanged) => {
            return Err(ApiError(
                axum::http::StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        Err(sakka_db::admission::Refusal::MfaRequired) => {
            return Err(ApiError(
                axum::http::StatusCode::UNAUTHORIZED,
                "MFA is required for this network zone; sign in again with TOTP.".into(),
            ));
        }
        Err(refusal) => return Err(super::auth::sign_in_refusal(refusal)),
    };

    Ok(Json(CreateTokenResponse {
        token: token.token().to_owned(),
        id: token.id(),
        name,
        scope: scope.to_string(),
        created_at: token.created_at(),
        expires_at,
    }))
}

/// `DELETE /api/auth/tokens/:id`
///
/// Deletes one of the current user's API tokens. The delete runs under the
/// caller's credential write and matches the owner, so another user's token
/// and a token deleted after the caller's credential was revoked both stay.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path(id): Path<i64>,
) -> Result<Json<DeletedId>, ApiError> {
    let _mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    let mut write = authority.begin(&state).await?;
    if !sakka_db::api_tokens::delete_owned(&mut write, id).await? {
        return Err(ApiError::not_found("token not found"));
    }
    write.commit().await?;
    Ok(Json(DeletedId { deleted: id }))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::AuthUser;
    use axum::http::StatusCode;
    use sakka_auth::sha256_hex;
    use tempfile::TempDir;

    async fn create(
        State(state): State<Arc<AppState>>,
        Extension(auth_user): Extension<AuthUser>,
        Json(payload): Json<CreateTokenRequest>,
    ) -> Result<Json<CreateTokenResponse>, ApiError> {
        let credential = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &credential, auth_user.id, 3600)
            .await
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {credential}").parse().unwrap(),
        );
        super::create(
            State(state),
            Extension(auth_user),
            crate::api::origin_from("127.0.0.1"),
            headers,
            Json(payload),
        )
        .await
    }

    /// `DELETE` as the router calls it: under `auth_user`'s credential
    /// write, presenting a fresh session of that user.
    async fn delete(
        State(state): State<Arc<AppState>>,
        Extension(auth_user): Extension<AuthUser>,
        Path(id): Path<i64>,
    ) -> Result<Json<DeletedId>, ApiError> {
        let credential = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &credential, auth_user.id, 3600)
            .await
            .unwrap();
        let authority = WriteAuthority::for_test(
            auth_user,
            Some(sha256_hex(&credential)),
            crate::api::policy::AuthLevel::Auth,
            None,
        );
        super::delete(State(state), authority, Path(id)).await
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn make_auth_user(id: i64) -> AuthUser {
        AuthUser {
            id,
            username: "testuser".to_string(),
            role: "admin".to_string(),
        }
    }

    async fn create_user(state: &AppState, username: &str) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, sakka_db::users::Role::Admin)
            .await
            .unwrap()
    }

    // -- sha256_hex --------------------------------------------------------

    #[test]
    fn test_sha256_hex_deterministic() {
        let a = sha256_hex("hello");
        let b = sha256_hex("hello");
        assert_eq!(a, b, "same input must produce the same hash");

        let c = sha256_hex("world");
        assert_ne!(a, c, "different inputs must produce different hashes");
    }

    #[test]
    fn test_sha256_hex_length() {
        // SHA-256 produces 32 bytes → 64 hex characters
        assert_eq!(sha256_hex("").len(), 64);
        assert_eq!(sha256_hex("short").len(), 64);
        assert_eq!(sha256_hex(&"x".repeat(10_000)).len(), 64);

        // Verify all characters are valid lowercase hex
        for ch in sha256_hex("test").chars() {
            assert!(ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase());
        }
    }

    // -- list --------------------------------------------------------------

    #[tokio::test]
    async fn test_list_empty_for_new_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(entries) = list(State(state), Extension(make_auth_user(uid)))
            .await
            .unwrap();
        assert!(entries.is_empty());
    }

    // -- create ------------------------------------------------------------

    #[tokio::test]
    async fn test_create_returns_raw_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(resp) = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "ci-deploy".to_string(),
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap();

        assert!(!resp.token.is_empty(), "raw token must be returned");
        assert_eq!(resp.name, "ci-deploy");
        assert!(resp.id > 0);
    }

    #[tokio::test]
    async fn test_create_empty_name_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        // Completely empty
        let err = create(
            State(state.clone()),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "".to_string(),
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);

        // Whitespace-only (trimmed to empty)
        let err = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "   ".to_string(),
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_create_name_too_long_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let long_name = "a".repeat(65);
        let err = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: long_name,
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_create_with_expiry() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(resp) = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "short-lived".to_string(),
                expires_in_days: Some(30),
                scope: None,
            }),
        )
        .await
        .unwrap();

        let expires = resp.expires_at.expect("expires_at should be set");
        // 30 days = 2_592_000 seconds from created_at
        assert_eq!(expires - resp.created_at, 30 * 86400);
    }

    #[tokio::test]
    async fn test_create_without_expiry() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let Json(resp) = create(
            State(state),
            Extension(make_auth_user(uid)),
            Json(CreateTokenRequest {
                name: "permanent".to_string(),
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap();

        assert!(resp.expires_at.is_none(), "no expiry requested → None");
    }

    // -- list after create -------------------------------------------------

    #[tokio::test]
    async fn test_list_after_create() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;
        let auth = make_auth_user(uid);

        let _ = create(
            State(state.clone()),
            Extension(auth.clone()),
            Json(CreateTokenRequest {
                name: "my-token".to_string(),
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap();

        let Json(entries) = list(State(state), Extension(auth)).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "my-token");
    }

    // -- delete ------------------------------------------------------------

    #[tokio::test]
    async fn test_delete_own_token() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;
        let auth = make_auth_user(uid);

        let Json(created) = create(
            State(state.clone()),
            Extension(auth.clone()),
            Json(CreateTokenRequest {
                name: "disposable".to_string(),
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap();

        let Json(resp) = delete(
            State(state.clone()),
            Extension(auth.clone()),
            Path(created.id),
        )
        .await
        .unwrap();
        assert_eq!(resp.deleted, created.id);

        // Confirm it's gone
        let Json(entries) = list(State(state), Extension(auth)).await.unwrap();
        assert!(entries.is_empty());
    }

    #[tokio::test]
    async fn test_delete_other_users_token_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let uid_a = create_user(&state, "alice").await;
        let uid_b = create_user(&state, "bob").await;

        let auth_a = AuthUser {
            id: uid_a,
            username: "alice".to_string(),
            role: "admin".to_string(),
        };
        let auth_b = AuthUser {
            id: uid_b,
            username: "bob".to_string(),
            role: "admin".to_string(),
        };

        // Alice creates a token
        let Json(created) = create(
            State(state.clone()),
            Extension(auth_a),
            Json(CreateTokenRequest {
                name: "alice-secret".to_string(),
                expires_in_days: None,
                scope: None,
            }),
        )
        .await
        .unwrap();

        // Bob tries to delete it → 404
        let err = delete(State(state), Extension(auth_b), Path(created.id))
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_delete_nonexistent_returns_404() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;

        let err = delete(State(state), Extension(make_auth_user(uid)), Path(999))
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    // -- scope authorization -------------------------------------------------

    #[tokio::test]
    async fn test_create_baitai_scope_rejected_for_non_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;
        let non_admin = AuthUser {
            id: uid,
            username: "testuser".to_string(),
            role: "user".to_string(),
        };

        let err = create(
            State(state),
            Extension(non_admin),
            Json(CreateTokenRequest {
                name: "encoder".to_string(),
                expires_in_days: None,
                scope: Some("baitai".to_string()),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_create_unknown_scope_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = create_user(&state, "testuser").await;
        let admin = make_auth_user(uid); // role = admin
        for bad in ["Convert", "USER", " user", ""] {
            let err = create(
                State(state.clone()),
                Extension(admin.clone()),
                Json(CreateTokenRequest {
                    name: "t".to_string(),
                    expires_in_days: None,
                    scope: Some(bad.to_string()),
                }),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err.0,
                StatusCode::BAD_REQUEST,
                "scope {bad:?} must be rejected"
            );
        }
    }
}
