//! Portable auth types, helpers, and traits.
//!
//! This module contains everything that would move into a `sakka-auth`
//! crate if/when the auth surface is extracted. No axum or sqlx
//! dependencies — pure Rust types and functions.
//!
//! Consumers of auth types should import from here. The handler module
//! (`auth.rs`) re-exports everything for backward compatibility.

use std::sync::LazyLock;

// ── Types ───────────────────────────────────────────────────────────────────

/// Authenticated user identity injected by the auth middleware.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id:       i64,
    pub username: String,
    pub role:     String,
}

/// Successful authentication response (session token + user info).
#[derive(Debug, serde::Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user:  UserInfo,
}

/// Public-facing user info (subset of the full DB row).
#[derive(Debug, serde::Serialize)]
pub struct UserInfo {
    pub id:           i64,
    pub username:     String,
    pub role:         String,
    pub display_name: Option<String>,
}

/// 7-day session lifetime.
pub const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;

// ── Errors ──────────────────────────────────────────────────────────────────

/// Auth-specific error type, decoupled from any HTTP framework.
#[allow(dead_code)] // Variants used as more auth methods are added
///
/// Handlers map these to their framework's error type (e.g. ApiError)
/// via `From` or `.map_err()`. This keeps auth logic portable across
/// axum handlers, CLI tools, plugin sandboxes, and federation endpoints.
#[derive(Debug)]
pub enum AuthError {
    /// Credentials are invalid (wrong password, expired token, etc.)
    InvalidCredentials,
    /// The requested resource/action requires a higher role.
    InsufficientRole(&'static str),
    /// Input validation failed (bad username, weak password, etc.)
    Validation(String),
    /// Internal error (DB failure, hashing failure, etc.)
    Internal(String),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCredentials => write!(f, "invalid credentials"),
            Self::InsufficientRole(msg) => write!(f, "{msg}"),
            Self::Validation(msg) => write!(f, "{msg}"),
            Self::Internal(msg) => write!(f, "internal auth error: {msg}"),
        }
    }
}

impl std::error::Error for AuthError {}

// ── Permission checks ───────────────────────────────────────────────────────

pub fn require_admin(user: &AuthUser) -> Result<(), AuthError> {
    if user.role == "admin" {
        Ok(())
    } else {
        Err(AuthError::InsufficientRole("requires admin role"))
    }
}

pub fn require_editor_or_admin(user: &AuthUser) -> Result<(), AuthError> {
    if user.role == "admin" || user.role == "editor" {
        Ok(())
    } else {
        Err(AuthError::InsufficientRole("requires editor or admin role"))
    }
}

pub fn require_owner_or_editor(
    user: &AuthUser,
    author_id: Option<i64>,
) -> Result<(), AuthError> {
    if user.role == "admin" || user.role == "editor" {
        return Ok(());
    }
    if user.role == "author" && author_id == Some(user.id) {
        return Ok(());
    }
    Err(AuthError::InsufficientRole(
        "requires editor/admin role or ownership",
    ))
}

// ── Validation ──────────────────────────────────────────────────────────────

/// Validate a username: 3–64 ASCII alphanumeric chars, underscores, or hyphens.
pub fn validate_username(username: &str) -> Result<(), AuthError> {
    let len = username.len();
    if len < 3 {
        return Err(AuthError::Validation("username must be at least 3 characters".into()));
    }
    if len > 64 {
        return Err(AuthError::Validation("username must be at most 64 characters".into()));
    }
    if !username.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return Err(AuthError::Validation(
            "username may only contain letters, digits, underscores, and hyphens".into(),
        ));
    }
    Ok(())
}

/// Validate a password length (8–256 chars).
pub fn validate_password(password: &str) -> Result<(), AuthError> {
    if password.len() < 8 {
        return Err(AuthError::Validation("password must be at least 8 characters".into()));
    }
    if password.len() > 256 {
        return Err(AuthError::Validation(
            "password must be at most 256 characters".into(),
        ));
    }
    Ok(())
}

// ── Token helpers ───────────────────────────────────────────────────────────

/// Generate a cryptographically random 48-character alphanumeric token.
pub fn generate_token() -> String {
    use rand::RngExt;
    rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

/// SHA-256 hex digest of an input string.
pub fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Pre-computed argon2id dummy hash for timing-safe login.
///
/// When a login attempt targets a non-existent user, this hash is verified
/// instead — ensuring the response time is indistinguishable from a real
/// (but wrong) password attempt, preventing user enumeration.
pub static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    hash_password("__sakka_dummy_timing_password__")
        .expect("argon2 failed to compute dummy hash")
});

