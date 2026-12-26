//! Published history and status through real admission, export and promotion.
//! Retention checks use private saves; no test writes published files.
use super::*;
use crate::publications::posts::tests::public_output_tests::publish;
use serde_json::{Value, json};

async fn published(p: &Pool, a: &crate::test_support::TestWriter) -> PostDocumentState {
    let first = create_document(p, a.grant(), request()).await.unwrap();
    publish(p, a, &first.post_id, "1", "version-1").await;
    get_document(p, &a.reader(), &first.post_id).await.unwrap()
}

fn status(state: &PostDocumentState) -> Value {
    serde_json::to_value(state).unwrap()["status"].clone()
}

#[tokio::test]
async fn a_replayed_create_answers_with_its_first_status() {
    let (p, a) = fixture().await;
    let request = request();
    let first = create_document(&p, a.grant(), request.clone())
        .await
        .unwrap();
    let mut document = first.document.clone();
    document.body = "Later private text".into();
    save_document(&p, a.grant(), &first.post_id, "1", document, None)
        .await
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_draft_slots SET saved_at=saved_at+100 WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();

    let replayed = create_document(&p, a.grant(), request).await.unwrap();
    assert_eq!(replayed.status, first.status);
    assert_eq!(replayed, first);
    cleanup(p).await;
}

