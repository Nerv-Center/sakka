use super::Pool;
use anyhow::Result;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ApiTokenRow {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub token_hash: String,
    pub scope: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub expires_at: Option<i64>,
}

/// Insert a new API token. Returns the auto-assigned id.
/// `token_hash` must be hex(sha256(raw_token)) — never store raw tokens.
/// `scope` is `"user"` (full owner privilege) or `"baitai"` (machine token,
/// valid only on the baitai API).
pub async fn create(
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

/// Mint a token only while the presenting session or personal user token is
/// still active. Locking the user row serializes this check and insert with
/// password replacement, which updates that row before revoking credentials.
/// A request admitted before revocation cannot create a successor afterward.
pub async fn create_if_credential_active(
    pool: &Pool,
    user_id: i64,
    presenting_hash: &str,
    name: &str,
    new_token_hash: &str,
    scope: &str,
    expires_at: Option<i64>,
) -> Result<Option<i64>> {
    let mut tx = pool.begin().await?;
    if !crate::users::lock_active_credential(&mut tx, user_id, presenting_hash).await? {
        tx.rollback().await?;
        return Ok(None);
    }
    let now = sakka_content::dates::now_seconds();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO api_tokens (user_id, name, token_hash, scope, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    ))
    .bind(user_id)
    .bind(name)
    .bind(new_token_hash)
    .bind(scope)
    .bind(now)
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(id))
}

