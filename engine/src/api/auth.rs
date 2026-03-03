use std::sync::Arc;

use rand::RngExt;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;

use super::ApiError;

/// 7-day session lifetime.
const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;

// ---------------------------------------------------------------------------
// AuthUser — injected into request extensions by the auth middleware
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id:       i64,
    pub username: String,
    pub role:     String,
}

// ---------------------------------------------------------------------------
// Request / response types
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub username:         String,
    pub password:         String,
    pub invitation_token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user:  UserInfo,
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub id:           i64,
    pub username:     String,
    pub role:         String,
    pub display_name: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn generate_token() -> String {
    rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

/// Sha256 hex of the invitation token (for invitation lookup).
fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `POST /auth/login`
///
/// Accepts username + password. Returns a session token on success.
/// Always returns 401 on any credential failure — no differentiation between
/// "user not found" and "wrong password" to prevent user enumeration.
pub async fn login(
    State(state): State<Arc<AppState>>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    // Constant-time helper: do a dummy bcrypt verify so timing is consistent
    // whether the user exists or not.
    const DUMMY_HASH: &str = "$2b$12$invalidhashfortimingequalisation000000000000000000000";

    let user_opt = crate::db::users::find_by_username(&state.pool, &body.username).await?;

    let (user, hash) = match user_opt {
        Some(u) => {
            let h = u.password_hash.clone();
            (Some(u), h)
        }
        None => (None, DUMMY_HASH.to_string()),
    };

    let password_ok = bcrypt::verify(&body.password, &hash).unwrap_or(false);

    let user = match (user, password_ok) {
        (Some(u), true) => u,
        _ => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "invalid username or password".to_string(),
            ))
        }
    };

    let token = generate_token();
    crate::db::sessions::create(&state.pool, &token, user.id, SESSION_TTL_SECS).await?;

    Ok(Json(AuthResponse {
        token,
        user: UserInfo {
            id:           user.id,
            username:     user.username,
            role:         user.role,
            display_name: user.display_name,
        },
    }))
}

/// `POST /auth/logout`
///
/// Invalidates the current session token. Requires a valid Bearer token.
/// The token is extracted from the Authorization header here (rather than
/// from the injected AuthUser) so we can delete the exact session.
pub async fn logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Some(token) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    {
        let _ = crate::db::sessions::delete(&state.pool, token).await;
    }
    StatusCode::NO_CONTENT
}

/// `POST /auth/register`
///
/// Creates a new user account. Allowed when:
/// - The users table is empty (bootstrap — first admin setup), OR
/// - `registration_open = true` in settings, OR
/// - A valid invitation token is provided
pub async fn register(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RegisterRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    let pool = &state.pool;

    // --- Bootstrap: allow first user regardless of settings ---
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap_or(0);

    let is_bootstrap = user_count == 0;

    // --- Invitation check (before the registration_open gate) ---
    let invitation = if let Some(ref inv_token) = body.invitation_token {
        let hash = sha256_hex(inv_token);
        let inv = crate::db::invitations::find_valid(pool, &hash).await?;
        if inv.is_none() {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "invitation token is invalid or expired".to_string(),
            ));
        }
        inv
    } else {
        None
    };

    // --- Registration gate ---
    if !is_bootstrap && invitation.is_none() {
        let open = crate::db::settings::registration_open(pool).await.unwrap_or(false);
        if !open {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "registration is closed".to_string(),
            ));
        }
    }

    // --- Input validation ---
    let username = body.username.trim();
    if username.is_empty() {
        return Err(ApiError::bad_request("username must not be empty"));
    }
    if body.password.len() < 8 {
        return Err(ApiError::bad_request("password must be at least 8 characters"));
    }

    // --- Uniqueness check ---
    if crate::db::users::find_by_username(pool, username).await?.is_some() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "username already taken".to_string(),
        ));
    }

    // --- Determine role ---
    let role = if is_bootstrap {
        // First user always becomes admin.
        "admin".to_string()
    } else if let Some(ref inv) = invitation {
        inv.role.clone()
    } else {
        crate::db::settings::default_role(pool).await.unwrap_or_else(|_| "author".to_string())
    };

    // --- Create user ---
    let password_hash = bcrypt::hash(&body.password, bcrypt::DEFAULT_COST)
        .map_err(|e| anyhow::anyhow!("bcrypt error: {e}"))?;

    let role_enum = match role.as_str() {
        "admin"  => crate::db::users::Role::Admin,
        "editor" => crate::db::users::Role::Editor,
        _        => crate::db::users::Role::Author,
    };

    let user_id = crate::db::users::create(pool, username, &password_hash, role_enum).await?;

    // --- Consume invitation if used ---
    if let Some(ref inv_token) = body.invitation_token {
        let hash = sha256_hex(inv_token);
        let _ = crate::db::invitations::mark_used(pool, &hash).await;
    }

    // --- Create session ---
    let token = generate_token();
    crate::db::sessions::create(pool, &token, user_id, SESSION_TTL_SECS).await?;

    Ok(Json(AuthResponse {
        token,
        user: UserInfo {
            id:           user_id,
            username:     username.to_string(),
            role,
            display_name: None,
        },
    }))
}

