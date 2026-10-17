//! Portable auth types, helpers, and traits.
//!
//! This crate contains framework-agnostic auth primitives: types,
//! validation, password hashing (argon2id), token generation, and the
//! `IdentityResolver` trait. No axum, sqlx, or database dependencies.
//!
//! Consumers: the main Sakka binary, the convert server sidecar,
//! the plugin runtime, and (eventually) federation endpoints.

pub mod bitfield;
pub mod mac;
pub mod media_cap;
pub mod share_token;

use std::sync::LazyLock;

// ── Types ───────────────────────────────────────────────────────────────────

/// Authenticated user identity injected by the auth middleware.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub role: String,
}

/// Successful authentication response (session token + user info).
#[derive(Debug, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserInfo,
}

/// The MFA-challenge shape an interactive login issues instead of a session
/// when TOTP is enrolled and required: the caller must redeem `mfa_token`
/// via `POST /auth/totp/verify` before a session is created. `needs_totp` is
/// always `true` on the wire (its presence, not its value, is what a caller
/// branches on) — modeled as `bool` rather than a literal-true type since no
/// schemars/TypeBox construct in this codebase's generator pipeline
/// expresses a single-value boolean constant.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct MfaRequiredResponse {
    pub needs_totp: bool,
    pub mfa_token: String,
}

/// The response shape of every interactive login entry point (password
/// login, passkey authentication): either a full session (`AuthResponse`)
/// or an MFA challenge (`MfaRequiredResponse`) when TOTP is enrolled and the
/// MAC policy requires it. `#[serde(untagged)]` matches the handlers' actual
/// wire behavior exactly — there is no discriminant field on the wire, only
/// the two disjoint field sets (`token`+`user` vs. `needs_totp`+`mfa_token`).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum LoginResult {
    Success(AuthResponse),
    MfaRequired(MfaRequiredResponse),
}

/// Public-facing user info (subset of the full DB row).
#[derive(Debug, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct UserInfo {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub display_name: Option<String>,
    /// Persona-bundle the user lands in after login.
    /// `None` when the user has no admin access (viewer role).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_bundle: Option<String>,
    /// Opt-in to surface the user's name in public contributor stacks.
    /// Defaults to `false` (privacy-by-default). Toggled via
    /// `PATCH /api/profile`. `#[serde(default)]` ensures backwards
    /// compatibility with older clients/serialized payloads.
    #[serde(default)]
    pub public_contributions: bool,
}

