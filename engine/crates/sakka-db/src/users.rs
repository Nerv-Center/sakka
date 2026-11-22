use super::{Pool, q};
use anyhow::Result;

mod authorized_delete;
mod authorized_role;
mod profile;
mod registration;
pub use authorized_delete::{AuthorizedDelete, delete_preserving_admin_authorized};
pub use authorized_role::{AuthorizedRoleUpdate, update_role, update_role_authorized};
pub use profile::update_profile_with_credential;
pub use registration::{RegistrationAdmission, create_if_registration_open};
pub(crate) use registration::{
    admission_policy_shared_in, registration_open_in, registration_policy_row_in,
    role_mac_decision_in,
};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub role: String,
    pub created_at: i64,
    pub updated_at: i64,
    // Added by migration 0006
    pub display_name: Option<String>,
    pub email: Option<String>,
    /// When true, this user's edits surface in public contributor stacks.
    /// Defaults to `false` (opt-out / privacy-by-default). Added by
    /// migration 0054.
    pub public_contributions: bool,
}

/// Valid role values for the `role` column (2-tier: admin | user).
///
/// The legacy 5-tier roles (moderator, editor, author, viewer) were collapsed
/// to `user` in migration 0050 (PG) / 0015 (SQLite). Per-space editorial
/// nuance lives in `space_permissions.role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    User,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::User => "user",
        }
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Insert a new user. Returns the auto-assigned id.
/// `password_hash` must be an argon2id hash — never store plaintext.
pub async fn create(pool: &Pool, username: &str, password_hash: &str, role: Role) -> Result<i64> {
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

/// Create the one and only bootstrap administrator.
///
/// The singleton claim and user insert share a transaction. Concurrent setup
/// requests therefore cannot both observe an empty user table and create two
/// administrators with the same one-time setup token.
pub async fn create_first_admin(
    pool: &Pool,
    username: &str,
    password_hash: &str,
) -> Result<Option<i64>> {
    let mut tx = pool.begin().await?;

    #[cfg(feature = "sqlite")]
    sqlx::query("PRAGMA busy_timeout = 5000")
        .execute(&mut *tx)
        .await?;

    let now = sakka_content::dates::now_seconds();
    let claimed = sqlx::query_scalar::<_, i32>(crate::sq(
        "INSERT INTO bootstrap_claim (id, claimed_at)
         VALUES (1, $1)
         ON CONFLICT(id) DO NOTHING
         RETURNING id",
    ))
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?;

    if claimed.is_none() {
        tx.rollback().await?;
        return Ok(None);
    }

    let user_id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO users (username, password_hash, role, created_at, updated_at)
         VALUES ($1, $2, 'admin', $3, $4)
         RETURNING id",
    ))
    .bind(username)
    .bind(password_hash)
    .bind(now)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Some(user_id))
}

