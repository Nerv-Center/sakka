//! Real database checks for session slots, retained references and receipt expiry.
//! These checks exercise private saves without publishing files.
use super::*;

#[tokio::test]
async fn a_session_less_explicit_save_never_rewrites_a_server_slot() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let mut tx = crate::begin_write(&p).await.unwrap();
    let server_slot = crate::post_documents::slots::add_server_slot_in(
        &mut tx,
        &first.post_id,
        1,
        false,
        None,
        sakka_content::dates::now_seconds(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let before = slots(&p, &first.post_id).await;
    assert_eq!(before.last(), Some(&(server_slot, 1, false)));
    let mut document = first.document.clone();
    document.body = "Explicit save after outside edit".into();
    let saved = save_document_once(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
        document,
        mode(SaveKind::Explicit, None),
        None,
    )
    .await
    .unwrap();
    let after = slots(&p, &first.post_id).await;
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after.iter().find(|s| s.0 == server_slot).unwrap().1, 1);
    assert_eq!(after.last().unwrap().1.to_string(), saved.draft_revision);
    cleanup(p).await;
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn pruning_finds_receipts_and_schedule_requests_by_index() {
    use crate::post_documents::slots::{
        DELETE_EXPIRED_CREATION_RECEIPTS, DELETE_EXPIRED_SCHEDULE_REQUESTS,
    };
    let p = pool().await;
    let mut uses_expected_indexes = true;
    let mut scans_receipt_tables = false;
    for (statement, index, table) in [
        (
            DELETE_EXPIRED_CREATION_RECEIPTS,
            "post_document_creation_receipt_revision",
            "post_document_creation_receipts",
        ),
        (
            DELETE_EXPIRED_SCHEDULE_REQUESTS,
            "post_schedule_request_revision",
            "post_schedule_requests",
        ),
    ] {
        let explain = format!("EXPLAIN QUERY PLAN {statement}");
        let rows: Vec<(i64, i64, i64, String)> = sqlx::query_as(crate::sq(&explain))
            .bind("post-for-query-plan")
            .bind(0i64)
            .fetch_all(&p)
            .await
            .unwrap();
        let details = rows
            .into_iter()
            .map(|row| row.3)
            .collect::<Vec<_>>()
            .join("\n");
        eprintln!("{table} pruning plan:\n{details}");
        uses_expected_indexes &= details.contains(&format!("USING INDEX {index}"))
            || details.contains(&format!("USING COVERING INDEX {index}"));
        scans_receipt_tables |= details.contains(&format!("SCAN {table}"));
    }
    assert!(uses_expected_indexes);
    assert!(!scans_receipt_tables);
    cleanup(p).await;
}

fn mode(kind: SaveKind, session: Option<&str>) -> SaveMode {
    SaveMode {
        kind,
        edit_session: session.map(str::to_owned),
        schedule_version: None,
    }
}
async fn create(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    kind: SaveKind,
) -> PostDocumentState {
    let mut r = request();
    r.mode = mode(kind, Some("a"));
    create_document(p, a.grant(), r).await.unwrap()
}
async fn save(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    s: &PostDocumentState,
    kind: SaveKind,
    session: &str,
    text: &str,
) -> PostDocumentState {
    let mut d = s.document.clone();
    d.body = text.into();
    save_document_once(
        p,
        a.grant(),
        &s.post_id,
        &s.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        d,
        mode(kind, Some(session)),
        None,
    )
    .await
    .unwrap()
}
async fn slots(p: &Pool, post: &str) -> Vec<(i64, i64, bool)> {
    sqlx::query_as(crate::sq(
        "SELECT slot,revision,kept FROM post_document_draft_slots WHERE post_id=$1 ORDER BY slot",
    ))
    .bind(post)
    .fetch_all(p)
    .await
    .unwrap()
}
async fn revisions(p: &Pool, post: &str) -> Vec<i64> {
    sqlx::query_scalar(crate::sq(
        "SELECT revision FROM post_document_revisions WHERE post_id=$1 ORDER BY revision",
    ))
    .bind(post)
    .fetch_all(p)
    .await
    .unwrap()
}
// Replace an unpinned historical fixture row to age it without updating immutable data.
async fn age_creation(p: &Pool, post: &str) {
    let mut tx = crate::begin_write(p).await.unwrap();
    let receipt: (i64, String, String, String, i64) = sqlx::query_as(crate::sq("DELETE FROM post_document_creation_receipts WHERE post_id=$1 RETURNING actor_id,space,request_id,request_hash,revision"))
        .bind(post).fetch_one(&mut **tx).await.unwrap();
    let row: storage::StoredRevision = sqlx::query_as(crate::sq("DELETE FROM post_document_revisions WHERE post_id=$1 AND revision=$2 RETURNING revision,space,category,slug,raw_post,source_hash,created_by,created_at"))
        .bind(post).bind(receipt.4).fetch_one(&mut **tx).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"))
        .bind(post).bind(row.revision).bind(row.space).bind(row.category).bind(row.slug).bind(row.raw_post).bind(row.source_hash).bind(row.created_by).bind(sakka_content::dates::now_seconds()-90_000).execute(&mut **tx).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_document_creation_receipts(actor_id,space,request_id,request_hash,post_id,revision) VALUES($1,$2,$3,$4,$5,$6)"))
        .bind(receipt.0).bind(receipt.1).bind(receipt.2).bind(receipt.3).bind(post).bind(receipt.4).execute(&mut **tx).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn automatic_saves_in_one_session_rewrite_the_newest_slot() {
    let (p, a) = fixture().await;
    let mut s = create(&p, &a, SaveKind::Automatic).await;
    for text in ["one", "two", "three"] {
        s = save(&p, &a, &s, SaveKind::Automatic, "a", text).await;
    }
    assert_eq!(slots(&p, &s.post_id).await, vec![(1, 4, false)]);
    assert_eq!(revisions(&p, &s.post_id).await, vec![1, 4]);
    age_creation(&p, &s.post_id).await;
    s = save(&p, &a, &s, SaveKind::Automatic, "a", "four").await;
    assert_eq!(slots(&p, &s.post_id).await, vec![(1, 5, false)]);
    assert_eq!(revisions(&p, &s.post_id).await, vec![5]);
    cleanup(p).await;
}
#[tokio::test]
async fn a_new_edit_session_starts_a_new_slot() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let s = save(&p, &a, &first, SaveKind::Automatic, "b", "b text").await;
    assert_eq!(
        slots(&p, &s.post_id).await,
        vec![(1, 1, false), (2, 2, false)]
    );
    cleanup(p).await;
}
#[tokio::test]
async fn explicit_save_keeps_the_working_slot_and_the_next_automatic_save_starts_another() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let kept = save(&p, &a, &first, SaveKind::Explicit, "a", "kept").await;
    assert_eq!(slots(&p, &kept.post_id).await, vec![(1, 2, true)]);
    let s = save(&p, &a, &kept, SaveKind::Automatic, "a", "working").await;
    assert_eq!(
        slots(&p, &s.post_id).await,
        vec![(1, 2, true), (2, 3, false)]
    );
    cleanup(p).await;
}
#[tokio::test]
async fn only_the_last_explicit_save_is_kept() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let kept = save(&p, &a, &first, SaveKind::Explicit, "a", "kept").await;
    let working = save(&p, &a, &kept, SaveKind::Automatic, "a", "working").await;
    let s = save(&p, &a, &working, SaveKind::Explicit, "a", "new kept").await;
    assert_eq!(
        slots(&p, &s.post_id).await,
        vec![(1, 2, false), (2, 4, true)]
    );
    cleanup(p).await;
}
#[tokio::test]
async fn a_sixth_slot_drops_the_oldest_slot_that_is_not_kept() {
    let (p, a) = fixture().await;
    let mut s = create(&p, &a, SaveKind::Explicit).await;
    for session in ["b", "c", "d", "e", "f"] {
        s = save(&p, &a, &s, SaveKind::Automatic, session, session).await;
    }
    assert_eq!(
        slots(&p, &s.post_id).await,
        vec![
            (1, 1, true),
            (3, 3, false),
            (4, 4, false),
            (5, 5, false),
            (6, 6, false)
        ]
    );
    assert!(!revisions(&p, &s.post_id).await.contains(&2));
    cleanup(p).await;
}
#[tokio::test]
async fn two_edit_sessions_never_rewrite_each_others_slot() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let b = save(&p, &a, &first, SaveKind::Automatic, "b", "b text").await;
    let mut stale = first.document.clone();
    stale.body = "stale a".into();
    assert!(matches!(
        save_document_once(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &uuid::Uuid::new_v4().to_string(),
            stale,
            mode(SaveKind::Automatic, Some("a")),
            None
        )
        .await,
        Err(DocumentError::Conflict)
    ));
    let s = save(&p, &a, &b, SaveKind::Automatic, "a", "new a").await;
    assert_eq!(
        slots(&p, &s.post_id).await,
        vec![(1, 1, false), (2, 2, false), (3, 3, false)]
    );
    assert_eq!(
        get_revision(&p, &a.reader(), &s.post_id, "2")
            .await
            .unwrap()
            .raw_post,
        SourceEnvelope::from_draft(&b.document).unwrap().raw()
    );
    cleanup(p).await;
}
#[tokio::test]
async fn pruning_keeps_schedule_live_and_pending_publication_revisions() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let scheduled = save(&p, &a, &first, SaveKind::Automatic, "b", "scheduled").await;
    crate::post_schedules::schedule_post(
        &p,
        a.grant(),
        &first.post_id,
        crate::post_schedules::ScheduleRequest {
            expected_revision: scheduled.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: "2030-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    let pending = save(&p, &a, &scheduled, SaveKind::Automatic, "c", "pending").await;
    let op = crate::publications::posts::enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &pending.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let live = save(&p, &a, &pending, SaveKind::Automatic, "d", "live").await;
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET published_revision=$1 WHERE post_id=$2",
    ))
    .bind(live.draft_revision.parse::<i64>().unwrap())
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    // Scheduling kept S; keep a different slot without re-pointing the schedule,
    // so evicting S tests the schedule reference rather than slot retention.
    let mut tx = crate::begin_write(&p).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_draft_slots SET kept=FALSE WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut s = live;
    for session in ["e", "f", "g", "h", "i", "j"] {
        s = save(&p, &a, &s, SaveKind::Automatic, session, session).await;
    }
    let retained = slots(&p, &s.post_id).await;
    assert_eq!(retained.len(), 5);
    assert!(retained.iter().all(|(_, r, _)| ![2, 3, 4].contains(r)));
    let rows = revisions(&p, &s.post_id).await;
    for revision in [2, op.revision, 4] {
        assert!(rows.contains(&revision));
    }
    cleanup(p).await;
}
#[tokio::test]
async fn automatic_save_without_an_edit_session_is_invalid() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let result = save_document_once(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
        first.document,
        mode(SaveKind::Automatic, None),
        None,
    )
    .await;
    assert!(matches!(result, Err(DocumentError::Invalid(_))));
    cleanup(p).await;
}
#[tokio::test]
async fn old_receipts_are_removed_on_save() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Explicit).await;
    let old = uuid::Uuid::new_v4().to_string();
    let recent = uuid::Uuid::new_v4().to_string();
    for (id, age) in [(&old, 90_000), (&recent, 10)] {
        save_document_once(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            id,
            first.document.clone(),
            mode(SaveKind::Explicit, Some("a")),
            None,
        )
        .await
        .unwrap();
        sqlx::query(crate::sq("UPDATE post_document_save_receipts SET created_at=$1 WHERE post_id=$2 AND request_id=$3"))
            .bind(sakka_content::dates::now_seconds()-age).bind(&first.post_id).bind(id).execute(&p).await.unwrap();
    }
    save(&p, &a, &first, SaveKind::Automatic, "b", "later").await;
    let ids: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT request_id FROM post_document_save_receipts WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert!(!ids.contains(&old));
    assert!(ids.contains(&recent));
    cleanup(p).await;
}
#[tokio::test]
async fn invalid_edit_sessions_are_rejected_for_both_save_kinds() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    for kind in [SaveKind::Automatic, SaveKind::Explicit] {
        for session in [
            "".to_string(),
            "a".repeat(65),
            "a b".into(),
            "é".into(),
            "a/b".into(),
        ] {
            let result = save_document_once(
                &p,
                a.grant(),
                &first.post_id,
                "1",
                &uuid::Uuid::new_v4().to_string(),
                first.document.clone(),
                mode(kind, Some(&session)),
                None,
            )
            .await;
            assert!(
                matches!(result, Err(DocumentError::Invalid(_))),
                "{kind:?}: {session:?}"
            );
        }
    }
    cleanup(p).await;
}
#[tokio::test]
async fn automatic_create_without_an_edit_session_is_invalid() {
    let (p, a) = fixture().await;
    let mut r = request();
    r.mode = mode(SaveKind::Automatic, None);
    assert!(matches!(
        create_document(&p, a.grant(), r).await,
        Err(DocumentError::Invalid(_))
    ));
    assert_eq!(count(&p).await, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn a_retried_save_gets_its_original_answer() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let id = uuid::Uuid::new_v4().to_string();
    let mut d = first.document.clone();
    d.body = "answered".into();
    let one = save_document_once(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &id,
        d.clone(),
        mode(SaveKind::Automatic, Some("a")),
        None,
    )
    .await
    .unwrap();
    let two = save_document_once(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &id,
        d,
        mode(SaveKind::Automatic, Some("a")),
        None,
    )
    .await
    .unwrap();
    assert_eq!(one, two);
    assert_eq!(slots(&p, &first.post_id).await, vec![(1, 2, false)]);
    cleanup(p).await;
}
#[tokio::test]
async fn rewriting_a_slot_drops_the_old_revision_and_its_save_receipt() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let second = save(&p, &a, &first, SaveKind::Automatic, "a", "answered").await;
    let id: String = sqlx::query_scalar(crate::sq(
        "SELECT request_id FROM post_document_save_receipts WHERE post_id=$1 AND revision=2",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    let third = save(&p, &a, &second, SaveKind::Automatic, "a", "new text").await;
    assert_eq!(revisions(&p, &first.post_id).await, vec![1, 3]);
    let ids: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT request_id FROM post_document_save_receipts WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert!(!ids.contains(&id));
    assert!(matches!(
        save_document_once(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            &id,
            second.document,
            mode(SaveKind::Automatic, Some("a")),
            None
        )
        .await,
        Err(DocumentError::Conflict)
    ));
    assert_eq!(slots(&p, &third.post_id).await, vec![(1, 3, false)]);
    cleanup(p).await;
}
#[tokio::test]
async fn slot_constraints_reject_nonpositive_numbers_and_other_posts_revisions() {
    let (p, a) = fixture().await;
    let first = create(&p, &a, SaveKind::Automatic).await;
    let mut r = request();
    r.slug = Some("other-post".into());
    let other = create_document(&p, a.grant(), r).await.unwrap();
    let second = save(&p, &a, &other, SaveKind::Automatic, "b", "other revision").await;
    assert_eq!(second.draft_revision, "2");
    for (slot, revision) in [(0, 1), (-1, 1), (99, 2)] {
        let mut tx = crate::begin_write(&p).await.unwrap();
        let result = sqlx::query(crate::sq("INSERT INTO post_document_draft_slots(post_id,slot,revision,saved_at) VALUES($1,$2,$3,0)"))
            .bind(&first.post_id).bind(i64::from(slot)).bind(i64::from(revision)).execute(&mut **tx).await;
        assert!(result.is_err());
        drop(tx);
    }
    cleanup(p).await;
}
