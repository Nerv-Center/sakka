//! Share links for private posts, one row per link that may still open its
//! post. The signed token a reader holds carries the row's id; a token whose
//! row is gone opens nothing.
//!
//! A row names the account that made the link. Disabling the account or
//! taking its admin role away deletes its rows, and deleting the account
//! deletes them with it, so access given back later does not bring a link
//! back. A link made with the instance token names no account.
//!
//! What it does not do: store the token, the post or the post's nonce.
//! Rotating the nonce still ends every link of one post.

use crate::authorized::Authorized;
use crate::{Pool, sq};
use anyhow::Result;

/// Store a link that lasts until `expires_at`, made by the account `write`
/// was admitted for, and return the id its token carries. Also deletes the
/// links that have expired.
pub async fn record_authorized(write: &mut Authorized, expires_at: u64) -> Result<String> {
    let id = sakka_auth::generate_token();
    let created_by = write.user_id();
    let tx = write.tx();
    // Another transaction may be ending links of an account. Its rows are left
    // out: waiting for them could deadlock with it.
    #[cfg(feature = "postgres")]
    let expired = "DELETE FROM post_share_links WHERE id IN (
           SELECT id FROM post_share_links WHERE expires_at < $1 FOR UPDATE SKIP LOCKED
         )";
    #[cfg(feature = "sqlite")]
    let expired = "DELETE FROM post_share_links WHERE expires_at < $1";
    sqlx::query(sq(expired))
        .bind(sakka_content::dates::now_seconds())
        .execute(&mut ***tx)
        .await?;
    sqlx::query(sq(
        "INSERT INTO post_share_links (id, created_by, expires_at) VALUES ($1, $2, $3)",
    ))
    .bind(&id)
    .bind(created_by)
    .bind(i64::try_from(expires_at)?)
    .execute(&mut ***tx)
    .await?;
    Ok(id)
}

/// Whether the link `id` may still open its post. The caller has checked the
/// expiry its token carries.
pub async fn is_active(pool: &Pool, id: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(sq(
        "SELECT EXISTS (SELECT 1 FROM post_share_links WHERE id = $1)",
    ))
    .bind(id)
    .fetch_one(pool)
    .await
}

/// End every link `user_id` made.
pub(crate) async fn end_links_of(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: i64,
) -> Result<()> {
    sqlx::query(sq("DELETE FROM post_share_links WHERE created_by = $1"))
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authorized::{Begin, Scope, begin_content};
    use crate::grant_authority::GrantActor;

    async fn record(pool: &Pool, expires_at: u64) -> String {
        let Begin::Granted(mut write) = begin_content(pool, GrantActor::GlobalToken, Scope::Admin)
            .await
            .unwrap()
        else {
            panic!("the instance token may administer the site");
        };
        let id = record_authorized(&mut write, expires_at).await.unwrap();
        write.commit().await.unwrap();
        id
    }

    #[tokio::test]
    async fn recording_a_link_deletes_the_expired_ones() {
        let pool = crate::test_support::pool().await;
        let now = u64::try_from(sakka_content::dates::now_seconds()).unwrap();
        let expired = record(&pool, now - 10).await;
        assert!(is_active(&pool, &expired).await.unwrap());

        let live = record(&pool, now + 3600).await;

        assert!(!is_active(&pool, &expired).await.unwrap());
        assert!(is_active(&pool, &live).await.unwrap());
        assert!(!is_active(&pool, "unknown").await.unwrap());
    }

    /// Taking an account's access away locks its links in an order of its own.
    /// Making a link must not wait for one of them.
    #[cfg(feature = "postgres")]
    #[tokio::test]
    async fn recording_a_link_waits_for_no_link_another_transaction_ends() {
        let pool = crate::test_support::pool().await;
        let now = u64::try_from(sakka_content::dates::now_seconds()).unwrap();
        let expired = record(&pool, now - 10).await;
        let mut other = pool.begin().await.unwrap();
        sqlx::query("DELETE FROM post_share_links WHERE id = $1")
            .bind(&expired)
            .execute(&mut *other)
            .await
            .unwrap();

        let live =
            tokio::time::timeout(std::time::Duration::from_secs(5), record(&pool, now + 3600))
                .await
                .expect("making a link waits for the other transaction");

        other.commit().await.unwrap();
        assert!(!is_active(&pool, &expired).await.unwrap());
        assert!(is_active(&pool, &live).await.unwrap());
    }
}
