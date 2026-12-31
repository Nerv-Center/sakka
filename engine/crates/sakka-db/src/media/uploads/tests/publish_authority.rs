//! Publishing an upload whose account or claim changes before it.

use super::*;
use crate::test_support::HANG_LIMIT;

/// Claim the test file as `user_id` and publish it with a credential that was
/// signed out.
async fn publish_signed_out(
    claim: Claim,
    row: MediaRow,
    user_id: i64,
) -> Result<AuthorizedPublish> {
    let actor = UploadActor::Personal {
        user_id,
        presenting_hash: "signed-out",
    };
    publish_authorized(claim, &row, actor, true).await
}

/// A deletion locks the account first and deletes its row last. An upload of
/// that account that starts to publish in between must wait without a lock the
/// deletion needs.
#[tokio::test]
async fn an_upload_waits_for_the_deletion_of_its_account_without_blocking_it() {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(dir.path()).await;
    let user_id = owner(&pool, "deleted-uploader").await;
    let row = media_row(user_id);
    let (claim, _) = reserve(&pool, &row, Some(user_id), false)
        .await
        .unwrap()
        .unwrap();

    let mut deletion = crate::begin_write(&pool).await.unwrap();
    assert!(
        crate::grant_authority::lock_user(&mut deletion, user_id)
            .await
            .unwrap()
    );
    #[cfg(feature = "postgres")]
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut **deletion)
        .await
        .unwrap();
    let publish = tokio::spawn(publish_signed_out(claim, row, user_id));
    #[cfg(feature = "postgres")]
    crate::test_support::wait_until_blocked_by(&pool, holder).await;
    #[cfg(feature = "sqlite")]
    tokio::task::yield_now().await;

    tokio::time::timeout(HANG_LIMIT, async {
        sqlx::query(crate::sq("DELETE FROM users WHERE id = $1"))
            .bind(user_id)
            .execute(&mut **deletion)
            .await?;
        deletion.commit().await
    })
    .await
    .expect("the deletion ends")
    .expect("the deletion succeeds");
    let published = tokio::time::timeout(HANG_LIMIT, publish)
        .await
        .expect("the upload ends")
        .unwrap()
        .expect("the upload gets an answer");
    assert!(matches!(
        published,
        AuthorizedPublish::Refused(_, UploadRefusal::CredentialRevoked)
    ));
}

/// A refusal tells the caller to delete the file by its name, so it must not
/// come once another operation holds the name.
#[tokio::test]
async fn a_refused_upload_that_lost_its_name_is_not_told_to_delete_the_file() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "superseded-uploader").await;
    let row = media_row(user_id);
    let (claim, _) = reserve(&pool, &row, Some(user_id), false)
        .await
        .unwrap()
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET token = 'newer-operation' WHERE filename = $1",
    ))
    .bind(&row.filename)
    .execute(&pool)
    .await
    .unwrap();

    assert!(publish_signed_out(claim, row, user_id).await.is_err());
}
