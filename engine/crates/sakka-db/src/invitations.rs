use anyhow::Result;
use super::{Pool, q};

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct InvitationRow {
    pub token_hash:     String,
    pub email:          Option<String>,
    pub role:           String,
    pub invited_by:     Option<i64>,
    pub created_at:     i64,
    pub expires_at:     i64,
    pub used_at:        Option<i64>,
    pub identity_type:  Option<String>,
    pub identity_value: Option<String>,
    pub scope_type:     String,
    pub scope_value:    Option<String>,
    pub max_uses:       i64,
    pub use_count:      i64,
    pub theme:          Option<String>,
    pub message:        Option<String>,
}

/// Parameters for creating an invitation.
pub struct CreateParams<'a> {
    pub token_hash:     &'a str,
    pub email:          Option<&'a str>,
    pub role:           &'a str,
    pub invited_by:     Option<i64>,
    pub ttl_secs:       i64,
    pub identity_type:  Option<&'a str>,
    pub identity_value: Option<&'a str>,
    pub scope_type:     &'a str,
    pub scope_value:    Option<&'a str>,
    pub max_uses:       i64,
    pub theme:          Option<&'a str>,
    pub message:        Option<&'a str>,
}

/// Create an invitation. `token_hash` must be hex(sha256(raw_token)).
pub async fn create(pool: &Pool, p: &CreateParams<'_>) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + p.ttl_secs;

    sqlx::query(
        &q("INSERT INTO invitations
         (token_hash, email, role, invited_by, created_at, expires_at,
          identity_type, identity_value, scope_type, scope_value,
          max_uses, use_count, theme, message)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 0, $12, $13)"),
    )
    .bind(p.token_hash)
    .bind(p.email)
    .bind(p.role)
    .bind(p.invited_by)
    .bind(now)
    .bind(expires_at)
    .bind(p.identity_type)
    .bind(p.identity_value)
    .bind(p.scope_type)
    .bind(p.scope_value)
    .bind(p.max_uses)
    .bind(p.theme)
    .bind(p.message)
    .execute(pool)
    .await?;

    Ok(())
}