pub async fn find_by_id(pool: &Pool, id: i64) -> Result<Option<UserRow>> {
    let row = sqlx::query_as::<_, UserRow>(crate::sq("SELECT * FROM users WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn find_by_username(pool: &Pool, username: &str) -> Result<Option<UserRow>> {
    let row = sqlx::query_as::<_, UserRow>(crate::sq("SELECT * FROM users WHERE username = $1"))
        .bind(username)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn list(pool: &Pool) -> Result<Vec<UserRow>> {
    let rows =
        sqlx::query_as::<_, UserRow>(crate::sq("SELECT * FROM users ORDER BY created_at ASC"))
            .fetch_all(pool)
            .await?;
    Ok(rows)
}

/// Paginated user list.
pub async fn list_paginated(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<UserRow>> {
    let rows = sqlx::query_as::<_, UserRow>(crate::sq(
        "SELECT * FROM users ORDER BY created_at ASC LIMIT $1 OFFSET $2",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Total number of users (for pagination metadata).
pub async fn count(pool: &Pool) -> Result<i64> {
    let count = sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM users"))
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// Number of users with the admin role.
pub async fn count_admins(pool: &Pool) -> Result<i64> {
    let count =
        sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM users WHERE role = $1"))
            .bind(Role::Admin.as_str())
            .fetch_one(pool)
            .await?;
    Ok(count)
}

/// Delete an account while preserving at least one administrator. Returns
/// false when the target is the last administrator.
pub async fn delete_preserving_admin(pool: &Pool, id: i64) -> Result<bool> {
    let mut tx = pool.begin().await?;
    lock_admin_changes(&mut tx, sakka_content::dates::now_seconds()).await?;
    if is_last_admin(&mut tx, id).await? {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query(crate::sq("DELETE FROM users WHERE id = $1"))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// The bootstrap singleton is present on every migrated populated site.
/// Upsert also supports test databases that inserted users directly. The
/// write lock serializes role changes and deletions across SQLite and PG.
async fn lock_admin_changes(tx: &mut sqlx::Transaction<'_, crate::Db>, now: i64) -> Result<()> {
    sqlx::query(crate::sq(
        "INSERT INTO bootstrap_claim (id, claimed_at) VALUES (1, $1)
         ON CONFLICT(id) DO UPDATE SET claimed_at = bootstrap_claim.claimed_at",
    ))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn is_last_admin(tx: &mut sqlx::Transaction<'_, crate::Db>, id: i64) -> Result<bool> {
    let target_role =
        sqlx::query_scalar::<_, String>(crate::sq("SELECT role FROM users WHERE id = $1"))
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    if target_role.as_deref() != Some("admin") {
        return Ok(false);
    }
    let count =
        sqlx::query_scalar::<_, i64>(crate::sq("SELECT COUNT(*) FROM users WHERE role = 'admin'"))
            .fetch_one(&mut **tx)
            .await?;
    Ok(count <= 1)
}

pub async fn delete(pool: &Pool, id: i64) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM users WHERE id = $1"))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Replace a password by username and revoke sessions and API tokens atomically.
/// Returns `true` if the user was found and updated, `false` if no such user exists.
/// `new_hash` must be an argon2id hash — never pass plaintext.
pub async fn update_password(pool: &Pool, username: &str, new_hash: &str) -> Result<bool> {
    let Some(user) = find_by_username(pool, username).await? else {
        return Ok(false);
    };
    replace_password(pool, user.id, None, new_hash).await
}

/// Replace a user's password and revoke sessions and API tokens atomically.
/// Returns `true` if the user was found and updated, `false` if no such user exists.
/// `new_hash` must be an argon2id hash — never pass plaintext.
pub async fn update_password_by_id(pool: &Pool, id: i64, new_hash: &str) -> Result<bool> {
    replace_password(pool, id, None, new_hash).await
}

/// Replace a verified password only if another credential change has not won.
/// A stale verification never replaces the new password or revokes its credentials.
pub async fn update_password_if_current(
    pool: &Pool,
    id: i64,
    expected_hash: &str,
    new_hash: &str,
) -> Result<bool> {
    replace_password(pool, id, Some(expected_hash), new_hash).await
}

async fn replace_password(
    pool: &Pool,
    id: i64,
    expected_hash: Option<&str>,
    new_hash: &str,
) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = pool.begin().await?;
    let rows = sqlx::query(crate::sq(
        "UPDATE users SET password_hash = $1, updated_at = $2 WHERE id = $3
         AND (password_hash = $4 OR $5 = FALSE)",
    ))
    .bind(new_hash)
    .bind(now)
    .bind(id)
    .bind(expected_hash.unwrap_or(""))
    .bind(expected_hash.is_some())
    .execute(&mut *tx)
    .await?;
    if rows.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query(crate::sq("DELETE FROM sessions WHERE user_id = $1"))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(crate::sq("DELETE FROM api_tokens WHERE user_id = $1"))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(rows.rows_affected() > 0)
}

/// Serialize a security-sensitive grant with password replacement and verify
/// that its presenting session or personal user token still exists. Callers
/// must perform their grant in this same transaction before committing it.
pub(crate) async fn lock_active_credential(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: i64,
    presenting_hash: &str,
) -> Result<bool> {
    if !crate::grant_authority::lock_user(tx, user_id).await? {
        return Ok(false);
    }
    let now = sakka_content::dates::now_seconds();
    let active = sqlx::query_scalar::<_, i64>(crate::sq(
        "SELECT CAST(1 AS BIGINT) FROM sessions WHERE token = $1 AND user_id = $2 AND expires_at > $3
         UNION ALL
         SELECT CAST(1 AS BIGINT) FROM api_tokens WHERE token_hash = $1 AND user_id = $2
           AND scope = 'user' AND (expires_at IS NULL OR expires_at > $3)
         LIMIT 1",
    ))
    .bind(presenting_hash)
    .bind(user_id)
    .bind(now)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(active.is_some())
}

/// Check whether a session or personal token still belongs to this user.
/// Long-lived read connections use this to stop when their issuing credential
/// is revoked, without holding a write transaction for their lifetime.
pub async fn credential_active(pool: &Pool, user_id: i64, presenting_hash: &str) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let active = sqlx::query_scalar::<_, i64>(crate::sq(
        "SELECT CAST(1 AS BIGINT) FROM sessions WHERE token = $1 AND user_id = $2 AND expires_at > $3
         UNION ALL
         SELECT CAST(1 AS BIGINT) FROM api_tokens WHERE token_hash = $1 AND user_id = $2
           AND scope = 'user' AND (expires_at IS NULL OR expires_at > $3)
         LIMIT 1",
    ))
    .bind(presenting_hash)
    .bind(user_id)
    .bind(now)
    .fetch_optional(pool)
    .await?;
    Ok(active.is_some())
}

/// Set the public-contributions opt-in flag for the given user.
///
/// Defaults to `false` (privacy-by-default). When `true`, this user's edits
/// surface in public contributor stacks; when `false`, they remain hidden.
pub async fn set_public_contributions(pool: &Pool, id: i64, opted_in: bool) -> Result<()> {
    sqlx::query(crate::sq(
        "UPDATE users SET public_contributions = $1 WHERE id = $2",
    ))
    .bind(opted_in)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Returns true iff the user exists AND has opted in to public contributions.
///
/// Missing users return `false` (deny by default — callers must never reveal
/// nonexistent ids by treating "missing" differently from "opted out").
pub async fn is_public_contributor(pool: &Pool, id: i64) -> Result<bool> {
    let row: Option<(bool,)> = sqlx::query_as(crate::sq(
        "SELECT public_contributions FROM users WHERE id = $1",
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.0).unwrap_or(false))
}

/// Set (or clear) the display name for a user. `None` clears it back to
/// `NULL`, so callers (e.g. the profile page) fall back to showing the
/// username instead. Callers are responsible for trimming/validating —
/// this is a plain setter, matching [`set_public_contributions`].
pub async fn set_display_name(pool: &Pool, id: i64, display_name: Option<&str>) -> Result<()> {
    sqlx::query(crate::sq(
        "UPDATE users SET display_name = $1 WHERE id = $2",
    ))
    .bind(display_name)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Batch sibling of [`is_public_contributor`].  Given a set of user ids,
/// returns the subset that **exist and have opted in** to public
/// contributions.  Missing ids and opted-out users are simply absent from the
/// set — deny by default, matching `is_public_contributor`'s semantics.
/// Callers test set membership instead of querying per id, collapsing an
/// N-query contributor-visibility loop into a single lookup.
pub async fn public_contributor_ids(
    pool: &Pool,
    ids: &[i64],
) -> Result<std::collections::HashSet<i64>> {
    let mut out: std::collections::HashSet<i64> = std::collections::HashSet::new();
    if ids.is_empty() {
        return Ok(out);
    }
    for chunk in ids.chunks(500) {
        let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "SELECT id FROM users WHERE public_contributions = TRUE AND id IN ({})",
            placeholders.join(", "),
        );
        let sql = q(&raw);
        let mut query = sqlx::query_as::<_, (i64,)>(sqlx::AssertSqlSafe(sql));
        for &id in chunk {
            query = query.bind(id);
        }
        for (id,) in query.fetch_all(pool).await? {
            out.insert(id);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
