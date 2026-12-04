//! Deleted identities retain protected history and can restore only their own location.
use super::*;
#[tokio::test]
async fn retained_history_and_restore_keep_identity_private_source_and_cancelled_schedule() {
    let (p, a) = fixture().await;
    let mut req = request();
    req.document.table_sources = vec![binding(
        sakka_content::content::table_sources::BindingResolution::Unresolved,
    )];
    let first = create_document(&p, a.grant(), req).await.unwrap();
    let scheduled = crate::post_schedules::schedule_post(
        &p,
        a.grant(),
        &first.post_id,
        crate::post_schedules::ScheduleRequest {
            expected_revision: "1".into(),
            expected_schedule_version: None,
            due_at: "2030-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    assert_eq!(scheduled.state, PostScheduleState::Waiting);
    let old = get_revision(&p, &a.reader(), &first.post_id, "1")
        .await
        .unwrap();
    tombstone_document(&p, a.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(matches!(
        get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    assert_eq!(
        get_revision(&p, &a.reader(), &first.post_id, "1")
            .await
            .unwrap(),
        old
    );
    assert_eq!(
        history(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        revision_metadata(&p, &a.reader(), &first.post_id, None, 50)
            .await
            .unwrap()
            .len(),
        1
    );
    let (restored, _) = restore_revision(&p, a.grant(), &first.post_id, "1", "1")
        .await
        .unwrap();
    let newest = revision_metadata_newest(&p, &a.reader(), &first.post_id, None, 50)
        .await
        .unwrap();
    assert_eq!(
        newest
            .iter()
            .map(|r| r.revision.as_str())
            .collect::<Vec<_>>(),
        vec!["2", "1"]
    );
    let older = revision_metadata_newest(&p, &a.reader(), &first.post_id, Some("2"), 50)
        .await
        .unwrap();
    assert_eq!(
        older
            .iter()
            .map(|r| r.revision.as_str())
            .collect::<Vec<_>>(),
        vec!["1"]
    );
    assert!(matches!(
        revision_metadata_newest(&p, &a.reader(), &first.post_id, Some("02"), 50).await,
        Err(DocumentError::Invalid(_))
    ));
    assert_eq!(restored.post_id, first.post_id);
    assert_eq!(restored.draft_revision, "2");
    assert!(restored.document.metadata.draft);
    assert!(restored.document.metadata.publish_at.is_none());
    assert_eq!(
        restored.schedule.as_ref().unwrap().state,
        PostScheduleState::Cancelled
    );
    assert_eq!(restored.document.body, first.document.body);
    assert_eq!(
        restored.document.table_sources,
        first.document.table_sources
    );
    let raw = get_revision(&p, &a.reader(), &first.post_id, "2")
        .await
        .unwrap()
        .raw_post;
    assert!(raw.contains("custom = 17"));
    assert!(raw.contains("value = \"untouched\""));
    assert!(raw.contains("# keep"));
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        restored
    );
    cleanup(p).await;
}
#[tokio::test]
async fn retained_source_rechecks_owner_and_reused_location_conflicts_without_mutation() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    tombstone_document(&p, a.grant(), &first.post_id, "1")
        .await
        .unwrap();
    let other = crate::users::create(&p, "retained-other", "fake", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        get_revision(&p, &DocumentReader::new(other), &first.post_id, "1").await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        get_retained_document(&p, &DocumentReader::new(other), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        revision_metadata_newest(&p, &DocumentReader::new(other), &first.post_id, None, 50).await,
        Err(DocumentError::Missing)
    ));
    let replacement = create_document(&p, a.grant(), request()).await.unwrap();
    assert_ne!(replacement.post_id, first.post_id);
    assert!(matches!(
        restore_revision(&p, a.grant(), &first.post_id, "1", "1").await,
        Err(DocumentError::Conflict)
    ));
    assert_eq!(
        get_document(&p, &a.reader(), &replacement.post_id)
            .await
            .unwrap(),
        replacement
    );
    assert!(matches!(
        get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    assert_eq!(
        get_revision(&p, &a.reader(), &first.post_id, "1")
            .await
            .unwrap()
            .revision,
        "1"
    );
    cleanup(p).await;
}

async fn finish_generation(
    p: &Pool,
    generation: &str,
    overlay: &sakka_content::content::published_inputs::PublishedInputOverlay,
) {
    let mut tx = crate::begin_write(p).await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        generation,
        overlay,
        &overlay.posts.iter().map(|p| p.post_id.clone()).collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    crate::post_exports::finish(p, generation).await.unwrap();
}
#[tokio::test]
async fn retained_restore_waits_for_a_queued_removal() {
    let (p, a) = fixture().await;
    let mut req = request();
    req.document.table_sources = vec![binding(
        sakka_content::content::table_sources::BindingResolution::Unresolved,
    )];
    let first = create_document(&p, a.grant(), req).await.unwrap();
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: sakka_content::content::published_inputs::PublishedPostInput =
        serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "retained-a")
        .await
        .unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    finish_generation(&p, "retained-a", &overlay).await;
    crate::publications::succeed(&p, &op.id).await.unwrap();
    let mut private = first.document.clone();
    private.body = "PRIVATE B".into();
    save_document(&p, a.grant(), &first.post_id, "1", private, None)
        .await
        .unwrap();
    let removal = crate::publications::posts::enqueue_post_removal(
        &p,
        a.grant(),
        &first.post_id,
        "2",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(matches!(
        restore_revision(&p, a.grant(), &first.post_id, "2", "1").await,
        Err(DocumentError::PublishingInProgress)
    ));
    let deleted: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT deleted_at FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(deleted.is_some());
    crate::publications::start(&p, &removal.id, "retained-removal")
        .await
        .unwrap();
    assert!(matches!(
        restore_revision(&p, a.grant(), &first.post_id, "2", "1").await,
        Err(DocumentError::PublishingInProgress)
    ));
    let mut overlay = crate::publications::posts::list_published_inputs(&p, None)
        .await
        .unwrap();
    overlay.posts.retain(|post| post.post_id != first.post_id);
    finish_generation(&p, "retained-removal", &overlay).await;
    crate::publications::succeed(&p, &removal.id).await.unwrap();
    let (restored, operation) = restore_revision(&p, a.grant(), &first.post_id, "2", "1")
        .await
        .unwrap();
    assert_eq!(restored.draft_revision, "3");
    assert!(restored.document.metadata.draft);
    assert_eq!(restored.document.body, first.document.body);
    let operation = operation.unwrap();
    assert_eq!(operation.status, "queued");
    let live_revision: i64 = sqlx::query_scalar(crate::sq(
        "SELECT v.revision FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    )).bind(&first.post_id).fetch_one(&p).await.unwrap();
    assert_eq!(operation.revision, live_revision);
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        restored
    );
    assert!(
        crate::publications::posts::list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    assert_eq!(
        get_revision(&p, &a.reader(), &first.post_id, "1")
            .await
            .unwrap()
            .raw_post,
        input.envelope.raw()
    );
    cleanup(p).await;
}

#[tokio::test]
async fn succeed_reports_what_it_published_and_removed() {
    use crate::publications::{PostAction, SucceededPost};

    let (p, a) = fixture().await;
    let req = request();
    let title = req.document.metadata.title.clone();
    let first = create_document(&p, a.grant(), req).await.unwrap();
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "reported-publish")
        .await
        .unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    finish_generation(&p, "reported-publish", &overlay).await;
    sqlx::query(crate::sq(
        "UPDATE post_publication_claims SET note='Fixed a typo' WHERE operation_id=$1",
    ))
    .bind(&op.id)
    .execute(&p)
    .await
    .unwrap();
    assert_eq!(
        crate::publications::succeed(&p, &op.id).await.unwrap(),
        Some(SucceededPost {
            post_id: first.post_id.clone(),
            location: first.location.clone(),
            previous_location: None,
            action: PostAction::Publish,
            title,
            note: Some("Fixed a typo".into()),
        })
    );
    assert_eq!(
        crate::publications::succeed(&p, &op.id).await.unwrap(),
        None
    );

    let mut private = first.document.clone();
    private.metadata.title = "Revision 2".into();
    private.body = "PRIVATE B".into();
    save_document(&p, a.grant(), &first.post_id, "1", private, None)
        .await
        .unwrap();
    let removal = crate::publications::posts::enqueue_post_removal(
        &p,
        a.grant(),
        &first.post_id,
        "2",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    crate::publications::start(&p, &removal.id, "reported-removal")
        .await
        .unwrap();
    let mut overlay = crate::publications::posts::list_published_inputs(&p, None)
        .await
        .unwrap();
    overlay.posts.retain(|post| post.post_id != first.post_id);
    finish_generation(&p, "reported-removal", &overlay).await;
    assert_eq!(
        crate::publications::succeed(&p, &removal.id).await.unwrap(),
        Some(SucceededPost {
            post_id: first.post_id,
            location: first.location,
            previous_location: None,
            action: PostAction::Remove,
            title: "Revision 2".into(),
            note: None,
        })
    );
    cleanup(p).await;
}

#[tokio::test]
async fn purge_needs_admin_and_rejects_live_or_publication_references() {
    let (p, owner) = fixture().await;
    let first = create_document(&p, owner.grant(), request()).await.unwrap();
    let admin_id = crate::users::create(&p, "purge-admin", "fake", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&p, admin_id, "news", "space-admin")
        .await
        .unwrap();
    let admin = crate::test_support::writer(&p, admin_id).await;
    assert!(matches!(
        purge_retained_document(&p, admin.grant(), &first.post_id, "1").await,
        Err(DocumentError::Conflict)
    ));
    tombstone_document(&p, owner.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(matches!(
        purge_retained_document(&p, owner.grant(), &first.post_id, "1").await,
        Err(DocumentError::Denied)
    ));
    let locations = retained_source_locations(&p, &admin.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(locations, vec![first.location.clone()]);
    purge_retained_document(&p, admin.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(matches!(
        get_retained_document(&p, &admin.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn purge_waits_for_pending_publication_work() {
    let (p, owner) = fixture().await;
    let first = create_document(&p, owner.grant(), request()).await.unwrap();
    let op = crate::publications::posts::enqueue_post(
        &p,
        owner.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(!op.id.is_empty());
    tombstone_document(&p, owner.grant(), &first.post_id, "1")
        .await
        .unwrap();
    let admin_id = crate::users::create(&p, "purge-admin-two", "fake", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&p, admin_id, "news", "space-admin")
        .await
        .unwrap();
    let admin = crate::test_support::writer(&p, admin_id).await;
    assert!(matches!(
        purge_retained_document(&p, admin.grant(), &first.post_id, "1").await,
        Err(DocumentError::Invalid(reason)) if reason == "Publication work must finish before purge"
    ));
    assert_eq!(
        get_revision(&p, &owner.reader(), &first.post_id, "1")
            .await
            .unwrap()
            .revision,
        "1"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn purge_accepts_completed_never_published_removal_but_keeps_operation_until_purge() {
    let (p, owner) = fixture().await;
    let first = create_document(&p, owner.grant(), request()).await.unwrap();
    let admin_id =
        crate::users::create(&p, "removal-purge-admin", "fake", crate::users::Role::Admin)
            .await
            .unwrap();
    crate::permissions::set(&p, admin_id, "news", "space-admin")
        .await
        .unwrap();
    let admin = crate::test_support::writer(&p, admin_id).await;
    let op = crate::publications::posts::enqueue_post_removal(
        &p,
        owner.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(matches!(
        purge_retained_document(&p, admin.grant(), &first.post_id, "1").await,
        Err(DocumentError::Invalid(_))
    ));
    crate::publications::start(&p, &op.id, "never-published-removal")
        .await
        .unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, None)
        .await
        .unwrap();
    assert!(overlay.posts.is_empty());
    let mut tx = crate::begin_write(&p).await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        "never-published-removal",
        &overlay,
        &std::collections::BTreeSet::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    crate::post_exports::finish(&p, "never-published-removal")
        .await
        .unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    assert_eq!(
        crate::publications::posts::operation_for_actor(
            &p,
            &owner.reader(),
            &first.post_id,
            &op.id
        )
        .await
        .unwrap()
        .status,
        "succeeded"
    );
    purge_retained_document(&p, admin.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(
        crate::publications::get(&p, &op.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        get_retained_document(&p, &owner.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn purge_accepts_adopted_public_baseline_after_successful_removal() {
    let (p, owner) = fixture().await;
    sqlx::query(crate::sq("UPDATE users SET role='admin' WHERE id=$1"))
        .bind(owner.user_id)
        .execute(&p)
        .await
        .unwrap();
    let location = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "adopted-baseline".into(),
    };
    let post_id =
        crate::test_support::insert_baseline_head(&p, &location, RAW, None, owner.user_id).await;
    let adopted = crate::post_documents::get_document(&p, &owner.reader(), &post_id)
        .await
        .unwrap();
    assert!(adopted.published_revision.is_none());
    let removal = crate::publications::posts::enqueue_post_removal(
        &p,
        owner.grant(),
        &adopted.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    crate::publications::start(&p, &removal.id, "adopted-baseline-removal")
        .await
        .unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, None)
        .await
        .unwrap();
    assert!(overlay.posts.is_empty());
    let mut tx = crate::begin_write(&p).await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        "adopted-baseline-removal",
        &overlay,
        &std::collections::BTreeSet::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    crate::post_exports::finish(&p, "adopted-baseline-removal")
        .await
        .unwrap();
    crate::publications::succeed(&p, &removal.id).await.unwrap();
    let purged = purge_retained_document(&p, owner.grant(), &adopted.post_id, "1")
        .await
        .unwrap();
    assert!(
        purged
            .known_hashes
            .contains(&crate::post_documents::source_hash(RAW))
    );
    assert!(matches!(
        get_revision(&p, &owner.reader(), &adopted.post_id, "1").await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}

async fn make_admin(p: &Pool, owner: &crate::test_support::TestWriter) {
    sqlx::query(crate::sq("UPDATE users SET role='admin' WHERE id=$1"))
        .bind(owner.user_id)
        .execute(p)
        .await
        .unwrap();
}

async fn complete_removal(
    p: &Pool,
    owner: &crate::test_support::TestWriter,
    post: &str,
    generation: &str,
) -> crate::publications::Operation {
    let op = crate::publications::posts::enqueue_post_removal(
        p,
        owner.grant(),
        post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    crate::publications::start(p, &op.id, generation)
        .await
        .unwrap();
    let mut overlay = crate::publications::posts::list_published_inputs(p, None)
        .await
        .unwrap();
    overlay.posts.retain(|input| input.post_id != post);
    finish_generation(p, generation, &overlay).await;
    crate::publications::succeed(p, &op.id).await.unwrap();
    crate::post_exports::retain_active(p, Some(generation))
        .await
        .unwrap();
    op
}

async fn prune_completed_operations(p: &Pool) {
    // These newer unrelated completions fill the production queue's global
    // retention window, so terminal() invokes the real operation pruning path.
    let mut tx = crate::begin_write(p).await.unwrap();
    let mut last = String::new();
    for index in 0..100_i64 {
        last = uuid::Uuid::new_v4().to_string();
        sqlx::query(crate::sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'page',1,1,'{}','succeeded',$3,$4)"))
            .bind(&last).bind(uuid::Uuid::new_v4().to_string())
            .bind(i64::MAX - index).bind(i64::MAX - index)
            .execute(&mut **tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    crate::publications::terminal(p, &last, "failed", "Unrelated retained completion")
        .await
        .unwrap();
}

#[tokio::test]
async fn purge_accepts_never_published_removal_after_global_operation_pruning() {
    let (p, owner) = fixture().await;
    make_admin(&p, &owner).await;
    let first = create_document(&p, owner.grant(), request()).await.unwrap();
    let removal = complete_removal(&p, &owner, &first.post_id, "pruned-private-removal").await;
    prune_completed_operations(&p).await;
    assert!(
        crate::publications::get(&p, &removal.id)
            .await
            .unwrap()
            .is_none()
    );
    let claims: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_publication_claims WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(claims, 0);
    purge_retained_document(&p, owner.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(matches!(
        get_retained_document(&p, &owner.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn purge_accepts_published_source_after_removal_and_global_operation_pruning() {
    let (p, owner) = fixture().await;
    make_admin(&p, &owner).await;
    let first = create_document(&p, owner.grant(), request()).await.unwrap();
    let op = crate::publications::posts::enqueue_post(
        &p,
        owner.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "pruned-publication")
        .await
        .unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    finish_generation(&p, "pruned-publication", &overlay).await;
    crate::publications::succeed(&p, &op.id).await.unwrap();
    let removal = complete_removal(&p, &owner, &first.post_id, "pruned-public-removal").await;
    prune_completed_operations(&p).await;
    assert!(
        crate::publications::get(&p, &op.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        crate::publications::get(&p, &removal.id)
            .await
            .unwrap()
            .is_none()
    );
    purge_retained_document(&p, owner.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(matches!(
        get_revision(&p, &owner.reader(), &first.post_id, "1").await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn purge_removes_failed_removal_capture_and_claim() {
    let (p, owner) = fixture().await;
    make_admin(&p, &owner).await;
    let first = create_document(&p, owner.grant(), request()).await.unwrap();
    let removal = crate::publications::posts::enqueue_post_removal(
        &p,
        owner.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    crate::publications::terminal(&p, &removal.id, "failed", "Output generation failed")
        .await
        .unwrap();
    purge_retained_document(&p, owner.grant(), &first.post_id, "1")
        .await
        .unwrap();
    assert!(
        crate::publications::get(&p, &removal.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        get_revision(&p, &owner.reader(), &first.post_id, "1").await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}
