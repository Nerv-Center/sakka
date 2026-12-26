//! Schedule capture follows explicit saves and ignores later automatic typing.
//! Publication admission is checked without running a filesystem build.
use super::*;
use crate::post_documents::{
    self as documents, CreateDocumentRequest, PostDocumentState, RestoreSource, SaveKind, SaveMode,
};
use crate::test_support::{TestWriter, cleanup, pool};
use sakka_content::content::source_envelope::SourceEnvelope;

pub(super) async fn setup() -> (Pool, TestWriter, PostDocumentState) {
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
                schedule_version: None,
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
pub(super) async fn save(
    p: &Pool,
    a: &TestWriter,
    s: &PostDocumentState,
    kind: SaveKind,
    text: &str,
) -> PostDocumentState {
    save_knowing(p, a, s, kind, text, None).await
}
/// A save by a writer who saw the schedule `version`.
pub(super) async fn save_knowing(
    p: &Pool,
    a: &TestWriter,
    s: &PostDocumentState,
    kind: SaveKind,
    text: &str,
    version: Option<&str>,
) -> PostDocumentState {
    let request = uuid::Uuid::new_v4().to_string();
    send(p, a, s, &request, kind, text, version).await.unwrap()
}
async fn send(
    p: &Pool,
    a: &TestWriter,
    s: &PostDocumentState,
    request: &str,
    kind: SaveKind,
    text: &str,
    version: Option<&str>,
) -> Result<PostDocumentState, DocumentError> {
    let mut d = s.document.clone();
    d.body = text.into();
    documents::save_document_once(
        p,
        a.grant(),
        &s.post_id,
        &s.draft_revision,
        request,
        d,
        SaveMode {
            kind,
            edit_session: Some("a".into()),
            schedule_version: version.map(str::to_owned),
        },
        None,
    )
    .await
}
pub(super) async fn schedule(p: &Pool, a: &TestWriter, s: &PostDocumentState) -> PostSchedule {
    schedule_at(p, a, s, "2030-01-01T00:00:00Z", None).await
}
/// Schedule the draft for `due_at` in place of the schedule `replaces`.
async fn schedule_at(
    p: &Pool,
    a: &TestWriter,
    s: &PostDocumentState,
    due_at: &str,
    replaces: Option<&str>,
) -> PostSchedule {
    schedule_post(
        p,
        a.grant(),
        &s.post_id,
        ScheduleRequest {
            expected_revision: s.draft_revision.clone(),
            expected_schedule_version: replaces.map(str::to_owned),
            due_at: due_at.into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap()
}
/// The revision and the text of the one publication that waits.
async fn queued(p: &Pool) -> (String, String) {
    let (revision, snapshot): (i64, String) = sqlx::query_as(
        "SELECT revision,snapshot_json FROM publication_operations WHERE resource_kind='post'",
    )
    .fetch_one(p)
    .await
    .unwrap();
    let input: sakka_content::content::published_inputs::PublishedPostInput =
        serde_json::from_str(&snapshot).unwrap();
    (revision.to_string(), input.envelope.raw().to_owned())
}
#[tokio::test]
async fn automatic_saves_never_change_the_scheduled_revision() {
    let (p, a, s) = setup().await;
    let scheduled = schedule(&p, &a, &s).await;
    let unaware = save(&p, &a, &s, SaveKind::Automatic, "typed later").await;
    assert_ne!(unaware.draft_revision, s.draft_revision);
    assert_eq!(unaware.schedule, Some(scheduled.clone()));
    let aware = save_knowing(
        &p,
        &a,
        &unaware,
        SaveKind::Automatic,
        "typed with the schedule on screen",
        Some(&scheduled.version),
    )
    .await;
    assert_eq!(aware.schedule, Some(scheduled));
    cleanup(p).await;
}
#[tokio::test]
async fn explicit_save_repoints_a_waiting_schedule() {
    let (p, a, s) = setup().await;
    let scheduled = schedule(&p, &a, &s).await;
    let later = save_knowing(
        &p,
        &a,
        &s,
        SaveKind::Explicit,
        "saved later",
        Some(&scheduled.version),
    )
    .await;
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
            "2030-01-02T00:00:00Z".parse::<jiff::Timestamp>().unwrap()
        )
        .await
        .unwrap(),
        1
    );
    let (revision, raw) = queued(&p).await;
    assert_eq!(revision, kept.draft_revision);
    assert!(raw.contains("kept text"));
    assert!(!raw.contains("typed later"));
    cleanup(p).await;
}
#[tokio::test]
async fn an_explicit_save_that_names_no_schedule_leaves_the_waiting_one() {
    let (p, a, s) = setup().await;
    let scheduled = schedule(&p, &a, &s).await;
    let later = save(&p, &a, &s, SaveKind::Explicit, "unfinished text").await;
    assert_eq!(later.document.body, "unfinished text");
    assert_ne!(later.draft_revision, s.draft_revision);
    assert_eq!(later.schedule, Some(scheduled.clone()));
    // The writer knows the schedule now, so saving the same text again includes it.
    let again = save_knowing(
        &p,
        &a,
        &later,
        SaveKind::Explicit,
        "unfinished text",
        Some(&scheduled.version),
    )
    .await;
    assert_eq!(again.draft_revision, later.draft_revision);
    assert_eq!(again.schedule.unwrap().saved_revision, later.draft_revision);
    cleanup(p).await;
}
#[tokio::test]
async fn an_explicit_save_that_names_an_older_schedule_leaves_the_new_time() {
    let (p, a, s) = setup().await;
    let seen = schedule(&p, &a, &s).await;
    let changed = schedule_at(&p, &a, &s, "2031-01-01T00:00:00Z", Some(&seen.version)).await;
    assert_ne!(changed.version, seen.version);
    let later = save_knowing(
        &p,
        &a,
        &s,
        SaveKind::Explicit,
        "unfinished text",
        Some(&seen.version),
    )
    .await;
    assert_ne!(later.draft_revision, s.draft_revision);
    assert_eq!(later.schedule, Some(changed));
    cleanup(p).await;
}
#[tokio::test]
async fn a_due_schedule_publishes_the_text_before_a_save_that_did_not_know_it() {
    let (p, a, s) = setup().await;
    schedule(&p, &a, &s).await;
    save(&p, &a, &s, SaveKind::Explicit, "unfinished text").await;
    let due = "2030-01-02T00:00:00Z".parse::<jiff::Timestamp>().unwrap();
    assert_eq!(dispatch_due_posts(&p, due).await.unwrap(), 1);
    let (revision, raw) = queued(&p).await;
    assert_eq!(revision, s.draft_revision);
    assert!(raw.contains("Initial"));
    assert!(!raw.contains("unfinished text"));
    cleanup(p).await;
}
#[tokio::test]
async fn a_repeated_save_that_did_not_know_the_schedule_answers_the_same() {
    let (p, a, s) = setup().await;
    let scheduled = schedule(&p, &a, &s).await;
    let request = uuid::Uuid::new_v4().to_string();
    let text = "unfinished text";
    let first = send(&p, &a, &s, &request, SaveKind::Explicit, text, None)
        .await
        .unwrap();
    assert_eq!(first.schedule, Some(scheduled.clone()));
    schedule_at(
        &p,
        &a,
        &first,
        "2031-01-01T00:00:00Z",
        Some(&scheduled.version),
    )
    .await;
    let repeated = send(&p, &a, &s, &request, SaveKind::Explicit, text, None)
        .await
        .unwrap();
    assert_eq!(repeated.draft_revision, first.draft_revision);
    assert_eq!(repeated.document, first.document);
    assert_eq!(repeated.schedule, first.schedule);
    // The same request ID with another known schedule is another request.
    assert!(matches!(
        send(&p, &a, &s, &request, SaveKind::Explicit, text, Some("1")).await,
        Err(DocumentError::Conflict)
    ));
    cleanup(p).await;
}
/// Save receipts hash the serialized mode, and a request sent before the field existed
/// must still match its receipt.
#[test]
fn a_mode_without_a_schedule_serializes_as_before_the_field() {
    let mode = SaveMode {
        kind: SaveKind::Explicit,
        edit_session: Some("a".into()),
        schedule_version: None,
    };
    assert_eq!(
        serde_json::to_string(&mode).unwrap(),
        r#"{"kind":"explicit","editSession":"a"}"#
    );
    let read: SaveMode = serde_json::from_str(r#"{"kind":"explicit","editSession":"a"}"#).unwrap();
    assert_eq!(read, mode);
}
#[tokio::test]
async fn a_save_refuses_a_schedule_version_that_is_no_version_number() {
    let (p, a, s) = setup().await;
    for version in ["", "0", "-1", "01", "one"] {
        for kind in [SaveKind::Explicit, SaveKind::Automatic] {
            let request = uuid::Uuid::new_v4().to_string();
            let refused = send(&p, &a, &s, &request, kind, "text", Some(version)).await;
            assert!(
                matches!(&refused, Err(DocumentError::Invalid(m)) if m == "Invalid schedule version"),
                "{version:?}: {refused:?}"
            );
        }
    }
    let current = documents::get_document(&p, &a.reader(), &s.post_id)
        .await
        .unwrap();
    assert_eq!(current, s);
    cleanup(p).await;
}
#[tokio::test]
async fn a_restore_moves_only_the_schedule_the_writer_saw() {
    let (p, a, s) = setup().await;
    let older = save(&p, &a, &s, SaveKind::Explicit, "older text").await;
    let saved = save(&p, &a, &older, SaveKind::Explicit, "newer text").await;
    let scheduled = schedule(&p, &a, &saved).await;
    let slot = documents::list_slots(&p, &a.reader(), &s.post_id)
        .await
        .unwrap()[0]
        .slot;
    let restore = async |expected: &str, version: Option<&str>| {
        documents::restore_version_audited(
            &p,
            a.grant(),
            &s.post_id,
            expected,
            RestoreSource::DraftSlot(slot),
            version,
            None,
            &[],
        )
        .await
        .unwrap()
        .0
    };
    let unaware = restore(&saved.draft_revision, None).await;
    assert_eq!(unaware.document.body, "older text");
    assert_ne!(unaware.draft_revision, saved.draft_revision);
    assert_eq!(unaware.schedule, Some(scheduled.clone()));
    let aware = restore(&unaware.draft_revision, Some(&scheduled.version)).await;
    assert_eq!(aware.schedule.unwrap().saved_revision, aware.draft_revision);
    let revision = RestoreSource::Revision(s.draft_revision.clone());
    let refused = documents::restore_version_audited(
        &p,
        a.grant(),
        &s.post_id,
        &aware.draft_revision,
        revision,
        Some(&scheduled.version),
        None,
        &[],
    )
    .await;
    assert!(matches!(refused, Err(DocumentError::Invalid(_))));
    cleanup(p).await;
}
