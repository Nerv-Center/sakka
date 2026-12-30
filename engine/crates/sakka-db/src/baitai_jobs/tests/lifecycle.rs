//! Retry and cancellation behavior for queued encode jobs.
use super::*;

#[tokio::test]
async fn terminal_pruning_preserves_automatic_video_selection() {
    let pool = test_database().await;
    crate::test_support::completed_video_after_history_prune(&pool, "clip.mov").await;
    assert_eq!(
        video_variant_manifest(&pool).await.unwrap().get("clip.mov"),
        Some(&true),
        "bounded diagnostics must not own durable playback metadata"
    );
}

#[tokio::test]
async fn user_and_unattributed_terminal_history_are_bounded() {
    let pool = test_database().await;
    let mut counts = Vec::new();
    for creator in [Some(41_i64), None] {
        let mut tx = crate::begin_write(&pool).await.unwrap();
        for _ in 0..1001 {
            let id = enqueue_with_refs_in(
                &mut tx,
                "small.png",
                None,
                "local",
                "avif",
                80,
                None,
                creator,
                None,
                None,
                None,
            )
            .await
            .unwrap();
            sqlx::query(crate::sq(
                "UPDATE baitai_jobs SET status='done' WHERE id=$1",
            ))
            .bind(id)
            .execute(&mut **tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        let newest =
            enqueue_attributed(&pool, "small.png", None, "local", "avif", 80, None, creator)
                .await
                .unwrap();
        sqlx::query(crate::sq(
            "UPDATE baitai_jobs SET status='processing' WHERE id=$1",
        ))
        .bind(newest)
        .execute(&pool)
        .await
        .unwrap();
        mark_done(&pool, newest).await.unwrap();
        let retained: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM baitai_jobs
             WHERE (created_by = $1 OR (created_by IS NULL AND $1 IS NULL))
               AND created_by_key IS NULL AND status='done'",
        ))
        .bind(creator)
        .fetch_one(&pool)
        .await
        .unwrap();
        counts.push((creator, retained));
    }
    assert!(
        counts.iter().all(|(_, count)| *count <= 1000),
        "terminal history remains unbounded: {counts:?}"
    );
}

#[tokio::test]
async fn retry_resets_failed_job_to_pending() {
    let pool = test_database().await;
    let tid = make_token(&pool, "r1").await;
    let id = enqueue_one(&pool).await;

    // Drive to terminal failed (max_attempts=1 means one strike and it's done).
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    let before = sakka_content::dates::now_seconds();
    mark_failed(&pool, id, "boom", 1).await.unwrap();
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(
        j.status, "failed",
        "precondition: job must be terminal failed"
    );
    assert!(
        j.completed_at
            .is_some_and(|t| (before..=sakka_content::dates::now_seconds()).contains(&t)),
        "a failed job records its end time"
    );

    // retry must return true and reset all fields.
    let reset = retry(&pool, id).await.unwrap();
    assert!(reset, "retry should return true for a failed job");

    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "pending");
    assert_eq!(j.attempts, 0);
    assert_eq!(j.progress, 0);
    assert!(j.claimed_by.is_none());
    assert!(j.last_error.is_none());
    assert_eq!(j.completed_at, None, "a retried job has not ended");
}

#[tokio::test]
async fn retry_clears_a_stored_end_time() {
    let pool = test_database().await;
    let id = enqueue_one(&pool).await;
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status = 'failed', completed_at = $1 WHERE id = $2",
    ))
    .bind(sakka_content::dates::now_seconds())
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();

    assert!(retry(&pool, id).await.unwrap());
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "pending");
    assert_eq!(j.completed_at, None, "a retried job clears its end time");
}

#[tokio::test]
async fn a_failure_with_attempts_left_records_no_end_time() {
    let pool = test_database().await;
    let tid = make_token(&pool, "r2").await;
    let id = enqueue_one(&pool).await;
    let claim = claim_next(&pool, tid, LEASE, &[]).await.unwrap().unwrap();
    let recorded = claim
        .fail(Failure {
            summary: "boom",
            stage: "encode",
            exit_code: None,
            log: "",
            max_attempts: 3,
        })
        .await
        .unwrap();
    assert!(recorded);
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "pending");
    assert_eq!(j.completed_at, None);
}