/// `GET /auth/me`
///
/// Returns current user info from the injected `AuthUser` extension.
/// Returns 401 if no AuthUser is present (machine token auth, no user).
pub async fn me(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<UserInfo>, ApiError> {
    let user = crate::db::users::find_by_id(&state.pool, auth_user.id)
        .await?
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "session user not found".to_string()))?;

    Ok(Json(UserInfo {
        id:           user.id,
        username:     user.username,
        role:         user.role,
        display_name: user.display_name,
    }))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media;
    use crate::rate_limit::RateLimiter;
    use std::time::Duration;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = crate::db::init_in_memory().await.expect("in-memory DB");
        let media_backend = media::create_backend(
            &crate::config::MediaConfig::default(),
            tmp,
        )
        .unwrap();
        Arc::new(AppState {
            project_dir:      tmp.to_path_buf(),
            output_dir:       tmp.join("public"),
            api_token_hash:   None,
            media_backend,
            rate_limiter:     RateLimiter::new(100, Duration::from_secs(60)),
            package_cache:    Arc::new(crate::api::packages::PackageCache::new()),
            pool,
            lsp_semaphore:    Arc::new(tokio::sync::Semaphore::new(5)),
        })
    }

    async fn register_user(
        state: Arc<AppState>,
        username: &str,
        password: &str,
    ) -> AuthResponse {
        // Enable open registration in settings
        crate::db::settings::set(&state.pool, crate::db::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();

        let resp = register(
            State(state),
            Json(RegisterRequest {
                username:         username.to_string(),
                password:         password.to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap();
        resp.0
    }

    // --- login ---

    #[tokio::test]
    async fn test_login_success() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "alice", "hunter2hunter2").await;

        let resp = login(
            State(state),
            Json(LoginRequest {
                username: "alice".to_string(),
                password: "hunter2hunter2".to_string(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.0.user.username, "alice");
        assert!(!resp.0.token.is_empty());
        drop(auth);
    }

    #[tokio::test]
    async fn test_login_wrong_password() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "bob", "correctpassword123").await;

        let err = login(
            State(state),
            Json(LoginRequest {
                username: "bob".to_string(),
                password: "wrongpassword".to_string(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_login_nonexistent_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = login(
            State(state),
            Json(LoginRequest {
                username: "nobody".to_string(),
                password: "somepassword".to_string(),
            }),
        )
        .await
        .unwrap_err();
        // Same error as wrong password — no user enumeration
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    // --- logout ---

    #[tokio::test]
    async fn test_logout_invalidates_session() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "carol", "password12345").await;
        let token = auth.token.clone();

        // Session must be valid before logout
        assert!(crate::db::sessions::find(&state.pool, &token).await.unwrap());

        let mut headers = HeaderMap::new();
        headers.insert(
            "authorization",
            format!("Bearer {token}").parse().unwrap(),
        );
        logout(State(state.clone()), headers).await;

        // Session must be gone after logout
        assert!(!crate::db::sessions::find(&state.pool, &token).await.unwrap());
    }

    // --- register ---

    #[tokio::test]
    async fn test_register_bootstrap_first_user_becomes_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // registration_open is 'false' by default — bootstrap must bypass it

        let resp = register(
            State(state),
            Json(RegisterRequest {
                username:         "first_admin".to_string(),
                password:         "password12345".to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.0.user.username, "first_admin");
        assert_eq!(resp.0.user.role, "admin");
    }

    #[tokio::test]
    async fn test_register_when_open() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // Create a first user to get past bootstrap
        register_user(state.clone(), "admin", "adminpass12345").await;
        // registration_open is already set to true by register_user helper

        let resp = register(
            State(state),
            Json(RegisterRequest {
                username:         "newuser".to_string(),
                password:         "password12345".to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.0.user.username, "newuser");
    }

    #[tokio::test]
    async fn test_register_when_closed_no_invitation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // Create admin to exit bootstrap mode (registration_open stays false)
        let pool = state.pool.clone();
        let ph = bcrypt::hash("adminpass12345", bcrypt::DEFAULT_COST).unwrap();
        crate::db::users::create(&pool, "admin", &ph, crate::db::users::Role::Admin)
            .await
            .unwrap();

        let err = register(
            State(state),
            Json(RegisterRequest {
                username:         "hacker".to_string(),
                password:         "password12345".to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_register_with_valid_invitation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let pool = state.pool.clone();

        // Create admin to exit bootstrap
        let ph = bcrypt::hash("adminpass12345", bcrypt::DEFAULT_COST).unwrap();
        let admin_id = crate::db::users::create(&pool, "admin", &ph, crate::db::users::Role::Admin)
            .await
            .unwrap();

        // Create invitation
        let raw_token = "invitation-raw-token-12345";
        let hash = sha256_hex(raw_token);
        crate::db::invitations::create(&pool, &hash, None, "editor", Some(admin_id), 3600)
            .await
            .unwrap();

        let resp = register(
            State(state),
            Json(RegisterRequest {
                username:         "invited".to_string(),
                password:         "password12345".to_string(),
                invitation_token: Some(raw_token.to_string()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp.0.user.role, "editor");

        // Invitation must be consumed
        assert!(
            crate::db::invitations::find_valid(&pool, &hash).await.unwrap().is_none(),
            "invitation must be marked used"
        );
    }

    #[tokio::test]
    async fn test_register_duplicate_username() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        register_user(state.clone(), "taken", "password12345").await;

        let err = register(
            State(state),
            Json(RegisterRequest {
                username:         "taken".to_string(),
                password:         "anotherpassword".to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn test_register_password_too_short() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;

        let err = register(
            State(state),
            Json(RegisterRequest {
                username:         "newuser".to_string(),
                password:         "short".to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    // --- me ---

    #[tokio::test]
    async fn test_me_returns_current_user() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "diana", "password12345").await;

        let auth_user = AuthUser {
            id:       auth.user.id,
            username: auth.user.username.clone(),
            role:     auth.user.role.clone(),
        };

        let resp = me(State(state), Extension(auth_user)).await.unwrap();
        assert_eq!(resp.0.username, "diana");
        assert_eq!(resp.0.id, auth.user.id);
    }
}
