use std::sync::{Arc, LazyLock};

use rand::RngExt;

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::serve::AppState;

use super::{ApiError, ClientIp};

/// 7-day session lifetime.
pub(crate) const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;

/// A pre-computed bcrypt hash used when the requested username does not exist.
///
/// bcrypt::verify is run against this hash so that the response time for a
/// non-existent username is indistinguishable from a wrong-password response,
/// preventing user enumeration via timing. The hash is computed once at first
/// access and cached; the startup warm-up in serve.rs ensures it is ready
/// before the first request arrives.
///
/// IMPORTANT: the dummy hash MUST be a syntactically valid bcrypt hash so that
/// bcrypt::verify runs the full computation rather than failing fast on a parse
/// error (which would reveal that the user does not exist via timing).
pub(crate) static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    bcrypt::hash("__sakka_dummy_timing_password__", bcrypt::DEFAULT_COST)
        .expect("bcrypt failed to compute dummy hash")
});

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

pub(crate) fn generate_token() -> String {
    rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

/// Sha256 hex of an input string.
pub(crate) fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Validate a username: 3–64 ASCII alphanumeric chars, underscores, or hyphens.
///
/// Restrictions prevent unicode lookalike attacks (e.g. Cyrillic `а` vs Latin
/// `a`) and ensure usernames are safe in URLs and log files.
fn validate_username(username: &str) -> Result<(), ApiError> {
    let len = username.len();
    if len < 3 {
        return Err(ApiError::bad_request("username must be at least 3 characters"));
    }
    if len > 64 {
        return Err(ApiError::bad_request("username must be at most 64 characters"));
    }
    if !username.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return Err(ApiError::bad_request(
            "username may only contain letters, digits, underscores, and hyphens",
        ));
    }
    Ok(())
}

/// Validate a password length.
///
/// Minimum 8 characters. Maximum 72 characters — bcrypt silently truncates
/// inputs beyond 72 bytes, so two passwords differing only after byte 72 would
/// produce the same hash. We reject over-long passwords rather than silently
/// truncating them.
fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.len() < 8 {
        return Err(ApiError::bad_request("password must be at least 8 characters"));
    }
    if password.len() > 72 {
        return Err(ApiError::bad_request(
            "password must be at most 72 characters (bcrypt limit)",
        ));
    }
    Ok(())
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
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    let user_opt = crate::db::users::find_by_username(&state.pool, &body.username).await?;

    let (user, hash) = match user_opt {
        Some(u) => {
            let h = u.password_hash.clone();
            (Some(u), h)
        }
        // Use the pre-computed valid dummy hash so bcrypt runs the full cost
        // regardless — prevents user enumeration via response-time measurement.
        None => (None, DUMMY_HASH.clone()),
    };

    // bcrypt::verify is a CPU-bound ~300ms operation. Running it on the async
    // executor would block the thread and starve other tasks. spawn_blocking
    // offloads it to tokio's dedicated blocking thread pool.
    let password = body.password.clone();
    let password_ok = tokio::task::spawn_blocking(move || {
        bcrypt::verify(&password, &hash).unwrap_or(false)
    })
    .await
    .unwrap_or(false);

    let user = match (user, password_ok) {
        (Some(u), true) => u,
        _ => {
            // Fire-and-forget audit event: failed login (user_id unknown)
            let pool = state.pool.clone();
            let ip_clone = ip.clone();
            let username = body.username.clone();
            tokio::spawn(async move {
                let _ = crate::db::audit::log(
                    &pool, None,
                    crate::db::audit::actions::USER_LOGIN_FAIL,
                    Some("auth"), Some(&username), None, ip_clone.as_deref(),
                ).await;
            });

            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "invalid username or password".to_string(),
            ));
        }
    };

    let token = generate_token();
    crate::db::sessions::create(&state.pool, &token, user.id, SESSION_TTL_SECS).await?;

    // Fire-and-forget audit event: successful login
    let pool = state.pool.clone();
    let uid = user.id;
    tokio::spawn(async move {
        let _ = crate::db::audit::log(
            &pool, Some(uid),
            crate::db::audit::actions::USER_LOGIN,
            None, None, None, ip.as_deref(),
        ).await;
    });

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
        // Look up user before deleting the session so the audit entry has a user_id.
        let user_id = crate::db::sessions::find_for_user(&state.pool, token).await.ok().flatten();
        let _ = crate::db::sessions::delete(&state.pool, token).await;
        let _ = crate::db::audit::log(
            &state.pool, user_id, crate::db::audit::actions::USER_LOGOUT,
            None, None, None, None,
        ).await;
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
    Extension(ClientIp(ip)): Extension<ClientIp>,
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
    validate_username(username)?;
    validate_password(&body.password)?;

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
    let password_for_hash = body.password.clone();
    let password_hash = tokio::task::spawn_blocking(move || {
        bcrypt::hash(&password_for_hash, bcrypt::DEFAULT_COST)
    })
    .await
    .map_err(|e| anyhow::anyhow!("spawn_blocking join error: {e}"))?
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

    // Fire-and-forget audit event: new user created
    let pool_clone = state.pool.clone();
    let username_owned = username.to_string();
    tokio::spawn(async move {
        let _ = crate::db::audit::log(
            &pool_clone, Some(user_id),
            crate::db::audit::actions::USER_CREATE,
            Some("user"), Some(&username_owned), None, ip.as_deref(),
        ).await;
    });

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

