//! Withdrawal, live-copy conflicts and draft resets use real database captures.
//! No test renders a project or touches user source files.
use super::*;
use crate::post_documents::{
    PostDocumentState, PostState, discard_draft, get_document, record_file_edit,
};
use crate::publications::posts::tests::public_output_tests::publish;

async fn promote(p: &Pool, op: &Operation) {
    let generation = uuid::Uuid::new_v4().to_string();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(p, &op.id, &generation)
        .await
        .unwrap();
    let overlay = list_published_inputs(p, Some(&input)).await.unwrap();
    receipt(p, &generation, &overlay).await;
    crate::post_exports::finish(p, &generation).await.unwrap();
    crate::publications::succeed(p, &op.id).await.unwrap();
}

async fn live(p: &Pool, post: &str) -> String {
    sqlx::query_scalar(crate::sq("SELECT raw_post FROM post_document_versions WHERE post_id=$1 ORDER BY version DESC LIMIT 1"))
        .bind(post).fetch_one(p).await.unwrap()
}

async fn raw_draft(p: &Pool, state: &PostDocumentState) -> String {
    sqlx::query_scalar(crate::sq(
        "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=$2",
    ))
    .bind(&state.post_id)
    .bind(state.draft_revision.parse::<i64>().unwrap())
    .fetch_one(p)
    .await
    .unwrap()
}

async fn outside_edit(p: &Pool, state: &PostDocumentState) {
    let envelope = SourceEnvelope::parse(live(p, &state.post_id).await).unwrap();
    let mut draft = envelope.draft();
    draft.body = "Outside edit".into();
    let raw = envelope.apply(&draft).unwrap();
    assert!(matches!(
        record_file_edit(p, &state.location, raw.raw(), None)
            .await
            .unwrap(),
        post_documents::FileEditOutcome::Recorded {
            version: 2,
            draft_followed: false
        }
    ));
}

