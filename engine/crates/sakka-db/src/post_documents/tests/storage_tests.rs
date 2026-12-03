//! Revision identity and published-source storage checks against real databases.
//! These checks leave filesystem publication and draft-slot retention to their callers.
use super::*;

#[tokio::test]
async fn noop_restore_fills_a_missing_draft_publish_hash() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_publish_hash=NULL WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    let (restored, operation) = restore_revision(&p, a.grant(), &first.post_id, "1", "1")
        .await
        .unwrap();
    assert_eq!(restored.draft_revision, "1");
    assert!(operation.is_none());
    let mut tx = crate::begin_write(&p).await.unwrap();
    let head = storage::maintenance_head(&mut tx, &first.post_id)
        .await
        .unwrap();
    assert_eq!(
        head.draft_publish_hash,
        Some(storage::publish_hash(&SourceEnvelope::parse(RAW.into()).unwrap()).unwrap())
    );
    tx.commit().await.unwrap();
    cleanup(p).await;
}

/// A save that changes publish_at to text that is not a time is refused and
/// stores no revision. A post that already stores such text still saves.
#[tokio::test]
async fn a_save_refuses_a_new_publication_time_that_is_not_a_time() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let mut document = first.document.clone();
    document.metadata.publish_at = Some("soon".into());
    let refused = save_document(&p, a.grant(), &first.post_id, "1", document, None).await;
    assert!(matches!(refused, Err(DocumentError::Invalid(_))));
    assert_eq!(count(&p).await, 1);

    let mut stored = request();
    stored.slug = Some("stored".into());
    stored.document = SourceEnvelope::parse(RAW.replacen(
        "custom = 17",
        "publish_at = \"soon\"\r\ncustom = 17",
        1,
    ))
    .unwrap()
    .draft();
    let second = create_document(&p, a.grant(), stored).await.unwrap();
    let mut document = second.document.clone();
    assert_eq!(document.metadata.publish_at.as_deref(), Some("soon"));
    document.metadata.title = "Edited".into();
    save_document(&p, a.grant(), &second.post_id, "1", document, None)
        .await
        .unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn revision_numbers_never_repeat_after_the_newest_revision_is_pruned() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    assert_eq!(first.draft_revision, "1");
    let mut document = first.document.clone();
    document.body = "Second revision".into();
    let second = save_document(&p, a.grant(), &first.post_id, "1", document, None)
        .await
        .unwrap();
    assert_eq!(second.draft_revision, "2");
    let mut tx = crate::begin_write(&p).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_revision=1 WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "DELETE FROM post_document_draft_slots WHERE post_id=$1 AND revision=2",
    ))
    .bind(&first.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    let deleted = sqlx::query(crate::sq(
        "DELETE FROM post_document_revisions WHERE post_id=$1 AND revision=2",
    ))
    .bind(&first.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    assert_eq!(deleted.rows_affected(), 1);
    tx.commit().await.unwrap();

    let mut document = first.document.clone();
    document.body = "After pruning".into();
    let state = save_document(&p, a.grant(), &first.post_id, "1", document, None)
        .await
        .unwrap();
    assert_eq!(state.draft_revision, "3");
    cleanup(p).await;
}

#[tokio::test]
async fn restoring_a_tombstone_then_saving_never_reuses_a_revision_number() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    assert_eq!(first.draft_revision, "1");
    tombstone_document(&p, a.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(matches!(
        get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    let (restored, operation) = restore_revision(&p, a.grant(), &first.post_id, "1", "1")
        .await
        .unwrap();
    assert_eq!(restored.draft_revision, "2");
    assert!(operation.is_none());
    assert!(restored.document.metadata.draft);
    let mut document = restored.document;
    document.body = "Saved after restoration".into();
    let state = save_document(&p, a.grant(), &first.post_id, "2", document, None)
        .await
        .unwrap();
    assert_eq!(state.draft_revision, "3");
    cleanup(p).await;
}

#[tokio::test]
async fn published_sources_accept_rows_without_an_operation() {
    let (p, a) = fixture().await;
    let state = create_document(&p, a.grant(), request()).await.unwrap();
    let input = sakka_content::content::published_inputs::PublishedPostInput::new(
        state.post_id.clone(),
        state.draft_revision.clone(),
        state.location.clone(),
        SourceEnvelope::parse(RAW.into()).unwrap(),
    )
    .unwrap();
    let before = crate::build_revision::read(&p).await.unwrap();
    let inserted = sqlx::query(crate::sq(
        "INSERT INTO post_published_sources(post_id,revision,input_json,operation_id,generation,space,category,slug) VALUES($1,1,$2,NULL,NULL,'news','articles','original')",
    ))
    .bind(&state.post_id)
    .bind(serde_json::to_string(&input).unwrap())
    .execute(&p)
    .await;
    assert!(inserted.is_ok(), "{inserted:?}");
    assert_eq!(crate::build_revision::read(&p).await.unwrap(), before + 1);
    cleanup(p).await;
}

#[tokio::test]
async fn save_records_the_hash_of_the_published_form() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let mut document = first.document;
    let mut tx = crate::begin_write(&p).await.unwrap();
    let head = storage::maintenance_head(&mut tx, &first.post_id)
        .await
        .unwrap();
    let original = SourceEnvelope::parse(RAW.into()).unwrap();
    assert_eq!(
        head.draft_publish_hash,
        Some(storage::publish_hash(&original).unwrap())
    );
    tx.commit().await.unwrap();
    document.metadata.draft = true;
    document.metadata.publish_at = Some("2030-01-01T00:00:00Z".into());
    document.body = "Scheduled draft".into();
    let saved = save_document(&p, a.grant(), &first.post_id, "1", document, None)
        .await
        .unwrap();
    let mut tx = crate::begin_write(&p).await.unwrap();
    let envelope = storage::envelope_at(&mut tx, &first.post_id, 2)
        .await
        .unwrap();
    let published = storage::publish_form(&envelope).unwrap();
    assert!(!published.metadata().draft);
    assert!(published.metadata().publish_at.is_none());
    assert_eq!(published.draft().body, "Scheduled draft");
    assert!(published.raw().contains("custom = 17"));
    let expected = storage::publish_hash(&published).unwrap();
    assert_eq!(expected, storage::hash(published.raw().as_bytes()));
    assert_ne!(expected, storage::hash(envelope.raw().as_bytes()));
    let head = storage::maintenance_head(&mut tx, &first.post_id)
        .await
        .unwrap();
    assert_eq!(head.draft_publish_hash.as_deref(), Some(expected.as_str()));
    tx.commit().await.unwrap();

    // An older head may not have a hash until its first save after migration.
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_publish_hash=NULL WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    let noop = save_document(&p, a.grant(), &first.post_id, "2", saved.document, None)
        .await
        .unwrap();
    assert_eq!(noop.draft_revision, "2");
    let mut tx = crate::begin_write(&p).await.unwrap();
    let head = storage::maintenance_head(&mut tx, &first.post_id)
        .await
        .unwrap();
    assert_eq!(head.draft_publish_hash.as_deref(), Some(expected.as_str()));
    tx.commit().await.unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn migration_preserves_published_sources_and_backfills_the_highest_revision() {
    let p = crate::test_support::pool_at_version(118).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    let post = uuid::Uuid::new_v4().to_string();
    let mut tx = crate::begin_write(&p).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_document_heads(post_id,space,category,slug,draft_revision,created_at) VALUES($1,'news','articles','original',1,0)"))
        .bind(&post).execute(&mut **tx).await.unwrap();
    for revision in [1i64, 3] {
        sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,$2,'news','articles','original',$3,$4,0,0)"))
            .bind(&post).bind(revision).bind(RAW).bind(storage::hash(RAW.as_bytes())).execute(&mut **tx).await.unwrap();
    }
    let input = sakka_content::content::published_inputs::PublishedPostInput::new(
        post.clone(),
        "1".into(),
        PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: "original".into(),
        },
        SourceEnvelope::parse(RAW.into()).unwrap(),
    )
    .unwrap();
    let json = serde_json::to_string(&input).unwrap();
    sqlx::query(crate::sq("INSERT INTO post_published_sources(post_id,revision,input_json,operation_id,generation,space,category,slug) VALUES($1,1,$2,'operation','generation','news','articles','original')"))
        .bind(&post).bind(&json).execute(&mut **tx).await.unwrap();
    tx.commit().await.unwrap();
    let before = crate::build_revision::read(&p).await.unwrap();

    crate::test_support::finish_migrations(&p).await;
    assert_eq!(crate::build_revision::read(&p).await.unwrap(), before);
    let mut tx = crate::begin_write(&p).await.unwrap();
    let head = storage::maintenance_head(&mut tx, &post).await.unwrap();
    assert_eq!(head.draft_revision, 1);
    assert_eq!(head.revision_counter, 3);
    assert_eq!((head.live_version, head.base_version), (None, None));
    assert!(!head.address_follows_title);
    assert!(!head.file_removed);
    assert!(head.draft_publish_hash.is_none());
    assert_eq!(
        crate::post_documents::allocate_revision_in(&mut tx, &post)
            .await
            .unwrap(),
        4
    );
    tx.commit().await.unwrap();
    let copied: (i64, String, Option<String>, Option<String>, String, String, String) =
        sqlx::query_as(crate::sq("SELECT revision,input_json,operation_id,generation,space,category,slug FROM post_published_sources WHERE post_id=$1"))
            .bind(&post).fetch_one(&p).await.unwrap();
    assert_eq!(
        copied,
        (
            1,
            json,
            Some("operation".into()),
            Some("generation".into()),
            "news".into(),
            "articles".into(),
            "original".into()
        )
    );
    sqlx::query(crate::sq(
        "UPDATE post_published_sources SET generation=NULL WHERE post_id=$1",
    ))
    .bind(&post)
    .execute(&p)
    .await
    .unwrap();
    assert_eq!(crate::build_revision::read(&p).await.unwrap(), before + 1);
    sqlx::query(crate::sq(
        "DELETE FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&post)
    .execute(&p)
    .await
    .unwrap();
    assert_eq!(crate::build_revision::read(&p).await.unwrap(), before + 2);
    cleanup(p).await;
}
