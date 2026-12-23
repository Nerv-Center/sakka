//! baitai's OWN API-key store, decoupled from Sakka's user-scoped `api_tokens`.
//! A key authenticates a CLIENT of baitai by ROLE, not by Sakka user:
//! `submit` (may POST jobs + read status) or `worker` (may claim + report).
//! When baitai extracts into its own service this table moves with it.

use anyhow::Result;

use super::Pool;
use crate::grant_authority::{GrantError, WriteActor};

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
    /// without an owner reaches what an anonymous caller can read.
    pub owner_user_id: Option<i64>,
    /// Whether the key may submit unscoped (instance) media.
    pub instance_media: bool,
    /// The stored [`SpaceScope`].
    pub space_scope: String,
}

/// Which spaces a submit key reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceScope {
    /// The spaces listed for the key, where its owner can read the media.
    Listed,
    /// Every space, where the key's owner can read the media.
    OwnerReadable,
}

impl SpaceScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Listed => "listed",
            Self::OwnerReadable => "owner_readable",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        [Self::Listed, Self::OwnerReadable]
            .into_iter()
            .find(|scope| scope.as_str() == stored)
    }
}

/// Where a submit key may reach, on top of its owner's read access.
pub struct SubmitScope<'a> {
    pub owner_user_id: i64,
    /// The listed spaces; only a [`SpaceScope::Listed`] key has any.
    pub spaces: &'a [String],
    pub space_scope: SpaceScope,
    pub instance_media: bool,
}

impl SubmitScope<'_> {
    /// Refuse a scope that reaches nothing or lists spaces it does not use.
    fn ensure_grantable(&self) -> Result<()> {
        match self.space_scope {
            SpaceScope::OwnerReadable => anyhow::ensure!(
                self.spaces.is_empty(),
                "a key reaching every space lists no spaces"
            ),
            SpaceScope::Listed => anyhow::ensure!(
                !self.spaces.is_empty() || self.instance_media,
                "a submit key needs a space, all spaces or instance media"
            ),
        }
        Ok(())
    }
}

/// Refuse an owner whose account is disabled. The account stays locked until
/// `tx` ends, before any key is written, the order a disable takes them in: a
/// disable either refuses the key here or revokes it afterwards.
async fn ensure_owner_enabled(tx: &mut crate::WriteTransaction, owner: i64) -> Result<()> {
    match WriteActor::enabled_requester(tx, owner).await {
        Ok(_) => Ok(()),
        Err(GrantError::Storage(error)) => Err(error),
        Err(GrantError::Denied | GrantError::Hidden | GrantError::CredentialRevoked) => {
            anyhow::bail!(
                "the owner's account is disabled; enable the account or choose another owner"
            )
        }
    }
}

/// Create a submit key owned by `scope.owner_user_id` reaching `scope`.
/// `key_hash` must be `hex(sha256(raw))`. A scope that reaches nothing and an
/// owner whose account is disabled are refused.
pub async fn create_submit(
    pool: &Pool,
    key_hash: &str,
    label: &str,
    scope: SubmitScope<'_>,
) -> Result<i64> {
    scope.ensure_grantable()?;
    let now = sakka_content::dates::now_seconds();
    let mut tx = crate::begin_write(pool).await?;
    ensure_owner_enabled(&mut tx, scope.owner_user_id).await?;
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO baitai_api_keys
            (key_hash, role, label, created_at, owner_user_id, space_scope, instance_media)
         VALUES ($1, 'submit', $2, $3, $4, $5, $6) RETURNING id",
    ))
    .bind(key_hash)
    .bind(label)
    .bind(now)
    .bind(scope.owner_user_id)
    .bind(scope.space_scope.as_str())
    .bind(scope.instance_media)
    .fetch_one(&mut **tx)
    .await?;
    insert_spaces(&mut tx, id, scope.spaces).await?;
    tx.commit().await?;
    Ok(id)
}

async fn insert_spaces(tx: &mut crate::WriteTransaction, id: i64, spaces: &[String]) -> Result<()> {
    for space in spaces {
        sqlx::query(crate::sq(
            "INSERT INTO baitai_api_key_spaces (key_id, space) VALUES ($1, $2)
             ON CONFLICT DO NOTHING",
        ))
        .bind(id)
        .bind(space)
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}

/// What [`set_scope`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum SetScope {
    Updated,
    NotFound,
    WorkerKey,
    Revoked,
}