#[tokio::test]
async fn unpublish_keeps_the_post_listed_with_its_draft() {
    let (p, a, first) = fixture().await;
    let published = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    promote(&p, &published).await;
    let mut draft = first.document.clone();
    draft.metadata.title = "Draft title".into();
    let saved = post_documents::save_document(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap();
    assert!(saved.status.draft_differs);
    let op = enqueue_unpublish(
        &p,
        a.grant(),
        &first.post_id,
        1,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    promote(&p, &op).await;
    let rows =
        post_documents::list_management_posts(&p, &a.reader(), Some(&first.location.space), 100, 0)
            .await;
    assert!(
        rows.is_ok(),
        "the inventory must keep the draft metadata: {:?}",
        rows.as_ref().err()
    );
    let title = rows
        .unwrap()
        .into_iter()
        .find_map(|row| match row {
            post_documents::ManagementPost::Managed(summary)
                if summary.location == first.location =>
            {
                Some(summary.metadata.title)
            }
            _ => None,
        })
        .expect("the inventory must contain the managed post");
    assert_eq!(title, "Draft title");
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(after.draft_revision, saved.draft_revision);
    assert_eq!(after.status.state, PostState::Draft);
    cleanup(p).await;
}

#[tokio::test]
async fn unpublish_takes_the_post_off_the_site_and_keeps_the_draft() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "initial").await;
    let saved = save_b(&p, &a, &first).await;
    let before = raw_draft(&p, &saved).await;
    let op = enqueue_unpublish(
        &p,
        a.grant(),
        &first.post_id,
        1,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await;
    assert!(op.is_ok(), "unpublish must be admitted: {op:?}");
    let op = op.unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    assert!(input.envelope.metadata().draft);
    assert_eq!(input.envelope.draft().body, first.document.body);
    assert_eq!(input.envelope.metadata().publish_at, None);
    promote(&p, &op).await;
    let published = read_public_inputs(&p, "news", "articles", Some("article"))
        .await
        .unwrap();
    assert_eq!(published.posts.len(), 1);
    assert_eq!(published.posts[0].post_id, first.post_id);
    assert!(published.posts[0].envelope.metadata().draft);
    let mut tx = crate::begin_write(&p).await.unwrap();
    assert!(
        !crate::publications::posts::currently_public(&mut tx, &first.post_id)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();
    let origin: String = sqlx::query_scalar(crate::sq(
        "SELECT origin FROM post_document_versions WHERE post_id=$1 ORDER BY version DESC LIMIT 1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(origin, "unpublish");
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(after.draft_revision, saved.draft_revision);
    assert_eq!(raw_draft(&p, &after).await, before);
    assert_eq!(after.status.state, PostState::Draft);
    cleanup(p).await;
}

#[tokio::test]
async fn unpublish_of_a_never_published_post_is_refused() {
    let (p, a, first) = fixture().await;
    let result = enqueue_unpublish(
        &p,
        a.grant(),
        &first.post_id,
        1,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await;
    assert!(
        matches!(result, Err(DocumentError::NotPublished)),
        "expected NotPublished, got {result:?}"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn publish_over_a_changed_live_copy_needs_the_new_live_version() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "initial").await;
    let saved = save_b(&p, &a, &first).await;
    outside_edit(&p, &saved).await;
    let request = uuid::Uuid::new_v4().to_string();
    let refused = enqueue_post_with(
        &p,
        a.grant(),
        &first.post_id,
        &saved.draft_revision,
        &request,
        PublishOptions {
            expected_live_version: Some(1),
            ..Default::default()
        },
    )
    .await;
    assert!(
        matches!(refused, Err(DocumentError::LiveChanged)),
        "expected LiveChanged, got {refused:?}"
    );
    let op = enqueue_post_with(
        &p,
        a.grant(),
        &first.post_id,
        &saved.draft_revision,
        &request,
        PublishOptions {
            expected_live_version: Some(2),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    promote(&p, &op).await;
    let versions: (Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT base_version,live_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(versions, (Some(3), Some(3)));
    let retry = enqueue_post_with(
        &p,
        a.grant(),
        &first.post_id,
        &saved.draft_revision,
        &request,
        PublishOptions {
            expected_live_version: Some(2),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(retry.id, op.id);
    cleanup(p).await;
}

#[tokio::test]
async fn discard_returns_the_draft_to_the_live_copy() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "initial").await;
    let saved = save_b(&p, &a, &first).await;
    outside_edit(&p, &saved).await;
    assert!(
        get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .status
            .live_changed
    );
    let result = discard_draft(&p, a.grant(), &first.post_id, &saved.draft_revision).await;
    assert!(result.is_ok(), "discard must succeed: {result:?}");
    let after = result.unwrap();
    assert_eq!(raw_draft(&p, &after).await, live(&p, &first.post_id).await);
    assert!(!after.status.draft_differs);
    assert!(!after.status.live_changed);
    let (base_version, live_version): (Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT base_version,live_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(base_version, live_version);
    let kept: bool = sqlx::query_scalar(crate::sq("SELECT kept FROM post_document_draft_slots WHERE post_id=$1 AND revision=$2 ORDER BY slot DESC LIMIT 1"))
        .bind(&first.post_id).bind(after.draft_revision.parse::<i64>().unwrap()).fetch_one(&p).await.unwrap();
    assert!(kept);
    cleanup(p).await;
}

#[tokio::test]
async fn discard_moves_a_waiting_schedule_to_the_live_text() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "initial").await;
    let saved = save_b(&p, &a, &first).await;
    crate::post_schedules::schedule_post(
        &p,
        a.grant(),
        &first.post_id,
        crate::post_schedules::ScheduleRequest {
            expected_revision: saved.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: "2099-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    let result = discard_draft(&p, a.grant(), &first.post_id, &saved.draft_revision).await;
    assert!(result.is_ok(), "discard must succeed: {result:?}");
    let after = result.unwrap();
    assert_ne!(after.draft_revision, saved.draft_revision);
    let schedule: (i64, String) = sqlx::query_as(crate::sq(
        "SELECT saved_revision,state FROM post_document_schedules WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        schedule,
        (after.draft_revision.parse().unwrap(), "waiting".into())
    );
    cleanup(p).await;
}

#[tokio::test]
async fn an_unpublish_retry_with_the_same_request_returns_the_same_operation() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "initial").await;
    let request = uuid::Uuid::new_v4().to_string();
    let result = enqueue_unpublish(&p, a.grant(), &first.post_id, 1, &request).await;
    assert!(result.is_ok(), "unpublish must be admitted: {result:?}");
    let op = result.unwrap();
    promote(&p, &op).await;
    let retry = enqueue_unpublish(&p, a.grant(), &first.post_id, 1, &request)
        .await
        .unwrap();
    assert_eq!(retry.id, op.id);
    cleanup(p).await;
}

#[tokio::test]
async fn publish_note_is_stored_on_the_version() {
    for (note, expected) in [
        ("  Fixed the date  ", Some("Fixed the date")),
        ("   ", None),
    ] {
        let (p, a, first) = fixture().await;
        let result = enqueue_post_with(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string(),
            PublishOptions {
                note: Some(note),
                ..Default::default()
            },
        )
        .await;
        assert!(result.is_ok(), "publish with note must succeed: {result:?}");
        promote(&p, &result.unwrap()).await;
        let stored: Option<String> = sqlx::query_scalar(crate::sq(
            "SELECT note FROM post_document_versions WHERE post_id=$1 AND version=1",
        ))
        .bind(&first.post_id)
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(stored.as_deref(), expected);
        cleanup(p).await;
    }
}

#[tokio::test]
async fn discard_while_a_publish_is_queued_is_refused() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "initial").await;
    let saved = save_b(&p, &a, &first).await;
    let queued = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(queued.status, "queued");
    let result = discard_draft(&p, a.grant(), &first.post_id, &saved.draft_revision).await;
    assert!(
        matches!(result, Err(DocumentError::PublishingInProgress)),
        "expected PublishingInProgress, got {:?}",
        result.map(|_| ())
    );
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(after.draft_revision, saved.draft_revision);
    cleanup(p).await;
}

#[tokio::test]
async fn unpublish_while_a_publish_is_queued_answers_publishing_in_progress() {
    let (p, a, first) = fixture().await;
    publish(&p, &a, &first.post_id, "1", "initial").await;
    let saved = save_b(&p, &a, &first).await;
    let queued = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(queued.status, "queued");
    let result = enqueue_unpublish(
        &p,
        a.grant(),
        &first.post_id,
        1,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await;
    assert!(
        matches!(result, Err(DocumentError::PublishingInProgress)),
        "expected PublishingInProgress, got {:?}",
        result.map(|_| ())
    );
    cleanup(p).await;
}

#[tokio::test]
async fn an_unpublish_reusing_a_publish_request_id_is_refused() {
    let (p, a, first) = fixture().await;
    let request = uuid::Uuid::new_v4().to_string();
    let op = enqueue_post(&p, a.grant(), &first.post_id, "1", &request)
        .await
        .unwrap();
    promote(&p, &op).await;
    let result = enqueue_unpublish(&p, a.grant(), &first.post_id, 1, &request).await;
    assert!(
        matches!(result, Err(DocumentError::Conflict)),
        "expected Conflict, got {:?}",
        result.map(|_| ())
    );
    cleanup(p).await;
}

#[tokio::test]
async fn publish_note_with_a_control_character_is_refused() {
    let (p, a, first) = fixture().await;
    let result = enqueue_post_with(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
        PublishOptions {
            note: Some("Fixed\u{0}date"),
            ..Default::default()
        },
    )
    .await;
    assert!(
        matches!(result, Err(DocumentError::Invalid(_))),
        "expected Invalid, got {:?}",
        result.map(|_| ())
    );
    cleanup(p).await;
}

#[tokio::test]
async fn publish_note_normalizes_crlf_line_breaks() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post_with(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
        PublishOptions {
            note: Some("Line one\r\nLine two"),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    promote(&p, &op).await;
    let note: Option<String> = sqlx::query_scalar(crate::sq(
        "SELECT note FROM post_document_versions WHERE post_id=$1 AND version=1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(note.as_deref(), Some("Line one\nLine two"));
    cleanup(p).await;
}
