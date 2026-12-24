//! Whether a file is public after an earlier upload of it ended in doubt.

use super::*;

const NAME: &str = "photo.png";

fn row(owner: i64, is_private: bool) -> MediaRow {
    MediaRow {
        filename: NAME.into(),
        content_type: "image/png".into(),
        size: 8,
        sha256: "photo".into(),
        uploaded_at: 1,
        uploaded_by: Some(owner),
        backend: "local".into(),
        is_private,
        probe_json: None,
    }
}

async fn account(pool: &Pool, name: &str) -> i64 {
    crate::users::create(pool, name, "*", crate::users::Role::User)
        .await
        .unwrap()
}

async fn reserved(pool: &Pool, row: &MediaRow) -> (Claim, Option<MediaRow>) {
    reserve(pool, row, row.uploaded_by, false)
        .await
        .unwrap()
        .expect("the name can be used")
}

/// An upload whose storage did not answer.
async fn fail(pool: &Pool, row: &MediaRow) {
    reserved(pool, row).await.0.uncertain().await.unwrap();
}

/// Whether the file is private after `row` was stored.
async fn private_after(pool: &Pool, row: &MediaRow) -> bool {
    let (claim, _) = reserved(pool, row).await;
    let published = publish(claim, row, row.uploaded_by).await.unwrap();
    let stored = crate::media::find(pool, NAME).await.unwrap().unwrap();
    assert_eq!(stored.is_private, published.is_private);
    assert!(!read_blocked(pool, NAME).await.unwrap());
    published.is_private
}

/// Claims the name as a deletion or a move does.
async fn take(pool: &Pool, owner: i64) -> Claim {
    acquire(pool, &[NAME.into()], Some(owner), false, true, false)
        .await
        .unwrap()
        .expect("the owner may take the name")
}

#[tokio::test]
async fn a_public_file_stays_public_after_failed_public_attempts() {
    for failures in [1, 3] {
        let pool = crate::test_support::pool().await;
        let public = row(account(&pool, "owner").await, false);
        for _ in 0..failures {
            fail(&pool, &public).await;
        }
        assert!(!private_after(&pool, &public).await, "{failures}");
    }
}

#[tokio::test]
async fn an_attempt_that_stored_nothing_leaves_the_retry_public() {
    let pool = crate::test_support::pool().await;
    let public = row(account(&pool, "owner").await, false);
    fail(&pool, &public).await;
    let (claim, previous) = reserved(&pool, &public).await;
    reject(claim, previous.as_ref(), NAME).await.unwrap();
    assert!(!private_after(&pool, &public).await);
}

#[tokio::test]
async fn a_failed_private_attempt_makes_every_later_one_private() {
    for attempts in [
        &[true][..],
        &[true, false],
        &[false, true],
        &[false, true, false],
    ] {
        let pool = crate::test_support::pool().await;
        let owner = account(&pool, "owner").await;
        for &is_private in attempts {
            fail(&pool, &row(owner, is_private)).await;
        }
        assert!(
            private_after(&pool, &row(owner, false)).await,
            "{attempts:?}"
        );
    }
}

#[tokio::test]
async fn a_private_retry_of_a_public_file_is_private() {
    let pool = crate::test_support::pool().await;
    let owner = account(&pool, "owner").await;
    fail(&pool, &row(owner, false)).await;
    assert!(private_after(&pool, &row(owner, true)).await);
}

#[tokio::test]
async fn a_file_made_private_after_the_failed_attempt_stays_private() {
    let pool = crate::test_support::pool().await;
    let public = row(account(&pool, "owner").await, false);
    fail(&pool, &public).await;
    sqlx::query("UPDATE media SET is_private = TRUE")
        .execute(&pool)
        .await
        .unwrap();
    assert!(private_after(&pool, &public).await);
}

#[tokio::test]
async fn after_a_deletion_of_the_failed_file_only_a_private_one_gets_its_name() {
    for failed_private in [false, true] {
        let pool = crate::test_support::pool().await;
        let owner = account(&pool, "owner").await;
        let public = row(owner, false);
        fail(&pool, &row(owner, failed_private)).await;
        let deletion = take(&pool, owner).await;
        crate::media::delete(&pool, NAME).await.unwrap();
        deletion.finish().await.unwrap();
        // A refused upload leaves the name as it was.
        for _ in 0..2 {
            let refused = reserve(&pool, &public, Some(owner), false).await.unwrap();
            assert!(refused.is_none(), "private: {failed_private}");
            assert!(crate::media::find(&pool, NAME).await.unwrap().is_none());
        }
        let other_name = MediaRow {
            filename: "photo-2.png".into(),
            ..public
        };
        let (claim, _) = reserved(&pool, &other_name).await;
        let published = publish(claim, &other_name, Some(owner)).await.unwrap();
        assert!(!published.is_private, "private: {failed_private}");

        assert!(private_after(&pool, &row(owner, true)).await);
    }
}

#[tokio::test]
async fn an_upload_over_a_published_file_in_doubt_is_private() {
    // The file was published at once, or by a retry.
    for failures in [0, 1] {
        let pool = crate::test_support::pool().await;
        let public = row(account(&pool, "owner").await, false);
        for _ in 0..failures {
            fail(&pool, &public).await;
        }
        assert!(!private_after(&pool, &public).await);
        let change = take(&pool, public.uploaded_by.unwrap()).await;
        change.uncertain().await.unwrap();
        assert!(private_after(&pool, &public).await, "{failures}");
    }
}

#[tokio::test]
async fn nobody_else_can_use_the_name_of_a_failed_public_upload() {
    let pool = crate::test_support::pool().await;
    let public = row(account(&pool, "owner").await, false);
    let other = row(account(&pool, "other").await, false);
    fail(&pool, &public).await;
    for admin in [false, true] {
        let taken = reserve(&pool, &other, other.uploaded_by, admin)
            .await
            .unwrap();
        assert!(taken.is_none(), "admin: {admin}");
    }
}
