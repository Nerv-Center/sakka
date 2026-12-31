//! Claims on the files of an account that is being deleted. The deletion locks
//! the account, then clears the owner of its files and of the claims on them.
//! A claim's transaction that changes the same rows must wait for the account
//! before it holds one of them.

use super::*;
use crate::test_support::HANG_LIMIT;
use std::future::Future;

/// Run `work` while a transaction deletes `account`: it starts once the
/// deletion has begun and must let the deletion end.
async fn during_deletion<T: Send + 'static>(
    pool: &Pool,
    account: i64,
    work: impl Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    let mut deletion = crate::begin_write(pool).await.unwrap();
    assert!(
        crate::grant_authority::lock_user(&mut deletion, account)
            .await
            .unwrap()
    );
    // As far as PostgreSQL gets with the deletion before it needs a row of a
    // claim: the account is locked against every other lock, and its files
    // belong to nobody.
    #[cfg(feature = "postgres")]
    let holder: i32 = {
        for step in [
            "SELECT id FROM users WHERE id = $1 FOR UPDATE",
            "UPDATE media SET uploaded_by = NULL WHERE uploaded_by = $1",
        ] {
            sqlx::query(step)
                .bind(account)
                .execute(&mut **deletion)
                .await
                .unwrap();
        }
        sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut **deletion)
            .await
            .unwrap()
    };
    let work = tokio::spawn(work);
    #[cfg(feature = "postgres")]
    crate::test_support::wait_until_blocked_by(pool, holder).await;
    #[cfg(feature = "sqlite")]
    tokio::task::yield_now().await;

    tokio::time::timeout(HANG_LIMIT, async {
        sqlx::query(crate::sq("DELETE FROM users WHERE id = $1"))
            .bind(account)
            .execute(&mut **deletion)
            .await?;
        deletion.commit().await
    })
    .await
    .expect("the deletion ends")
    .expect("the deletion succeeds");
    tokio::time::timeout(HANG_LIMIT, work)
        .await
        .expect("the claim ends")
        .unwrap()
}

/// An upload that has its name and not yet its row has nobody to belong to
/// once its account is gone.
#[tokio::test]
async fn an_upload_that_reserves_its_row_does_not_block_the_deletion_of_its_account() {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let user_id = owner(&pool, "deleted-uploader").await;
    let row = media_row(user_id);
    let claim = acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        Some(user_id),
        false,
        false,
        true,
    )
    .await
    .unwrap()
    .unwrap();

    let reserved = during_deletion(&pool, user_id, {
        let row = row.clone();
        async move { reserve_claimed(&row, claim, UploadLimits::default()).await }
    })
    .await
    .expect("the upload gets an answer");
    assert!(matches!(reserved, Reservation::AccountDeleted));
    assert!(!name_taken(&pool, &row.filename).await.unwrap());
}

/// Everything an administrator does with a file of the account changes the
/// claim's row and the file's row, in the opposite order to the deletion.
#[tokio::test]
async fn a_claim_on_a_file_does_not_block_the_deletion_of_its_owner() {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let user_id = owner(&pool, "deleted-owner").await;
    let row = media_row(user_id);
    let (claim, _) = reserve(&pool, &row, Some(user_id), false)
        .await
        .unwrap()
        .unwrap();
    publish(claim, &row, Some(user_id)).await.unwrap();
    let mut claim = acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        None,
        true,
        false,
        false,
    )
    .await
    .unwrap()
    .unwrap();

    let filename = row.filename.clone();
    during_deletion(&pool, user_id, async move {
        let mut tx = claim.transaction().await?;
        crate::media::set_visibility(&mut **tx, &filename, true).await?;
        claim.release(&mut tx, true).await?;
        tx.commit().await?;
        claim.committed();
        Ok(())
    })
    .await
    .expect("the change is made");
    let stored = crate::media::find(&pool, &row.filename)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((stored.uploaded_by, stored.is_private), (None, true));
}
