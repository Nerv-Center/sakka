//! Removal admission and activation are separate durable boundaries.
use super::*;
#[tokio::test]
async fn post_removal_tombstones_and_withdraws_public_a_atomically_on_admission() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "generation-a")
        .await
        .unwrap();
    let overlay = list_published_inputs(&p, Some(&input)).await.unwrap();
    receipt(&p, "generation-a", &overlay).await;
    crate::post_exports::finish(&p, "generation-a")
        .await
        .unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    let key = uuid::Uuid::new_v4().to_string();
    let remove = enqueue_post_removal(&p, a.grant(), &first.post_id, "1", &key)
        .await
        .unwrap();
    assert!(matches!(
        post_documents::get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    assert_eq!(
        enqueue_post_removal(&p, a.grant(), &first.post_id, "1", &key)
            .await
            .unwrap()
            .id,
        remove.id
    );
    assert!(
        enqueue_post(&p, a.grant(), &first.post_id, "1", &key)
            .await
            .is_err()
    );
    crate::publications::start(&p, &remove.id, "generation-remove")
        .await
        .unwrap();
    assert!(crate::publications::succeed(&p, &remove.id).await.is_err());
    let mut removed = list_published_inputs(&p, None).await.unwrap();
    removed.posts.clear();
    receipt(&p, "generation-remove", &removed).await;
    assert!(crate::publications::succeed(&p, &remove.id).await.is_err());
    crate::post_exports::finish(&p, "generation-remove")
        .await
        .unwrap();
    crate::publications::succeed(&p, &remove.id).await.unwrap();
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    assert!(
        crate::posts::find_title(&p, "news", "articles", "article")
            .await
            .unwrap()
            .is_none()
    );
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_revisions")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn post_publication_status_rechecks_owner_and_survives_removal_tombstone() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post_removal(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(
        operation_for_actor(&p, &a.reader(), &first.post_id, &op.id)
            .await
            .unwrap()
            .id,
        op.id
    );
    let other = crate::users::create(&p, "status-other", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        operation_for_actor(
            &p,
            &crate::post_documents::DocumentReader::new(other),
            &first.post_id,
            &op.id
        )
        .await,
        Err(DocumentError::Denied)
    ));
    assert!(matches!(
        operation_for_actor(
            &p,
            &a.reader(),
            &first.post_id,
            &uuid::Uuid::new_v4().to_string()
        )
        .await,
        Err(DocumentError::Missing)
    ));
    crate::permissions::set(&p, a.user_id, "news", "reader")
        .await
        .unwrap();
    assert!(matches!(
        operation_for_actor(&p, &a.reader(), &first.post_id, &op.id).await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn non_blog_space_answers_denied_from_removal() {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(&p)
        .await
        .unwrap();
    assert!(matches!(
        enqueue_post_removal(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string()
        )
        .await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}