#[tokio::test]
async fn retry_is_noop_on_non_failed() {
    let pool = test_database().await;
    let tid = make_token(&pool, "r2").await;
    let id = enqueue_one(&pool).await;

    // Pending job: retry is a no-op.
    let result = retry(&pool, id).await.unwrap();
    assert!(!result, "retry on a pending job must return false");
    assert_eq!(
        get(&pool, id).await.unwrap().unwrap().status,
        "pending",
        "pending job must remain pending"
    );

    // Processing job: retry is also a no-op.
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    let result = retry(&pool, id).await.unwrap();
    assert!(!result, "retry on a processing job must return false");
    assert_eq!(
        get(&pool, id).await.unwrap().unwrap().status,
        "processing",
        "processing job must remain processing"
    );
}

#[tokio::test]
async fn retry_is_noop_on_missing_id() {
    let pool = test_database().await;
    let result = retry(&pool, 9999).await.unwrap();
    assert!(!result, "retry on a missing id must return false");
}

// --- Cancel tests ---

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn cancellation_is_dated_after_waiting_for_the_writer() {
    let pool = test_database().await;
    let id = enqueue_one(&pool).await;
    let writer = crate::begin_write(&pool).await.unwrap();
    let mut cancel = std::pin::pin!(cancel(&pool, id));
    tokio::select! {
        biased;
        _ = &mut cancel => panic!("a second writer finished before the first"),
        _ = tokio::time::sleep(std::time::Duration::from_millis(1100)) => {}
    }
    let released = sakka_content::dates::now_seconds();
    writer.commit().await.unwrap();
    assert!(cancel.await.unwrap());
    let job = get(&pool, id).await.unwrap().unwrap();
    assert!(
        job.completed_at.is_some_and(|at| at >= released),
        "cancellation was dated before the write"
    );
}

#[tokio::test]
async fn cancel_pending_job_returns_true_and_marks_canceled() {
    let pool = test_database().await;
    let id = enqueue_one(&pool).await;

    let before = sakka_content::dates::now_seconds();
    let result = cancel(&pool, id).await.unwrap();
    assert!(result, "cancel on a pending job must return true");

    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "canceled");
    assert!(j.claimed_by.is_none(), "claimed_by must be cleared");
    assert!(j.claimed_at.is_none(), "claimed_at must be cleared");
    assert!(
        j.completed_at
            .is_some_and(|t| (before..=sakka_content::dates::now_seconds()).contains(&t)),
        "a canceled job records its end time"
    );
}

#[tokio::test]
async fn cancel_processing_job_returns_true_then_mark_done_is_noop() {
    let pool = test_database().await;
    let tid = make_token(&pool, "cp1").await;
    let id = enqueue_one(&pool).await;

    // Claim it — now processing.
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "processing", "precondition: must be processing");

    // Cancel it.
    let result = cancel(&pool, id).await.unwrap();
    assert!(result, "cancel on a processing job must return true");

    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "canceled", "status must be canceled after cancel");
    assert!(j.claimed_by.is_none(), "claimed_by must be cleared");

    // Now mark_done — guarded WHERE status='processing', so it's a no-op.
    mark_done(&pool, id).await.unwrap();
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(
        j.status, "canceled",
        "mark_done must not override canceled status — guard verified"
    );
}

#[tokio::test]
async fn cancel_done_job_returns_false() {
    let pool = test_database().await;
    let tid = make_token(&pool, "cd1").await;
    let id = enqueue_one(&pool).await;

    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_done(&pool, id).await.unwrap();
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "done", "precondition: job must be done");

    let result = cancel(&pool, id).await.unwrap();
    assert!(!result, "cancel on a done job must return false");
    assert_eq!(
        get(&pool, id).await.unwrap().unwrap().status,
        "done",
        "done job must remain done"
    );
}

#[tokio::test]
async fn cancel_missing_id_returns_false() {
    let pool = test_database().await;
    let result = cancel(&pool, 9999).await.unwrap();
    assert!(!result, "cancel on a missing id must return false");
}