/// Find an invitation that is valid: not expired, not fully used.
/// For multi-use tokens, checks `use_count < max_uses` instead of `used_at IS NULL`.
pub async fn find_valid(
    pool:       &Pool,
    token_hash: &str,
) -> Result<Option<InvitationRow>> {
    let now = chrono::Utc::now().timestamp();

    let row = sqlx::query_as::<_, InvitationRow>(
        &q("SELECT * FROM invitations
         WHERE token_hash = $1
           AND use_count < max_uses
           AND expires_at > $2"),
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Atomically claim one use of an invitation.
/// For single-use (max_uses=1): sets used_at and increments use_count.
/// For multi-use: increments use_count, sets used_at only when fully consumed.
///
/// Returns `Some(row)` if valid and successfully claimed, `None` otherwise.
pub async fn claim(pool: &Pool, token_hash: &str) -> Result<Option<InvitationRow>> {
    let now = chrono::Utc::now().timestamp();

    let row = sqlx::query_as::<_, InvitationRow>(
        &q("UPDATE invitations
         SET use_count = use_count + 1,
             used_at = CASE
               WHEN use_count + 1 >= max_uses THEN $1
               ELSE used_at
             END
         WHERE token_hash = $2
           AND use_count < max_uses
           AND expires_at > $3
         RETURNING *"),
    )
    .bind(now)
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Find a valid invitation by identity (for identity-based invitations).
/// Used during registration to match an incoming identity against pending invitations.
pub async fn find_by_identity(
    pool:           &Pool,
    identity_type:  &str,
    identity_value: &str,
) -> Result<Option<InvitationRow>> {
    let now = chrono::Utc::now().timestamp();

    let row = sqlx::query_as::<_, InvitationRow>(
        &q("SELECT * FROM invitations
         WHERE identity_type = $1
           AND identity_value = $2
           AND use_count < max_uses
           AND expires_at > $3
         LIMIT 1"),
    )
    .bind(identity_type)
    .bind(identity_value)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Parameters for updating an existing invitation. All fields optional.
pub struct UpdateParams {
    pub role:           Option<String>,
    pub scope_type:     Option<String>,
    pub scope_value:    Option<String>,
    pub max_uses:       Option<i64>,
    pub theme:          Option<String>,
    pub message:        Option<String>,
}

/// Update an existing invitation. Only non-None fields are changed.
/// Returns the updated row, or None if the invitation doesn't exist.
pub async fn update(
    pool:       &Pool,
    token_hash: &str,
    p:          &UpdateParams,
) -> Result<Option<InvitationRow>> {
    let mut sets = Vec::new();
    let mut binds: Vec<String> = Vec::new();
    let mut param_idx = 1usize;

    if let Some(ref v) = p.role {
        sets.push(format!("role = ${param_idx}"));
        param_idx += 1;
        binds.push(v.clone());
    }
    if let Some(ref v) = p.scope_type {
        sets.push(format!("scope_type = ${param_idx}"));
        param_idx += 1;
        binds.push(v.clone());
    }
    if let Some(ref v) = p.scope_value {
        sets.push(format!("scope_value = ${param_idx}"));
        param_idx += 1;
        binds.push(v.clone());
    }
    if let Some(v) = p.max_uses {
        sets.push(format!("max_uses = ${param_idx}"));
        param_idx += 1;
        binds.push(v.to_string());
    }
    if let Some(ref v) = p.theme {
        sets.push(format!("theme = ${param_idx}"));
        param_idx += 1;
        binds.push(v.clone());
    }
    if let Some(ref v) = p.message {
        sets.push(format!("message = ${param_idx}"));
        param_idx += 1;
        binds.push(v.clone());
    }

    if sets.is_empty() {
        return Ok(sqlx::query_as::<_, InvitationRow>(
            &q("SELECT * FROM invitations WHERE token_hash = $1"),
        )
        .bind(token_hash)
        .fetch_optional(pool)
        .await?);
    }

    let sql = q(&format!(
        "UPDATE invitations SET {} WHERE token_hash = ${param_idx} RETURNING *",
        sets.join(", ")
    ));

    let mut query = sqlx::query_as::<_, InvitationRow>(&sql);
    for b in &binds {
        query = query.bind(b.to_string());
    }
    query = query.bind(token_hash);

    Ok(query.fetch_optional(pool).await?)
}

/// Delete a single invitation by its token hash (revoke). Returns true if it existed.
pub async fn delete_one(pool: &Pool, token_hash: &str) -> Result<bool> {
    let result = sqlx::query(&q("DELETE FROM invitations WHERE token_hash = $1"))
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn delete_expired(pool: &Pool) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(&q("DELETE FROM invitations WHERE expires_at <= $1"))
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

/// List invitations (for the admin UI) with pagination.
pub async fn list(pool: &Pool, limit: i64, offset: i64) -> Result<Vec<InvitationRow>> {
    let rows = sqlx::query_as::<_, InvitationRow>(
        &q("SELECT * FROM invitations ORDER BY created_at DESC LIMIT $1 OFFSET $2"),
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// List invitations restricted to one scope (e.g. scope_type="space",
/// scope_value="tech"), newest first, with pagination. Powers the space-scoped
/// invitation surface so a space-admin only ever sees their own space's invites.
pub async fn list_for_scope(
    pool:        &Pool,
    scope_type:  &str,
    scope_value: &str,
    limit:       i64,
    offset:      i64,
) -> Result<Vec<InvitationRow>> {
    let rows = sqlx::query_as::<_, InvitationRow>(
        &q("SELECT * FROM invitations
            WHERE scope_type = $1 AND scope_value = $2
            ORDER BY created_at DESC
            LIMIT $3 OFFSET $4"),
    )
    .bind(scope_type)
    .bind(scope_value)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Count invitations by status for the admin summary.
pub async fn count_by_status(pool: &Pool) -> Result<StatusCounts> {
    let now = chrono::Utc::now().timestamp();

    let row = sqlx::query_as::<_, StatusCounts>(
        &q("SELECT
           COALESCE(SUM(CASE WHEN use_count < max_uses AND expires_at > $1 THEN 1 ELSE 0 END), 0) AS active,
           COALESCE(SUM(CASE WHEN use_count >= max_uses THEN 1 ELSE 0 END), 0) AS used,
           COALESCE(SUM(CASE WHEN expires_at <= $2 AND use_count < max_uses THEN 1 ELSE 0 END), 0) AS expired
         FROM invitations"),
    )
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct StatusCounts {
    pub active:  i64,
    pub used:    i64,
    pub expired: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct RedemptionRow {
    pub id:          i64,
    pub token_hash:  String,
    pub user_id:     i64,
    pub redeemed_at: i64,
    pub ip_addr:     Option<String>,
}

/// Record that `user_id` redeemed the invitation `token_hash`. One row per
/// redemption — for multi-use invites this is how "who joined via this link"
/// is answered (the invitations counter only has use_count/used_at).
pub async fn record_redemption(
    pool:       &Pool,
    token_hash: &str,
    user_id:    i64,
    ip_addr:    Option<&str>,
) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    sqlx::query(
        &q("INSERT INTO invite_redemptions (token_hash, user_id, redeemed_at, ip_addr)
         VALUES ($1, $2, $3, $4)"),
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(now)
    .bind(ip_addr)
    .execute(pool)
    .await?;
    Ok(())
}

/// List redemptions for one invitation, newest first.
pub async fn list_redemptions(pool: &Pool, token_hash: &str) -> Result<Vec<RedemptionRow>> {
    let rows = sqlx::query_as::<_, RedemptionRow>(
        &q("SELECT * FROM invite_redemptions WHERE token_hash = $1
            ORDER BY redeemed_at DESC, id DESC"),
    )
    .bind(token_hash)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct RedeemerRow {
    pub user_id:     i64,
    pub username:    String,
    pub redeemed_at: i64,
}

/// List the redeemers of one invitation with usernames resolved (one indexed
/// join). Powers the instance oversight "Redeemed by" column.
pub async fn list_redeemers(pool: &Pool, token_hash: &str) -> Result<Vec<RedeemerRow>> {
    let rows = sqlx::query_as::<_, RedeemerRow>(
        &q("SELECT ir.user_id AS user_id, u.username AS username, ir.redeemed_at AS redeemed_at \
            FROM invite_redemptions ir JOIN users u ON u.id = ir.user_id \
            WHERE ir.token_hash = $1 ORDER BY ir.redeemed_at DESC"),
    )
    .bind(token_hash)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init_in_memory;

    async fn make_user(pool: &Pool) -> i64 {
        crate::users::create(pool, "inviter", "$2b$hash", crate::users::Role::Admin)
            .await
            .unwrap()
    }

    fn default_params(token_hash: &str) -> CreateParams<'_> {
        CreateParams {
            token_hash,
            email: None,
            role: "author",
            invited_by: None,
            ttl_secs: 3600,
            identity_type: None,
            identity_value: None,
            scope_type: "site",
            scope_value: None,
            max_uses: 1,
            theme: None,
            message: None,
        }
    }

    #[tokio::test]
    async fn test_create_and_find_valid() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        let p = CreateParams {
            email: Some("user@example.com"),
            invited_by: Some(uid),
            ..default_params("goodhash")
        };
        create(&pool, &p).await.unwrap();
        let inv = find_valid(&pool, "goodhash").await.unwrap().expect("must find invitation");
        assert_eq!(inv.email.as_deref(), Some("user@example.com"));
        assert_eq!(inv.role, "author");
        assert!(inv.used_at.is_none());
        assert_eq!(inv.scope_type, "site");
        assert_eq!(inv.max_uses, 1);
        assert_eq!(inv.use_count, 0);
    }

    #[tokio::test]
    async fn test_expired_invitation_not_found() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams { ttl_secs: -1, ..default_params("exphash") };
        create(&pool, &p).await.unwrap();
        assert!(find_valid(&pool, "exphash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_used_invitation_not_found() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, &default_params("usedhash")).await.unwrap();
        claim(&pool, "usedhash").await.unwrap();
        assert!(find_valid(&pool, "usedhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_claim_then_find_valid_returns_none() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams { email: Some("a@b.com"), role: "editor", ..default_params("markhash") };
        create(&pool, &p).await.unwrap();
        assert!(find_valid(&pool, "markhash").await.unwrap().is_some());
        let claimed = claim(&pool, "markhash").await.unwrap();
        assert!(claimed.is_some(), "claim must return the invitation");
        let c = claimed.unwrap();
        assert!(c.used_at.is_some(), "single-use claimed invitation must have used_at set");
        assert_eq!(c.use_count, 1);
        assert!(find_valid(&pool, "markhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_multi_use_token() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams { max_uses: 3, ..default_params("multihash") };
        create(&pool, &p).await.unwrap();

        // First two claims should succeed and keep the token valid
        let c1 = claim(&pool, "multihash").await.unwrap().unwrap();
        assert_eq!(c1.use_count, 1);
        assert!(c1.used_at.is_none(), "multi-use not fully consumed yet");
        assert!(find_valid(&pool, "multihash").await.unwrap().is_some());

        let c2 = claim(&pool, "multihash").await.unwrap().unwrap();
        assert_eq!(c2.use_count, 2);
        assert!(c2.used_at.is_none());
        assert!(find_valid(&pool, "multihash").await.unwrap().is_some());

        // Third claim fully consumes
        let c3 = claim(&pool, "multihash").await.unwrap().unwrap();
        assert_eq!(c3.use_count, 3);
        assert!(c3.used_at.is_some(), "fully consumed — used_at must be set");
        assert!(find_valid(&pool, "multihash").await.unwrap().is_none());

        // Fourth claim fails
        assert!(claim(&pool, "multihash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_identity_based_invitation() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams {
            identity_type: Some("email"),
            identity_value: Some("alice@example.com"),
            ..default_params("idhash")
        };
        create(&pool, &p).await.unwrap();

        let found = find_by_identity(&pool, "email", "alice@example.com").await.unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap().token_hash, "idhash");

        // Wrong identity should not find it
        let nope = find_by_identity(&pool, "email", "bob@example.com").await.unwrap();
        assert!(nope.is_none());
    }

    #[tokio::test]
    async fn test_scoped_invitation() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams {
            scope_type: "space",
            scope_value: Some("tech"),
            ..default_params("scopehash")
        };
        create(&pool, &p).await.unwrap();
        let inv = find_valid(&pool, "scopehash").await.unwrap().unwrap();
        assert_eq!(inv.scope_type, "space");
        assert_eq!(inv.scope_value.as_deref(), Some("tech"));
    }

    #[tokio::test]
    async fn test_theme_and_message() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams {
            theme: Some("prism"),
            message: Some("Welcome aboard!"),
            ..default_params("themehash")
        };
        create(&pool, &p).await.unwrap();
        let inv = find_valid(&pool, "themehash").await.unwrap().unwrap();
        assert_eq!(inv.theme.as_deref(), Some("prism"));
        assert_eq!(inv.message.as_deref(), Some("Welcome aboard!"));
    }

    #[tokio::test]
    async fn test_delete_expired_removes_only_expired() {
        let pool = init_in_memory().await.unwrap();
        let p1 = CreateParams { ttl_secs: -1, ..default_params("exphash2") };
        create(&pool, &p1).await.unwrap();
        create(&pool, &default_params("validhash")).await.unwrap();

        delete_expired(&pool).await.unwrap();

        assert!(find_valid(&pool, "exphash2").await.unwrap().is_none());
        assert!(find_valid(&pool, "validhash").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_list_all() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, &default_params("h1")).await.unwrap();
        let p2 = CreateParams { role: "editor", ..default_params("h2") };
        create(&pool, &p2).await.unwrap();

        let invs = list(&pool, 1000, 0).await.unwrap();
        assert_eq!(invs.len(), 2);
    }

    #[tokio::test]
    async fn test_count_by_status() {
        let pool = init_in_memory().await.unwrap();
        // Active
        create(&pool, &default_params("active1")).await.unwrap();
        create(&pool, &default_params("active2")).await.unwrap();
        // Used
        create(&pool, &default_params("used1")).await.unwrap();
        claim(&pool, "used1").await.unwrap();
        // Expired
        let exp = CreateParams { ttl_secs: -1, ..default_params("exp1") };
        create(&pool, &exp).await.unwrap();

        let counts = count_by_status(&pool).await.unwrap();
        assert_eq!(counts.active, 2);
        assert_eq!(counts.used, 1);
        assert_eq!(counts.expired, 1);
    }

    #[tokio::test]
    async fn test_claim_is_atomic_no_double_use() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, &default_params("atomichash")).await.unwrap();

        let first = claim(&pool, "atomichash").await.unwrap();
        assert!(first.is_some(), "first claim must succeed");

        let second = claim(&pool, "atomichash").await.unwrap();
        assert!(second.is_none(), "second claim must fail — invitation already consumed");
    }

    #[tokio::test]
    async fn test_claim_expired_returns_none() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams { ttl_secs: -1, ..default_params("expclaimhash") };
        create(&pool, &p).await.unwrap();
        assert!(claim(&pool, "expclaimhash").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_claim_nonexistent_returns_none() {
        let pool = init_in_memory().await.unwrap();
        assert!(claim(&pool, "ghost").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_list_pagination() {
        let pool = init_in_memory().await.unwrap();
        for i in 0..5 {
            create(&pool, &default_params(&format!("page{i}"))).await.unwrap();
        }

        let page1 = list(&pool, 2, 0).await.unwrap();
        assert_eq!(page1.len(), 2);

        let page2 = list(&pool, 2, 2).await.unwrap();
        assert_eq!(page2.len(), 2);

        let page3 = list(&pool, 2, 4).await.unwrap();
        assert_eq!(page3.len(), 1);

        let empty = list(&pool, 10, 100).await.unwrap();
        assert!(empty.is_empty());
    }

    #[tokio::test]
    async fn test_sql_injection_in_token_hash() {
        let pool = init_in_memory().await.unwrap();
        let injection = "'; DROP TABLE invitations; --";
        create(&pool, &default_params(injection)).await.unwrap();
        let inv = find_valid(&pool, injection).await.unwrap().expect("must survive injection");
        assert_eq!(inv.token_hash, injection);
    }

    #[tokio::test]
    async fn test_unicode_in_email() {
        let pool = init_in_memory().await.unwrap();
        let p = CreateParams { email: Some("用户@example.日本語"), ..default_params("unihash") };
        create(&pool, &p).await.unwrap();
        let inv = find_valid(&pool, "unihash").await.unwrap().unwrap();
        assert_eq!(inv.email.as_deref(), Some("用户@example.日本語"));
    }

    // ── Update tests ──

    #[tokio::test]
    async fn test_update_role() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, &default_params("upd1")).await.unwrap();

        let inv = update(&pool, "upd1", &UpdateParams {
            role: Some("admin".into()),
            scope_type: None, scope_value: None, max_uses: None, theme: None, message: None,
        }).await.unwrap().unwrap();
        assert_eq!(inv.role, "admin");

        // Other fields unchanged
        assert_eq!(inv.scope_type, "site");
        assert_eq!(inv.max_uses, 1);
    }

    #[tokio::test]
    async fn test_update_multiple_fields() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, &default_params("upd2")).await.unwrap();

        let inv = update(&pool, "upd2", &UpdateParams {
            role: Some("editor".into()),
            scope_type: Some("space".into()),
            scope_value: Some("blog".into()),
            max_uses: Some(10),
            theme: Some("dark".into()),
            message: Some("Welcome!".into()),
        }).await.unwrap().unwrap();

        assert_eq!(inv.role, "editor");
        assert_eq!(inv.scope_type, "space");
        assert_eq!(inv.scope_value.as_deref(), Some("blog"));
        assert_eq!(inv.max_uses, 10);
        assert_eq!(inv.theme.as_deref(), Some("dark"));
        assert_eq!(inv.message.as_deref(), Some("Welcome!"));
    }

    #[tokio::test]
    async fn test_update_no_fields_returns_existing() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, &default_params("upd3")).await.unwrap();

        let inv = update(&pool, "upd3", &UpdateParams {
            role: None, scope_type: None, scope_value: None,
            max_uses: None, theme: None, message: None,
        }).await.unwrap().unwrap();
        assert_eq!(inv.role, "author"); // unchanged default
    }

    #[tokio::test]
    async fn test_update_nonexistent_returns_none() {
        let pool = init_in_memory().await.unwrap();

        let inv = update(&pool, "doesnotexist", &UpdateParams {
            role: Some("admin".into()),
            scope_type: None, scope_value: None, max_uses: None, theme: None, message: None,
        }).await.unwrap();
        assert!(inv.is_none());
    }

    #[tokio::test]
    async fn test_delete_one_removes_invitation() {
        let pool = init_in_memory().await.unwrap();
        create(&pool, &default_params("del1")).await.unwrap();
        assert!(find_valid(&pool, "del1").await.unwrap().is_some());

        let found = delete_one(&pool, "del1").await.unwrap();
        assert!(found, "delete_one must return true for existing invitation");
        assert!(find_valid(&pool, "del1").await.unwrap().is_none());

        // Second delete returns false (already gone)
        let found2 = delete_one(&pool, "del1").await.unwrap();
        assert!(!found2, "delete_one must return false when invitation is already deleted");
    }

    #[tokio::test]
    async fn test_delete_one_nonexistent_returns_false() {
        let pool = init_in_memory().await.unwrap();
        let found = delete_one(&pool, "nosuchhash").await.unwrap();
        assert!(!found);
    }

    #[tokio::test]
    async fn test_record_and_list_redemptions() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await;
        create(&pool, &default_params("redeemhash")).await.unwrap();

        // No redemptions yet.
        assert!(list_redemptions(&pool, "redeemhash").await.unwrap().is_empty());

        // Record one redemption.
        record_redemption(&pool, "redeemhash", uid, Some("203.0.113.7")).await.unwrap();

        let rows = list_redemptions(&pool, "redeemhash").await.unwrap();
        assert_eq!(rows.len(), 1, "exactly one redemption recorded");
        assert_eq!(rows[0].token_hash, "redeemhash");
        assert_eq!(rows[0].user_id, uid);
        assert_eq!(rows[0].ip_addr.as_deref(), Some("203.0.113.7"));
        assert!(rows[0].redeemed_at > 0, "redeemed_at must be a real timestamp");
    }

    #[tokio::test]
    async fn test_list_redeemers_resolves_usernames() {
        let pool = init_in_memory().await.unwrap();
        let uid = make_user(&pool).await; // username "inviter"
        create(&pool, &default_params("rdz")).await.unwrap();
        record_redemption(&pool, "rdz", uid, None).await.unwrap();

        let redeemers = list_redeemers(&pool, "rdz").await.unwrap();
        assert_eq!(redeemers.len(), 1);
        assert_eq!(redeemers[0].user_id, uid);
        assert_eq!(redeemers[0].username, "inviter");
    }

    #[tokio::test]
    async fn test_list_for_scope_filters_to_space() {
        let pool = init_in_memory().await.unwrap();
        // Two space-scoped invites for "tech", one for "cooking", one site-wide.
        create(&pool, &CreateParams { scope_type: "space", scope_value: Some("tech"),    ..default_params("t1") }).await.unwrap();
        create(&pool, &CreateParams { scope_type: "space", scope_value: Some("tech"),    ..default_params("t2") }).await.unwrap();
        create(&pool, &CreateParams { scope_type: "space", scope_value: Some("cooking"), ..default_params("c1") }).await.unwrap();
        create(&pool, &default_params("site1")).await.unwrap();

        let tech = list_for_scope(&pool, "space", "tech", 100, 0).await.unwrap();
        assert_eq!(tech.len(), 2, "only the two tech invites");
        assert!(tech.iter().all(|r| r.scope_value.as_deref() == Some("tech")));

        let cooking = list_for_scope(&pool, "space", "cooking", 100, 0).await.unwrap();
        assert_eq!(cooking.len(), 1);
    }
}
