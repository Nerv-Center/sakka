//! Stores hashed session tokens and checks their authoritative expiry times.

use super::Pool;
use anyhow::Result;
use sakka_auth::{
    NetworkZone,
    mac::{MacDecision, MfaRequirement},
    sha256_hex,
};

/// Create a session for `user_id` that expires in `ttl_secs` seconds.
/// Only the sha256 hash of `token` is stored — never the raw token.
pub async fn create(pool: &Pool, token: &str, user_id: i64, ttl_secs: i64) -> Result<()> {
    let hash = sha256_hex(token);
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + ttl_secs;

    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id) VALUES ($1, $2, $3, $4)",
    ))
    .bind(&hash)
    .bind(now)
    .bind(expires_at)
    .bind(user_id)
    .execute(pool)
    .await?;

    Ok(())
}

/// Issue a session only while the verified credential and evaluated role remain current.
/// The user-row lock serializes admission with password replacement and session
/// revocation on both databases, including PostgreSQL's snapshot visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordSessionOutcome {
    Created,
    CredentialsChanged,
    ZoneDenied,
    MfaRequired,
}

/// Proof already checked by the calling authentication flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordSessionProof {
    PasswordOnly,
    /// The first-admin bootstrap's one-time server setup token was verified.
    BootstrapSetupToken,
}

pub async fn create_if_credentials_current(
    pool: &Pool,
    token: &str,
    user_id: i64,
    password_hash: &str,
    role: &str,
    zone: NetworkZone,
    proof: PasswordSessionProof,
    ttl_secs: i64,
) -> Result<PasswordSessionOutcome> {
    let mut tx = pool.begin().await?;
    let matched = sqlx::query(crate::sq(
        "UPDATE users SET id=id WHERE id=$1 AND password_hash=$2 AND role=$3",
    ))
    .bind(user_id)
    .bind(password_hash)
    .bind(role)
    .execute(&mut *tx)
    .await?;
    if matched.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(PasswordSessionOutcome::CredentialsChanged);
    }
    anyhow::ensure!(
        crate::users::registration_policy_row_in(&mut tx)
            .await?
            .is_some(),
        "missing registration policy lock row"
    );
    let config = crate::mac::load_config_in(&mut tx).await?;
    let configured = config.evaluate(user_id, role, zone);
    let setup_satisfies_floor = proof == PasswordSessionProof::BootstrapSetupToken
        && role == "admin"
        && zone != NetworkZone::Local
        && matches!(
            &configured,
            MacDecision::Allow(MfaRequirement::Optional | MfaRequirement::Exempt)
        );
    let decision = sakka_auth::mac::enforce_admin_nonlocal_mfa(configured, role, zone);
    match decision {
        MacDecision::Deny => return Ok(PasswordSessionOutcome::ZoneDenied),
        MacDecision::Allow(MfaRequirement::Required) if !setup_satisfies_floor => {
            return Ok(PasswordSessionOutcome::MfaRequired);
        }
        MacDecision::Allow(_) => {}
    }
    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id) VALUES ($1,$2,$3,$4)",
    ))
    .bind(sha256_hex(token))
    .bind(now)
    .bind(now + ttl_secs)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(PasswordSessionOutcome::Created)
}

/// Outcome of a TOTP-authenticated session attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotpSessionOutcome {
    /// The code was claimed and the session committed together.
    Created,
    /// This account already redeemed the code while it was valid.
    Replay,
    /// The verified credential, role, or enrolled secret changed in flight.
    CredentialsChanged,
}

