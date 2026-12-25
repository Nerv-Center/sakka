//! Admissions while a publication of the post waits for its build or is built.
use super::*;
use crate::post_documents::PostScheduleState;
use crate::post_schedules::{ScheduleRequest, dispatch_due_posts, schedule_post};

fn request_id() -> String {
    uuid::Uuid::new_v4().to_string()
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
    let op = enqueue_post(&p, a.grant(), &first.post_id, "1", &request_id())
        .await
        .unwrap();
    schedule_post(
        &p,
        a.grant(),
        &first.post_id,
        ScheduleRequest {
            expected_revision: saved.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: "2026-10-27T12:00:00Z".into(),
            request_id: request_id(),
        },
    )
    .await
    .unwrap();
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
