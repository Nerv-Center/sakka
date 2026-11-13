//! Schedule capture follows explicit saves and ignores later automatic typing.
//! Publication admission is checked without running a filesystem build.
use super::*;
use crate::post_documents::{
    self as documents, CreateDocumentRequest, PostDocumentState, SaveKind, SaveMode,
};
use crate::test_support::{TestWriter, cleanup, pool};
use sakka_content::content::source_envelope::SourceEnvelope;

async fn setup() -> (Pool, TestWriter, PostDocumentState) {
    let p = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    let id = crate::users::create(&p, "schedule-slots", "fake", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, id, "news", "author")
        .await
        .unwrap();
    let a = crate::test_support::writer(&p, id).await;
    let s = documents::create_document(
        &p,
        a.grant(),
        CreateDocumentRequest {
            space: "news".into(),
            category: "articles".into(),
            slug: Some("scheduled".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            mode: SaveMode {
                kind: SaveKind::Automatic,
                edit_session: Some("a".into()),
            },
            document: SourceEnvelope::parse(
                "---\ntitle = \"Scheduled\"\ndate = \"2026-11-13\"\n---\nInitial".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap();
    (p, a, s)
}
async fn save(
    p: &Pool,
    a: &TestWriter,
    s: &PostDocumentState,
    kind: SaveKind,
    text: &str,
) -> PostDocumentState {
    let mut d = s.document.clone();
    d.body = text.into();
    documents::save_document_once(
        p,
        a.grant(),
        &s.post_id,
        &s.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        d,
        SaveMode {
            kind,
            edit_session: Some("a".into()),
        },
        None,
    )
    .await
    .unwrap()
}
async fn schedule(p: &Pool, a: &TestWriter, s: &PostDocumentState) -> PostSchedule {
    schedule_post(
        p,
        a.grant(),
        &s.post_id,
        ScheduleRequest {
            expected_revision: s.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: "2030-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap()
}
#[tokio::test]
async fn automatic_saves_never_change_the_scheduled_revision() {
    let (p, a, s) = setup().await;
    let scheduled = schedule(&p, &a, &s).await;
    let later = save(&p, &a, &s, SaveKind::Automatic, "typed later").await;
    assert_eq!(
        later.schedule.unwrap().saved_revision,
        scheduled.saved_revision
    );
    cleanup(p).await;
}
#[tokio::test]
async fn explicit_save_repoints_a_waiting_schedule() {
    let (p, a, s) = setup().await;
    let scheduled = schedule(&p, &a, &s).await;
    let later = save(&p, &a, &s, SaveKind::Explicit, "saved later").await;
    let updated = later.schedule.unwrap();
    assert_eq!(updated.saved_revision, later.draft_revision);
    assert_eq!(updated.version, scheduled.version);
    cleanup(p).await;
}
#[tokio::test]
async fn scheduling_marks_the_scheduled_revision_kept() {
    let (p, a, s) = setup().await;
    let working = save(&p, &a, &s, SaveKind::Automatic, "working").await;
    schedule(&p, &a, &working).await;
    let kept: Vec<(i64, bool)> = sqlx::query_as(sq(
        "SELECT revision,kept FROM post_document_draft_slots WHERE post_id=$1 ORDER BY slot",
    ))
    .bind(&s.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(kept, vec![(2, true)]);
    cleanup(p).await;
}
#[tokio::test]
async fn a_due_schedule_publishes_the_kept_revision_not_later_automatic_text() {
    let (p, a, s) = setup().await;
    let kept = save(&p, &a, &s, SaveKind::Explicit, "kept text").await;
    schedule(&p, &a, &kept).await;
    let later = save(&p, &a, &kept, SaveKind::Automatic, "typed later").await;
    assert_ne!(later.draft_revision, kept.draft_revision);
    assert_eq!(
        dispatch_due_posts(
            &p,
            DateTime::parse_from_rfc3339("2030-01-02T00:00:00Z")
                .unwrap()
                .to_utc()
        )
        .await
        .unwrap(),
        1
    );
    let (revision, snapshot): (i64, String) = sqlx::query_as(
        "SELECT revision,snapshot_json FROM publication_operations WHERE resource_kind='post'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(revision, kept.draft_revision.parse::<i64>().unwrap());
    let input: sakka_content::content::published_inputs::PublishedPostInput =
        serde_json::from_str(&snapshot).unwrap();
    assert!(input.envelope.raw().contains("kept text"));
    assert!(!input.envelope.raw().contains("typed later"));
    cleanup(p).await;
}