/// `POST /auth/lsp-ticket`
///
/// Issues a short-lived (60-second), single-use ticket for the LSP WebSocket.
///
/// Storing the session token directly in the WebSocket URL (`?token=`) is
/// unsafe: the URL appears in proxy access logs, browser history, and Referer
/// headers. Instead the CMS calls this endpoint to get a ticket, then passes
/// the ticket in the WebSocket URL. The LSP handler redeems and discards the
/// ticket on first use, so even if the URL is logged it cannot be replayed.
pub async fn lsp_ticket(
    State(state): State<Arc<AppState>>,
    // Presence of AuthUser proves the caller has a valid session.
    Extension(_auth_user): Extension<AuthUser>,
) -> impl IntoResponse {
    let raw = generate_token();
    let hash = sha256_hex(&raw);
    let expiry = std::time::Instant::now() + std::time::Duration::from_secs(60);

    {
        let mut tickets = state.lsp_tickets.lock().unwrap();
        // Lazy cleanup: sweep expired tickets while we have the lock.
        let now = std::time::Instant::now();
        tickets.retain(|_, exp| *exp > now);
        tickets.insert(hash, expiry);
    }

    (
        [(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        )],
        Json(serde_json::json!({ "ticket": raw })),
    )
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
            project_dir:       tmp.to_path_buf(),
            output_dir:        tmp.join("public"),
            api_token_hash:    None,
            media_backend,
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            pool,
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(5)),
            lsp_tickets:       Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap()
                        .rp_name("Sakka Test")
                        .build()
                        .unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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
        assert!(crate::db::sessions::find_for_user(&state.pool, &token).await.unwrap().is_some());

        let mut headers = HeaderMap::new();
        headers.insert(
            "authorization",
            format!("Bearer {token}").parse().unwrap(),
        );
        logout(State(state.clone()), headers).await;

        // Session must be gone after logout
        assert!(crate::db::sessions::find_for_user(&state.pool, &token).await.unwrap().is_none());
    }

    // --- register ---

    #[tokio::test]
    async fn test_register_bootstrap_first_user_becomes_admin() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // registration_open is 'false' by default — bootstrap must bypass it

        let resp = register(
            State(state),
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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
            Extension(crate::api::ClientIp(None)),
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

    // --- input validation ---

    #[tokio::test]
    async fn test_register_username_too_short() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let err = register(
            State(state),
            Extension(crate::api::ClientIp(None)),
            Json(RegisterRequest {
                username:         "ab".to_string(),
                password:         "password12345".to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_register_username_too_long() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let err = register(
            State(state),
            Extension(crate::api::ClientIp(None)),
            Json(RegisterRequest {
                username:         "a".repeat(65),
                password:         "password12345".to_string(),
                invitation_token: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_register_username_invalid_chars() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // Unicode lookalike (Cyrillic 'а') must be rejected.
        for bad in &["us er", "us@er", "us/er", "аdmin", "us\0er"] {
            let err = register(
                State(state.clone()),
                Extension(crate::api::ClientIp(None)),
                Json(RegisterRequest {
                    username:         bad.to_string(),
                    password:         "password12345".to_string(),
                    invitation_token: None,
                }),
            )
            .await
            .unwrap_err();
            assert_eq!(err.0, StatusCode::BAD_REQUEST, "expected rejection of '{bad}'");
        }
    }

    #[tokio::test]
    async fn test_register_password_too_long() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // 73 chars — one over bcrypt's 72-byte truncation limit.
        let err = register(
            State(state),
            Extension(crate::api::ClientIp(None)),
            Json(RegisterRequest {
                username:         "newuser".to_string(),
                password:         "p".repeat(73),
                invitation_token: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    // --- lsp_ticket ---

    #[tokio::test]
    async fn test_lsp_ticket_issued_and_single_use() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = register_user(state.clone(), "tick-user", "password12345").await;

        let auth_user = AuthUser {
            id:       auth.user.id,
            username: auth.user.username.clone(),
            role:     auth.user.role.clone(),
        };

        // Issue a ticket
        let resp = lsp_ticket(State(state.clone()), Extension(auth_user)).await;
        let resp = resp.into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let ticket = json["ticket"].as_str().unwrap().to_string();
        assert!(!ticket.is_empty());

        // Ticket must be in the store
        let hash = sha256_hex(&ticket);
        assert!(state.lsp_tickets.lock().unwrap().contains_key(&hash));

        // Simulate ticket redemption (as lsp_ws_handler does it)
        let redeemed = {
            let mut tickets = state.lsp_tickets.lock().unwrap();
            let now = std::time::Instant::now();
            match tickets.get(&hash).copied() {
                Some(exp) if exp > now => { tickets.remove(&hash); true }
                _ => false,
            }
        };
        assert!(redeemed, "ticket must be redeemable");

        // After redemption the ticket must be gone (single-use)
        assert!(!state.lsp_tickets.lock().unwrap().contains_key(&hash));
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
