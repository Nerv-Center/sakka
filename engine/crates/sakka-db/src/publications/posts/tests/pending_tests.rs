//! Admissions while a publication of the post waits for its build or is built.
use super::*;
use crate::post_documents::PostScheduleState;
use crate::post_schedules::{ScheduleRequest, dispatch_due_posts, schedule_post};

fn request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn schedule_request(revision: &str) -> ScheduleRequest {
    ScheduleRequest {
        expected_revision: revision.into(),
        expected_schedule_version: None,
        due_at: "2026-10-27T12:00:00Z".into(),
        request_id: request_id(),
    }
}

#[tokio::test]
async fn a_newer_revision_and_a_removal_wait_until_a_publication_is_over() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(&p, a.grant(), &first.post_id, "1", &request_id())
        .await
        .unwrap();
    let removal = enqueue_post_removal(&p, a.grant(), &first.post_id, "1", &request_id()).await;
    assert!(
        matches!(removal, Err(DocumentError::PublishingInProgress)),
        "{removal:?}"
    );
    let saved = save_b(&p, &a, &first).await;
    let newer = saved.draft_revision.as_str();
    for is_building in [false, true] {
        if is_building {
            crate::publications::start(&p, &op.id, "building")
                .await
                .unwrap();
        }
        let results = [
            enqueue_post(&p, a.grant(), &first.post_id, newer, &request_id()).await,
            enqueue_post_removal(&p, a.grant(), &first.post_id, newer, &request_id()).await,
        ];
        for result in results {
            assert!(
                matches!(result, Err(DocumentError::PublishingInProgress)),
                "{result:?}"
            );
        }
        // Asking again for what waits is no conflict.
        let same = enqueue_post(&p, a.grant(), &first.post_id, "1", &request_id())
            .await
            .unwrap();
        assert_eq!(same.id, op.id);
    }
    cleanup(p).await;
}

/// A due schedule is no refusal that somebody has to answer; it is admitted once
/// the other publication is over.
#[tokio::test]
async fn a_schedule_that_is_due_while_another_revision_is_published_keeps_waiting() {
    let (p, a, first) = fixture().await;
    let saved = save_b(&p, &a, &first).await;
    let request = schedule_request(&saved.draft_revision);
    let stored = schedule_post(&p, a.grant(), &first.post_id, request.clone())
        .await
        .unwrap();
    let op = enqueue_post(&p, a.grant(), &first.post_id, "1", &request_id())
        .await
        .unwrap();
    // Asking again for what is stored is no conflict.
    let same = schedule_post(&p, a.grant(), &first.post_id, request)
        .await
        .unwrap();
    assert_eq!(same.version, stored.version);
    let now = "2026-10-28T12:00:00Z".parse().unwrap();
    assert_eq!(dispatch_due_posts(&p, now).await.unwrap(), 0);
    let schedule = || async {
        post_documents::get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .schedule
            .unwrap()
            .state
    };
    assert_eq!(schedule().await, PostScheduleState::Waiting);
    crate::publications::terminal(&p, &op.id, "failed", "test")
        .await
        .unwrap();
    assert_eq!(dispatch_due_posts(&p, now).await.unwrap(), 1);
    assert_eq!(schedule().await, PostScheduleState::Admitted);
    cleanup(p).await;
}

/// The post would become public before the time that was just stored for it.
#[tokio::test]
async fn a_post_gets_no_time_while_it_is_published() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(&p, a.grant(), &first.post_id, "1", &request_id())
        .await
        .unwrap();
    for is_building in [false, true] {
        if is_building {
            crate::publications::start(&p, &op.id, "building")
                .await
                .unwrap();
        }
        let result = schedule_post(&p, a.grant(), &first.post_id, schedule_request("1")).await;
        assert!(
            matches!(result, Err(DocumentError::PublishingInProgress)),
            "{result:?}"
        );
        let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_schedules")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(stored, 0);
    }
    crate::publications::terminal(&p, &op.id, "failed", "test")
        .await
        .unwrap();
    schedule_post(&p, a.grant(), &first.post_id, schedule_request("1"))
        .await
        .unwrap();
    cleanup(p).await;
}

/// The build that withdraws the post ends after the time was stored.
#[tokio::test]
async fn a_post_gets_no_time_while_it_is_withdrawn() {
    let (p, a, first) = fixture().await;
    super::public_output_tests::publish(&p, &a, &first.post_id, "1", "initial").await;
    let op = enqueue_unpublish(&p, a.grant(), &first.post_id, 1, &request_id())
        .await
        .unwrap();
    let schedule = || schedule_post(&p, a.grant(), &first.post_id, schedule_request("1"));
    let result = schedule().await;
    assert!(
        matches!(result, Err(DocumentError::PublishingInProgress)),
        "{result:?}"
    );
    crate::publications::terminal(&p, &op.id, "failed", "test")
        .await
        .unwrap();
    schedule().await.unwrap();
    cleanup(p).await;
}
