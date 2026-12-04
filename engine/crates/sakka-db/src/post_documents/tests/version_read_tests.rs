//! Version, draft slot and live comparison reads, and restoring a version as a kept draft.
use super::*;
use crate::publications::posts::tests::public_output_tests::publish;

async fn published(p: &Pool, a: &crate::test_support::TestWriter) -> PostDocumentState {
    let first = create_document(p, a.grant(), request()).await.unwrap();
    publish(p, a, &first.post_id, &first.draft_revision, "version-1").await;
    get_document(p, &a.reader(), &first.post_id).await.unwrap()
}

async fn save_body(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    state: &PostDocumentState,
    body: &str,
) -> PostDocumentState {
    let mut draft = state.document.clone();
    draft.body = body.into();
    save_document(
        p,
        a.grant(),
        &state.post_id,
        &state.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap()
}

async fn raw(p: &Pool, a: &crate::test_support::TestWriter, state: &PostDocumentState) -> String {
    get_revision(p, &a.reader(), &state.post_id, &state.draft_revision)
        .await
        .unwrap()
        .raw_post
}

#[tokio::test]
async fn versions_list_newest_first_with_the_live_one_marked() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let second = save_body(&p, &a, &first, "B").await;
    publish(&p, &a, &first.post_id, &second.draft_revision, "version-2").await;
    let state = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    let list = list_versions(&p, &a.reader(), &first.post_id, None, 50)
        .await
        .unwrap();
    assert_eq!(
        list.published.iter().map(|v| v.version).collect::<Vec<_>>(),
        vec![2, 1]
    );
    assert!(list.published[0].live);
    assert!(!list.published[1].live);
    for entry in &list.published {
        assert_eq!(entry.origin, VersionOrigin::Editor);
        assert!(!entry.draft);
        assert_eq!(entry.published_by.as_ref().map(|p| p.id), Some(a.user_id));
        assert!(!entry.published_by.as_ref().unwrap().name.is_empty());
    }
    assert!(
        list.drafts
            .windows(2)
            .all(|pair| pair[0].slot > pair[1].slot)
    );
    let current = list.drafts.iter().filter(|s| s.current).collect::<Vec<_>>();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].revision, state.draft_revision);
    assert!(list.drafts.iter().all(|s| {
        s.saved_by
            .as_ref()
            .is_some_and(|p| p.id == a.user_id && !p.name.is_empty())
    }));
    // A second slot for the same text must not create two current entries.
    let (same, operation) = restore_version(
        &p,
        a.grant(),
        &state.post_id,
        &state.draft_revision,
        RestoreSource::PublishedVersion(2),
    )
    .await
    .unwrap();
    assert!(operation.is_none());
    assert_eq!(same.draft_revision, state.draft_revision);
    let list = list_versions(&p, &a.reader(), &first.post_id, None, 50)
        .await
        .unwrap();
    assert!(
        list.drafts
            .iter()
            .filter(|s| s.revision == state.draft_revision)
            .count()
            > 1
    );
    assert_eq!(list.drafts.iter().filter(|s| s.current).count(), 1);
    assert!(list.drafts[0].current);
    cleanup(p).await;
}