/// Find a valid (non-expired) token by its hash.
pub async fn find_by_hash(pool: &Pool, token_hash: &str) -> Result<Option<ApiTokenRow>> {
    let now = sakka_content::dates::now_seconds();

    let row = sqlx::query_as::<_, ApiTokenRow>(crate::sq(
        "SELECT * FROM api_tokens
         WHERE token_hash = $1
           AND (expires_at IS NULL OR expires_at > $2)",
    ))
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Find a valid baitai worker token only while its owner is an admin.
/// The owner role is checked on every worker request, so demotion immediately
/// removes access to queued private media without waiting for token expiry.
pub async fn find_admin_baitai_by_hash(
    pool: &Pool,
    token_hash: &str,
) -> Result<Option<ApiTokenRow>> {
    let now = sakka_content::dates::now_seconds();
    let row = sqlx::query_as::<_, ApiTokenRow>(crate::sq(
        "SELECT t.id, t.user_id, t.name, t.token_hash, t.scope,
                t.created_at, t.last_used_at, t.expires_at
         FROM api_tokens t
         JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = $1 AND t.scope = 'baitai'
           AND u.role = 'admin'
           AND (t.expires_at IS NULL OR t.expires_at > $2)",
    ))
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn list_for_user(pool: &Pool, user_id: i64) -> Result<Vec<ApiTokenRow>> {
    let rows = sqlx::query_as::<_, ApiTokenRow>(crate::sq(
        "SELECT * FROM api_tokens WHERE user_id = $1 ORDER BY created_at ASC",
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Update last_used_at to now. Called on each successful authenticated request.
pub async fn touch_last_used(pool: &Pool, id: i64) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "UPDATE api_tokens SET last_used_at = $1 WHERE id = $2",
    ))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// The most recent `last_used_at` across all tokens of a given scope, or `None`
/// if no such token has ever been used. Used to derive an "encoder online"
/// heuristic for the admin queue (a live baitai worker touches its token on
/// every poll / progress post).
pub async fn latest_used_at_for_scope(pool: &Pool, scope: &str) -> Result<Option<i64>> {
    let ts = sqlx::query_scalar::<_, Option<i64>>(crate::sq(
        "SELECT MAX(last_used_at) FROM api_tokens WHERE scope = $1",
    ))
    .bind(scope)
    .fetch_one(pool)
    .await?;
    Ok(ts)
}

pub async fn delete(pool: &Pool, id: i64) -> Result<()> {
    sqlx::query(crate::sq("DELETE FROM api_tokens WHERE id = $1"))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_expired(pool: &Pool) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "DELETE FROM api_tokens WHERE expires_at IS NOT NULL AND expires_at <= $1",
    ))
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    async fn make_user(pool: &Pool, username: &str) -> i64 {
        crate::users::create(pool, username, "$2b$hash", crate::users::Role::User)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_create_and_find_by_hash() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        let id = create(&pool, uid, "CI token", "deadbeef", "user", None)
            .await
            .unwrap();
        assert!(id > 0);

        let tok = find_by_hash(&pool, "deadbeef")
            .await
            .unwrap()
            .expect("must find token");
        assert_eq!(tok.user_id, uid);
        assert_eq!(tok.name, "CI token");
        assert!(tok.last_used_at.is_none());
        assert!(tok.expires_at.is_none());
    }

    #[tokio::test]
    async fn test_expired_token_not_found() {
        let pool = test_database().await;
        let uid = make_user(&pool, "bob").await;
        let past = sakka_content::dates::now_seconds() - 1;
        create(&pool, uid, "old", "expiredhash", "user", Some(past))
            .await
            .unwrap();
        assert!(find_by_hash(&pool, "expiredhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_non_expiring_token_always_valid() {
        let pool = test_database().await;
        let uid = make_user(&pool, "carol").await;
        create(&pool, uid, "forever", "foreverhash", "user", None)
            .await
            .unwrap();
        assert!(find_by_hash(&pool, "foreverhash").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_find_nonexistent_returns_none() {
        let pool = test_database().await;
        assert!(find_by_hash(&pool, "ghost").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_list_for_user_isolates_by_user() {
        let pool = test_database().await;
        let u1 = make_user(&pool, "u1").await;
        let u2 = make_user(&pool, "u2").await;
        create(&pool, u1, "tok1", "hash1", "user", None)
            .await
            .unwrap();
        create(&pool, u1, "tok2", "hash2", "user", None)
            .await
            .unwrap();
        create(&pool, u2, "tok3", "hash3", "user", None)
            .await
            .unwrap();

        let u1_tokens = list_for_user(&pool, u1).await.unwrap();
        assert_eq!(u1_tokens.len(), 2);
        assert!(u1_tokens.iter().all(|t| t.user_id == u1));

        let u2_tokens = list_for_user(&pool, u2).await.unwrap();
        assert_eq!(u2_tokens.len(), 1);
    }

    #[tokio::test]
    async fn test_touch_last_used() {
        let pool = test_database().await;
        let uid = make_user(&pool, "dave").await;
        let id = create(&pool, uid, "tok", "touchhash", "user", None)
            .await
            .unwrap();

        let before = sakka_content::dates::now_seconds();
        touch_last_used(&pool, id).await.unwrap();
        let after = sakka_content::dates::now_seconds();

        let tok = find_by_hash(&pool, "touchhash").await.unwrap().unwrap();
        let lu = tok.last_used_at.expect("last_used_at must be set");
        assert!(lu >= before && lu <= after);
    }

    #[tokio::test]
    async fn test_delete_removes_token() {
        let pool = test_database().await;
        let uid = make_user(&pool, "eve").await;
        let id = create(&pool, uid, "tok", "delhash", "user", None)
            .await
            .unwrap();
        delete(&pool, id).await.unwrap();
        assert!(find_by_hash(&pool, "delhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_delete_nonexistent_is_noop() {
        let pool = test_database().await;
        delete(&pool, 999).await.unwrap();
    }

    #[tokio::test]
    async fn test_delete_expired_removes_only_expired() {
        let pool = test_database().await;
        let uid = make_user(&pool, "frank").await;
        let past = sakka_content::dates::now_seconds() - 1;
        let future = sakka_content::dates::now_seconds() + 9999;
        create(&pool, uid, "expired", "exphash", "user", Some(past))
            .await
            .unwrap();
        create(&pool, uid, "valid", "validhash", "user", Some(future))
            .await
            .unwrap();
        create(&pool, uid, "forever", "forhash", "user", None)
            .await
            .unwrap();

        delete_expired(&pool).await.unwrap();

        assert!(find_by_hash(&pool, "exphash").await.unwrap().is_none());
        assert!(find_by_hash(&pool, "validhash").await.unwrap().is_some());
        assert!(find_by_hash(&pool, "forhash").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_sql_injection_in_token_hash() {
        let pool = test_database().await;
        let uid = make_user(&pool, "grace").await;
        let injection = "'; DROP TABLE api_tokens; --";
        let id = create(&pool, uid, "tok", injection, "user", None)
            .await
            .unwrap();
        let tok = find_by_hash(&pool, injection)
            .await
            .unwrap()
            .expect("must survive injection");
        assert_eq!(tok.id, id);
        assert!(find_by_hash(&pool, "legit").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_unicode_in_name() {
        let pool = test_database().await;
        let uid = make_user(&pool, "heidi").await;
        let name = "CI 🦀 日本語";
        let id = create(&pool, uid, name, "unihash", "user", None)
            .await
            .unwrap();
        let toks = list_for_user(&pool, uid).await.unwrap();
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0].id, id);
        assert_eq!(toks[0].name, name);
    }

    #[tokio::test]
    async fn test_create_with_baitai_scope_round_trips() {
        let pool = test_database().await;
        let uid = make_user(&pool, "ivan").await;
        create(&pool, uid, "encoder", "convhash", "baitai", None)
            .await
            .unwrap();
        let tok = find_by_hash(&pool, "convhash")
            .await
            .unwrap()
            .expect("token");
        assert_eq!(tok.scope, "baitai");
    }

    #[tokio::test]
    async fn latest_used_at_for_scope_returns_max_or_none() {
        let pool = test_database().await;
        let uid = make_user(&pool, "judy").await;

        // No tokens at all → None.
        let ts = latest_used_at_for_scope(&pool, "baitai").await.unwrap();
        assert!(ts.is_none(), "no tokens → None");

        // Two baitai tokens, neither used yet → still None.
        let id1 = create(&pool, uid, "enc-1", "baitai-hash-1", "baitai", None)
            .await
            .unwrap();
        let _id2 = create(&pool, uid, "enc-2", "baitai-hash-2", "baitai", None)
            .await
            .unwrap();
        let ts = latest_used_at_for_scope(&pool, "baitai").await.unwrap();
        assert!(ts.is_none(), "tokens exist but none used → None");

        // Touch one token; now returns Some with a positive timestamp.
        let before = sakka_content::dates::now_seconds();
        touch_last_used(&pool, id1).await.unwrap();
        let after = sakka_content::dates::now_seconds();

        let ts = latest_used_at_for_scope(&pool, "baitai").await.unwrap();
        let ts = ts.expect("used token must yield Some");
        assert!(
            ts >= before && ts <= after,
            "timestamp must be in the touch window"
        );

        // A scope with no matching tokens always returns None.
        let ts_user = latest_used_at_for_scope(&pool, "user").await.unwrap();
        assert!(ts_user.is_none(), "scope with no tokens → None");
    }
}