/// Replace submit key `id`'s owner and whole scope in one write transaction.
/// Worker keys, revoked keys and unknown ids are left unchanged, and so is
/// every key when `scope` reaches nothing or its owner's account is disabled.
pub async fn set_scope(pool: &Pool, id: i64, scope: SubmitScope<'_>) -> Result<SetScope> {
    scope.ensure_grantable()?;
    let mut tx = crate::begin_write(pool).await?;
    ensure_owner_enabled(&mut tx, scope.owner_user_id).await?;
    let key = sqlx::query_as::<_, (String, bool)>(crate::sq(
        "SELECT role, revoked FROM baitai_api_keys WHERE id = $1",
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let outcome = match key {
        None => return Ok(SetScope::NotFound),
        Some((role, _)) if role != "submit" => return Ok(SetScope::WorkerKey),
        Some((_, true)) => return Ok(SetScope::Revoked),
        Some(_) => SetScope::Updated,
    };
    sqlx::query(crate::sq(
        "UPDATE baitai_api_keys SET owner_user_id = $1, space_scope = $2, instance_media = $3
         WHERE id = $4",
    ))
    .bind(scope.owner_user_id)
    .bind(scope.space_scope.as_str())
    .bind(scope.instance_media)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(crate::sq(
        "DELETE FROM baitai_api_key_spaces WHERE key_id = $1",
    ))
    .bind(id)
    .execute(&mut **tx)
    .await?;
    insert_spaces(&mut tx, id, scope.spaces).await?;
    tx.commit().await?;
    Ok(outcome)
}

/// A key as `sakka baitai-key list` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyListing {
    pub id: i64,
    pub role: String,
    pub label: String,
    pub revoked: bool,
    /// The owner's username; `None` when the key has no owner.
    pub owner: Option<String>,
    pub space_scope: SpaceScope,
    /// Listed spaces in name order.
    pub spaces: Vec<String>,
    pub instance_media: bool,
}

/// Every key, revoked ones included, in id order.
pub async fn list(pool: &Pool) -> Result<Vec<KeyListing>> {
    let rows =
        sqlx::query_as::<_, (i64, String, String, bool, Option<String>, String, bool)>(crate::sq(
            "SELECT k.id, k.role, k.label, k.revoked, u.username, k.space_scope, k.instance_media
               FROM baitai_api_keys k LEFT JOIN users u ON u.id = k.owner_user_id
              ORDER BY k.id",
        ))
        .fetch_all(pool)
        .await?;
    let spaces = sqlx::query_as::<_, (i64, String)>(crate::sq(
        "SELECT key_id, space FROM baitai_api_key_spaces ORDER BY key_id, space",
    ))
    .fetch_all(pool)
    .await?;
    let mut by_key: std::collections::HashMap<i64, Vec<String>> = std::collections::HashMap::new();
    for (key, space) in spaces {
        by_key.entry(key).or_default().push(space);
    }
    rows.into_iter()
        .map(
            |(id, role, label, revoked, owner, space_scope, instance_media)| {
                let space_scope = SpaceScope::parse(&space_scope).ok_or_else(|| {
                    anyhow::anyhow!("key {id} has unknown space scope '{space_scope}'")
                })?;
                Ok(KeyListing {
                    spaces: by_key.remove(&id).unwrap_or_default(),
                    id,
                    role,
                    label,
                    revoked,
                    owner,
                    space_scope,
                    instance_media,
                })
            },
        )
        .collect()
}

/// Insert a key with no owner or scope. `key_hash` must be `hex(sha256(raw))`;
/// raw keys are never stored. A submit key created this way is refused until
/// [`set_scope`] gives it an owner and scope. Returns the new id.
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

/// SQL condition: the account in column `owner` is not disabled. Holds for a
/// key without an owner.
pub(crate) fn owner_not_disabled(owner: &str) -> String {
    format!("NOT EXISTS (SELECT 1 FROM users ku WHERE ku.id = {owner} AND ku.disabled = TRUE)")
}

/// Find a non-revoked key by its hash. A key whose owner is disabled is not
/// found.
pub async fn find_by_hash(pool: &Pool, key_hash: &str) -> Result<Option<BaitaiApiKey>> {
    let row = sqlx::query_as::<_, BaitaiApiKey>(crate::sq(&format!(
        "SELECT * FROM baitai_api_keys WHERE key_hash = $1 AND revoked = $2 AND {}",
        owner_not_disabled("owner_user_id")
    )))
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
                    space_scope: SpaceScope::Listed,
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
                space_scope: SpaceScope::Listed,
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

    fn every_space(owner_user_id: i64) -> SubmitScope<'static> {
        SubmitScope {
            owner_user_id,
            spaces: &[],
            space_scope: SpaceScope::OwnerReadable,
            instance_media: true,
        }
    }

    async fn keys(pool: &Pool) -> Vec<(String, Option<i64>)> {
        sqlx::query_as("SELECT key_hash, owner_user_id FROM baitai_api_keys ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_disabled_account_gets_no_submit_key() {
        let pool = test_database().await;
        let [ana, bo] = ["ana", "bo"].map(|name| {
            let pool = pool.clone();
            async move {
                crate::users::create(&pool, name, "hash", crate::users::Role::User)
                    .await
                    .unwrap()
            }
        });
        let (ana, bo) = (ana.await, bo.await);
        let id = create_submit(&pool, "ana-key", "k", every_space(ana))
            .await
            .unwrap();
        sqlx::query(crate::sq("UPDATE users SET disabled = TRUE WHERE id = $1"))
            .bind(bo)
            .execute(&pool)
            .await
            .unwrap();

        let created = create_submit(&pool, "bo-key", "k", every_space(bo)).await;
        assert!(created.unwrap_err().to_string().contains("is disabled"));
        let moved = set_scope(&pool, id, every_space(bo)).await;
        assert!(moved.unwrap_err().to_string().contains("is disabled"));
        assert_eq!(keys(&pool).await, [("ana-key".to_string(), Some(ana))]);
    }

    /// The account is being disabled in a transaction that has not committed.
    #[tokio::test]
    async fn a_submit_key_waits_for_a_running_disable_of_its_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let pool = crate::test_support::concurrent_pool(tmp.path()).await;
        let owner = crate::users::create(&pool, "ana", "hash", crate::users::Role::User)
            .await
            .unwrap();
        let mut disable = crate::begin_write(&pool).await.unwrap();
        sqlx::query("UPDATE users SET disabled = TRUE")
            .execute(&mut **disable)
            .await
            .unwrap();
        let (created, ()) = tokio::time::timeout(crate::test_support::HANG_LIMIT, async {
            tokio::join!(
                create_submit(&pool, "late", "k", every_space(owner)),
                async { disable.commit().await.unwrap() },
            )
        })
        .await
        .unwrap();
        assert!(created.is_err());
        assert!(keys(&pool).await.is_empty());
        crate::test_support::cleanup(pool).await;
    }
}