/// Claim a validated TOTP code and create its session in one shared transaction.
/// The user-row write lock serializes password changes; the TOTP-row lock also
/// prevents an enrolment change between verification and session creation.
pub async fn create_with_totp_if_current(
    pool: &Pool,
    token: &str,
    user_id: i64,
    password_hash: &str,
    role: &str,
    secret: &str,
    code: &str,
    ttl_secs: i64,
) -> Result<TotpSessionOutcome> {
    let mut tx = pool.begin().await?;
    let matched = sqlx::query(crate::sq(
        "UPDATE users SET id=id WHERE id=$1 AND password_hash=$2 AND role=$3",
    ))
    .bind(user_id)
    .bind(password_hash)
    .bind(role)
    .execute(&mut *tx)
    .await?;
    if matched.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(TotpSessionOutcome::CredentialsChanged);
    }

    #[cfg(feature = "postgres")]
    let secret_sql = crate::sq("SELECT secret FROM user_totp WHERE user_id=$1 FOR UPDATE");
    #[cfg(feature = "sqlite")]
    let secret_sql = crate::sq("SELECT secret FROM user_totp WHERE user_id=$1");
    let current_secret: Option<String> = sqlx::query_scalar(secret_sql)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
    if current_secret.as_deref() != Some(secret) {
        tx.rollback().await?;
        return Ok(TotpSessionOutcome::CredentialsChanged);
    }

    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq("DELETE FROM totp_code_claims WHERE used_at < $1"))
        .bind(now - 180)
        .execute(&mut *tx)
        .await?;
    // The enrolled secret supplies entropy to this digest; a six-digit code
    // alone is enumerable and must not be stored or hashed without the secret.
    let code_hash = sha256_hex(&format!("totp-code-v1:{}:{secret}:{code}", secret.len()));
    let claim = sqlx::query(crate::sq(
        "INSERT INTO totp_code_claims (user_id, code_hash, used_at)
         VALUES ($1, $2, $3) ON CONFLICT(user_id, code_hash) DO NOTHING",
    ))
    .bind(user_id)
    .bind(code_hash)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if claim.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(TotpSessionOutcome::Replay);
    }

    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id) VALUES ($1,$2,$3,$4)",
    ))
    .bind(sha256_hex(token))
    .bind(now)
    .bind(now + ttl_secs)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(TotpSessionOutcome::Created)
}

/// Return the user_id for a valid, non-expired, user-bound session.
/// Returns None if the token is invalid, expired, or not tied to a user.
pub async fn find_for_user(pool: &Pool, token: &str) -> Result<Option<i64>> {
    Ok(find_active_for_user(pool, token)
        .await?
        .map(|session| session.user_id))
}

/// A valid user-bound session and its database expiration time.
#[derive(Debug, PartialEq, Eq)]
pub struct ActiveSession {
    /// The authenticated user's ID.
    pub user_id: i64,
    /// Expiration as a Unix timestamp in seconds.
    pub expires_at: i64,
}

/// Return identity and expiry together so caches cannot extend session lifetime.
pub async fn find_active_for_user(pool: &Pool, token: &str) -> Result<Option<ActiveSession>> {
    let hash = sha256_hex(token);
    let now = chrono::Utc::now().timestamp();

    let row: Option<(i64, i64)> = sqlx::query_as(crate::sq(
        "SELECT user_id, expires_at FROM sessions
         WHERE token = $1 AND expires_at > $2 AND user_id IS NOT NULL",
    ))
    .bind(&hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|(user_id, expires_at)| ActiveSession {
        user_id,
        expires_at,
    }))
}

/// Delete a specific session by raw token (for logout).
pub async fn delete(pool: &Pool, token: &str) -> Result<()> {
    let hash = sha256_hex(token);
    sqlx::query(crate::sq("DELETE FROM sessions WHERE token = $1"))
        .bind(&hash)
        .execute(pool)
        .await?;
    Ok(())
}