#[tokio::test]
async fn versions_list_returns_the_publish_note() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let second = save_body(&p, &a, &first, "B").await;
    let operation = crate::publications::posts::enqueue_post_with(
        &p,
        a.grant(),
        &first.post_id,
        &second.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        crate::publications::posts::PublishOptions {
            note: Some("Fixed the date"),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    publish(&p, &a, &first.post_id, &second.draft_revision, "version-2").await;
    assert_eq!(
        crate::publications::get(&p, &operation.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    let list = list_versions(&p, &a.reader(), &first.post_id, None, 50)
        .await
        .unwrap();
    assert_eq!(list.published[0].note.as_deref(), Some("Fixed the date"));
    assert_eq!(list.published[1].note, None);
    cleanup(p).await;
}

#[tokio::test]
async fn versions_list_names_each_published_revision_and_counts_them() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let second = save_body(&p, &a, &first, "B").await;
    publish(&p, &a, &first.post_id, &second.draft_revision, "version-2").await;
    let third = save_body(&p, &a, &second, "C").await;
    publish(&p, &a, &first.post_id, &third.draft_revision, "version-3").await;
    let texts = [
        raw(&p, &a, &first).await,
        raw(&p, &a, &second).await,
        raw(&p, &a, &third).await,
    ];
    let page = list_versions(&p, &a.reader(), &first.post_id, None, 2)
        .await
        .unwrap();
    assert_eq!(page.published.len(), 2);
    assert_eq!(
        page.published.iter().map(|v| v.version).collect::<Vec<_>>(),
        vec![3, 2]
    );
    assert_eq!(page.published_total, 3);
    let older = list_versions(&p, &a.reader(), &first.post_id, Some(2), 2)
        .await
        .unwrap();
    assert_eq!(
        older
            .published
            .iter()
            .map(|v| v.version)
            .collect::<Vec<_>>(),
        vec![1]
    );
    assert_eq!(older.published_total, 3);
    for entry in page.published.iter().chain(&older.published) {
        let revision = get_revision(&p, &a.reader(), &first.post_id, &entry.revision)
            .await
            .unwrap();
        assert_eq!(revision.raw_post, texts[(entry.version - 1) as usize]);
    }
    for (before, limit) in [(None, 0), (None, 201), (Some(0), 50)] {
        assert!(matches!(
            list_versions(&p, &a.reader(), &first.post_id, before, limit).await,
            Err(DocumentError::Invalid(_))
        ));
    }
    cleanup(p).await;
}

#[tokio::test]
async fn a_published_version_comes_with_the_one_before_it() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let second = save_body(&p, &a, &first, "B").await;
    publish(&p, &a, &first.post_id, &second.draft_revision, "version-2").await;
    let source = published_source(&p, &a.reader(), &first.post_id, 2)
        .await
        .unwrap();
    assert_eq!(source.source, raw(&p, &a, &second).await);
    assert_eq!(source.previous_source, Some(raw(&p, &a, &first).await));
    assert_eq!(
        published_source(&p, &a.reader(), &first.post_id, 1)
            .await
            .unwrap()
            .previous_source,
        None
    );
    assert!(matches!(
        published_source(&p, &a.reader(), &first.post_id, 9).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        published_source(&p, &a.reader(), &first.post_id, 0).await,
        Err(DocumentError::Invalid(_))
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn a_draft_slot_compares_with_the_next_older_slot_or_the_live_base() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let second = save_body(&p, &a, &first, "B").await;
    let third = save_body(&p, &a, &second, "C").await;
    let slots = list_slots(&p, &a.reader(), &first.post_id).await.unwrap();
    let third_slot = slots
        .iter()
        .find(|s| s.revision.to_string() == third.draft_revision)
        .unwrap()
        .slot;
    let source = slot_source(&p, &a.reader(), &first.post_id, third_slot)
        .await
        .unwrap();
    assert_eq!(source.source, raw(&p, &a, &third).await);
    assert_eq!(source.previous_source, Some(raw(&p, &a, &second).await));
    let oldest = slot_source(&p, &a.reader(), &first.post_id, slots[0].slot)
        .await
        .unwrap();
    assert_eq!(oldest.previous_source, Some(raw(&p, &a, &first).await));
    let mut req = request();
    req.slug = Some("unpublished".into());
    let never = create_document(&p, a.grant(), req).await.unwrap();
    let slots = list_slots(&p, &a.reader(), &never.post_id).await.unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(
        slot_source(&p, &a.reader(), &never.post_id, slots[0].slot)
            .await
            .unwrap()
            .previous_source,
        None
    );
    assert!(matches!(
        slot_source(&p, &a.reader(), &first.post_id, 99).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        slot_source(&p, &a.reader(), &first.post_id, 0).await,
        Err(DocumentError::Invalid(_))
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn restoring_a_published_version_makes_a_kept_draft_and_changes_nothing_live() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let second = save_body(&p, &a, &first, "B").await;
    publish(&p, &a, &first.post_id, &second.draft_revision, "version-2").await;
    let mut document = second.document.clone();
    document.body = "C".into();
    document.metadata.draft = true;
    document.metadata.publish_at = Some("2099-01-01T00:00:00Z".into());
    let third = save_document(
        &p,
        a.grant(),
        &first.post_id,
        &second.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    let source_sql = "SELECT revision,input_json,operation_id,generation,space,category,slug FROM post_published_sources WHERE post_id=$1";
    let before: (
        i64,
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
    ) = sqlx::query_as(crate::sq(source_sql))
        .bind(&first.post_id)
        .fetch_one(&p)
        .await
        .unwrap();
    let versions_before = list_versions(&p, &a.reader(), &first.post_id, None, 50)
        .await
        .unwrap()
        .published_total;
    let head_before: (Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT live_version,base_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    let (restored, operation) = restore_version(
        &p,
        a.grant(),
        &first.post_id,
        &third.draft_revision,
        RestoreSource::PublishedVersion(1),
    )
    .await
    .unwrap();
    assert!(operation.is_none());
    assert_ne!(restored.draft_revision, third.draft_revision);
    assert_eq!(restored.document.body, first.document.body);
    assert!(restored.document.metadata.draft);
    assert_eq!(
        restored.document.metadata.publish_at,
        third.document.metadata.publish_at
    );
    assert_eq!(restored.location, third.location);
    assert_eq!(restored.live_version, third.live_version);
    let slots = list_slots(&p, &a.reader(), &first.post_id).await.unwrap();
    assert!(slots.last().unwrap().kept);
    assert_eq!(
        slots.last().unwrap().revision.to_string(),
        restored.draft_revision
    );
    assert_eq!(
        list_versions(&p, &a.reader(), &first.post_id, None, 50)
            .await
            .unwrap()
            .published_total,
        versions_before
    );
    let after: (
        i64,
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
    ) = sqlx::query_as(crate::sq(source_sql))
        .bind(&first.post_id)
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(before, after);
    let head_after: (Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT live_version,base_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(head_before, head_after);
    assert!(matches!(
        restore_version(
            &p,
            a.grant(),
            &first.post_id,
            &third.draft_revision,
            RestoreSource::PublishedVersion(1)
        )
        .await,
        Err(DocumentError::Conflict)
    ));
    assert!(matches!(
        restore_version(
            &p,
            a.grant(),
            &first.post_id,
            &restored.draft_revision,
            RestoreSource::PublishedVersion(99)
        )
        .await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        restore_version(
            &p,
            a.grant(),
            &first.post_id,
            &restored.draft_revision,
            RestoreSource::PublishedVersion(0)
        )
        .await,
        Err(DocumentError::Invalid(_))
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn restoring_a_draft_slot_makes_a_kept_draft_with_its_text() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let second = save_body(&p, &a, &first, "B\r\n").await;
    let third = save_body(&p, &a, &second, "C").await;
    let second_raw = raw(&p, &a, &second).await;
    let slots = list_slots(&p, &a.reader(), &first.post_id).await.unwrap();
    let slot = slots
        .iter()
        .find(|s| s.revision.to_string() == second.draft_revision)
        .unwrap()
        .slot;
    let (restored, operation) = restore_version(
        &p,
        a.grant(),
        &first.post_id,
        &third.draft_revision,
        RestoreSource::DraftSlot(slot),
    )
    .await
    .unwrap();
    assert!(operation.is_none());
    assert_eq!(raw(&p, &a, &restored).await, second_raw);
    let slots = list_slots(&p, &a.reader(), &first.post_id).await.unwrap();
    assert!(slots.last().unwrap().kept);
    assert_eq!(
        slots.last().unwrap().revision.to_string(),
        restored.draft_revision
    );
    assert!(matches!(
        restore_version(
            &p,
            a.grant(),
            &first.post_id,
            &third.draft_revision,
            RestoreSource::DraftSlot(slot)
        )
        .await,
        Err(DocumentError::Conflict)
    ));
    assert!(matches!(
        restore_version(
            &p,
            a.grant(),
            &first.post_id,
            &restored.draft_revision,
            RestoreSource::DraftSlot(99)
        )
        .await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        restore_version(
            &p,
            a.grant(),
            &first.post_id,
            &restored.draft_revision,
            RestoreSource::DraftSlot(0)
        )
        .await,
        Err(DocumentError::Invalid(_))
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn live_comparison_returns_draft_live_and_base_texts() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let outside = save_body(&p, &a, &first, "Outside edit F").await;
    let file = SourceEnvelope::parse(raw(&p, &a, &outside).await).unwrap();
    let mut tx = crate::begin_write(&p).await.unwrap();
    crate::post_documents::versions::record_version_in(
        &mut tx,
        NewVersion {
            post: &first.post_id,
            revision: outside.draft_revision.parse().unwrap(),
            raw: file.raw(),
            origin: VersionOrigin::File,
            draft: false,
            note: None,
            by: None,
            now: 124,
            moves_base: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let draft = save_body(&p, &a, &outside, "B").await;
    let comparison = live_comparison(&p, &a.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(comparison.draft_source, raw(&p, &a, &draft).await);
    assert_eq!(comparison.live_source.as_deref(), Some(file.raw()));
    assert_eq!(comparison.base_source, Some(raw(&p, &a, &first).await));
    assert_eq!(comparison.live_version, Some(2));
    assert_eq!(comparison.base_version, Some(1));
    assert!(comparison.live_changed);
    assert_eq!(
        comparison.live_changed,
        get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .status
            .live_changed
    );
    let mut req = request();
    req.slug = Some("unpublished".into());
    let never = create_document(&p, a.grant(), req).await.unwrap();
    let comparison = live_comparison(&p, &a.reader(), &never.post_id)
        .await
        .unwrap();
    assert_eq!(comparison.draft_source, raw(&p, &a, &never).await);
    assert_eq!(comparison.live_source, None);
    assert_eq!(comparison.base_source, None);
    assert_eq!(comparison.live_version, None);
    assert_eq!(comparison.base_version, None);
    assert!(!comparison.live_changed);
    // Restoring an older text must preserve the base after an outside edit.
    let (restored, _) = restore_version(
        &p,
        a.grant(),
        &first.post_id,
        &draft.draft_revision,
        RestoreSource::PublishedVersion(1),
    )
    .await
    .unwrap();
    let comparison = live_comparison(&p, &a.reader(), &restored.post_id)
        .await
        .unwrap();
    assert_eq!(comparison.base_version, Some(1));
    assert_eq!(comparison.live_version, Some(2));
    cleanup(p).await;
}

#[tokio::test]
async fn a_reader_without_access_cannot_list_versions() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let slots = list_slots(&p, &a.reader(), &first.post_id).await.unwrap();
    let uid = crate::users::create(&p, "outsider", "test", crate::users::Role::User)
        .await
        .unwrap();
    let outsider = crate::test_support::writer(&p, uid).await;
    assert!(matches!(
        list_versions(&p, &outsider.reader(), &first.post_id, None, 50).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        published_source(&p, &outsider.reader(), &first.post_id, 1).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        slot_source(&p, &outsider.reader(), &first.post_id, slots[0].slot).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        live_comparison(&p, &outsider.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        restore_version(
            &p,
            outsider.grant(),
            &first.post_id,
            &first.draft_revision,
            RestoreSource::PublishedVersion(1)
        )
        .await,
        Err(DocumentError::Missing)
    ));
    tombstone_document(&p, a.grant(), &first.post_id, &first.draft_revision)
        .await
        .unwrap();
    assert!(matches!(
        list_versions(&p, &a.reader(), &first.post_id, None, 50).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        published_source(&p, &a.reader(), &first.post_id, 1).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        slot_source(&p, &a.reader(), &first.post_id, slots[0].slot).await,
        Err(DocumentError::Missing)
    ));
    assert!(matches!(
        live_comparison(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}