// ── Password hashing (argon2id) ─────────────────────────────────────────

/// Hash a password with argon2id using OWASP-recommended parameters
/// (19 MiB memory, 2 iterations, 1 thread).
///
/// New registrations and password resets use this. Existing bcrypt hashes
/// are transparently rehashed on the next successful login.
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    use argon2::{Argon2, PasswordHasher, password_hash::SaltString};

    let salt = SaltString::generate(&mut argon2::password_hash::rand_core::OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AuthError::Internal(format!("argon2 hash failed: {e}")))
}

/// Verify a password against either an argon2id or bcrypt hash.
///
/// Hash format is detected by prefix: `$argon2` → argon2, `$2` → bcrypt.
/// Unknown formats (including the `"*"` dummy for OIDC-only accounts)
/// always return false.
pub fn verify_password(password: &str, hash: &str) -> bool {
    if hash.starts_with("$argon2") {
        use argon2::{Argon2, PasswordHash, PasswordVerifier};
        let Ok(parsed) = PasswordHash::new(hash) else { return false };
        Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok()
    } else if hash.starts_with("$2") {
        bcrypt::verify(password, hash).unwrap_or(false)
    } else {
        false
    }
}

/// True if the hash uses legacy bcrypt and should be rehashed to argon2id
/// on the next successful login.
pub fn needs_rehash(hash: &str) -> bool {
    hash.starts_with("$2")
}

// ── Identity resolution trait ───────────────────────────────────────────────

/// Maps external identity credentials to local user IDs.
///
/// Every auth method that resolves an external identity to a local user
/// follows this pattern: OIDC (provider + subject), EU eID (issuer +
/// personal ID), ActivityPub (actor URI), SSI (DID). Implementing this
/// trait lets new auth methods plug in without touching handler code.
pub trait IdentityResolver: Send + Sync {
    /// Find the local user_id for an external identity.
    /// Returns `None` if no account is linked.
    async fn resolve(&self, provider: &str, subject: &str) -> Result<Option<i64>, AuthError>;

    /// Link an external identity to an existing local user.
    async fn link(&self, provider: &str, subject: &str, user_id: i64) -> Result<(), AuthError>;

    /// Unlink an external identity from a user (cleanup on user deletion, etc.)
    async fn unlink(&self, provider: &str, user_id: i64) -> Result<(), AuthError>;
}

/// OIDC implementation of `IdentityResolver` — delegates to `sakka_db::oidc`.
///
/// This is the reference implementation. EU eID, ActivityPub actor
/// resolution, and SSI will follow the same pattern with different
/// backing stores.
pub struct OidcIdentityResolver {
    pool: sqlx::SqlitePool,
}

impl OidcIdentityResolver {
    pub fn new(pool: sqlx::SqlitePool) -> Self {
        Self { pool }
    }
}

impl IdentityResolver for OidcIdentityResolver {
    async fn resolve(&self, provider: &str, subject: &str) -> Result<Option<i64>, AuthError> {
        sakka_db::oidc::find_by_subject(&self.pool, provider, subject)
            .await
            .map_err(|e| AuthError::Internal(e.to_string()))
    }

    async fn link(&self, provider: &str, subject: &str, user_id: i64) -> Result<(), AuthError> {
        sakka_db::oidc::link(&self.pool, user_id, provider, subject)
            .await
            .map_err(|e| AuthError::Internal(e.to_string()))
    }

    async fn unlink(&self, provider: &str, user_id: i64) -> Result<(), AuthError> {
        sakka_db::oidc::unlink(&self.pool, user_id, provider)
            .await
            .map(|_| ())
            .map_err(|e| AuthError::Internal(e.to_string()))
    }
}

// ── Session creation ────────────────────────────────────────────────────────