#[tokio::test]
async fn a_replayed_save_answers_with_its_first_status() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let request = uuid::Uuid::new_v4().to_string();
    let mut document_a = first.document.clone();
    document_a.metadata.draft = true;
    let saved = save_document_once(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &request,
        document_a.clone(),
        SaveMode::default(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(saved.draft_revision, "2");
    assert!(!saved.status.draft_differs);
    let mut document_b = saved.document.clone();
    document_b.body = "Later private text".into();
    let later = save_document(&p, a.grant(), &first.post_id, "2", document_b, None)
        .await
        .unwrap();
    assert!(later.status.draft_differs);
    sqlx::query(crate::sq(
        "UPDATE post_document_draft_slots SET saved_at=saved_at+100 WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();

    let replayed = save_document_once(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &request,
        document_a,
        SaveMode::default(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(replayed.status, saved.status);
    assert_eq!(replayed, saved);
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_records_a_version_with_the_publisher() {
    let (p, a) = fixture().await;
    let state = published(&p, &a).await;
    let rows: Vec<(i64, i64, String, bool, Option<i64>, Option<String>, String, String, String)> =
        sqlx::query_as(crate::sq("SELECT version,revision,origin,draft,published_by,note,raw_post,source_hash,publish_hash FROM post_document_versions WHERE post_id=$1 ORDER BY version"))
            .bind(&state.post_id).fetch_all(&p).await.unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(
        (row.0, row.1, row.2.as_str(), row.3, row.4),
        (1, 1, "editor", false, Some(a.user_id))
    );
    assert_eq!(row.5, None);
    let live = crate::publications::posts::list_published_inputs(&p, None)
        .await
        .unwrap();
    assert_eq!(row.6, live.posts[0].envelope.raw());
    assert_eq!(row.7, storage::hash(row.6.as_bytes()));
    assert_eq!(row.8, row.7);
    let head: (Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT live_version,base_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(head, (Some(1), Some(1)));
    assert_eq!(serde_json::to_value(&state).unwrap()["liveVersion"], 1);
    assert_eq!(
        serde_json::to_value(&state).unwrap()["addressFollowsTitle"],
        false
    );
    cleanup(p).await;
}

#[tokio::test]
async fn status_is_published_with_no_changes_right_after_publish() {
    let (p, a) = fixture().await;
    let state = published(&p, &a).await;
    let s = status(&state);
    assert_eq!(s["state"], "published");
    assert_eq!(s["scheduledFor"], Value::Null);
    assert_eq!(s["draftDiffers"], false);
    assert_eq!(s["liveChanged"], false);
    assert_eq!(s["live"]["version"], 1);
    assert_eq!(
        s["live"]["publishedBy"],
        json!({"id": a.user_id, "name": "owner"})
    );
    assert!(s["live"]["publishedAt"].as_i64().unwrap() > 0);
    let saved: i64 = sqlx::query_scalar(crate::sq(
        "SELECT created_at FROM post_document_revisions WHERE post_id=$1 AND revision=1",
    ))
    .bind(&state.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(s["draftSavedAt"], saved);
    crate::users::set_display_name(&p, a.user_id, Some("An Author"))
        .await
        .unwrap();
    let state = get_document(&p, &a.reader(), &state.post_id).await.unwrap();
    assert_eq!(status(&state)["live"]["publishedBy"]["name"], "An Author");
    cleanup(p).await;
}

#[tokio::test]
async fn status_shows_changes_after_a_draft_save() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let mut document = first.document;
    document.body = "Private changes".into();
    let state = save_document(&p, a.grant(), &first.post_id, "1", document, None)
        .await
        .unwrap();
    let s = status(&state);
    assert_eq!(s["draftDiffers"], true);
    assert_eq!(s["state"], "published");
    assert_eq!(s["liveChanged"], false);
    // A different base matters only while the draft differs from live.
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET base_version=NULL WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .execute(&p)
    .await
    .unwrap();
    let state = get_document(&p, &a.reader(), &state.post_id).await.unwrap();
    assert_eq!(status(&state)["liveChanged"], true);
    cleanup(p).await;
}

#[tokio::test]
async fn a_draft_saved_with_draft_flag_matches_its_published_copy() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let mut document = first.document;
    document.metadata.draft = true;
    document.metadata.publish_at = Some("2099-01-01T00:00:00Z".into());
    let state = save_document(&p, a.grant(), &first.post_id, "1", document, None)
        .await
        .unwrap();
    assert_eq!(state.draft_revision, "2");
    assert!(state.document.metadata.draft);
    assert_eq!(status(&state)["draftDiffers"], false);
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET base_version=NULL WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .execute(&p)
    .await
    .unwrap();
    let state = get_document(&p, &a.reader(), &state.post_id).await.unwrap();
    assert_eq!(status(&state)["liveChanged"], false);
    cleanup(p).await;
}

#[tokio::test]
async fn never_published_post_is_a_draft_and_scheduled_post_is_scheduled() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let s = status(&first);
    assert_eq!(s["state"], "draft");
    assert_eq!(s["draftDiffers"], false);
    assert_eq!(s["liveChanged"], false);
    assert_eq!(s["live"], Value::Null);
    crate::post_schedules::schedule_post(
        &p,
        a.grant(),
        &first.post_id,
        crate::post_schedules::ScheduleRequest {
            expected_revision: "1".into(),
            expected_schedule_version: None,
            due_at: "2099-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    let state = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(status(&state)["state"], "scheduled");
    assert_eq!(
        status(&state)["scheduledFor"],
        "2099-01-01T00:00:00.000000000Z"
    );
    let mut tx = p.begin().await.unwrap();
    let head = storage::maintenance_head(&mut tx, &state.post_id)
        .await
        .unwrap();
    let unscheduled = crate::post_documents::status::status_for(&mut tx, &head, 1, None, 0)
        .await
        .unwrap();
    assert_eq!(unscheduled.state, PostState::Draft);
    assert!(unscheduled.scheduled_for.is_none());
    tx.commit().await.unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn versions_are_never_pruned() {
    let (p, a) = fixture().await;
    let mut state = published(&p, &a).await;
    for n in 2..=3 {
        let mut document = state.document.clone();
        document.body = format!("Published {n}");
        state = save_document(
            &p,
            a.grant(),
            &state.post_id,
            &state.draft_revision,
            document,
            None,
        )
        .await
        .unwrap();
        publish(
            &p,
            &a,
            &state.post_id,
            &state.draft_revision,
            &format!("version-{n}"),
        )
        .await;
    }
    for n in 0..6 {
        let mut document = state.document.clone();
        document.body = format!("Automatic {n}");
        state = save_document_once(
            &p,
            a.grant(),
            &state.post_id,
            &state.draft_revision,
            &uuid::Uuid::new_v4().to_string(),
            document,
            SaveMode {
                kind: SaveKind::Automatic,
                edit_session: Some(format!("session-{n}")),
                schedule_version: None,
            },
            None,
        )
        .await
        .unwrap();
    }
    let versions: Vec<(i64, i64)> = sqlx::query_as(crate::sq(
        "SELECT version,revision FROM post_document_versions WHERE post_id=$1 ORDER BY version",
    ))
    .bind(&state.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(versions, vec![(1, 1), (2, 2), (3, 3)]);
    let revisions: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT revision FROM post_document_revisions WHERE post_id=$1 ORDER BY revision",
    ))
    .bind(&state.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(revisions, vec![1, 2, 3, 6, 7, 8, 9]);
    let slots: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_document_draft_slots WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(slots, 5);
    cleanup(p).await;
}

#[tokio::test]
async fn status_of_a_head_without_a_recorded_publish_hash_compares_the_draft_text() {
    let (p, a) = fixture().await;
    let state = published(&p, &a).await;
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_publish_hash=NULL WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .execute(&p)
    .await
    .unwrap();
    let state = get_document(&p, &a.reader(), &state.post_id).await.unwrap();
    assert_eq!(status(&state)["draftDiffers"], false);
    let mut document = state.document;
    document.body = "Changed draft without a cached hash".into();
    save_document(&p, a.grant(), &state.post_id, "1", document, None)
        .await
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_publish_hash=NULL WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .execute(&p)
    .await
    .unwrap();
    let state = get_document(&p, &a.reader(), &state.post_id).await.unwrap();
    assert_eq!(status(&state)["draftDiffers"], true);
    cleanup(p).await;
}

#[tokio::test]
async fn version_constraints_refuse_invalid_origin_long_note_and_foreign_revision() {
    let (p, a) = fixture().await;
    let state = create_document(&p, a.grant(), request()).await.unwrap();
    let long_note = "界".repeat(501);
    for (origin, note, revision) in [
        ("unknown", None, 1),
        ("editor", Some(long_note.as_str()), 1),
        ("editor", None, 2),
    ] {
        let result = sqlx::query(crate::sq("INSERT INTO post_document_versions(post_id,version,revision,raw_post,source_hash,publish_hash,origin,draft,note,published_at) VALUES($1,1,$2,$3,'source','published',$4,FALSE,$5,0)"))
            .bind(&state.post_id).bind(revision).bind(RAW).bind(origin).bind(note).execute(&p).await;
        assert!(result.is_err(), "accepted invalid version: {result:?}");
    }
    cleanup(p).await;
}

#[test]
fn file_status_uses_the_draft_flag_and_future_publish_time() {
    for (draft, at, now, state, scheduled, invalid) in [
        (
            true,
            Some("2030-01-01T00:00:00Z"),
            0,
            PostState::Draft,
            None,
            None,
        ),
        (
            false,
            Some("2030-01-01T00:00:00Z"),
            0,
            PostState::Scheduled,
            Some("2030-01-01T00:00:00Z"),
            None,
        ),
        (
            false,
            Some("2030-01-01T01:00:00+01:00"),
            1_893_456_000,
            PostState::Published,
            None,
            None,
        ),
        (
            false,
            Some("2030-01-01T00:00:00.5Z"),
            1_893_456_000,
            PostState::Scheduled,
            Some("2030-01-01T00:00:00.5Z"),
            None,
        ),
        (
            false,
            Some("2020-01-01T00:00:00Z"),
            1_893_456_000,
            PostState::Published,
            None,
            None,
        ),
        (
            false,
            Some("9999-12-31T00:00:00Z"),
            1_893_456_000,
            PostState::Scheduled,
            Some("9999-12-31T00:00:00Z"),
            None,
        ),
        (
            false,
            Some("9999-12-31T23:59:60.5-23:59"),
            1_893_456_000,
            PostState::Scheduled,
            Some("9999-12-31T23:59:60.5-23:59"),
            None,
        ),
        (
            false,
            Some("1970-01-01T00:00:60Z"),
            59,
            PostState::Scheduled,
            Some("1970-01-01T00:00:60Z"),
            None,
        ),
        (
            false,
            Some("1969-12-31T23:59:59.5Z"),
            -1,
            PostState::Scheduled,
            Some("1969-12-31T23:59:59.5Z"),
            None,
        ),
        (
            false,
            Some("1969-12-31T23:59:59.5Z"),
            0,
            PostState::Published,
            None,
            None,
        ),
        (
            false,
            Some("invalid"),
            0,
            PostState::InvalidPublishAt,
            None,
            Some("invalid"),
        ),
        (
            false,
            Some("2030-01-01"),
            0,
            PostState::InvalidPublishAt,
            None,
            Some("2030-01-01"),
        ),
        (true, Some("invalid"), 0, PostState::Draft, None, None),
        (false, Some(""), 0, PostState::Published, None, None),
        (false, None, 0, PostState::Published, None, None),
    ] {
        assert_eq!(
            file_status(draft, at, false, now),
            PostStatus {
                state,
                scheduled_for: scheduled.map(str::to_owned),
                invalid_publish_at: invalid.map(str::to_owned),
                draft_differs: false,
                live_changed: false,
                live: None,
                draft_saved_at: None,
            }
        );
    }
}

#[test]
fn a_blocked_schedule_shows_its_time_unless_a_new_one_waits() {
    let at = "2030-01-01T00:00:00Z";
    for (draft, now) in [(false, 0), (true, 0), (false, i64::MAX), (true, i64::MAX)] {
        let status = file_status(draft, Some(at), true, now);
        assert_eq!(status.state, PostState::ScheduleBlocked, "{draft}, {now}");
        assert_eq!(status.scheduled_for.as_deref(), Some(at));
    }
    let status = |waiting_due_at| {
        crate::post_documents::status::status_from(
            crate::post_documents::status::StatusInput {
                live: None,
                draft_publish_hash: None,
                live_version: None,
                base_version: None,
                waiting_due_at,
                blocked_at: Some(at),
                draft_saved_at: None,
            },
            0,
        )
    };
    assert_eq!(status(None).state, PostState::ScheduleBlocked);
    assert_eq!(status(None).scheduled_for.as_deref(), Some(at));
    let new = "2031-01-01T00:00:00Z";
    assert_eq!(status(Some(new)).state, PostState::Scheduled);
    assert_eq!(status(Some(new)).scheduled_for.as_deref(), Some(new));
}

/// A waiting schedule shows the post as scheduled, even when its live
/// version stores a publish time that is not a time.
#[test]
fn a_waiting_schedule_shows_over_an_invalid_publish_time() {
    let input = |waiting_due_at| crate::post_documents::status::StatusInput {
        live: Some(crate::post_documents::status::LiveStatusInput {
            version: 1,
            draft: false,
            withdrawn: false,
            publish_at: Some("soon"),
            publish_hash: "hash",
            published_at: 0,
            published_by: None,
        }),
        draft_publish_hash: Some("hash"),
        live_version: Some(1),
        base_version: Some(1),
        waiting_due_at,
        blocked_at: None,
        draft_saved_at: None,
    };
    let invalid = crate::post_documents::status::status_from(input(None), 0);
    assert_eq!(invalid.state, PostState::InvalidPublishAt);
    assert_eq!(invalid.invalid_publish_at.as_deref(), Some("soon"));
    let waiting =
        crate::post_documents::status::status_from(input(Some("2030-01-01T00:00:00Z")), 0);
    assert_eq!(waiting.state, PostState::Scheduled);
    assert_eq!(
        waiting.scheduled_for.as_deref(),
        Some("2030-01-01T00:00:00Z")
    );
    assert_eq!(waiting.invalid_publish_at, None);
}

#[tokio::test]
async fn a_live_file_version_with_a_future_publish_time_stays_scheduled() {
    let (p, a) = fixture().await;
    let mut request = request();
    request.document.metadata.publish_at = Some("2099-01-01T00:00:00Z".into());
    let first = create_document(&p, a.grant(), request).await.unwrap();
    let raw = get_revision(&p, &a.reader(), &first.post_id, "1")
        .await
        .unwrap()
        .raw_post;
    let mut tx = crate::begin_write(&p).await.unwrap();
    let version = crate::post_documents::versions::record_version_in(
        &mut tx,
        NewVersion {
            post: &first.post_id,
            revision: 1,
            raw: &raw,
            origin: VersionOrigin::File,
            draft: false,
            note: None,
            by: None,
            now: 123,
            moves_base: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(version, 1);
    tx.commit().await.unwrap();
    let state = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(state.status.state, PostState::Scheduled);
    assert_eq!(
        state.status.scheduled_for.as_deref(),
        Some("2099-01-01T00:00:00Z")
    );
    assert!(!state.status.draft_differs);
    assert_eq!(
        state.status.live,
        Some(LiveInfo {
            version: 1,
            published_at: 123,
            published_by: None
        })
    );
    cleanup(p).await;
}

#[tokio::test]
async fn recording_a_live_version_without_moving_the_base_preserves_draft_ancestry() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let mut document = first.document;
    document.body = "New file text".into();
    let saved = save_document(&p, a.grant(), &first.post_id, "1", document, None)
        .await
        .unwrap();
    let raw = get_revision(&p, &a.reader(), &first.post_id, "2")
        .await
        .unwrap()
        .raw_post;
    let mut tx = crate::begin_write(&p).await.unwrap();
    let version = crate::post_documents::versions::record_version_in(
        &mut tx,
        NewVersion {
            post: &first.post_id,
            revision: 2,
            raw: &raw,
            origin: VersionOrigin::File,
            draft: false,
            note: Some("External update"),
            by: None,
            now: 124,
            moves_base: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(version, 2);
    tx.commit().await.unwrap();
    let head: (Option<i64>, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT live_version,base_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(head, (Some(2), Some(1)));
    let mut document = saved.document;
    document.body = "Private draft after file update".into();
    let state = save_document(&p, a.grant(), &first.post_id, "2", document, None)
        .await
        .unwrap();
    assert!(state.status.draft_differs);
    assert!(state.status.live_changed);
    assert_eq!(state.status.live.unwrap().version, 2);
    cleanup(p).await;
}

#[tokio::test]
async fn a_live_draft_version_reports_draft_state() {
    let (p, a) = fixture().await;
    let mut request = request();
    request.document.metadata.draft = true;
    let first = create_document(&p, a.grant(), request).await.unwrap();
    let raw = get_revision(&p, &a.reader(), &first.post_id, "1")
        .await
        .unwrap()
        .raw_post;
    let mut tx = crate::begin_write(&p).await.unwrap();
    crate::post_documents::versions::record_version_in(
        &mut tx,
        NewVersion {
            post: &first.post_id,
            revision: 1,
            raw: &raw,
            origin: VersionOrigin::Legacy,
            draft: true,
            note: None,
            by: None,
            now: 125,
            moves_base: true,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let state = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(state.status.state, PostState::Draft);
    assert!(!state.status.draft_differs);
    assert!(state.status.live.is_some());
    cleanup(p).await;
}

#[tokio::test]
async fn promotion_records_the_claim_note_and_does_not_duplicate_a_replayed_success() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let operation = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_publication_claims SET note=$1 WHERE operation_id=$2",
    ))
    .bind("Ready to publish")
    .bind(&operation.id)
    .execute(&p)
    .await
    .unwrap();
    // Admission coalesces this same queued revision; the shared helper promotes it.
    publish(&p, &a, &first.post_id, "1", "claim-note").await;
    crate::publications::succeed(&p, &operation.id)
        .await
        .unwrap();
    let rows: Vec<(i64, Option<String>, Option<i64>)> = sqlx::query_as(crate::sq(
        "SELECT version,note,published_by FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![(1, Some("Ready to publish".into()), Some(a.user_id))]
    );
    cleanup(p).await;
}
