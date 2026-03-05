use anyhow::Result;
use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct InvitationRow {
    pub token_hash:  String,
    pub email:       Option<String>,
    pub role:        String,
    pub invited_by:  Option<i64>,
    pub created_at:  i64,
    pub expires_at:  i64,
    pub used_at:     Option<i64>,
}

/// Create an invitation. `token_hash` must be hex(sha256(raw_token)).
pub async fn create(
    pool:        &SqlitePool,
    token_hash:  &str,
    email:       Option<&str>,
    role:        &str,
    invited_by:  Option<i64>,
    ttl_secs:    i64,
) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + ttl_secs;

    sqlx::query(
        "INSERT INTO invitations
         (token_hash, email, role, invited_by, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(token_hash)
    .bind(email)
    .bind(role)
    .bind(invited_by)
    .bind(now)
    .bind(expires_at)
    .execute(pool)
    .await?;

    Ok(())
}

/// Find an invitation that is neither expired nor already used.
pub async fn find_valid(
    pool:       &SqlitePool,
    token_hash: &str,
) -> Result<Option<InvitationRow>> {
    let now = chrono::Utc::now().timestamp();

    let row = sqlx::query_as::<_, InvitationRow>(
        "SELECT * FROM invitations
         WHERE token_hash = ?
           AND used_at IS NULL
           AND expires_at > ?",
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Mark an invitation as consumed. Called at registration time.
pub async fn mark_used(pool: &SqlitePool, token_hash: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query("UPDATE invitations SET used_at = ? WHERE token_hash = ?")
        .bind(now)
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}

/// Delete a single invitation by its token hash (revoke). Returns true if it existed.
pub async fn delete_one(pool: &SqlitePool, token_hash: &str) -> Result<bool> {
    let result = sqlx::query("DELETE FROM invitations WHERE token_hash = ?")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn delete_expired(pool: &SqlitePool) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query("DELETE FROM invitations WHERE expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

/// List all invitations (for the admin UI).
pub async fn list(pool: &SqlitePool) -> Result<Vec<InvitationRow>> {
    let rows = sqlx::query_as::<_, InvitationRow>(
        "SELECT * FROM invitations ORDER BY created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn make_user(pool: &SqlitePool) -> i64 {
        crate::users::create(pool, "inviter", "$2b$hash", crate::users::Role::Admin)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_create_and_find_valid() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, "goodhash", Some("user@example.com"), "author", Some(uid), 3600)
            .await
            .unwrap();
        let inv = find_valid(&pool, "goodhash").await.unwrap().expect("must find invitation");
        assert_eq!(inv.email.as_deref(), Some("user@example.com"));
        assert_eq!(inv.role, "author");
        assert!(inv.used_at.is_none());
    }

    #[tokio::test]
    async fn test_expired_invitation_not_found() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "exphash", None, "author", None, -1).await.unwrap();
        assert!(find_valid(&pool, "exphash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_used_invitation_not_found() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "usedhash", None, "author", None, 3600).await.unwrap();
        mark_used(&pool, "usedhash").await.unwrap();
        assert!(find_valid(&pool, "usedhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_mark_used_then_find_valid_returns_none() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "markhash", Some("a@b.com"), "editor", None, 3600).await.unwrap();
        assert!(find_valid(&pool, "markhash").await.unwrap().is_some());
        mark_used(&pool, "markhash").await.unwrap();
        assert!(find_valid(&pool, "markhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_expired_removes_only_expired() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "exphash2", None, "author", None, -1).await.unwrap();
        create(&pool, "validhash", None, "author", None, 9999).await.unwrap();

        delete_expired(&pool).await.unwrap();

        assert!(find_valid(&pool, "exphash2").await.unwrap().is_none());
        assert!(find_valid(&pool, "validhash").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_list_all() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "h1", None, "author", None, 9999).await.unwrap();
        create(&pool, "h2", None, "editor", None, 9999).await.unwrap();

        let invs = list(&pool).await.unwrap();
        assert_eq!(invs.len(), 2);
    }

    #[tokio::test]
    async fn test_invitation_without_email() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, "noemail", None, "author", None, 3600).await.unwrap();
        let inv = find_valid(&pool, "noemail").await.unwrap().unwrap();
        assert!(inv.email.is_none());
    }

    #[tokio::test]
    async fn test_sql_injection_in_token_hash() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE invitations; --";
        create(&pool, injection, None, "author", None, 3600).await.unwrap();
        let inv = find_valid(&pool, injection).await.unwrap().expect("must survive injection");
        assert_eq!(inv.token_hash, injection);
        assert!(find_valid(&pool, "legit").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_unicode_in_email() {
        let pool = init_in_memory().await.unwrap();
        let email = "用户@example.日本語";
        create(&pool, "unihash", Some(email), "author", None, 3600).await.unwrap();
        let inv = find_valid(&pool, "unihash").await.unwrap().unwrap();
        assert_eq!(inv.email.as_deref(), Some(email));
    }
}
