//! A new schedule needs a time that is still to come; one that was stored
//! already is answered again whenever it is repeated.
use super::tests::{fixture, now, req};
use super::*;
use crate::test_support::cleanup;

#[tokio::test]
async fn a_time_that_is_not_after_now_is_refused_and_stores_nothing() {
    let (p, a, s) = fixture().await;
    for due in [
        "2026-10-27T11:59:59.999999999Z",
        "2026-10-27T12:00:00Z",
        "2026-10-27T14:00:00+02:00",
    ] {
        let answer = schedule_post_audited(&p, a.grant(), &s.post_id, req(due), None, now).await;
        assert!(
            matches!(&answer, Err(DocumentError::Invalid(text))
                if text == "The publish time has passed."),
            "{due}: {answer:?}"
        );
    }
    let stored: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM post_document_schedules) \
         + (SELECT COUNT(*) FROM post_schedule_requests)",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(stored, 0);
    let next = req("2026-10-27T12:00:00.000000001Z");
    schedule_post_audited(&p, a.grant(), &s.post_id, next, None, now)
        .await
        .unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn a_stored_request_keeps_its_answer_after_its_time() {
    let (p, a, s) = fixture().await;
    let request = req("2026-10-27T13:00:00Z");
    let first = schedule_post_audited(&p, a.grant(), &s.post_id, request.clone(), None, now)
        .await
        .unwrap();
    let later = || now() + jiff::SignedDuration::from_hours(2);
    let again = schedule_post_audited(&p, a.grant(), &s.post_id, request, None, later)
        .await
        .unwrap();
    assert_eq!((again.version, again.due_at), (first.version, first.due_at));
    cleanup(p).await;
}