/// Map a user role to their default persona bundle.
///
/// System tier is binary: `admin` → admin bundle, `user` → editor bundle
/// (users can be invited to spaces with author/editor per-space roles).
/// Legacy 5-tier role strings are treated conservatively: `user` covers them.
pub fn default_bundle_for_role(role: &str) -> Option<String> {
    match role {
        "admin" => Some("admin".to_string()),
        "user" => Some("editor".to_string()),
        // Legacy role strings from pre-migration data — map conservatively.
        "editor" | "author" | "moderator" => Some("editor".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod default_bundle_tests {
    use super::default_bundle_for_role;

    #[test]
    fn admin_role_maps_to_admin_bundle() {
        assert_eq!(default_bundle_for_role("admin"), Some("admin".into()));
    }

    #[test]
    fn user_role_maps_to_editor_bundle() {
        assert_eq!(default_bundle_for_role("user"), Some("editor".into()));
    }

    // Legacy role strings from pre-migration data handled conservatively.
    #[test]
    fn legacy_editor_maps_to_editor_bundle() {
        assert_eq!(default_bundle_for_role("editor"), Some("editor".into()));
    }

    #[test]
    fn legacy_author_maps_to_editor_bundle() {
        assert_eq!(default_bundle_for_role("author"), Some("editor".into()));
    }

    #[test]
    fn legacy_moderator_maps_to_editor_bundle() {
        assert_eq!(default_bundle_for_role("moderator"), Some("editor".into()));
    }

    #[test]
    fn legacy_viewer_has_no_bundle() {
        // viewer was the bottom tier — no bundle, no content access.
        assert_eq!(default_bundle_for_role("viewer"), None);
    }

    #[test]
    fn unknown_role_has_no_bundle() {
        assert_eq!(default_bundle_for_role("alien"), None);
    }
}

/// 7-day session lifetime.
pub const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;

// ── Errors ──────────────────────────────────────────────────────────────────

/// Auth-specific error type, decoupled from any HTTP framework.
///
/// Handlers map these to their framework's error type (e.g. ApiError)
/// via `From` or `.map_err()`. This keeps auth logic portable across
/// axum handlers, CLI tools, plugin sandboxes, and federation endpoints.
#[allow(dead_code)] // Variants used as more auth methods are added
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

/// Require at least `user` role — rejects only completely unrecognised roles.
///
/// After the 5-tier → 2-tier migration, all authenticated users hold either
/// `admin` or `user`. Both are allowed to create content (write access is
/// further gated by per-space roles via `require_space_write`). This function
/// acts as a lightweight authenticated-user guard at the system tier.
pub fn require_content_creator(user: &AuthUser) -> Result<(), AuthError> {
    match user.role.as_str() {
        "admin" | "user" => Ok(()),
        _ => Err(AuthError::InsufficientRole(
            "requires authenticated user role",
        )),
    }
}

/// Require ownership of the resource OR system-admin role.
///
/// Deliberately owner-only below the system tier: a per-space `editor` role
/// does NOT satisfy this guard. Mutating someone else's resource on the
/// routes gated here requires being its owner or a system admin — per-space
/// roles govern the separate `require_space_write` check, not this one.
/// (`editor` stopped being a system role in the 5-tier → 2-tier migration.)
pub fn require_owner_or_admin(user: &AuthUser, author_id: Option<i64>) -> Result<(), AuthError> {
    if user.role == "admin" {
        return Ok(());
    }
    if author_id == Some(user.id) {
        return Ok(());
    }
    Err(AuthError::InsufficientRole(
        "requires admin role or ownership",
    ))
}

// ── Validation ──────────────────────────────────────────────────────────────

/// Validate a username: 3–64 ASCII alphanumeric chars, underscores, or hyphens.
pub fn validate_username(username: &str) -> Result<(), AuthError> {
    let len = username.len();
    if len < 3 {
        return Err(AuthError::Validation(
            "username must be at least 3 characters".into(),
        ));
    }
    if len > 64 {
        return Err(AuthError::Validation(
            "username must be at most 64 characters".into(),
        ));
    }
    if !username
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(AuthError::Validation(
            "username may only contain letters, digits, underscores, and hyphens".into(),
        ));
    }
    Ok(())
}

/// Validate a password length (8–256 chars).
pub fn validate_password(password: &str) -> Result<(), AuthError> {
    if password.len() < 8 {
        return Err(AuthError::Validation(
            "password must be at least 8 characters".into(),
        ));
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

// ── Password hashing (argon2id) ─────────────────────────────────────────────

/// Pre-computed argon2id dummy hash for timing-safe login.
///
/// When a login attempt targets a non-existent user, this hash is verified
/// instead — ensuring the response time is indistinguishable from a real
/// (but wrong) password attempt, preventing user enumeration.
pub static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    hash_password("__sakka_dummy_timing_password__").expect("argon2 failed to compute dummy hash")
});

/// Hash a password with argon2id using OWASP-recommended parameters
/// (19 MiB memory, 2 iterations, 1 thread).
///
/// All password storage uses this — argon2id is the only accepted scheme.
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    use argon2::{Argon2, PasswordHasher, password_hash::SaltString};

    let salt = SaltString::generate(&mut argon2::password_hash::rand_core::OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AuthError::Internal(format!("argon2 hash failed: {e}")))
}

/// Verify a password against an argon2id hash.
///
/// argon2id (`$argon2…`) is the only accepted scheme. Every other format —
/// a legacy bcrypt hash (`$2…`), the `"*"` dummy for OIDC-only accounts, or
/// anything malformed — returns false.
pub fn verify_password(password: &str, hash: &str) -> bool {
    if hash.starts_with("$argon2") {
        use argon2::{Argon2, PasswordHash, PasswordVerifier};
        let Ok(parsed) = PasswordHash::new(hash) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    } else {
        false
    }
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
    fn resolve(
        &self,
        provider: &str,
        subject: &str,
    ) -> impl std::future::Future<Output = Result<Option<i64>, AuthError>> + Send;

    /// Link an external identity to an existing local user.
    fn link(
        &self,
        provider: &str,
        subject: &str,
        user_id: i64,
    ) -> impl std::future::Future<Output = Result<(), AuthError>> + Send;

    /// Unlink an external identity from a user (cleanup on user deletion, etc.)
    fn unlink(
        &self,
        provider: &str,
        user_id: i64,
    ) -> impl std::future::Future<Output = Result<(), AuthError>> + Send;
}

// ── Network zone classification ─────────────────────────────────────────

/// Network zone for MAC policy evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetworkZone {
    Local,
    Lan,
    Wan,
}

impl NetworkZone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Lan => "lan",
            Self::Wan => "wan",
        }
    }
}

