//! Per-post access control: bit index assignment and user bitmask management.

use super::Pool;

/// Result of admitting a post access grant under current administrator authority.
pub enum AccessGrantAdmission {
    Current(u32),
    Missing,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Assign the post bit and grant a reader access in one current-authority
/// transaction. Password and role changes serialize with the actor user lock.
pub async fn grant_access_authorized(
    pool: &Pool,
    actor: crate::grant_authority::GrantActor<'_>,
    space: &str,
    category: &str,
    slug: &str,
    user_id: i64,
) -> anyhow::Result<AccessGrantAdmission> {
    use crate::grant_authority::GrantStatus;

    let mut tx = crate::content_references::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::CredentialRevoked => return Ok(AccessGrantAdmission::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(AccessGrantAdmission::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    let Some(bit_index) = ensure_bit_index_in(&mut tx, space, category, slug).await? else {
        return Ok(AccessGrantAdmission::Missing);
    };
    crate::grant_authority::lock_user(&mut tx, user_id).await?;
    let mask: Option<Vec<u8>> =
        sqlx::query_scalar(crate::sq("SELECT post_access FROM users WHERE id = $1"))
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    let new_mask = sakka_auth::bitfield::set_bit(mask.as_deref().unwrap_or_default(), bit_index);
    sqlx::query(crate::sq("UPDATE users SET post_access = $1 WHERE id = $2"))
        .bind(&new_mask)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(AccessGrantAdmission::Current(bit_index))
}

/// Result of revoking a reader's private-post access under current authority.
pub enum AccessRevokeAdmission {
    Current,
    Missing,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Clear a reader's access bit while holding the administrator's credential
/// and role through the write. Lock the reader before reading its mask so a
/// concurrent grant cannot be overwritten by a stale mask.
pub async fn revoke_access_authorized(
    pool: &Pool,
    actor: crate::grant_authority::GrantActor<'_>,
    space: &str,
    category: &str,
    slug: &str,
    reader_id: i64,
) -> anyhow::Result<AccessRevokeAdmission> {
    use crate::grant_authority::GrantStatus;

    let mut tx = crate::content_references::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::CredentialRevoked => return Ok(AccessRevokeAdmission::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(AccessRevokeAdmission::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    let bit_index: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT bit_index FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    let Some(bit_index) = bit_index else {
        return Ok(AccessRevokeAdmission::Missing);
    };
    crate::grant_authority::lock_user(&mut tx, reader_id).await?;
    let mask: Option<Vec<u8>> =
        sqlx::query_scalar(crate::sq("SELECT post_access FROM users WHERE id=$1"))
            .bind(reader_id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    let new_mask =
        sakka_auth::bitfield::clear_bit(mask.as_deref().unwrap_or_default(), bit_index as u32);
    let blob: Option<&[u8]> = if new_mask.is_empty() {
        None
    } else {
        Some(&new_mask)
    };
    sqlx::query(crate::sq("UPDATE users SET post_access=$1 WHERE id=$2"))
        .bind(blob)
        .bind(reader_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(AccessRevokeAdmission::Current)
}

/// Result of admitting a private-post link under current administrator authority.
pub enum ShareNonceAdmission {
    Current(String),
    CredentialRevoked,
    AuthorityRevoked,
}

/// Ensure a share nonce in the same transaction that checks the presenting
/// credential and current administrator role. The transaction serializes with
/// password and role changes through the user's row lock.
pub async fn ensure_share_nonce_authorized(
    pool: &Pool,
    actor: crate::grant_authority::GrantActor<'_>,
    space: &str,
    category: &str,
    slug: &str,
) -> anyhow::Result<ShareNonceAdmission> {
    use crate::grant_authority::GrantStatus;

    let mut tx = crate::content_references::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::CredentialRevoked => return Ok(ShareNonceAdmission::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(ShareNonceAdmission::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    let nonce = ensure_share_nonce_in(&mut tx, space, category, slug).await?;
    tx.commit().await?;
    Ok(ShareNonceAdmission::Current(nonce))
}

/// Assign a `bit_index` to a post if it doesn't already have one.
/// Returns the (possibly pre-existing) bit_index.
///
/// Acquires the content writer lock before reading MAX(bit_index), so
/// concurrent callers cannot select the same next index.
pub async fn ensure_bit_index(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<u32, sqlx::Error> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    let bit_index = ensure_bit_index_in(&mut tx, space, category, slug)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    tx.commit().await?;
    Ok(bit_index)
}

async fn ensure_bit_index_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<u32>, sqlx::Error> {
    let existing: Option<Option<i64>> = sqlx::query_scalar(crate::sq(
        "SELECT bit_index FROM posts WHERE space = $1 AND category = $2 AND slug = $3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(&mut **tx)
    .await?;

    let Some(existing) = existing else {
        return Ok(None);
    };
    if let Some(idx) = existing {
        return Ok(Some(idx as u32));
    }

    // Hold the allocation row until the post assignment commits. Its value is
    // monotonic even when a previously granted post is deleted.
    #[cfg(feature = "postgres")]
    let allocator_sql = "SELECT next_bit FROM post_access_allocator WHERE id=1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let allocator_sql = "SELECT next_bit FROM post_access_allocator WHERE id=1";
    let next: i64 = sqlx::query_scalar(crate::sq(allocator_sql))
        .fetch_one(&mut **tx)
        .await?;
    let bit = u32::try_from(next).map_err(|error| sqlx::Error::Decode(Box::new(error)))?;

    sqlx::query(crate::sq(
        "UPDATE post_access_allocator SET next_bit=next_bit+1 WHERE id=1",
    ))
    .execute(&mut **tx)
    .await?;

    let updated = sqlx::query(crate::sq(
        "UPDATE posts SET bit_index = $1 WHERE space = $2 AND category = $3 AND slug = $4",
    ))
    .bind(next)
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }

    Ok(Some(bit))
}

/// Get the `bit_index` for a post, if assigned.
pub async fn get_bit_index(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<u32>, sqlx::Error> {
    let row: Option<(Option<i64>,)> = sqlx::query_as(crate::sq(
        "SELECT bit_index FROM posts WHERE space = $1 AND category = $2 AND slug = $3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;

    Ok(row.and_then(|(idx,)| idx.map(|i| i as u32)))
}

/// Ensure a `share_nonce` exists for a post. Returns the nonce.
pub async fn ensure_share_nonce(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<String, sqlx::Error> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    let nonce = ensure_share_nonce_in(&mut tx, space, category, slug).await?;
    tx.commit().await?;
    Ok(nonce)
}

async fn ensure_share_nonce_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<String, sqlx::Error> {
    let existing: Option<(Option<String>,)> = sqlx::query_as(crate::sq(
        "SELECT share_nonce FROM posts WHERE space = $1 AND category = $2 AND slug = $3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(&mut **tx)
    .await?;

    if let Some((Some(nonce),)) = existing {
        return Ok(nonce);
    }

    let nonce = sakka_auth::generate_token();
    sqlx::query(crate::sq(
        "UPDATE posts SET share_nonce = $1 WHERE space = $2 AND category = $3 AND slug = $4",
    ))
    .bind(&nonce)
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut **tx)
    .await?;

    Ok(nonce)
}

/// Rotate a post's share_nonce, revoking all outstanding share links.
pub async fn rotate_share_nonce(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<String, sqlx::Error> {
    let nonce = sakka_auth::generate_token();
    sqlx::query(crate::sq(
        "UPDATE posts SET share_nonce = $1 WHERE space = $2 AND category = $3 AND slug = $4",
    ))
    .bind(&nonce)
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(pool)
    .await?;

    Ok(nonce)
}

/// Rotate a private-post link nonce while holding the current administrator
/// credential and role through the update. A missing post retains the route's
/// existing successful no-op behavior.
pub async fn rotate_share_nonce_authorized(
    pool: &Pool,
    actor: crate::grant_authority::GrantActor<'_>,
    space: &str,
    category: &str,
    slug: &str,
) -> anyhow::Result<crate::grant_authority::GrantStatus> {
    use crate::grant_authority::GrantStatus;

    let mut tx = crate::content_references::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::Current => {}
        denied => return Ok(denied),
    }
    let nonce = sakka_auth::generate_token();
    sqlx::query(crate::sq(
        "UPDATE posts SET share_nonce=$1 WHERE space=$2 AND category=$3 AND slug=$4",
    ))
    .bind(&nonce)
    .bind(space)
    .bind(category)
    .bind(slug)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(GrantStatus::Current)
}

/// Get the user's post_access bitmask.
pub async fn get_user_mask(pool: &Pool, user_id: i64) -> Result<Vec<u8>, sqlx::Error> {
    let row: Option<(Option<Vec<u8>>,)> =
        sqlx::query_as(crate::sq("SELECT post_access FROM users WHERE id = $1"))
            .bind(user_id)
            .fetch_optional(pool)
            .await?;

    Ok(row.and_then(|(m,)| m).unwrap_or_default())
}

/// Grant a user access to a post (set the bit).
pub async fn grant(pool: &Pool, user_id: i64, bit_index: u32) -> Result<(), sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    let new_mask = sakka_auth::bitfield::set_bit(&mask, bit_index);
    sqlx::query(crate::sq("UPDATE users SET post_access = $1 WHERE id = $2"))
        .bind(&new_mask)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Revoke a user's access to a post (clear the bit).
pub async fn revoke(pool: &Pool, user_id: i64, bit_index: u32) -> Result<(), sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    let new_mask = sakka_auth::bitfield::clear_bit(&mask, bit_index);
    let blob: Option<&[u8]> = if new_mask.is_empty() {
        None
    } else {
        Some(&new_mask)
    };
    sqlx::query(crate::sq("UPDATE users SET post_access = $1 WHERE id = $2"))
        .bind(blob)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Check if a user has access to a post by bit_index.
pub async fn has_access(pool: &Pool, user_id: i64, bit_index: u32) -> Result<bool, sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    Ok(sakka_auth::bitfield::has_bit(&mask, bit_index))
}

/// List all bit_indices a user has access to.
pub async fn list_access(pool: &Pool, user_id: i64) -> Result<Vec<u32>, sqlx::Error> {
    let mask = get_user_mask(pool, user_id).await?;
    Ok(sakka_auth::bitfield::set_indices(&mask))
}

/// Get the share_nonce for a specific post (used by engine API).
pub async fn get_share_nonce(
    pool: &Pool,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(Option<String>,)> = sqlx::query_as(crate::sq(
        "SELECT share_nonce FROM posts WHERE space = $1 AND category = $2 AND slug = $3",
    ))
    .bind(space)
    .bind(category)
    .bind(slug)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|r| r.0))
}

/// List all users that have a non-NULL post_access bitmask.
pub async fn list_users_with_grants(
    pool: &Pool,
) -> Result<Vec<(i64, String, Option<Vec<u8>>)>, sqlx::Error> {
    sqlx::query_as(crate::sq(
        "SELECT id, username, post_access FROM users WHERE post_access IS NOT NULL",
    ))
    .fetch_all(pool)
    .await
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

    fn post_row(space: &str, category: &str, slug: &str) -> crate::posts::PostRow {
        crate::posts::PostRow {
            space: space.into(),
            category: category.into(),
            slug: slug.into(),
            title: slug.into(),
            date: "2026-01-01".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::Public,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 1000,
            author_id: None,
            license: None,
            cover: None,
        }
    }

    // ── ensure_bit_index ──────────────────────────────────────────

    #[tokio::test]
    async fn ensure_bit_index_assigns_zero_to_first_post() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "first"))
            .await
            .unwrap();

        let idx = ensure_bit_index(&pool, "blog", "general", "first")
            .await
            .unwrap();
        assert_eq!(idx, 0);
    }

    #[tokio::test]
    async fn ensure_bit_index_assigns_sequential_indices() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "a"))
            .await
            .unwrap();
        crate::posts::upsert(&pool, &post_row("blog", "general", "b"))
            .await
            .unwrap();

        let idx_a = ensure_bit_index(&pool, "blog", "general", "a")
            .await
            .unwrap();
        let idx_b = ensure_bit_index(&pool, "blog", "general", "b")
            .await
            .unwrap();
        assert_eq!(idx_a, 0);
        assert_eq!(idx_b, 1);
    }

    #[tokio::test]
    async fn ensure_bit_index_is_idempotent() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();

        let first = ensure_bit_index(&pool, "blog", "general", "post")
            .await
            .unwrap();
        let second = ensure_bit_index(&pool, "blog", "general", "post")
            .await
            .unwrap();
        assert_eq!(first, second);
    }

    #[tokio::test]
    async fn deleting_private_post_does_not_grant_its_reader_a_new_post() {
        let pool = test_database().await;
        let mut first = post_row("blog", "general", "first-private");
        first.visibility = sakka_content::content::post_visibility::PostVisibility::Private;
        crate::posts::upsert(&pool, &first).await.unwrap();
        let reader = make_user(&pool, "former-private-reader").await;
        let first_bit = ensure_bit_index(&pool, "blog", "general", "first-private")
            .await
            .unwrap();
        grant(&pool, reader, first_bit).await.unwrap();
        assert!(has_access(&pool, reader, first_bit).await.unwrap());

        crate::posts::delete(&pool, "blog", "general", "first-private")
            .await
            .unwrap();
        let mut second = post_row("blog", "general", "second-private");
        second.visibility = sakka_content::content::post_visibility::PostVisibility::Private;
        crate::posts::upsert(&pool, &second).await.unwrap();
        let second_bit = ensure_bit_index(&pool, "blog", "general", "second-private")
            .await
            .unwrap();

        assert_ne!(
            second_bit, first_bit,
            "a deleted grant bit must not be reused"
        );
        assert!(!has_access(&pool, reader, second_bit).await.unwrap());
    }

    #[tokio::test]
    async fn missing_post_cannot_reserve_a_grant_bit() {
        let pool = test_database().await;
        assert!(
            ensure_bit_index(&pool, "blog", "general", "not-created")
                .await
                .is_err(),
            "a missing post must not yield a bit that a later post can reuse"
        );
    }

    #[tokio::test]
    async fn migration_preserves_bits_from_previously_deleted_posts() {
        let pool = crate::test_support::pool_at_version(116).await;
        let reader = make_user(&pool, "pre-migration-reader").await;
        let mut first = post_row("blog", "general", "deleted-before-upgrade");
        first.visibility = sakka_content::content::post_visibility::PostVisibility::Private;
        crate::posts::upsert(&pool, &first).await.unwrap();
        sqlx::query(crate::sq(
            "UPDATE posts SET bit_index=0 WHERE space=$1 AND category=$2 AND slug=$3",
        ))
        .bind("blog")
        .bind("general")
        .bind("deleted-before-upgrade")
        .execute(&pool)
        .await
        .unwrap();
        grant(&pool, reader, 0).await.unwrap();
        crate::posts::delete(&pool, "blog", "general", "deleted-before-upgrade")
            .await
            .unwrap();

        crate::test_support::finish_migrations(&pool).await;
        let mut second = post_row("blog", "general", "created-after-upgrade");
        second.visibility = sakka_content::content::post_visibility::PostVisibility::Private;
        crate::posts::upsert(&pool, &second).await.unwrap();
        let bit = ensure_bit_index(&pool, "blog", "general", "created-after-upgrade")
            .await
            .unwrap();
        assert!(bit >= 8, "backfill must include stored grant-mask bytes");
        assert!(!has_access(&pool, reader, bit).await.unwrap());
    }

    #[tokio::test]
    async fn concurrent_bit_indices_are_distinct_and_persisted() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "a"))
            .await
            .unwrap();
        crate::posts::upsert(&pool, &post_row("blog", "general", "b"))
            .await
            .unwrap();
        #[cfg(feature = "postgres")]
        let mut blocker = pool.begin().await.unwrap();
        #[cfg(feature = "postgres")]
        sqlx::query("SELECT slug FROM posts FOR UPDATE")
            .fetch_all(&mut *blocker)
            .await
            .unwrap();
        let a_pool = pool.clone();
        let b_pool = pool.clone();
        let a =
            tokio::spawn(async move { ensure_bit_index(&a_pool, "blog", "general", "a").await });
        let b =
            tokio::spawn(async move { ensure_bit_index(&b_pool, "blog", "general", "b").await });
        #[cfg(feature = "postgres")]
        {
            // Hold both post rows until both callers are waiting. Without a
            // writer lock, both have already read the same MAX(bit_index).
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    let waiting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pg_stat_activity WHERE datname=current_database() AND application_name=current_setting('application_name') AND cardinality(pg_blocking_pids(pid)) > 0")
                        .fetch_one(&pool).await.unwrap();
                    if waiting >= 2 { break; }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            }).await.expect("both access-index writers must reach a database lock");
            blocker.commit().await.unwrap();
        }
        let (a, b) = (a.await.unwrap().unwrap(), b.await.unwrap().unwrap());
        assert_ne!(a, b);
        assert_eq!(
            get_bit_index(&pool, "blog", "general", "a").await.unwrap(),
            Some(a)
        );
        assert_eq!(
            get_bit_index(&pool, "blog", "general", "b").await.unwrap(),
            Some(b)
        );
        crate::test_support::cleanup(pool).await;
    }

