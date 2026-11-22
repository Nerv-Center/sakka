use super::{Pool, q};
use anyhow::Result;

mod authorized_delete;
mod authorized_role;
#[cfg(test)]
mod content_delete_tests;
mod profile;
mod registration;
pub use authorized_delete::{AuthorizedDelete, delete_preserving_admin_authorized};
pub use authorized_role::{AuthorizedRoleUpdate, update_role, update_role_authorized};
pub use profile::update_profile_with_credential;
pub use registration::{RegistrationAdmission, create_if_registration_open};
pub(crate) use registration::{
    registration_open_in, registration_policy_row_in, role_mac_decision_in,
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
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        create(pool, username, "$2b$hash", Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_create_and_find_by_id() {
        let pool = test_database().await;
        let id = make_user(&pool, "alice").await;
        let user = find_by_id(&pool, id)
            .await
            .unwrap()
            .expect("user must exist");
        assert_eq!(user.username, "alice");
        assert_eq!(user.role, "user");
        assert_eq!(user.password_hash, "$2b$hash");
    }

    #[tokio::test]
    async fn test_find_by_username() {
        let pool = test_database().await;
        make_user(&pool, "bob").await;
        let user = find_by_username(&pool, "bob")
            .await
            .unwrap()
            .expect("must find bob");
        assert_eq!(user.username, "bob");
    }

    #[tokio::test]
    async fn test_find_nonexistent_returns_none() {
        let pool = test_database().await;
        assert!(find_by_id(&pool, 999).await.unwrap().is_none());
        assert!(find_by_username(&pool, "ghost").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_duplicate_username_is_error() {
        let pool = test_database().await;
        make_user(&pool, "carol").await;
        // Duplicate username is rejected regardless of role
        let result = create(&pool, "carol", "$2b$hash2", Role::User).await;
        assert!(result.is_err(), "duplicate username must be rejected");
    }

    #[tokio::test]
    async fn test_list_returns_all_in_insertion_order() {
        let pool = test_database().await;
        make_user(&pool, "alpha").await;
        make_user(&pool, "beta").await;
        make_user(&pool, "gamma").await;

        let users = list(&pool).await.unwrap();
        assert_eq!(users.len(), 3);
        assert_eq!(users[0].username, "alpha");
        assert_eq!(users[1].username, "beta");
        assert_eq!(users[2].username, "gamma");
    }

    #[tokio::test]
    async fn test_update_role() {
        let pool = test_database().await;
        let id = make_user(&pool, "dave").await;
        update_role(&pool, id, Role::Admin).await.unwrap();

        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.role, "admin");
    }

    #[tokio::test]
    async fn credential_role_change_revokes_existing_sessions() {
        let pool = test_database().await;
        let id = make_user(&pool, "promoted-session").await;
        crate::sessions::create(&pool, "before-promotion", id, 3600)
            .await
            .unwrap();
        update_role(&pool, id, Role::Admin).await.unwrap();
        assert_eq!(
            crate::sessions::find_for_user(&pool, "before-promotion")
                .await
                .unwrap(),
            None,
            "a pre-promotion session must not acquire admin privileges without fresh policy admission"
        );
    }

    #[tokio::test]
    async fn credential_role_change_rolls_back_if_session_revocation_fails() {
        let pool = test_database().await;
        let id = make_user(&pool, "role-rollback").await;
        crate::sessions::create(&pool, "role-rollback-token", id, 3600)
            .await
            .unwrap();
        crate::test_support::reject_write(&pool, "sessions", "DELETE").await;
        let result = update_role(&pool, id, Role::Admin).await;
        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(
            user.role, "user",
            "role changed despite failed session revocation"
        );
        assert!(result.is_err());
        assert_eq!(
            crate::sessions::find_for_user(&pool, "role-rollback-token")
                .await
                .unwrap(),
            Some(id)
        );
    }

    #[tokio::test]
    async fn credential_username_password_rolls_back_if_session_revocation_fails() {
        let pool = test_database().await;
        let id = make_user(&pool, "username-rollback").await;
        crate::sessions::create(&pool, "username-rollback-token", id, 3600)
            .await
            .unwrap();
        crate::test_support::reject_write(&pool, "sessions", "DELETE").await;
        let result = update_password(&pool, "username-rollback", "new-credential-hash").await;
        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(
            user.password_hash, "$2b$hash",
            "password changed despite failed session revocation"
        );
        assert!(result.is_err());
        assert_eq!(
            crate::sessions::find_for_user(&pool, "username-rollback-token")
                .await
                .unwrap(),
            Some(id)
        );
    }

    #[tokio::test]
    async fn password_change_rolls_back_if_api_token_revocation_fails() {
        let pool = test_database().await;
        let id = make_user(&pool, "token-rollback").await;
        crate::sessions::create(&pool, "token-rollback-session", id, 3600)
            .await
            .unwrap();
        crate::api_tokens::create(&pool, id, "automation", "token-rollback-hash", "user", None)
            .await
            .unwrap();
        crate::test_support::reject_write(&pool, "api_tokens", "DELETE").await;

        let result = update_password(&pool, "token-rollback", "new-credential-hash").await;
        assert!(result.is_err());
        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.password_hash, "$2b$hash");
        assert_eq!(
            crate::sessions::find_for_user(&pool, "token-rollback-session")
                .await
                .unwrap(),
            Some(id)
        );
        assert!(
            crate::api_tokens::find_by_hash(&pool, "token-rollback-hash")
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn test_delete_removes_user() {
        let pool = test_database().await;
        let id = make_user(&pool, "eve").await;
        delete(&pool, id).await.unwrap();
        assert!(find_by_id(&pool, id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = test_database().await;
        delete(&pool, 999).await.unwrap(); // must not error
    }

    /// SQL metacharacters in username must be stored and matched exactly.
    #[tokio::test]
    async fn test_sql_injection_in_username() {
        let pool = test_database().await;
        let injection = "'; DROP TABLE users; --";
        let id = create(&pool, injection, "$2b$hash", Role::User)
            .await
            .unwrap();

        // Table must survive and the user must be findable.
        let user = find_by_id(&pool, id)
            .await
            .unwrap()
            .expect("user must exist after injection");
        assert_eq!(user.username, injection);

        // A legitimately different username must not match.
        assert!(
            find_by_username(&pool, "legit-user")
                .await
                .unwrap()
                .is_none()
        );
    }

    /// Unicode in username must round-trip correctly.
    #[tokio::test]
    async fn test_unicode_username() {
        let pool = test_database().await;
        let username = "用户-🦀-المستخدم";
        let id = create(&pool, username, "$2b$hash", Role::User)
            .await
            .unwrap();
        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.username, username);
        assert_eq!(user.role, "user");

        // Partial match must not succeed.
        assert!(find_by_username(&pool, "用户").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_update_password() {
        let pool = test_database().await;
        let id = make_user(&pool, "grace").await;

        let updated = update_password(&pool, "grace", "$2b$newhash")
            .await
            .unwrap();
        assert!(updated);
        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.password_hash, "$2b$newhash");

        // Non-existent user returns false
        let not_found = update_password(&pool, "nobody", "$2b$x").await.unwrap();
        assert!(!not_found);
    }

    /// Role enum Display must produce the column string exactly.
    #[tokio::test]
    async fn test_role_display() {
        assert_eq!(Role::Admin.as_str(), "admin");
        assert_eq!(Role::User.as_str(), "user");
        assert_eq!(Role::Admin.to_string(), "admin");
        assert_eq!(Role::User.to_string(), "user");
    }

    /// created_at and updated_at are set on create; updated_at advances on role change.
    #[tokio::test]
    async fn test_timestamps() {
        let pool = test_database().await;
        let before = sakka_content::dates::now_seconds();
        let id = make_user(&pool, "frank").await;
        let after = sakka_content::dates::now_seconds();

        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert!(user.created_at >= before && user.created_at <= after);
        assert!(user.updated_at >= before && user.updated_at <= after);

        // update_role must advance updated_at
        update_role(&pool, id, Role::Admin).await.unwrap();
        let updated = find_by_id(&pool, id).await.unwrap().unwrap();
        assert!(updated.updated_at >= user.updated_at);
    }

    // ── 2-tier role migration regression tests ───────────────────────────

    /// Regression: the `role` column must only accept 'admin' and 'user' after
    /// the 0015/0050 migration. Attempting to insert a legacy role string must
    /// be rejected by the CHECK constraint.
    #[tokio::test]
    async fn regression_legacy_role_rejected_by_constraint() {
        let pool = test_database().await;

        // Attempt to bypass the Role enum and INSERT a legacy role string directly.
        let now = sakka_content::dates::now_seconds();
        for legacy_role in &["author", "editor", "moderator", "viewer"] {
            let result = sqlx::query(crate::sq(
                "INSERT INTO users (username, password_hash, role, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5)",
            ))
            .bind(format!("legacy-{legacy_role}"))
            .bind("$2b$hash")
            .bind(legacy_role)
            .bind(now)
            .bind(now)
            .execute(&pool)
            .await;

            let error = result.expect_err("legacy role must be rejected");
            assert_eq!(
                error.as_database_error().map(|error| error.kind()),
                Some(sqlx::error::ErrorKind::CheckViolation),
                "legacy role '{legacy_role}' must be rejected by the CHECK constraint: {error}"
            );
        }
    }

    /// Regression: 'user' is accepted as a valid role (new base role name).
    #[tokio::test]
    async fn regression_user_role_accepted() {
        let pool = test_database().await;
        let id = create(&pool, "newuser", "$2b$hash", Role::User)
            .await
            .unwrap();
        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.role, "user");
    }

    // ── Scalability regression tests ────────────────────────────────────

    /// Scalability regression: `list()` returns ALL users with no
    /// pagination — no limit/offset parameters. With thousands of users,
    /// this loads the entire table into memory in one query.
    ///
    /// After fix: `list()` will accept limit/offset for pagination.
    #[tokio::test]
    async fn scalability_list_returns_all_users_no_pagination() {
        let pool = test_database().await;

        for i in 0..50 {
            make_user(&pool, &format!("user_{i:03}")).await;
        }

        let all = list(&pool).await.unwrap();
        assert_eq!(all.len(), 50, "list() returns all 50 users — no LIMIT");
    }

    #[tokio::test]
    async fn test_count_admins() {
        let pool = test_database().await;
        assert_eq!(count_admins(&pool).await.unwrap(), 0);

        let id1 = create(&pool, "admin1", "$2b$hash", Role::Admin)
            .await
            .unwrap();
        assert_eq!(count_admins(&pool).await.unwrap(), 1);

        let _id2 = create(&pool, "admin2", "$2b$hash", Role::Admin)
            .await
            .unwrap();
        assert_eq!(count_admins(&pool).await.unwrap(), 2);

        // Non-admin doesn't affect count
        make_user(&pool, "regular").await;
        assert_eq!(count_admins(&pool).await.unwrap(), 2);

        // Demoting an admin reduces the count
        update_role(&pool, id1, Role::User).await.unwrap();
        assert_eq!(count_admins(&pool).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn database_demotions_cannot_remove_every_administrator() {
        let pool = test_database().await;
        let a = create(&pool, "ctf-admin-a", "$2b$hash", Role::Admin)
            .await
            .unwrap();
        let b = create(&pool, "ctf-admin-b", "$2b$hash", Role::Admin)
            .await
            .unwrap();
        let (first, second) = tokio::join!(
            update_role(&pool, a, Role::User),
            update_role(&pool, b, Role::User),
        );
        eprintln!("direct concurrent demotions: {first:?} {second:?}");
        assert_eq!(count_admins(&pool).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn database_deletions_cannot_remove_every_administrator() {
        let pool = test_database().await;
        let a = create(&pool, "ctf-delete-admin-a", "$2b$hash", Role::Admin)
            .await
            .unwrap();
        let b = create(&pool, "ctf-delete-admin-b", "$2b$hash", Role::Admin)
            .await
            .unwrap();
        let (first, second) = tokio::join!(
            delete_preserving_admin(&pool, a),
            delete_preserving_admin(&pool, b),
        );
        assert_eq!(count_admins(&pool).await.unwrap(), 1);
        assert_eq!(
            [first.unwrap(), second.unwrap()]
                .iter()
                .filter(|v| **v)
                .count(),
            1
        );
    }

    // ── Public contributions opt-in flag (migration 0054) ───────────────

    #[tokio::test]
    async fn public_contributions_defaults_to_false() {
        let pool = crate::test_support::pool().await;
        let uid = create(
            &pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            Role::Admin,
        )
        .await
        .unwrap();
        let row = find_by_id(&pool, uid).await.unwrap().expect("user exists");
        assert!(!row.public_contributions, "default must be opt-out");
    }

    #[tokio::test]
    async fn set_public_contributions_toggles_value() {
        let pool = crate::test_support::pool().await;
        let uid = create(
            &pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            Role::Admin,
        )
        .await
        .unwrap();

        set_public_contributions(&pool, uid, true).await.unwrap();
        let row1 = find_by_id(&pool, uid).await.unwrap().unwrap();
        assert!(
            row1.public_contributions,
            "should be opted in after toggle on"
        );

        set_public_contributions(&pool, uid, false).await.unwrap();
        let row2 = find_by_id(&pool, uid).await.unwrap().unwrap();
        assert!(
            !row2.public_contributions,
            "should be opted out after toggle off"
        );
    }

    #[tokio::test]
    async fn is_public_contributor_returns_false_for_missing_user() {
        let pool = crate::test_support::pool().await;
        assert!(
            !is_public_contributor(&pool, 9999).await.unwrap(),
            "missing user should return false (deny by default)"
        );
    }

    #[tokio::test]
    async fn is_public_contributor_returns_true_after_opt_in() {
        let pool = crate::test_support::pool().await;
        let uid = create(
            &pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            Role::Admin,
        )
        .await
        .unwrap();
        assert!(
            !is_public_contributor(&pool, uid).await.unwrap(),
            "default false"
        );
        set_public_contributions(&pool, uid, true).await.unwrap();
        assert!(
            is_public_contributor(&pool, uid).await.unwrap(),
            "true after opt-in"
        );
    }

    /// The batched lookup must agree with N individual `is_public_contributor`
    /// calls: it returns exactly the opted-in user ids, omitting opted-out and
    /// missing ids (deny by default).  Locks the contract that replaces the
    /// per-contributor N+1 in the post handlers.
    #[tokio::test]
    async fn public_contributor_ids_matches_per_user_check() {
        let pool = crate::test_support::pool().await;
        let opted_in_a = create(&pool, "in_a", "$2b$hash", Role::User).await.unwrap();
        let opted_in_b = create(&pool, "in_b", "$2b$hash", Role::User).await.unwrap();
        let opted_out_c = create(&pool, "out_c", "$2b$hash", Role::User)
            .await
            .unwrap();
        set_public_contributions(&pool, opted_in_a, true)
            .await
            .unwrap();
        set_public_contributions(&pool, opted_in_b, true)
            .await
            .unwrap();
        // opted_out_c left at default (false).

        let ids = [opted_in_a, opted_in_b, opted_out_c, 9999 /* missing */];
        let set = public_contributor_ids(&pool, &ids).await.unwrap();

        assert_eq!(set.len(), 2, "only the two opted-in users");
        assert!(set.contains(&opted_in_a));
        assert!(set.contains(&opted_in_b));
        assert!(!set.contains(&opted_out_c), "opted-out omitted");
        assert!(!set.contains(&9999), "missing user omitted");

        // Equivalence with the per-user check.
        for &id in &ids {
            assert_eq!(
                set.contains(&id),
                is_public_contributor(&pool, id).await.unwrap()
            );
        }
    }

    /// Empty input returns an empty set without issuing a query.
    #[tokio::test]
    async fn public_contributor_ids_empty_input() {
        let pool = crate::test_support::pool().await;
        assert!(public_contributor_ids(&pool, &[]).await.unwrap().is_empty());
    }

    // ── Display name (profile self-service) ─────────────────────────────

    #[tokio::test]
    async fn set_display_name_stores_value() {
        let pool = crate::test_support::pool().await;
        let uid = create(&pool, "alice", "$2b$hash", Role::User)
            .await
            .unwrap();
        set_display_name(&pool, uid, Some("Alice W."))
            .await
            .unwrap();
        let row = find_by_id(&pool, uid).await.unwrap().unwrap();
        assert_eq!(row.display_name.as_deref(), Some("Alice W."));
    }

    #[tokio::test]
    async fn set_display_name_none_clears_to_null() {
        let pool = crate::test_support::pool().await;
        let uid = create(&pool, "alice", "$2b$hash", Role::User)
            .await
            .unwrap();
        set_display_name(&pool, uid, Some("Alice W."))
            .await
            .unwrap();
        set_display_name(&pool, uid, None).await.unwrap();
        let row = find_by_id(&pool, uid).await.unwrap().unwrap();
        assert_eq!(row.display_name, None);
    }

    #[tokio::test]
    async fn set_display_name_defaults_to_null() {
        let pool = crate::test_support::pool().await;
        let uid = create(&pool, "alice", "$2b$hash", Role::User)
            .await
            .unwrap();
        let row = find_by_id(&pool, uid).await.unwrap().unwrap();
        assert_eq!(row.display_name, None, "no display name set at creation");
    }

    #[tokio::test]
    async fn first_admin_claim_creates_exactly_one_administrator() {
        let pool = crate::test_support::pool().await;
        let id = create_first_admin(&pool, "first-admin", "hash")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(find_by_id(&pool, id).await.unwrap().unwrap().role, "admin");
        assert_eq!(
            create_first_admin(&pool, "second-admin", "hash")
                .await
                .unwrap(),
            None
        );
        assert_eq!(count(&pool).await.unwrap(), 1);
        crate::test_support::cleanup(pool).await;
    }
}