impl std::fmt::Display for NetworkZone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Classify a client IP string into a network zone.
///
/// - `local`: 127.0.0.0/8, ::1
/// - `lan`: 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16, fe80::/10
/// - `wan`: everything else (including unparseable IPs)
pub fn classify_ip(ip: &str) -> NetworkZone {
    use std::net::IpAddr;

    let addr: IpAddr = match ip.parse() {
        Ok(a) => a,
        Err(_) => return NetworkZone::Wan,
    };

    match addr {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            if v4.is_loopback() {
                NetworkZone::Local
            } else if octets[0] == 10
                || (octets[0] == 172 && (16..=31).contains(&octets[1]))
                || (octets[0] == 192 && octets[1] == 168)
                || (octets[0] == 169 && octets[1] == 254)
            {
                NetworkZone::Lan
            } else {
                NetworkZone::Wan
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                NetworkZone::Local
            } else {
                let segments = v6.segments();
                if segments[0] & 0xffc0 == 0xfe80 {
                    NetworkZone::Lan
                } else {
                    NetworkZone::Wan
                }
            }
        }
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn user(role: &str) -> AuthUser {
        AuthUser {
            id: 1,
            username: "test".into(),
            role: role.into(),
        }
    }

    #[test]
    fn require_admin_accepts_admin() {
        assert!(require_admin(&user("admin")).is_ok());
    }

    #[test]
    fn require_admin_rejects_non_admin() {
        for role in &["user", "editor", "author", "viewer"] {
            assert!(require_admin(&user(role)).is_err(), "should reject {role}");
        }
    }

    #[test]
    fn require_owner_or_admin_admin_always() {
        assert!(require_owner_or_admin(&user("admin"), None).is_ok());
        assert!(require_owner_or_admin(&user("admin"), Some(999)).is_ok());
    }

    #[test]
    fn require_owner_or_admin_user_own_post() {
        let u = AuthUser {
            id: 42,
            username: "a".into(),
            role: "user".into(),
        };
        assert!(require_owner_or_admin(&u, Some(42)).is_ok());
    }

    #[test]
    fn require_owner_or_admin_user_other_post() {
        let u = AuthUser {
            id: 42,
            username: "a".into(),
            role: "user".into(),
        };
        assert!(require_owner_or_admin(&u, Some(99)).is_err());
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
        assert!(validate_password(&"a".repeat(73)).is_ok());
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

    #[test]
    fn hash_password_produces_argon2id() {
        let hash = hash_password("testpassword").unwrap();
        assert!(
            hash.starts_with("$argon2id$"),
            "should produce argon2id hash, got: {hash}"
        );
    }

    #[test]
    fn verify_password_argon2() {
        let hash = hash_password("correcthorse").unwrap();
        assert!(verify_password("correcthorse", &hash));
        assert!(!verify_password("wrongpassword", &hash));
    }

    #[test]
    fn verify_password_rejects_legacy_bcrypt() {
        // A real bcrypt hash of "oldpassword". It verified before the
        // argon2id-only migration; it must not verify now.
        let bcrypt_hash = "$2b$04$2BlNONa2yt2piX7z0c1UcOJDaKu6Nhj.iT994vF0Z9jn.lC3Qx7Am";
        assert!(
            !verify_password("oldpassword", bcrypt_hash),
            "legacy bcrypt hashes must no longer verify (argon2id-only)",
        );
    }

    #[test]
    fn verify_password_unknown_format_fails() {
        assert!(!verify_password("anything", "*"));
        assert!(!verify_password("anything", "not-a-hash"));
        assert!(!verify_password("anything", ""));
    }

    #[test]
    fn dummy_hash_is_argon2() {
        assert!(
            DUMMY_HASH.starts_with("$argon2id$"),
            "DUMMY_HASH should be argon2id"
        );
    }

    #[test]
    fn classify_localhost_v4() {
        assert_eq!(classify_ip("127.0.0.1"), NetworkZone::Local);
    }

    #[test]
    fn classify_localhost_v6() {
        assert_eq!(classify_ip("::1"), NetworkZone::Local);
    }

    #[test]
    fn classify_lan_10() {
        assert_eq!(classify_ip("10.0.0.5"), NetworkZone::Lan);
    }

    #[test]
    fn classify_lan_172() {
        assert_eq!(classify_ip("172.16.0.1"), NetworkZone::Lan);
        assert_eq!(classify_ip("172.31.255.255"), NetworkZone::Lan);
    }

    #[test]
    fn classify_lan_192() {
        assert_eq!(classify_ip("192.168.1.100"), NetworkZone::Lan);
    }

    #[test]
    fn classify_lan_link_local() {
        assert_eq!(classify_ip("169.254.1.1"), NetworkZone::Lan);
        assert_eq!(classify_ip("fe80::1"), NetworkZone::Lan);
    }

    #[test]
    fn classify_wan() {
        assert_eq!(classify_ip("8.8.8.8"), NetworkZone::Wan);
        assert_eq!(classify_ip("2001:db8::1"), NetworkZone::Wan);
    }

    #[test]
    fn classify_172_outside_lan_range() {
        assert_eq!(classify_ip("172.32.0.1"), NetworkZone::Wan);
    }

    #[test]
    fn classify_invalid_defaults_wan() {
        assert_eq!(classify_ip("not-an-ip"), NetworkZone::Wan);
    }
}
