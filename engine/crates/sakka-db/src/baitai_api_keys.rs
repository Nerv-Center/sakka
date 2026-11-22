//! baitai's OWN API-key store, decoupled from Sakka's user-scoped `api_tokens`.
//! A key authenticates a CLIENT of baitai by ROLE, not by Sakka user:
//! `submit` (may POST jobs + read status) or `worker` (may claim + report).
//! When baitai extracts into its own service this table moves with it.

use anyhow::Result;

use super::Pool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct BaitaiApiKey {
    pub id: i64,
    pub key_hash: String,
    pub role: String, // "submit" | "worker"
    pub label: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked: bool,
    /// The Sakka account whose read access bounds this key. A submit key
    /// without an owner is refused.
    pub owner_user_id: Option<i64>,
    /// Whether the key may submit unscoped (instance) media.
    pub instance_media: bool,
}

/// Where a submit key may reach, on top of its owner's read access.
pub struct SubmitScope<'a> {
    pub owner_user_id: i64,
    pub spaces: &'a [String],
    pub instance_media: bool,
}

/// Create a submit key owned by `scope.owner_user_id` that reaches the listed
/// spaces and, with `instance_media`, unscoped files. `key_hash` must be
/// `hex(sha256(raw))`. A key with no space and no instance media is refused.
pub async fn create_submit(
    pool: &Pool,
    key_hash: &str,
    label: &str,
    scope: SubmitScope<'_>,
) -> Result<i64> {
    anyhow::ensure!(
        !scope.spaces.is_empty() || scope.instance_media,
        "a submit key needs at least one space or instance media"
    );
    let now = sakka_content::dates::now_seconds();
    let mut tx = crate::begin_write(pool).await?;
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO baitai_api_keys
            (key_hash, role, label, created_at, owner_user_id, instance_media)
         VALUES ($1, 'submit', $2, $3, $4, $5) RETURNING id",
    ))
    .bind(key_hash)
    .bind(label)
    .bind(now)
    .bind(scope.owner_user_id)
    .bind(scope.instance_media)
    .fetch_one(&mut **tx)
    .await?;
    for space in scope.spaces {
        sqlx::query(crate::sq(
            "INSERT INTO baitai_api_key_spaces (key_id, space) VALUES ($1, $2)
             ON CONFLICT DO NOTHING",
        ))
        .bind(id)
        .bind(space)
        .execute(&mut **tx)
        .await?;
    }
    tx.commit().await?;
    Ok(id)
}

/// Insert a key with no owner or scope. `key_hash` must be `hex(sha256(raw))`;
/// raw keys are never stored. A submit key created this way is refused until
/// it is re-created with [`create_submit`]. Returns the new id.
pub async fn create(pool: &Pool, key_hash: &str, role: &str, label: &str) -> Result<i64> {
    let now = sakka_content::dates::now_seconds();
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO baitai_api_keys (key_hash, role, label, created_at) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    ))
    .bind(key_hash)
    .bind(role)
    .bind(label)
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Find a non-revoked key by its hash.
pub async fn find_by_hash(pool: &Pool, key_hash: &str) -> Result<Option<BaitaiApiKey>> {
    let row = sqlx::query_as::<_, BaitaiApiKey>(crate::sq(
        "SELECT * FROM baitai_api_keys WHERE key_hash = $1 AND revoked = $2",
    ))
    .bind(key_hash)
    .bind(false)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// Bump `last_used_at` to now (called on each authenticated request).
pub async fn touch_last_used(pool: &Pool, id: i64) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "UPDATE baitai_api_keys SET last_used_at = $1 WHERE id = $2",
    ))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    #[tokio::test]
    async fn create_find_round_trip_and_role_preserved() {
        let pool = test_database().await;
        let id = create(&pool, "hash-abc", "submit", "sakka").await.unwrap();
        assert!(id > 0);
        let k = find_by_hash(&pool, "hash-abc").await.unwrap().expect("key");
        assert_eq!(k.role, "submit");
        assert_eq!(k.label, "sakka");
        assert!(!k.revoked);
        assert!(k.last_used_at.is_none());
    }

    #[tokio::test]
    async fn find_excludes_revoked_and_unknown() {
        let pool = test_database().await;
        create(&pool, "live", "worker", "w1").await.unwrap();
        assert!(find_by_hash(&pool, "live").await.unwrap().is_some());
        assert!(find_by_hash(&pool, "ghost").await.unwrap().is_none());
        // Revoke and confirm it disappears from lookups.
        sqlx::query(crate::sq(
            "UPDATE baitai_api_keys SET revoked = $1 WHERE key_hash = $2",
        ))
        .bind(true)
        .bind("live")
        .execute(&pool)
        .await
        .unwrap();
        assert!(find_by_hash(&pool, "live").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn touch_sets_last_used() {
        let pool = test_database().await;
        let id = create(&pool, "th", "worker", "w").await.unwrap();
        let before = sakka_content::dates::now_seconds();
        touch_last_used(&pool, id).await.unwrap();
        let k = find_by_hash(&pool, "th").await.unwrap().unwrap();
        assert!(k.last_used_at.unwrap() >= before);
    }

    #[tokio::test]
    async fn submit_key_needs_a_scope_and_records_it() {
        let pool = test_database().await;
        let owner = crate::users::create(&pool, "key-owner", "hash", crate::users::Role::User)
            .await
            .unwrap();
        let none: [String; 0] = [];
        assert!(
            create_submit(
                &pool,
                "unscoped",
                "k",
                SubmitScope {
                    owner_user_id: owner,
                    spaces: &none,
                    instance_media: false,
                },
            )
            .await
            .is_err()
        );
        let spaces = ["news".to_string()];
        let id = create_submit(
            &pool,
            "scoped",
            "k",
            SubmitScope {
                owner_user_id: owner,
                spaces: &spaces,
                instance_media: false,
            },
        )
        .await
        .unwrap();
        let key = find_by_hash(&pool, "scoped").await.unwrap().unwrap();
        assert_eq!(
            (key.id, key.owner_user_id, key.instance_media),
            (id, Some(owner), false)
        );
        let listed: Vec<String> = sqlx::query_scalar(crate::sq(
            "SELECT space FROM baitai_api_key_spaces WHERE key_id = $1",
        ))
        .bind(id)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(listed, ["news"]);
    }
}
