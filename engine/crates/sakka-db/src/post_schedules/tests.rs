use super::*;
use crate::{
    post_documents::{self, CreateDocumentRequest, PostScheduleState},
    test_support::{cleanup, pool},
};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
pub(super) fn now() -> jiff::Timestamp {
    "2026-10-27T12:00:00Z".parse().unwrap()
}
pub(super) fn req(due: &str) -> ScheduleRequest {
    ScheduleRequest {
        expected_revision: "1".into(),
        expected_schedule_version: None,
        due_at: due.into(),
        request_id: uuid::Uuid::new_v4().to_string(),
    }
}
async fn seed(
    p: &Pool,
    name: &str,
) -> (
    crate::test_support::TestWriter,
    post_documents::PostDocumentState,
) {
    let a = crate::test_support::writer(
        p,
        crate::users::create(p, name, "test", crate::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    crate::permissions::set(p, a.user_id, "news", "author")
        .await
        .unwrap();
    let document = SourceEnvelope::parse(
        "---\ntitle = \"A\"\ndate = \"2026-10-27\"\ndraft = true\n---\nBody A".into(),
    )
    .unwrap()
    .draft();
    let s = post_documents::create_document(
        p,
        a.grant(),
        CreateDocumentRequest {
            mode: crate::post_documents::SaveMode {
                kind: crate::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "articles".into(),
            slug: Some(name.into()),
            title_slug: None,
            document,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    (a, s)
}
// Seed the schema as it existed at 0107, independently of current save APIs.
async fn seed_legacy_schedule_document(
    p: &Pool,
    name: &str,
    raw: &str,
) -> (crate::test_support::TestWriter, String) {
    use sha2::{Digest, Sha256};

    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(p)
        .await
        .unwrap();
    let actor = crate::test_support::writer_before_second_factors(
        p,
        crate::users::create(p, name, "test", crate::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    crate::permissions::set(p, actor.user_id, "news", "author")
        .await
        .unwrap();
    let post_id = uuid::Uuid::new_v4().to_string();
    let mut tx = crate::begin_write(p).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,created_at) VALUES($1,'news','articles',$2,$3,2,0)"))
        .bind(&post_id).bind(name).bind(actor.user_id).execute(&mut **tx).await.unwrap();
    let initial = "---\ntitle = \"A\"\ndate = \"2026-10-27\"\ndraft = true\n---\nBody A";
    for (revision, source) in [(1i64, initial), (2, raw)] {
        let checksum: String = Sha256::digest(source.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,$2,'news','articles',$3,$4,$5,$6,0)"))
            .bind(&post_id).bind(revision).bind(name).bind(source).bind(checksum).bind(actor.user_id).execute(&mut **tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    (actor, post_id)
}
pub(super) async fn fixture() -> (
    Pool,
    crate::test_support::TestWriter,
    post_documents::PostDocumentState,
) {
    let p = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    let (a, s) = seed(&p, "first").await;
    (p, a, s)
}
async fn operations(p: &Pool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations WHERE resource_kind='post'")
        .fetch_one(p)
        .await
        .unwrap()
}
#[tokio::test]
async fn post_schedules_capture_a_without_admission_until_exact_due() {
    let (p, a, s) = fixture().await;
    let saved = schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T14:00:00+02:00"))
        .await
        .unwrap();
    assert_eq!(saved.state, PostScheduleState::Waiting);
    assert_eq!(saved.due_at, "2026-10-27T12:00:00.000000000Z");
    assert_eq!(operations(&p).await, 0);
    let mut d = s.document;
    d.body = "SECRET B".into();
    d.metadata.title = "SECRET B".into();
    post_documents::save_document_once(
        &p,
        a.grant(),
        &s.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
        d,
        post_documents::SaveMode {
            kind: post_documents::SaveKind::Automatic,
            edit_session: Some("later".into()),
            schedule_version: None,
        },
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        dispatch_due_posts(&p, now() - jiff::SignedDuration::from_nanos(1))
            .await
            .unwrap(),
        0
    );
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    assert_eq!(
        dispatch_due_posts(&p, now() + jiff::SignedDuration::from_secs(1))
            .await
            .unwrap(),
        0
    );
    let json: String = sqlx::query_scalar(
        "SELECT snapshot_json FROM publication_operations WHERE resource_kind='post'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&json).unwrap();
    assert_eq!(input.revision, "1");
    assert_eq!(input.envelope.body(), "Body A");
    assert!(!json.contains("SECRET B"));
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_fractional_deadline_never_admits_early() {
    let (p, a, s) = fixture().await;
    schedule_post(
        &p,
        a.grant(),
        &s.post_id,
        req("2026-10-27T12:00:00.500000001Z"),
    )
    .await
    .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    assert_eq!(
        dispatch_due_posts(&p, now() + jiff::SignedDuration::from_nanos(500000000))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        dispatch_due_posts(&p, now() + jiff::SignedDuration::from_nanos(500000001))
            .await
            .unwrap(),
        1
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_replay_cas_cancel_and_reschedule_are_explicit() {
    let (p, a, s) = fixture().await;
    let r = req("2026-10-28T00:00:00Z");
    let first = schedule_post(&p, a.grant(), &s.post_id, r.clone())
        .await
        .unwrap();
    assert_eq!(
        schedule_post(&p, a.grant(), &s.post_id, r.clone())
            .await
            .unwrap(),
        first
    );
    let mut bad = r.clone();
    bad.due_at = "2026-10-29T00:00:00Z".into();
    assert!(matches!(
        schedule_post(&p, a.grant(), &s.post_id, bad).await,
        Err(DocumentError::Conflict)
    ));
    let cancelled = cancel_schedule(&p, a.grant(), &s.post_id, "1")
        .await
        .unwrap();
    assert_eq!(cancelled.version, "2");
    assert_eq!(cancelled.state, PostScheduleState::Cancelled);
    assert_eq!(
        cancel_schedule(&p, a.grant(), &s.post_id, "1")
            .await
            .unwrap(),
        cancelled
    );
    assert_eq!(
        schedule_post(&p, a.grant(), &s.post_id, r).await.unwrap(),
        first
    );
    let mut next = req("2026-10-30T00:00:00Z");
    next.expected_schedule_version = Some("2".into());
    assert_eq!(
        schedule_post(&p, a.grant(), &s.post_id, next)
            .await
            .unwrap()
            .version,
        "3"
    );
    assert!(
        cancel_schedule(&p, a.grant(), &s.post_id, "1")
            .await
            .is_err()
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_revoked_actor_is_blocked_without_starving_other_due_rows() {
    let (p, a, s) = fixture().await;
    let (b, t) = seed(&p, "second").await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T11:00:00Z"))
        .await
        .unwrap();
    schedule_post(&p, b.grant(), &t.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    crate::permissions::delete(&p, a.user_id, "news")
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    let state: String = sqlx::query_scalar(crate::sq(
        "SELECT state FROM post_document_schedules WHERE post_id=$1",
    ))
    .bind(&s.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(state, "blocked");
    crate::permissions::set(&p, a.user_id, "news", "author")
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    let mut r = req("2026-10-27T12:00:00Z");
    r.expected_schedule_version = Some("1".into());
    schedule_post(&p, a.grant(), &s.post_id, r).await.unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_concurrent_ticks_and_admitted_operation_protect_replacement() {
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    let (x, y) = tokio::join!(dispatch_due_posts(&p, now()), dispatch_due_posts(&p, now()));
    assert_eq!(x.unwrap() + y.unwrap(), 1);
    assert_eq!(operations(&p).await, 1);
    let mut r = req("2026-10-28T00:00:00Z");
    r.expected_schedule_version = Some("1".into());
    assert!(
        schedule_post(&p, a.grant(), &s.post_id, r.clone())
            .await
            .is_err()
    );
    assert!(
        cancel_schedule(&p, a.grant(), &s.post_id, "1")
            .await
            .is_err()
    );
    let id: String =
        sqlx::query_scalar("SELECT id FROM publication_operations WHERE resource_kind='post'")
            .fetch_one(&p)
            .await
            .unwrap();
    crate::publications::terminal(&p, &id, "failed", "Build failed")
        .await
        .unwrap();
    assert_eq!(
        schedule_post(&p, a.grant(), &s.post_id, r)
            .await
            .unwrap()
            .state,
        PostScheduleState::Waiting
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_move_keeps_capture_and_tombstone_cancels_waiting() {
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    crate::test_support::move_record(
        &p,
        &s.post_id,
        &post_documents::PostLocation {
            slug: "moved".into(),
            ..s.location.clone()
        },
    )
    .await
    .unwrap();
    let moved = post_documents::get_document(&p, &a.reader(), &s.post_id)
        .await
        .unwrap();
    assert_eq!(moved.schedule.unwrap().saved_revision, "1");
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    let json: String = sqlx::query_scalar(
        "SELECT snapshot_json FROM publication_operations WHERE resource_kind='post'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&json).unwrap();
    assert_eq!(input.location, moved.location);
    let (b, t) = seed(&p, "deleted").await;
    schedule_post(&p, b.grant(), &t.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    post_documents::tombstone_document(&p, b.grant(), &t.post_id, "1")
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    let state: String = sqlx::query_scalar(crate::sq(
        "SELECT state FROM post_document_schedules WHERE post_id=$1",
    ))
    .bind(t.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(state, "cancelled");
    cleanup(p).await;
}

#[tokio::test]
async fn post_schedules_upgrade_preserves_offset_nanoseconds_and_exact_legacy_source() {
    let p = crate::test_support::pool_at_version(107).await;
    let raw = "---\r\ntitle = \"A\" # retain\r\ndate = \"2026-10-27\"\r\ndraft = false\r\npublish_at = \"2026-10-27T14:00:00.000000001+02:00\"\r\ncustom = 7\r\n---\r\nBody A";
    let (a, post_id) = seed_legacy_schedule_document(&p, "upgrade", raw).await;
    sqlx::query(crate::sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state) VALUES($1,1,2,'2026-10-27T14:00:00.000000001+02:00',$2,0,$3,'waiting')")).bind(&post_id).bind(a.user_id).bind(uuid::Uuid::new_v4().to_string()).execute(&p).await.unwrap();
    crate::test_support::finish_migrations(&p).await;
    normalize_legacy_due_times(&p).await.unwrap();
    let due: String = sqlx::query_scalar("SELECT due_at FROM post_document_schedules")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(due, "2026-10-27T12:00:00.000000001Z");
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    assert_eq!(
        dispatch_due_posts(&p, now() + jiff::SignedDuration::from_nanos(1))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        post_documents::history(&p, &a.reader(), &post_id)
            .await
            .unwrap()[1]
            .raw_post,
        raw
    );
    cleanup(p).await;
    let (p, a, s) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let raw = "---\r\ntitle = \"Legacy\" # retain\r\ndate = \"2026-10-27\"\r\npublish_at = \"2030-01-01T03:00:00.123456789+03:00\"\r\ncustom = 7\r\n---\r\nBody";
    let adopted = crate::test_support::post_from_file(
        &p,
        a.grant(),
        &post_documents::PostLocation {
            slug: "legacy".into(),
            ..s.location
        },
        raw,
    )
    .await
    .unwrap();
    assert!(adopted.schedule.is_none());
    assert_eq!(
        adopted.status.scheduled_for.as_deref(),
        Some("2030-01-01T03:00:00.123456789+03:00")
    );
    assert_eq!(
        post_documents::history(&p, &a.reader(), &adopted.post_id)
            .await
            .unwrap()[0]
            .raw_post,
        raw
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_queue_full_stays_waiting_and_enqueue_failure_rolls_back() {
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    for n in 0..64i64 {
        sqlx::query(crate::sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'page',$3,0,'{}','queued',0,0)")).bind(uuid::Uuid::new_v4().to_string()).bind(uuid::Uuid::new_v4().to_string()).bind(n).execute(&p).await.unwrap();
    }
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    let state: String = sqlx::query_scalar("SELECT state FROM post_document_schedules")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(state, "waiting");
    sqlx::query("DELETE FROM publication_operations WHERE resource_kind='page' AND resource_id=0")
        .execute(&p)
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    cleanup(p).await;
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    crate::test_support::reject_write(&p, "publication_operations", "INSERT").await;
    assert!(dispatch_due_posts(&p, now()).await.is_err());
    assert_eq!(operations(&p).await, 0);
    let (state, operation): (String, Option<String>) =
        sqlx::query_as("SELECT state,operation_id FROM post_document_schedules")
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(state, "waiting");
    assert_eq!(operation, None);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_publication_resources")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(count, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_versions_ids_and_utc_year_are_bounded() {
    let (p, a, s) = fixture().await;
    for time in [
        "not a time",
        "+10000-01-01T00:00:00Z",
        "0000-01-01T00:00:00+01:00",
    ] {
        assert!(matches!(
            schedule_post(&p, a.grant(), &s.post_id, req(time)).await,
            Err(DocumentError::Invalid(_))
        ));
    }
    for rev in ["0", "01", "-1"] {
        let mut r = req("2026-10-27T12:00:00Z");
        r.expected_revision = rev.into();
        assert!(matches!(
            schedule_post(&p, a.grant(), &s.post_id, r).await,
            Err(DocumentError::Invalid(_))
        ));
    }
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    sqlx::query(crate::sq("UPDATE post_document_schedules SET version=$1"))
        .bind(i64::MAX)
        .execute(&p)
        .await
        .unwrap();
    assert!(matches!(
        cancel_schedule(&p, a.grant(), &s.post_id, &i64::MAX.to_string()).await,
        Err(DocumentError::Limit)
    ));
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    cleanup(p).await;
}
#[tokio::test]
async fn post_schedules_current_owner_and_membership_guard_every_action() {
    let (p, a, s) = fixture().await;
    let other = crate::test_support::writer(
        &p,
        crate::users::create(&p, "other", "test", crate::users::Role::Admin)
            .await
            .unwrap(),
    )
    .await;
    // A site admin with no role in the space may not learn the post exists.
    assert!(matches!(
        schedule_post(&p, other.grant(), &s.post_id, req("2026-10-27T12:00:00Z")).await,
        Err(DocumentError::Missing)
    ));
    crate::permissions::set(&p, other.user_id, "news", "author")
        .await
        .unwrap();
    let mut request = req("2026-10-27T12:00:00Z");
    request.expected_revision = "999".into();
    assert!(matches!(
        schedule_post(&p, other.grant(), &s.post_id, request).await,
        Err(DocumentError::Missing)
    ));
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    crate::permissions::delete(&p, a.user_id, "news")
        .await
        .unwrap();
    assert!(matches!(
        cancel_schedule(&p, a.grant(), &s.post_id, "1").await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn post_schedules_explicit_reschedule_selects_b_and_existing_admission_is_not_duplicated() {
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-28T12:00:00Z"))
        .await
        .unwrap();
    let mut d = s.document;
    d.body = "Explicit B".into();
    post_documents::save_document(&p, a.grant(), &s.post_id, "1", d, None)
        .await
        .unwrap();
    let mut next = req("2026-10-27T12:00:00Z");
    next.expected_revision = "2".into();
    next.expected_schedule_version = Some("1".into());
    let schedule = schedule_post(&p, a.grant(), &s.post_id, next)
        .await
        .unwrap();
    assert_eq!(schedule.saved_revision, "2");
    assert_eq!(schedule.version, "2");
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    let json: String = sqlx::query_scalar(
        "SELECT snapshot_json FROM publication_operations WHERE resource_kind='post'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&json).unwrap();
    assert_eq!(input.revision, "2");
    assert_eq!(input.envelope.body(), "Explicit B");
    cleanup(p).await;
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    let existing = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &s.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    assert_eq!(operations(&p).await, 1);
    let op: Option<String> = sqlx::query_scalar("SELECT operation_id FROM post_document_schedules")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(op, Some(existing.id));
    cleanup(p).await;
}

#[tokio::test]
async fn post_schedules_legacy_draft_future_metadata_does_not_create_publication_intent() {
    let (p, a, s) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let mut draft = s.document.clone();
    draft.metadata.publish_at = Some("2030-01-01T00:00:00Z".into());
    let created = post_documents::create_document(
        &p,
        a.grant(),
        CreateDocumentRequest {
            mode: crate::post_documents::SaveMode {
                kind: crate::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "articles".into(),
            slug: Some("new-private".into()),
            title_slug: None,
            document: draft,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    assert!(created.schedule.is_none());
    let mut draft = created.document;
    draft.body = "Still private".into();
    assert!(
        post_documents::save_document(&p, a.grant(), &created.post_id, "1", draft, None)
            .await
            .unwrap()
            .schedule
            .is_none()
    );
    let raw = "---\ntitle = \"Private draft\"\ndate = \"2026-10-27\"\ndraft = true\npublish_at = \"2030-01-01T00:00:00Z\"\n---\nPrivate body";
    let adopted = crate::test_support::post_from_file(
        &p,
        a.grant(),
        &post_documents::PostLocation {
            slug: "legacy-private".into(),
            ..s.location
        },
        raw,
    )
    .await
    .unwrap();
    assert!(adopted.schedule.is_none());
    assert_eq!(
        dispatch_due_posts(
            &p,
            "2031-01-01T00:00:00Z".parse::<jiff::Timestamp>().unwrap()
        )
        .await
        .unwrap(),
        0
    );
    assert_eq!(operations(&p).await, 0);
    assert_eq!(
        post_documents::history(&p, &a.reader(), &adopted.post_id)
            .await
            .unwrap()[0]
            .raw_post,
        raw
    );
    cleanup(p).await;
}

#[tokio::test]
async fn post_schedules_upgrade_does_not_revive_implicit_legacy_draft_intent() {
    let p = crate::test_support::pool_at_version(107).await;
    let raw = "---\ntitle = \"A\"\ndate = \"2026-10-27\"\ndraft = true\npublish_at = \"2030-01-01T00:00:00Z\"\n---\nBody A";
    let document = SourceEnvelope::parse(raw.into()).unwrap().draft();
    let (a, post_id) = seed_legacy_schedule_document(&p, "old-private", raw).await;
    sqlx::query(crate::sq("INSERT INTO post_document_schedules(post_id,version,saved_revision,due_at,requested_by,requested_at,request_id,state) VALUES($1,1,2,'2030-01-01T00:00:00Z',$2,0,$3,'waiting')")).bind(&post_id).bind(a.user_id).bind(uuid::Uuid::new_v4().to_string()).execute(&p).await.unwrap();
    crate::test_support::finish_migrations(&p).await;
    normalize_legacy_due_times(&p).await.unwrap();
    let current = post_documents::get_document(&p, &a.reader(), &post_id)
        .await
        .unwrap();
    assert_eq!(
        current.schedule.unwrap().state,
        PostScheduleState::Cancelled
    );
    assert_eq!(current.document, document);
    assert_eq!(
        dispatch_due_posts(
            &p,
            "2031-01-01T00:00:00Z".parse::<jiff::Timestamp>().unwrap()
        )
        .await
        .unwrap(),
        0
    );
    assert_eq!(operations(&p).await, 0);
    cleanup(p).await;
}
/// A public adopted post whose address other published content links to. A private revision
/// of it fails in `enqueue_in` after the operation and claim rows are written.
async fn linked_public_post(
    p: &Pool,
    a: &crate::test_support::TestWriter,
) -> post_documents::PostDocumentState {
    let raw = "---\ntitle = \"Linked\"\ndate = \"2026-10-27\"\n---\nBody";
    let location = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "linked".into(),
    };
    let fm = sakka_content::content::frontmatter::parse_frontmatter(raw)
        .unwrap()
        .0;
    crate::posts::upsert(
        p,
        &crate::posts::row_from_fm(
            "news",
            "articles",
            "linked",
            &fm,
            std::path::Path::new("missing"),
            Some(a.user_id),
        ),
    )
    .await
    .unwrap();
    let adopted = crate::test_support::post_from_file(p, a.grant(), &location, raw)
        .await
        .unwrap();
    let reference = crate::content_references::owned(
        p,
        "post",
        "news",
        "articles",
        "linked",
        crate::content_references::ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    sqlx::query(crate::sq("INSERT INTO content_dependencies(source_kind,source_id,source_owner,phase,target_key,owner_key) VALUES('page',1,'other','published',$1,$2)"))
        .bind(&reference.key).bind(&reference.key).execute(p).await.unwrap();
    let mut private = adopted.document.clone();
    private.metadata.visibility = "private".into();
    post_documents::save_document(p, a.grant(), &adopted.post_id, "1", private, None)
        .await
        .unwrap()
}
async fn rows_for(p: &Pool, post: &str) -> Vec<i64> {
    let mut counts = vec![];
    for sql in [
        "SELECT COUNT(*) FROM post_publication_claims WHERE post_id=$1",
        "SELECT COUNT(*) FROM post_public_retirements WHERE post_id=$1",
        "SELECT COUNT(*) FROM post_publication_resources WHERE post_id=$1",
    ] {
        counts.push(
            sqlx::query_scalar(crate::sq(sql))
                .bind(post)
                .fetch_one(p)
                .await
                .unwrap(),
        );
    }
    counts
}
#[tokio::test]
async fn post_schedules_one_refused_schedule_blocks_only_itself() {
    let (p, a, second) = fixture().await;
    let linked = linked_public_post(&p, &a).await;
    let mut request = req("2026-10-27T10:00:00Z");
    request.expected_revision = linked.draft_revision.clone();
    schedule_post(&p, a.grant(), &linked.post_id, request)
        .await
        .unwrap();
    schedule_post(&p, a.grant(), &second.post_id, req("2026-10-27T11:00:00Z"))
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    let state = |post: String| {
        let (p, a) = (p.clone(), a.reader());
        async move {
            post_documents::get_document(&p, &a, &post)
                .await
                .unwrap()
                .schedule
                .unwrap()
                .state
        }
    };
    assert_eq!(
        state(linked.post_id.clone()).await,
        PostScheduleState::Blocked
    );
    assert_eq!(
        state(second.post_id.clone()).await,
        PostScheduleState::Admitted
    );
    assert_eq!(operations(&p).await, 1);
    assert_eq!(
        rows_for(&p, &linked.post_id).await,
        vec![0, 0, 0],
        "A blocked schedule leaves no publication rows behind"
    );
    assert_eq!(
        dispatch_due_posts(&p, now() + jiff::SignedDuration::from_secs(1))
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn dispatch_admits_after_requester_session_is_gone() {
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    sqlx::query(crate::sq("DELETE FROM sessions WHERE user_id=$1"))
        .bind(a.user_id)
        .execute(&p)
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    assert_eq!(operations(&p).await, 1);
    cleanup(p).await;
}
async fn disable(p: &Pool, user: i64, disabled: bool) {
    use crate::users::{AccessUpdate, set_disabled_authorized};
    assert_eq!(
        set_disabled_authorized(p, user, disabled, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
}
async fn schedule_state(p: &Pool, post: &str) -> String {
    sqlx::query_scalar(crate::sq(
        "SELECT state FROM post_document_schedules WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(p)
    .await
    .unwrap()
}
#[tokio::test]
async fn a_schedule_due_while_its_author_is_disabled_needs_rescheduling() {
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    disable(&p, a.user_id, true).await;
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    assert_eq!(schedule_state(&p, &s.post_id).await, "blocked");

    disable(&p, a.user_id, false).await;
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    assert_eq!(operations(&p).await, 0);

    let writer = crate::test_support::writer(&p, a.user_id).await;
    let mut again = req("2026-10-27T12:00:00Z");
    again.expected_schedule_version = Some("1".into());
    schedule_post(&p, writer.grant(), &s.post_id, again)
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    cleanup(p).await;
}
/// A site administrator may schedule a post it does not own.
#[tokio::test]
async fn a_schedule_by_a_disabled_admin_is_blocked_on_another_authors_post() {
    let (p, _, s) = fixture().await;
    let admin = crate::users::create(&p, "admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&p, admin, "news", "author")
        .await
        .unwrap();
    crate::users::create(&p, "other-admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    let writer = crate::test_support::writer(&p, admin).await;
    schedule_post(&p, writer.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    disable(&p, admin, true).await;
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
    assert_eq!(schedule_state(&p, &s.post_id).await, "blocked");
    cleanup(p).await;
}
#[tokio::test]
async fn a_schedule_stays_blocked_after_its_author_gets_access_back() {
    for role_lost in [false, true] {
        let (p, a, s) = fixture().await;
        schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
            .await
            .unwrap();
        if role_lost {
            crate::permissions::delete(&p, a.user_id, "news")
                .await
                .unwrap();
        } else {
            disable(&p, a.user_id, true).await;
        }
        assert_eq!(schedule_state(&p, &s.post_id).await, "blocked");
        if role_lost {
            crate::permissions::set(&p, a.user_id, "news", "author")
                .await
                .unwrap();
        } else {
            disable(&p, a.user_id, false).await;
        }
        assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 0);
        assert_eq!(schedule_state(&p, &s.post_id).await, "blocked");
        cleanup(p).await;
    }
}
#[tokio::test]
async fn deleting_an_account_blocks_its_schedules() {
    let (p, a, s) = fixture().await;
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    crate::users::delete(&p, a.user_id).await.unwrap();
    assert_eq!(schedule_state(&p, &s.post_id).await, "blocked");
    cleanup(p).await;
}
#[tokio::test]
async fn losing_a_role_in_another_space_blocks_no_schedule() {
    let (p, a, s) = fixture().await;
    crate::permissions::set(&p, a.user_id, "other", "author")
        .await
        .unwrap();
    schedule_post(&p, a.grant(), &s.post_id, req("2026-10-27T12:00:00Z"))
        .await
        .unwrap();
    crate::permissions::delete(&p, a.user_id, "other")
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now()).await.unwrap(), 1);
    cleanup(p).await;
}
#[test]
fn canonical_due_at_matches_chrono() {
    fn due(input: &str) -> Result<String, String> {
        canonical_due_at(input).map_err(|error| match error {
            DocumentError::Invalid(message) => message,
            other => panic!("{input:?}: {other:?}"),
        })
    }
    let invalid = || Err::<String, String>("Invalid schedule time".into());
    let year = || Err::<String, String>("Schedule time must use a four-digit UTC year".into());
    let ok = |value: &str| Ok::<String, String>(value.into());
    let fraction_65_bytes = format!("2026-10-09T07:00:53.{}Z", "1".repeat(44));
    let cases = [
        ("2026-10-27T12:00:00Z", ok("2026-10-27T12:00:00.000000000Z")),
        (
            "2026-10-09T07:00:53.123+09:00",
            ok("2026-10-08T22:00:53.123000000Z"),
        ),
        (
            "2026-10-09T07:00:53-00:00",
            ok("2026-10-09T07:00:53.000000000Z"),
        ),
        (
            "2026-10-09T07:00:53\u{2212}01:00",
            ok("2026-10-09T08:00:53.000000000Z"),
        ),
        ("2026-10-09T23:59:60Z", ok("2026-10-09T23:59:60.000000000Z")),
        (
            "1969-12-31T23:59:59.5Z",
            ok("1969-12-31T23:59:59.500000000Z"),
        ),
        (
            "2026-10-09T07:00:53.1234567890123+09:00",
            ok("2026-10-08T22:00:53.123456789Z"),
        ),
        ("9999-12-31T23:00:00Z", ok("9999-12-31T23:00:00.000000000Z")),
        ("9999-12-31T23:00:00-05:00", year()),
        ("0000-01-01T00:00:00+01:00", year()),
        ("0000-01-01T00:00:00Z", ok("0000-01-01T00:00:00.000000000Z")),
        (fraction_65_bytes.as_str(), invalid()),
        ("2026-10-09T07:00:53", invalid()),
        ("2026-10-09T07:00:53+24:00", invalid()),
        ("garbage", invalid()),
    ];
    for (input, expected) in cases {
        assert_eq!(due(input), expected, "{input:?}");
    }
}
