//! Revisions survive deletion and derivative writes cannot advance a source.

use super::*;
use crate::media::{MediaRow, uploads};

async fn indexed() -> (Pool, MediaRow) {
    let pool = crate::test_support::pool().await;
    let owner = crate::users::create(&pool, "owner", "*", crate::users::Role::User)
        .await
        .unwrap();
    let row = MediaRow {
        filename: "photo.png".into(),
        content_type: "image/png".into(),
        size: 8,
        sha256: "original".into(),
        uploaded_at: 1,
        uploaded_by: Some(owner),
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    crate::media::upsert(&pool, &row).await.unwrap();
    (pool, row)
}

#[tokio::test]
async fn legacy_revision_is_stable_and_original_claims_leave_durable_tombstones() {
    let pool = crate::test_support::pool().await;
    assert_eq!(get(&pool, "legacy.png").await.unwrap(), None);
    let original = ensure(&pool, "legacy.png").await.unwrap();
    assert_eq!(ensure(&pool, "legacy.png").await.unwrap(), original);
    let delete = uploads::acquire(&pool, &["legacy.png".into()], None, true, true, false)
        .await
        .unwrap()
        .unwrap();
    let deleted = get(&pool, "legacy.png").await.unwrap().unwrap();
    assert_ne!(deleted, original);
    delete.finish().await.unwrap();
    assert_eq!(
        get(&pool, "legacy.png").await.unwrap().as_deref(),
        Some(deleted.as_str())
    );
    let reuse = uploads::acquire(&pool, &["legacy.png".into()], None, true, false, false)
        .await
        .unwrap()
        .unwrap();
    let replacement = get(&pool, "legacy.png").await.unwrap().unwrap();
    assert_ne!(replacement, deleted);
    reuse.finish().await.unwrap();
    assert_eq!(
        get(&pool, "legacy.png").await.unwrap().as_deref(),
        Some(replacement.as_str())
    );
}

#[tokio::test]
async fn sibling_derivatives_preserve_source_revision_and_verified_readability() {
    let (pool, row) = indexed().await;
    let revision = ensure(&pool, &row.filename).await.unwrap();
    assert!(
        uploads::acquire_for_version(&pool, &row.filename, &revision, "different")
            .await
            .unwrap()
            .is_none()
    );
    for _ in 0..2 {
        let derivative =
            uploads::acquire_for_version(&pool, &row.filename, &revision, &row.backend)
                .await
                .unwrap()
                .unwrap();
        assert!(!uploads::read_blocked(&pool, &row.filename).await.unwrap());
        assert!(
            uploads::acquire_for_version(&pool, &row.filename, &revision, &row.backend)
                .await
                .unwrap()
                .is_none()
        );
        derivative.finish().await.unwrap();
        assert_eq!(
            get(&pool, &row.filename).await.unwrap().as_deref(),
            Some(revision.as_str())
        );
    }
    let changed = uploads::acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        row.uploaded_by,
        false,
        true,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    changed.finish().await.unwrap();
    assert!(
        uploads::acquire_for_version(&pool, &row.filename, &revision, &row.backend)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn uncertain_output_cannot_reopen_the_same_revision() {
    let (pool, row) = indexed().await;
    let revision = ensure(&pool, &row.filename).await.unwrap();
    let claim = uploads::acquire_for_version(&pool, &row.filename, &revision, &row.backend)
        .await
        .unwrap()
        .unwrap();
    claim.uncertain().await.unwrap();
    assert!(uploads::read_blocked(&pool, &row.filename).await.unwrap());
    assert!(
        uploads::acquire_for_version(&pool, &row.filename, &revision, &row.backend)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn rejected_create_only_upload_does_not_revoke_the_existing_owner() {
    let (pool, row) = indexed().await;
    let revision = ensure(&pool, &row.filename).await.unwrap();
    let attacker = crate::users::create(&pool, "attacker", "*", crate::users::Role::User)
        .await
        .unwrap();
    assert!(
        uploads::reserve(&pool, &row, Some(attacker), false)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        get(&pool, &row.filename).await.unwrap().as_deref(),
        Some(revision.as_str())
    );
}
