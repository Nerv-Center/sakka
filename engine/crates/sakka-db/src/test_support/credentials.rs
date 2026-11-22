//! Direct inserts of sessions, accounts and API tokens for test setup.
//!
//! Production code creates these rows only through [`crate::admission`],
//! which rechecks the firewall, zone policy and proofs. These fixtures skip
//! every check and exist only in test builds.

use anyhow::Result;
use sakka_auth::sha256_hex;

use crate::{Pool, users::Role};

/// Create a session for `user_id` that expires in `ttl_secs` seconds.
/// Only the sha256 hash of `token` is stored, never the raw token.
pub async fn create_session(pool: &Pool, token: &str, user_id: i64, ttl_secs: i64) -> Result<()> {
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

/// Insert a new API token. Returns the auto-assigned id.
/// `token_hash` must be hex(sha256(raw_token)), never the raw token.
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
    let now = sakka_content::dates::now_seconds();

    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO api_tokens (user_id, name, token_hash, scope, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id",
    ))
    .bind(user_id)
    .bind(name)
    .bind(token_hash)
    .bind(scope)
    .bind(now)
    .bind(expires_at)
    .fetch_one(pool)
    .await?;

    Ok(id)
}