    // ── get_bit_index ─────────────────────────────────────────────

    #[tokio::test]
    async fn get_bit_index_returns_none_before_ensure() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();

        assert!(
            get_bit_index(&pool, "blog", "general", "post")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn get_bit_index_returns_some_after_ensure() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();

        let expected = ensure_bit_index(&pool, "blog", "general", "post")
            .await
            .unwrap();
        let got = get_bit_index(&pool, "blog", "general", "post")
            .await
            .unwrap();
        assert_eq!(got, Some(expected));
    }

    // ── ensure_share_nonce / get_share_nonce ──────────────────────

    #[tokio::test]
    async fn get_share_nonce_returns_none_initially() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();

        assert!(
            get_share_nonce(&pool, "blog", "general", "post")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn ensure_share_nonce_creates_nonce() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();

        let nonce = ensure_share_nonce(&pool, "blog", "general", "post")
            .await
            .unwrap();
        assert!(!nonce.is_empty());

        let fetched = get_share_nonce(&pool, "blog", "general", "post")
            .await
            .unwrap();
        assert_eq!(fetched, Some(nonce));
    }

    #[tokio::test]
    async fn ensure_share_nonce_is_idempotent() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();

        let first = ensure_share_nonce(&pool, "blog", "general", "post")
            .await
            .unwrap();
        let second = ensure_share_nonce(&pool, "blog", "general", "post")
            .await
            .unwrap();
        assert_eq!(first, second);
    }

    // ── rotate_share_nonce ────────────────────────────────────────

    #[tokio::test]
    async fn rotate_share_nonce_produces_new_value() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();

        let original = ensure_share_nonce(&pool, "blog", "general", "post")
            .await
            .unwrap();
        let rotated = rotate_share_nonce(&pool, "blog", "general", "post")
            .await
            .unwrap();
        assert_ne!(original, rotated);

        let fetched = get_share_nonce(&pool, "blog", "general", "post")
            .await
            .unwrap();
        assert_eq!(fetched, Some(rotated));
    }

    // ── get_user_mask ─────────────────────────────────────────────

    #[tokio::test]
    async fn get_user_mask_empty_for_new_user() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        let mask = get_user_mask(&pool, uid).await.unwrap();
        assert!(mask.is_empty());
    }

    // ── grant + has_access ────────────────────────────────────────

    #[tokio::test]
    async fn grant_enables_access() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();
        let idx = ensure_bit_index(&pool, "blog", "general", "post")
            .await
            .unwrap();

        assert!(!has_access(&pool, uid, idx).await.unwrap());
        grant(&pool, uid, idx).await.unwrap();
        assert!(has_access(&pool, uid, idx).await.unwrap());
    }

    #[tokio::test]
    async fn grant_is_idempotent() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;
        crate::posts::upsert(&pool, &post_row("blog", "general", "post"))
            .await
            .unwrap();
        let idx = ensure_bit_index(&pool, "blog", "general", "post")
            .await
            .unwrap();

        grant(&pool, uid, idx).await.unwrap();
        grant(&pool, uid, idx).await.unwrap();
        assert!(has_access(&pool, uid, idx).await.unwrap());

        // Mask should not grow from double-grant
        let mask = get_user_mask(&pool, uid).await.unwrap();
        assert_eq!(mask.len(), 1);
    }

    // ── revoke + has_access ───────────────────────────────────────

    #[tokio::test]
    async fn revoke_removes_access() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        grant(&pool, uid, 0).await.unwrap();
        assert!(has_access(&pool, uid, 0).await.unwrap());

        revoke(&pool, uid, 0).await.unwrap();
        assert!(!has_access(&pool, uid, 0).await.unwrap());
    }

    #[tokio::test]
    async fn revoke_on_ungranted_bit_is_noop() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        // Should not error even though user has no grants at all
        revoke(&pool, uid, 42).await.unwrap();
        assert!(!has_access(&pool, uid, 42).await.unwrap());
    }

    #[tokio::test]
    async fn revoke_sets_null_when_mask_empty() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        grant(&pool, uid, 0).await.unwrap();
        revoke(&pool, uid, 0).await.unwrap();

        // After revoking the only grant the mask column should be NULL,
        // which get_user_mask returns as an empty vec.
        let mask = get_user_mask(&pool, uid).await.unwrap();
        assert!(mask.is_empty());
    }

    // ── grant multiple + selective revoke ─────────────────────────

    #[tokio::test]
    async fn grant_multiple_posts() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        grant(&pool, uid, 0).await.unwrap();
        grant(&pool, uid, 3).await.unwrap();
        grant(&pool, uid, 7).await.unwrap();

        assert!(has_access(&pool, uid, 0).await.unwrap());
        assert!(has_access(&pool, uid, 3).await.unwrap());
        assert!(has_access(&pool, uid, 7).await.unwrap());
        assert!(!has_access(&pool, uid, 1).await.unwrap());
    }

    #[tokio::test]
    async fn revoke_one_does_not_affect_others() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        grant(&pool, uid, 0).await.unwrap();
        grant(&pool, uid, 5).await.unwrap();
        grant(&pool, uid, 10).await.unwrap();

        revoke(&pool, uid, 5).await.unwrap();

        assert!(has_access(&pool, uid, 0).await.unwrap());
        assert!(!has_access(&pool, uid, 5).await.unwrap());
        assert!(has_access(&pool, uid, 10).await.unwrap());
    }

    // ── list_access ───────────────────────────────────────────────

    #[tokio::test]
    async fn list_access_empty_for_new_user() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        assert!(list_access(&pool, uid).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn list_access_returns_all_granted_indices() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        grant(&pool, uid, 2).await.unwrap();
        grant(&pool, uid, 5).await.unwrap();
        grant(&pool, uid, 11).await.unwrap();

        let mut indices = list_access(&pool, uid).await.unwrap();
        indices.sort();
        assert_eq!(indices, vec![2, 5, 11]);
    }

    #[tokio::test]
    async fn list_access_reflects_revoke() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        grant(&pool, uid, 1).await.unwrap();
        grant(&pool, uid, 4).await.unwrap();
        revoke(&pool, uid, 1).await.unwrap();

        assert_eq!(list_access(&pool, uid).await.unwrap(), vec![4]);
    }

    // ── list_users_with_grants ────────────────────────────────────

    #[tokio::test]
    async fn list_users_with_grants_excludes_users_without_mask() {
        let pool = test_database().await;
        let alice = make_user(&pool, "alice").await;
        let _bob = make_user(&pool, "bob").await;

        grant(&pool, alice, 0).await.unwrap();

        let rows = list_users_with_grants(&pool).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, alice);
        assert_eq!(rows[0].1, "alice");
        assert!(rows[0].2.is_some());
    }

    #[tokio::test]
    async fn list_users_with_grants_empty_after_full_revoke() {
        let pool = test_database().await;
        let uid = make_user(&pool, "alice").await;

        grant(&pool, uid, 0).await.unwrap();
        revoke(&pool, uid, 0).await.unwrap();

        // revoke sets mask to NULL when empty, so user should vanish
        let rows = list_users_with_grants(&pool).await.unwrap();
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn list_users_with_grants_includes_multiple_users() {
        let pool = test_database().await;
        let alice = make_user(&pool, "alice").await;
        let bob = make_user(&pool, "bob").await;

        grant(&pool, alice, 0).await.unwrap();
        grant(&pool, bob, 1).await.unwrap();

        let mut rows = list_users_with_grants(&pool).await.unwrap();
        rows.sort_by_key(|r| r.0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1, "alice");
        assert_eq!(rows[1].1, "bob");
    }

    // ── TOCTOU regression ───────────────────────────────────

    /// Regression: ensure_bit_index must assign distinct indices to
    /// different posts. Before the transaction fix, concurrent calls
    /// could race on SELECT MAX / UPDATE and assign the same index.
    #[tokio::test]
    async fn regression_ensure_bit_index_distinct_for_different_posts() {
        let pool = test_database().await;
        crate::posts::upsert(&pool, &post_row("blog", "a", "post-x"))
            .await
            .unwrap();
        crate::posts::upsert(&pool, &post_row("blog", "a", "post-y"))
            .await
            .unwrap();

        let idx_x = ensure_bit_index(&pool, "blog", "a", "post-x")
            .await
            .unwrap();
        let idx_y = ensure_bit_index(&pool, "blog", "a", "post-y")
            .await
            .unwrap();

        assert_ne!(
            idx_x, idx_y,
            "two distinct posts must receive different bit_index values"
        );
    }
}
