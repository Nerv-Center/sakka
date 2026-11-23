//! Direct inserts of sessions, accounts and API tokens for test setup.
//!
//! Production code creates these rows only through [`crate::admission`],
//! which rechecks the firewall, zone policy and proofs. These fixtures skip
//! every check and exist only in test builds.

use anyhow::Result;
use sakka_auth::sha256_hex;

use crate::{Pool, admission::SecondFactor, users::Role};

/// Create a session for `user_id` that expires in `ttl_secs` seconds and
/// records a TOTP second factor, so the network policy accepts it in every
/// zone that allows the account. Only the sha256 hash of `token` is stored.
pub async fn create_session(pool: &Pool, token: &str, user_id: i64, ttl_secs: i64) -> Result<()> {
    create_session_with_factor(pool, token, user_id, ttl_secs, Some(SecondFactor::Totp)).await
}

/// A session row in the shape it had before second factors were recorded
/// (migration 0124), for a pool held at an older schema version. After the
/// upgrade it records no second factor.
pub async fn create_session_before_second_factors(
    pool: &Pool,
    token: &str,
    user_id: i64,
    ttl_secs: i64,
) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id)
         VALUES ($1, $2, $3, $4)",
    ))
    .bind(sha256_hex(token))
    .bind(now)
    .bind(now + ttl_secs)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// [`create_session`] with the recorded second factor given, `None` for a
/// session that proved none.
pub async fn create_session_with_factor(
    pool: &Pool,
    token: &str,
    user_id: i64,
    ttl_secs: i64,
    factor: Option<SecondFactor>,
) -> Result<()> {
    let hash = sha256_hex(token);
    let now = sakka_content::dates::now_seconds();
    let expires_at = now + ttl_secs;

    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id, second_factor)
         VALUES ($1, $2, $3, $4, $5)",
    ))
    .bind(&hash)
    .bind(now)
    .bind(expires_at)
    .bind(user_id)
    .bind(factor.map(SecondFactor::as_str))
    .execute(pool)
    .await?;

    Ok(())
}

/// Insert a new user. Returns the auto-assigned id.
/// `password_hash` must be an argon2id hash, never plaintext.
pub async fn create_user(
    pool: &Pool,
    username: &str,
    password_hash: &str,
    role: Role,
) -> Result<i64> {
    let now = sakka_content::dates::now_seconds();

    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO users (username, password_hash, role, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id",
    ))
    .bind(username)
    .bind(password_hash)
    .bind(role.as_str())
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await?;

    Ok(id)
}

/// Insert a new API token that records a TOTP second factor. Returns the
/// auto-assigned id. `token_hash` must be hex(sha256(raw_token)).
/// `scope` is `"user"` (full owner privilege) or `"baitai"` (machine token,
/// valid only on the baitai API).
pub async fn create_api_token(
    pool: &Pool,
    user_id: i64,
    name: &str,
    token_hash: &str,
    scope: &str,
    expires_at: Option<i64>,
) -> Result<i64> {
    create_api_token_with_factor(
        pool,
        user_id,
        name,
        token_hash,
        scope,
        expires_at,
        Some(SecondFactor::Totp),
    )
    .await
}

/// [`create_api_token`] with the recorded second factor given.
pub async fn create_api_token_with_factor(
    pool: &Pool,
    user_id: i64,
    name: &str,
    token_hash: &str,
    scope: &str,
    expires_at: Option<i64>,
    factor: Option<SecondFactor>,
) -> Result<i64> {
    let now = sakka_content::dates::now_seconds();

    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO api_tokens
         (user_id, name, token_hash, scope, created_at, expires_at, second_factor)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id",
    ))
    .bind(user_id)
    .bind(name)
    .bind(token_hash)
    .bind(scope)
    .bind(now)
    .bind(expires_at)
    .bind(factor.map(SecondFactor::as_str))
    .fetch_one(pool)
    .await?;

    Ok(id)
}

/// A current token row by its hash, for assertions.
pub async fn api_token_by_hash(
    pool: &Pool,
    token_hash: &str,
) -> Result<Option<crate::api_tokens::ApiTokenRow>> {
    crate::api_tokens::find_by_hash(pool, token_hash).await
}
