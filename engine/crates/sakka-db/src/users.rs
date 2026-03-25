use anyhow::Result;
use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserRow {
    pub id:            i64,
    pub username:      String,
    pub password_hash: String,
    pub role:          String,
    pub created_at:    i64,
    pub updated_at:    i64,
    // Added by migration 0006
    pub display_name:  Option<String>,
    pub email:         Option<String>,
}

/// Valid role values for the `role` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    Moderator,
    Editor,
    Author,
    Viewer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin     => "admin",
            Role::Moderator => "moderator",
            Role::Editor    => "editor",
            Role::Author    => "author",
            Role::Viewer    => "viewer",
        }
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Insert a new user. Returns the auto-assigned id.
/// `password_hash` must be a bcrypt hash — never store plaintext.
pub async fn create(
    pool:          &SqlitePool,
    username:      &str,
    password_hash: &str,
    role:          Role,
) -> Result<i64> {
    let now = chrono::Utc::now().timestamp();

    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO users (username, password_hash, role, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(username)
    .bind(password_hash)
    .bind(role.as_str())
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await?;

    Ok(id)
}

pub async fn find_by_id(pool: &SqlitePool, id: i64) -> Result<Option<UserRow>> {
    let row = sqlx::query_as::<_, UserRow>("SELECT * FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn find_by_username(pool: &SqlitePool, username: &str) -> Result<Option<UserRow>> {
    let row = sqlx::query_as::<_, UserRow>("SELECT * FROM users WHERE username = ?")
        .bind(username)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<UserRow>> {
    let rows = sqlx::query_as::<_, UserRow>(
        "SELECT * FROM users ORDER BY created_at ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Paginated user list.
pub async fn list_paginated(pool: &SqlitePool, limit: i64, offset: i64) -> Result<Vec<UserRow>> {
    let rows = sqlx::query_as::<_, UserRow>(
        "SELECT * FROM users ORDER BY created_at ASC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Total number of users (for pagination metadata).
pub async fn count(pool: &SqlitePool) -> Result<i64> {
    let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

pub async fn update_role(pool: &SqlitePool, id: i64, role: Role) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query("UPDATE users SET role = ?, updated_at = ? WHERE id = ?")
        .bind(role.as_str())
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Update the password hash for a user by username.
/// Returns `true` if the user was found and updated, `false` if no such user exists.
/// `new_hash` must be a bcrypt hash — never pass plaintext.
pub async fn update_password(
    pool:     &SqlitePool,
    username: &str,
    new_hash: &str,
) -> Result<bool> {
    let now = chrono::Utc::now().timestamp();
    let rows = sqlx::query(
        "UPDATE users SET password_hash = ?, updated_at = ? WHERE username = ?",
    )
    .bind(new_hash)
    .bind(now)
    .bind(username)
    .execute(pool)
    .await?;
    Ok(rows.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn make_user(pool: &SqlitePool, username: &str) -> i64 {
        create(pool, username, "$2b$hash", Role::Author).await.unwrap()
    }

    #[tokio::test]
    async fn test_create_and_find_by_id() {
        let pool = init_in_memory().await.unwrap();
        let id = make_user(&pool, "alice").await;
        let user = find_by_id(&pool, id).await.unwrap().expect("user must exist");
        assert_eq!(user.username, "alice");
        assert_eq!(user.role, "author");
        assert_eq!(user.password_hash, "$2b$hash");
    }

    #[tokio::test]
    async fn test_find_by_username() {
        let pool = init_in_memory().await.unwrap();
        make_user(&pool, "bob").await;
        let user = find_by_username(&pool, "bob").await.unwrap().expect("must find bob");
        assert_eq!(user.username, "bob");
    }

    #[tokio::test]
    async fn test_find_nonexistent_returns_none() {
        let pool = init_in_memory().await.unwrap();
        assert!(find_by_id(&pool, 999).await.unwrap().is_none());
        assert!(find_by_username(&pool, "ghost").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_duplicate_username_is_error() {
        let pool = init_in_memory().await.unwrap();
        make_user(&pool, "carol").await;
        let result = create(&pool, "carol", "$2b$hash2", Role::Admin).await;
        assert!(result.is_err(), "duplicate username must be rejected");
    }

    #[tokio::test]
    async fn test_list_returns_all_in_insertion_order() {
        let pool = init_in_memory().await.unwrap();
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
        let pool = init_in_memory().await.unwrap();
        let id = make_user(&pool, "dave").await;
        update_role(&pool, id, Role::Admin).await.unwrap();

        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.role, "admin");
    }

    #[tokio::test]
    async fn test_delete_removes_user() {
        let pool = init_in_memory().await.unwrap();
        let id = make_user(&pool, "eve").await;
        delete(&pool, id).await.unwrap();
        assert!(find_by_id(&pool, id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = init_in_memory().await.unwrap();
        delete(&pool, 999).await.unwrap(); // must not error
    }

    /// SQL metacharacters in username must be stored and matched exactly.
    #[tokio::test]
    async fn test_sql_injection_in_username() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE users; --";
        let id = create(&pool, injection, "$2b$hash", Role::Author).await.unwrap();

        // Table must survive and the user must be findable.
        let user = find_by_id(&pool, id).await.unwrap().expect("user must exist after injection");
        assert_eq!(user.username, injection);

        // A legitimately different username must not match.
        assert!(find_by_username(&pool, "legit-user").await.unwrap().is_none());
    }

    /// Unicode in username must round-trip correctly.
    #[tokio::test]
    async fn test_unicode_username() {
        let pool = init_in_memory().await.unwrap();
        let username = "用户-🦀-المستخدم";
        let id = create(&pool, username, "$2b$hash", Role::Editor).await.unwrap();
        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(user.username, username);
        assert_eq!(user.role, "editor");

        // Partial match must not succeed.
        assert!(find_by_username(&pool, "用户").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_update_password() {
        let pool = init_in_memory().await.unwrap();
        let id = make_user(&pool, "grace").await;

        let updated = update_password(&pool, "grace", "$2b$newhash").await.unwrap();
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
        assert_eq!(Role::Admin.as_str(),  "admin");
        assert_eq!(Role::Editor.as_str(), "editor");
        assert_eq!(Role::Author.as_str(), "author");
        assert_eq!(Role::Admin.to_string(),  "admin");
        assert_eq!(Role::Editor.to_string(), "editor");
        assert_eq!(Role::Author.to_string(), "author");
    }

    /// created_at and updated_at are set on create; updated_at advances on role change.
    #[tokio::test]
    async fn test_timestamps() {
        let pool = init_in_memory().await.unwrap();
        let before = chrono::Utc::now().timestamp();
        let id = make_user(&pool, "frank").await;
        let after = chrono::Utc::now().timestamp();

        let user = find_by_id(&pool, id).await.unwrap().unwrap();
        assert!(user.created_at >= before && user.created_at <= after);
        assert!(user.updated_at >= before && user.updated_at <= after);

        // update_role must advance updated_at
        update_role(&pool, id, Role::Admin).await.unwrap();
        let updated = find_by_id(&pool, id).await.unwrap().unwrap();
        assert!(updated.updated_at >= user.updated_at);
    }

    // ── Scalability regression tests ────────────────────────────────────

    /// Scalability regression: `list()` returns ALL users with no
    /// pagination — no limit/offset parameters. With thousands of users,
    /// this loads the entire table into memory in one query.
    ///
    /// After fix: `list()` will accept limit/offset for pagination.
    #[tokio::test]
    async fn scalability_list_returns_all_users_no_pagination() {
        let pool = init_in_memory().await.unwrap();

        for i in 0..50 {
            make_user(&pool, &format!("user_{i:03}")).await;
        }

        let all = list(&pool).await.unwrap();
        assert_eq!(all.len(), 50, "list() returns all 50 users — no LIMIT");
    }
}
