//! Stores hashed session tokens and checks their authoritative expiry times.

use super::Pool;
use anyhow::Result;
use sakka_auth::{
    NetworkZone,
    mac::{MacDecision, MfaRequirement},
    sha256_hex,
};

mod passkey;
pub use passkey::{PasskeySessionOutcome, create_if_passkey_current};

/// Create a session for `user_id` that expires in `ttl_secs` seconds.
/// Only the sha256 hash of `token` is stored — never the raw token.
pub async fn create(pool: &Pool, token: &str, user_id: i64, ttl_secs: i64) -> Result<()> {
    let hash = sha256_hex(token);
    let now = sakka_content::dates::now_seconds();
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

/// Result of checking current account credentials and network policy at session creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialSessionOutcome {
    Created,
    CredentialsChanged,
    ZoneDenied,
    MfaRequired,
}

/// Proof already checked by the calling authentication flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSecondFactor {
    None,
    /// The first-admin bootstrap's one-time server setup token was verified.
    VerifiedSetupToken,
}

/// Issue a session only while the verified credential, role, and MAC rule remain current.
/// The user-row lock serializes admission with password replacement and session
/// revocation, then the shared policy-row lock orders it with MAC writes.
pub async fn create_if_credentials_current(
    pool: &Pool,
    token: &str,
    user_id: i64,
    password_hash: &str,
    role: &str,
    zone: NetworkZone,
    proof: SessionSecondFactor,
    ttl_secs: i64,
) -> Result<CredentialSessionOutcome> {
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
        return Ok(CredentialSessionOutcome::CredentialsChanged);
    }
    anyhow::ensure!(
        crate::users::registration_policy_row_in(&mut tx)
            .await?
            .is_some(),
        "missing registration policy lock row"
    );
    let config = crate::mac::load_config_in(&mut tx).await?;
    let configured = config.evaluate(user_id, role, zone);
    let setup_satisfies_floor = proof == SessionSecondFactor::VerifiedSetupToken
        && role == "admin"
        && zone != NetworkZone::Local
        && matches!(
            &configured,
            MacDecision::Allow(MfaRequirement::Optional | MfaRequirement::Exempt)
        );
    let decision = sakka_auth::mac::enforce_admin_nonlocal_mfa(configured, role, zone);
    match decision {
        MacDecision::Deny => return Ok(CredentialSessionOutcome::ZoneDenied),
        MacDecision::Allow(MfaRequirement::Required) if !setup_satisfies_floor => {
            return Ok(CredentialSessionOutcome::MfaRequired);
        }
        MacDecision::Allow(_) => {}
    }
    let now = sakka_content::dates::now_seconds();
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
    Ok(CredentialSessionOutcome::Created)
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
    /// The current network rule denies this session; the code remains unused.
    ZoneDenied,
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
    zone: NetworkZone,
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

    anyhow::ensure!(
        crate::users::registration_policy_row_in(&mut tx)
            .await?
            .is_some(),
        "missing registration policy lock row"
    );
    let config = crate::mac::load_config_in(&mut tx).await?;
    let decision = sakka_auth::mac::enforce_admin_nonlocal_mfa(
        config.evaluate(user_id, role, zone),
        role,
        zone,
    );
    if decision == MacDecision::Deny {
        return Ok(TotpSessionOutcome::ZoneDenied);
    }

    let now = sakka_content::dates::now_seconds();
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
    let now = sakka_content::dates::now_seconds();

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
    let mut tx = crate::begin_write(pool).await?;
    let user: Option<i64> =
        sqlx::query_scalar(crate::sq("SELECT user_id FROM sessions WHERE token=$1"))
            .bind(&hash)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some(user) = user {
        crate::grant_authority::lock_user(&mut tx, user).await?;
    }
    sqlx::query(crate::sq("DELETE FROM sessions WHERE token = $1"))
        .bind(&hash)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Delete ALL sessions for a specific user (password change, account lockout).
pub async fn delete_for_user(pool: &Pool, user_id: i64) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    crate::grant_authority::lock_user(&mut tx, user_id).await?;
    sqlx::query(crate::sq("DELETE FROM sessions WHERE user_id = $1"))
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn delete_expired(pool: &Pool) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = crate::begin_write(pool).await?;
    // SQLite already owns the database writer. PostgreSQL must also wait for
    // admitted authority holders, in the same user-id order as other grants.
    #[cfg(feature = "postgres")]
    sqlx::query(
        "SELECT id FROM users WHERE id IN
        (SELECT user_id FROM sessions WHERE expires_at <= $1) ORDER BY id FOR UPDATE",
    )
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(crate::sq("DELETE FROM sessions WHERE expires_at <= $1"))
        .bind(now)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests;