/// Delete ALL sessions for a specific user (password change, account lockout).
pub async fn delete_for_user(pool: &Pool, user_id: i64) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM sessions WHERE user_id = $1"))
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_expired(pool: &Pool) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(crate::sq("DELETE FROM sessions WHERE expires_at <= $1"))
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn make_user(pool: &Pool) -> i64 {
        crate::users::create(pool, "testuser", "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn password_session_rechecks_current_network_deny() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        crate::settings::set(
            &pool,
            crate::settings::MAC_CONFIG,
            r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
        )
        .await
        .unwrap();
        let outcome = create_if_credentials_current(
            &pool,
            "denied-password-session",
            uid,
            "$2b$hash",
            "user",
            NetworkZone::Wan,
            PasswordSessionProof::PasswordOnly,
            3600,
        )
        .await
        .unwrap();
        assert_eq!(outcome, PasswordSessionOutcome::ZoneDenied);
        assert!(
            find_for_user(&pool, "denied-password-session")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn password_session_uses_current_user_override_and_mfa_rule() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        let mut policy = serde_json::json!({
            "roles": {"user": {"wan": {"allowed": false}}},
            "users": {}
        });
        policy["users"][uid.to_string()] = serde_json::json!({
            "wan": {"allowed": true, "mfa": "required"}
        });
        crate::settings::set(&pool, crate::settings::MAC_CONFIG, &policy.to_string())
            .await
            .unwrap();
        assert_eq!(
            create_if_credentials_current(
                &pool,
                "mfa-password-session",
                uid,
                "$2b$hash",
                "user",
                NetworkZone::Wan,
                PasswordSessionProof::PasswordOnly,
                3600,
            )
            .await
            .unwrap(),
            PasswordSessionOutcome::MfaRequired
        );
        policy["users"][uid.to_string()]["wan"]["mfa"] = serde_json::json!("optional");
        crate::settings::set(&pool, crate::settings::MAC_CONFIG, &policy.to_string())
            .await
            .unwrap();
        assert_eq!(
            create_if_credentials_current(
                &pool,
                "allowed-override-session",
                uid,
                "$2b$hash",
                "user",
                NetworkZone::Wan,
                PasswordSessionProof::PasswordOnly,
                3600,
            )
            .await
            .unwrap(),
            PasswordSessionOutcome::Created
        );
        assert!(
            find_for_user(&pool, "mfa-password-session")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            find_for_user(&pool, "allowed-override-session")
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn password_session_fails_closed_on_unreadable_policy_and_changed_credentials() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "true")
            .await
            .unwrap();
        crate::settings::set(&pool, crate::settings::MAC_CONFIG, "{")
            .await
            .unwrap();
        assert!(
            create_if_credentials_current(
                &pool,
                "malformed-password-session",
                uid,
                "$2b$hash",
                "user",
                NetworkZone::Wan,
                PasswordSessionProof::PasswordOnly,
                3600,
            )
            .await
            .is_err()
        );
        crate::settings::delete(&pool, crate::settings::MAC_CONFIG)
            .await
            .unwrap();
        assert_eq!(
            create_if_credentials_current(
                &pool,
                "changed-password-session",
                uid,
                "old-hash",
                "user",
                NetworkZone::Local,
                PasswordSessionProof::PasswordOnly,
                3600,
            )
            .await
            .unwrap(),
            PasswordSessionOutcome::CredentialsChanged
        );
        assert!(
            find_for_user(&pool, "malformed-password-session")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            find_for_user(&pool, "changed-password-session")
                .await
                .unwrap()
                .is_none()
        );
        crate::settings::delete(&pool, crate::settings::REGISTRATION_OPEN)
            .await
            .unwrap();
        assert!(
            create_if_credentials_current(
                &pool,
                "missing-lock-row-session",
                uid,
                "$2b$hash",
                "user",
                NetworkZone::Local,
                PasswordSessionProof::PasswordOnly,
                3600,
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn verified_setup_token_preserves_remote_bootstrap_but_not_network_deny() {
        let pool = test_database().await;
        let uid = crate::users::create(
            &pool,
            "bootstrap-admin",
            "$2b$hash",
            crate::users::Role::Admin,
        )
        .await
        .unwrap();
        crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "false")
            .await
            .unwrap();
        assert_eq!(
            create_if_credentials_current(
                &pool,
                "admin-password-only",
                uid,
                "$2b$hash",
                "admin",
                NetworkZone::Wan,
                PasswordSessionProof::PasswordOnly,
                3600,
            )
            .await
            .unwrap(),
            PasswordSessionOutcome::MfaRequired
        );
        assert_eq!(
            create_if_credentials_current(
                &pool,
                "admin-setup-token",
                uid,
                "$2b$hash",
                "admin",
                NetworkZone::Wan,
                PasswordSessionProof::BootstrapSetupToken,
                3600,
            )
            .await
            .unwrap(),
            PasswordSessionOutcome::Created
        );
        crate::settings::set(
            &pool,
            crate::settings::MAC_CONFIG,
            r#"{"roles":{"admin":{"wan":{"mfa":"required"}}}}"#,
        )
        .await
        .unwrap();
        assert_eq!(
            create_if_credentials_current(
                &pool,
                "admin-explicit-mfa",
                uid,
                "$2b$hash",
                "admin",
                NetworkZone::Wan,
                PasswordSessionProof::BootstrapSetupToken,
                3600,
            )
            .await
            .unwrap(),
            PasswordSessionOutcome::MfaRequired,
            "a setup token must not override an explicit MFA policy"
        );
        crate::settings::set(
            &pool,
            crate::settings::MAC_CONFIG,
            r#"{"roles":{"admin":{"wan":{"allowed":false}}}}"#,
        )
        .await
        .unwrap();
        assert_eq!(
            create_if_credentials_current(
                &pool,
                "admin-setup-denied",
                uid,
                "$2b$hash",
                "admin",
                NetworkZone::Wan,
                PasswordSessionProof::BootstrapSetupToken,
                3600,
            )
            .await
            .unwrap(),
            PasswordSessionOutcome::ZoneDenied
        );
        assert!(
            find_for_user(&pool, "admin-setup-token")
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            find_for_user(&pool, "admin-setup-denied")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn one_totp_code_creates_only_one_session() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        crate::totp::set_secret(&pool, uid, "synthetic-secret")
            .await
            .unwrap();

        let first = create_with_totp_if_current(
            &pool,
            "totp-session-a",
            uid,
            "$2b$hash",
            "user",
            "synthetic-secret",
            "731284",
            3600,
        )
        .await
        .unwrap();
        let second = create_with_totp_if_current(
            &pool,
            "totp-session-b",
            uid,
            "$2b$hash",
            "user",
            "synthetic-secret",
            "731284",
            3600,
        )
        .await
        .unwrap();
        assert_eq!(first, TotpSessionOutcome::Created);
        assert_eq!(second, TotpSessionOutcome::Replay);
        assert!(
            find_for_user(&pool, "totp-session-a")
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            find_for_user(&pool, "totp-session-b")
                .await
                .unwrap()
                .is_none()
        );
        let stored: String = sqlx::query_scalar(crate::sq(
            "SELECT code_hash FROM totp_code_claims WHERE user_id = $1",
        ))
        .bind(uid)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_ne!(stored, "731284", "raw TOTP codes must not be stored");
    }

    #[tokio::test]
    async fn changed_totp_secret_cannot_create_a_session() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        crate::totp::set_secret(&pool, uid, "replacement-secret")
            .await
            .unwrap();
        let outcome = create_with_totp_if_current(
            &pool,
            "stale-totp-session",
            uid,
            "$2b$hash",
            "user",
            "old-secret",
            "731284",
            3600,
        )
        .await
        .unwrap();
        assert_eq!(outcome, TotpSessionOutcome::CredentialsChanged);
        assert!(
            find_for_user(&pool, "stale-totp-session")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn failed_session_insert_rolls_back_totp_claim() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        crate::totp::set_secret(&pool, uid, "synthetic-secret")
            .await
            .unwrap();
        create(&pool, "occupied-token", uid, 3600).await.unwrap();
        let result = create_with_totp_if_current(
            &pool,
            "occupied-token",
            uid,
            "$2b$hash",
            "user",
            "synthetic-secret",
            "731284",
            3600,
        )
        .await;
        assert!(result.is_err());
        let outcome = create_with_totp_if_current(
            &pool,
            "fresh-token",
            uid,
            "$2b$hash",
            "user",
            "synthetic-secret",
            "731284",
            3600,
        )
        .await
        .unwrap();
        assert_eq!(outcome, TotpSessionOutcome::Created);
    }

    #[tokio::test]
    async fn concurrent_totp_claims_admit_exactly_one() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        crate::totp::set_secret(&pool, uid, "synthetic-secret")
            .await
            .unwrap();
        let (a, b) = tokio::join!(
            create_with_totp_if_current(
                &pool,
                "concurrent-a",
                uid,
                "$2b$hash",
                "user",
                "synthetic-secret",
                "731284",
                3600,
            ),
            create_with_totp_if_current(
                &pool,
                "concurrent-b",
                uid,
                "$2b$hash",
                "user",
                "synthetic-secret",
                "731284",
                3600,
            ),
        );
        let results = [a.unwrap(), b.unwrap()];
        assert!(results.contains(&TotpSessionOutcome::Created));
        assert!(results.contains(&TotpSessionOutcome::Replay));
    }

    #[tokio::test]
    async fn test_create_and_find() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "tok-abc", uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, "tok-abc").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_find_nonexistent() {
        let pool = test_database().await;
        assert!(find_for_user(&pool, "ghost-token").await.unwrap().is_none());
    }

    /// A session with a TTL of -1 second was expired at creation time.
    #[tokio::test]
    async fn test_expired_session_not_found() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "old-token", uid, -1).await.unwrap();
        assert!(
            find_for_user(&pool, "old-token").await.unwrap().is_none(),
            "expired token must not be accepted"
        );
    }

    /// delete_expired must remove only expired sessions, leaving valid ones intact.
    #[tokio::test]
    async fn test_delete_expired_removes_only_expired() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "valid-tok", uid, 3600).await.unwrap();
        create(&pool, "expired-tok", uid, -1).await.unwrap();

        delete_expired(&pool).await.unwrap();

        assert!(
            find_for_user(&pool, "valid-tok").await.unwrap().is_some(),
            "valid session must survive cleanup"
        );
        assert!(
            find_for_user(&pool, "expired-tok").await.unwrap().is_none(),
            "expired session must be removed"
        );
    }

    /// Multiple sessions must be independent — one does not leak into another.
    #[tokio::test]
    async fn test_multiple_sessions_are_independent() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "alice", uid, 3600).await.unwrap();
        create(&pool, "bob", uid, 3600).await.unwrap();

        assert!(find_for_user(&pool, "alice").await.unwrap().is_some());
        assert!(find_for_user(&pool, "bob").await.unwrap().is_some());
        assert!(find_for_user(&pool, "charlie").await.unwrap().is_none());
    }

    /// SQL metacharacters in the token value must be handled by sha256 hashing.
    #[tokio::test]
    async fn test_sql_injection_in_token() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        let injection = "'; DROP TABLE sessions; --";

        create(&pool, injection, uid, 3600).await.unwrap();

        // Table must still exist and the injected token must be a valid session.
        assert!(
            find_for_user(&pool, injection).await.unwrap().is_some(),
            "table must survive injection attempt"
        );
        // A legitimately different token must not match.
        assert!(find_for_user(&pool, "legit-token").await.unwrap().is_none());
    }

    /// Unicode in token values must round-trip correctly through sha256.
    #[tokio::test]
    async fn test_unicode_token() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        let token = "tok-🦀-日本語-العربية";
        create(&pool, token, uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, token).await.unwrap().is_some());
        assert!(
            find_for_user(&pool, "tok-🦀").await.unwrap().is_none(),
            "partial match must not succeed"
        );
    }

    /// find_for_user returns the user_id for a valid session.
    #[tokio::test]
    async fn test_find_for_user_returns_user_id() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "user-token", uid, 3600).await.unwrap();

        let found = find_for_user(&pool, "user-token").await.unwrap();
        assert_eq!(found, Some(uid));
    }

    /// find_for_user returns None for an expired session.
    #[tokio::test]
    async fn test_find_for_user_expired() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "expired", uid, -1).await.unwrap();
        assert!(find_for_user(&pool, "expired").await.unwrap().is_none());
    }

    /// find_for_user returns None for a nonexistent token.
    #[tokio::test]
    async fn test_find_for_user_nonexistent() {
        let pool = test_database().await;
        assert!(find_for_user(&pool, "ghost").await.unwrap().is_none());
    }

    /// delete removes the session; subsequent find returns None.
    #[tokio::test]
    async fn test_delete_removes_session() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "del-token", uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, "del-token").await.unwrap().is_some());

        delete(&pool, "del-token").await.unwrap();
        assert!(find_for_user(&pool, "del-token").await.unwrap().is_none());
    }

    /// delete on a nonexistent token must not error.
    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = test_database().await;
        delete(&pool, "ghost").await.unwrap();
    }

    /// Two tokens that look similar must map to different hashes.
    #[tokio::test]
    async fn test_distinct_tokens_are_independent() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "token-A", uid, 3600).await.unwrap();
        create(&pool, "token-B", uid, 3600).await.unwrap();

        assert!(find_for_user(&pool, "token-A").await.unwrap().is_some());
        assert!(find_for_user(&pool, "token-B").await.unwrap().is_some());
        // Neither "token-" nor "token" should match
        assert!(find_for_user(&pool, "token-").await.unwrap().is_none());
        assert!(find_for_user(&pool, "token").await.unwrap().is_none());
    }

    /// delete_for_user removes ALL sessions for that user.
    #[tokio::test]
    async fn test_delete_for_user_removes_all_sessions() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "sess-1", uid, 3600).await.unwrap();
        create(&pool, "sess-2", uid, 3600).await.unwrap();
        create(&pool, "sess-3", uid, 3600).await.unwrap();

        delete_for_user(&pool, uid).await.unwrap();

        assert!(find_for_user(&pool, "sess-1").await.unwrap().is_none());
        assert!(find_for_user(&pool, "sess-2").await.unwrap().is_none());
        assert!(find_for_user(&pool, "sess-3").await.unwrap().is_none());
    }

    /// Deleting a user must cascade-delete their sessions (ON DELETE CASCADE).
    #[tokio::test]
    async fn test_cascade_delete_removes_sessions() {
        let pool = test_database().await;
        let uid = make_user(&pool).await;
        create(&pool, "cascade-tok", uid, 3600).await.unwrap();
        assert!(find_for_user(&pool, "cascade-tok").await.unwrap().is_some());

        // Delete the user
        crate::users::delete(&pool, uid).await.unwrap();

        // Session must be gone due to ON DELETE CASCADE
        assert!(
            find_for_user(&pool, "cascade-tok").await.unwrap().is_none(),
            "session must be cascade-deleted when user is removed"
        );
    }

    /// PRAGMA foreign_keys must be ON — inserting a session with a
    /// nonexistent user_id must fail with an FK violation.
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_foreign_key_enforcement() {
        let pool = test_database().await;

        // Verify FK pragma is active
        let fk_on: (i64,) = sqlx::query_as("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(fk_on.0, 1, "PRAGMA foreign_keys must be ON");

        // Insert a session referencing a nonexistent user
        let result = create(&pool, "fk-test-token", 99999, 3600).await;
        assert!(
            result.is_err(),
            "FK violation must prevent inserting session for nonexistent user"
        );
    }
}