/// Build an `AuthResponse` from a DB user row. This is the shared tail
/// of every auth flow (password login, TOTP verify, passkey auth, OIDC
/// callback). The caller is responsible for creating the DB session
/// beforehand — this function only formats the response.
pub fn build_auth_response(token: String, user: &sakka_db::users::UserRow) -> AuthResponse {
    AuthResponse {
        token,
        user: UserInfo {
            id:           user.id,
            username:     user.username.clone(),
            role:         user.role.clone(),
            display_name: user.display_name.clone(),
        },
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn user(role: &str) -> AuthUser {
        AuthUser { id: 1, username: "test".into(), role: role.into() }
    }

    #[test]
    fn require_admin_accepts_admin() {
        assert!(require_admin(&user("admin")).is_ok());
    }

    #[test]
    fn require_admin_rejects_non_admin() {
        for role in &["editor", "author", "viewer"] {
            assert!(require_admin(&user(role)).is_err(), "should reject {role}");
        }
    }

    #[test]
    fn require_editor_or_admin_accepts_both() {
        assert!(require_editor_or_admin(&user("admin")).is_ok());
        assert!(require_editor_or_admin(&user("editor")).is_ok());
    }

    #[test]
    fn require_editor_or_admin_rejects_others() {
        assert!(require_editor_or_admin(&user("author")).is_err());
        assert!(require_editor_or_admin(&user("viewer")).is_err());
    }

    #[test]
    fn require_owner_or_editor_admin_always() {
        assert!(require_owner_or_editor(&user("admin"), None).is_ok());
        assert!(require_owner_or_editor(&user("admin"), Some(999)).is_ok());
    }

    #[test]
    fn require_owner_or_editor_author_own_post() {
        let u = AuthUser { id: 42, username: "a".into(), role: "author".into() };
        assert!(require_owner_or_editor(&u, Some(42)).is_ok());
    }

    #[test]
    fn require_owner_or_editor_author_other_post() {
        let u = AuthUser { id: 42, username: "a".into(), role: "author".into() };
        assert!(require_owner_or_editor(&u, Some(99)).is_err());
    }

    #[test]
    fn validate_username_valid() {
        assert!(validate_username("alice").is_ok());
        assert!(validate_username("bob-123").is_ok());
        assert!(validate_username("a_b").is_ok());
    }

    #[test]
    fn validate_username_too_short() {
        assert!(validate_username("ab").is_err());
    }

    #[test]
    fn validate_username_invalid_chars() {
        assert!(validate_username("hello world").is_err());
        assert!(validate_username("user@host").is_err());
    }

    #[test]
    fn validate_password_valid() {
        assert!(validate_password("12345678").is_ok());
    }

    #[test]
    fn validate_password_too_short() {
        assert!(validate_password("1234567").is_err());
    }

    #[test]
    fn validate_password_too_long() {
        assert!(validate_password(&"a".repeat(257)).is_err());
    }

    #[test]
    fn validate_password_former_bcrypt_limit_ok() {
        // 73 chars was the old bcrypt limit — should pass now with argon2
        assert!(validate_password(&"a".repeat(73)).is_ok());
    }

    #[test]
    fn hash_password_produces_argon2id() {
        let hash = hash_password("testpassword").unwrap();
        assert!(hash.starts_with("$argon2id$"), "should produce argon2id hash, got: {hash}");
    }

    #[test]
    fn verify_password_argon2() {
        let hash = hash_password("correcthorse").unwrap();
        assert!(verify_password("correcthorse", &hash));
        assert!(!verify_password("wrongpassword", &hash));
    }

    #[test]
    fn verify_password_bcrypt_legacy() {
        let hash = bcrypt::hash("oldpassword", 4).unwrap();
        assert!(verify_password("oldpassword", &hash));
        assert!(!verify_password("wrongpassword", &hash));
    }

    #[test]
    fn verify_password_unknown_format_fails() {
        assert!(!verify_password("anything", "*"));
        assert!(!verify_password("anything", "not-a-hash"));
        assert!(!verify_password("anything", ""));
    }

    #[test]
    fn needs_rehash_bcrypt() {
        let hash = bcrypt::hash("password", 4).unwrap();
        assert!(needs_rehash(&hash), "bcrypt hash should need rehash");
    }

    #[test]
    fn needs_rehash_argon2_no() {
        let hash = hash_password("password").unwrap();
        assert!(!needs_rehash(&hash), "argon2 hash should not need rehash");
    }

    #[test]
    fn dummy_hash_is_argon2() {
        assert!(DUMMY_HASH.starts_with("$argon2id$"), "DUMMY_HASH should be argon2id");
    }

    #[test]
    fn generate_token_length() {
        assert_eq!(generate_token().len(), 48);
    }

    #[test]
    fn sha256_hex_deterministic() {
        assert_eq!(sha256_hex("hello"), sha256_hex("hello"));
        assert_ne!(sha256_hex("hello"), sha256_hex("world"));
    }
}
