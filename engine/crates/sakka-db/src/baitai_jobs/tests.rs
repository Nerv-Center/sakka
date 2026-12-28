use super::*;
use crate::test_support::pool as test_database;

const LEASE: i64 = 600;
const MAX_ATTEMPTS: i64 = 3;

/// Requeue a failed job through `admit` as `System`.
async fn retry(pool: &Pool, id: i64) -> Result<bool> {
    let admission = Admission {
        retry_of: Some(id),
        ..fixture::avif(JobAuthority::System, None, "")
    };
    Ok(matches!(admit(pool, admission).await?, Admit::Admitted(_)))
}

/// A public source for `filename` (and a public space for a scoped name),
/// unless the test already made one, so a worker can reach the job.
async fn reachable(pool: &Pool, filename: &str) {
    if let Some(space) = sakka_content::media_scope::scoped_prefix(filename) {
        sqlx::query(crate::sq(
            "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $1, 'public')
             ON CONFLICT DO NOTHING",
        ))
        .bind(space)
        .execute(pool)
        .await
        .unwrap();
    }
    let present: bool = sqlx::query_scalar(crate::sq(
        "SELECT EXISTS (SELECT 1 FROM media WHERE filename = $1)",
    ))
    .bind(filename)
    .fetch_one(pool)
    .await
    .unwrap();
    if !present {
        fixture::media(pool, filename, None, false).await;
    }
}

async fn enqueue(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
) -> Result<i64> {
    reachable(pool, media_filename).await;
    super::enqueue(
        pool,
        media_filename,
        space,
        backend,
        kind,
        quality,
        params_json,
    )
    .await
}

async fn enqueue_attributed(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
) -> Result<i64> {
    reachable(pool, media_filename).await;
    super::enqueue_attributed(
        pool,
        media_filename,
        space,
        backend,
        kind,
        quality,
        params_json,
        created_by,
    )
    .await
}

async fn enqueue_with_refs(
    pool: &Pool,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: &str,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
    created_by_key: Option<i64>,
    download_url: Option<&str>,
    outputs_json: Option<&str>,
) -> Result<i64> {
    reachable(pool, media_filename).await;
    super::enqueue_with_refs(
        pool,
        media_filename,
        space,
        backend,
        kind,
        quality,
        params_json,
        created_by,
        created_by_key,
        download_url,
        outputs_json,
    )
    .await
}

#[tokio::test]
async fn worker_failure_stage_is_bounded_in_job_history() {
    let pool = test_database().await;
    let worker = make_token(&pool, "stage-bound").await;
    let id = enqueue(&pool, "stage.png", None, "local", "avif", 80, None)
        .await
        .unwrap();
    claim_next(&pool, worker, LEASE, &[])
        .await
        .unwrap()
        .unwrap();
    mark_failed_detailed(&pool, id, "failed", &"x".repeat(16 * 1024), None, "", 1)
        .await
        .unwrap();
    let row = get(&pool, id).await.unwrap().unwrap();
    let entries: Vec<AttemptFailure> =
        serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
    assert!(entries[0].stage.len() <= 64);
    assert!(row.error_log.unwrap().len() < 1024);
}

#[tokio::test]
async fn worker_failure_summary_is_bounded_in_job_history() {
    let pool = test_database().await;
    let worker = make_token(&pool, "summary-bound").await;
    let id = enqueue(&pool, "summary.png", None, "local", "avif", 80, None)
        .await
        .unwrap();
    claim_next(&pool, worker, LEASE, &[])
        .await
        .unwrap()
        .unwrap();
    mark_failed_detailed(&pool, id, &"x".repeat(16 * 1024), "encode", None, "", 1)
        .await
        .unwrap();
    let row = get(&pool, id).await.unwrap().unwrap();
    let entries: Vec<AttemptFailure> =
        serde_json::from_str(row.error_log.as_deref().unwrap()).unwrap();
    assert!(row.last_error.as_deref().unwrap().len() <= 2000);
    assert!(entries[0].summary.len() <= 2000);
}

#[tokio::test]
async fn submit_key_terminal_history_is_bounded() {
    let pool = test_database().await;
    let key = crate::baitai_api_keys::create(&pool, "terminal-history-key", "submit", "test")
        .await
        .unwrap();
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
            None,
            Some(key),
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

    let newest = enqueue_with_refs(
        &pool,
        "small.png",
        None,
        "local",
        "avif",
        80,
        None,
        None,
        Some(key),
        None,
        None,
    )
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
        "SELECT COUNT(*) FROM baitai_jobs WHERE created_by_key=$1 AND status='done'",
    ))
    .bind(key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        retained <= 1000,
        "retained {retained} terminal jobs for one submit key"
    );
}

/// Drive a job through the real lifecycle to `done`: enqueue → claim → done.
/// `mark_done` only transitions a `processing` job, so the claim is required.
async fn enqueue_done(pool: &Pool, token: i64, filename: &str, kind: &str, params: Option<&str>) {
    crate::media::upsert(
        pool,
        &crate::media::MediaRow {
            filename: filename.into(),
            content_type: "video/mp4".into(),
            size: 1,
            sha256: "a".repeat(64),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    crate::media::versions::ensure(pool, filename)
        .await
        .unwrap();
    let id = enqueue(pool, filename, None, "local", kind, 0, params)
        .await
        .unwrap();
    let claimed = claim_next(pool, token, LEASE, &[kind.to_string()])
        .await
        .unwrap();
    assert_eq!(
        claimed.as_ref().map(|j| j.id),
        Some(id),
        "claim should grab the new {kind} job"
    );
    mark_done(pool, id).await.unwrap();
}

#[tokio::test]
async fn video_variant_manifest_reflects_done_video_jobs() {
    let pool = test_database().await;
    let token = make_token(&pool, "vvm").await;
    enqueue_done(
        &pool,
        token,
        "a.mp4",
        "video",
        Some(r#"{"av1":true,"crf":23}"#),
    )
    .await;
    enqueue_done(&pool, token, "b.mp4", "video", Some(r#"{"av1":false}"#)).await;
    enqueue_done(&pool, token, "d.png", "avif", None).await;
    // c.mp4 stays pending (never claimed) → must be excluded.
    enqueue(
        &pool,
        "c.mp4",
        None,
        "local",
        "video",
        0,
        Some(r#"{"av1":true}"#),
    )
    .await
    .unwrap();

    let m = video_variant_manifest(&pool).await.unwrap();
    assert_eq!(m.get("a.mp4"), Some(&true), "av1 video → true: {m:?}");
    assert_eq!(m.get("b.mp4"), Some(&false), "non-av1 video → false: {m:?}");
    assert!(!m.contains_key("c.mp4"), "pending video excluded: {m:?}");
    assert!(!m.contains_key("d.png"), "non-video excluded: {m:?}");
    assert_eq!(m.len(), 2);
}

#[tokio::test]
async fn manual_encodes_do_not_replace_automatic_video_publication() {
    let pool = test_database().await;
    let token = make_token(&pool, "manual-manifest").await;
    enqueue_done(&pool, token, "a.mp4", "video", Some(r#"{"av1":false}"#)).await;
    enqueue_done(
        &pool,
        token,
        "a.mp4",
        "video",
        Some(r#"{"av1":true,"_encoding":{"version":1}}"#),
    )
    .await;
    enqueue_done(
        &pool,
        token,
        "b.mp4",
        "video",
        Some(r#"{"av1":true,"_encoding":{"version":1}}"#),
    )
    .await;
    let manifest = video_variant_manifest(&pool).await.unwrap();
    assert_eq!(manifest.get("a.mp4"), Some(&false));
    assert!(!manifest.contains_key("b.mp4"));
}

#[tokio::test]
async fn video_variant_manifest_latest_job_wins() {
    let pool = test_database().await;
    let token = make_token(&pool, "vvm2").await;
    // Re-encoded: first av1=true, then av1=false. The later job (higher id)
    // wins, reflecting the current encode settings.
    enqueue_done(&pool, token, "a.mp4", "video", Some(r#"{"av1":true}"#)).await;
    enqueue_done(&pool, token, "a.mp4", "video", Some(r#"{"av1":false}"#)).await;
    let m = video_variant_manifest(&pool).await.unwrap();
    assert_eq!(m.get("a.mp4"), Some(&false), "latest job wins: {m:?}");
}

/// A `baitai` token of a site admin, so a claim passes the worker check.
/// The baitai_jobs.claimed_by column is REFERENCES api_tokens(id).
async fn make_token(pool: &Pool, suffix: &str) -> i64 {
    // api_tokens requires a user; users requires a username.
    let uid = crate::users::create(
        pool,
        &format!("worker-{suffix}"),
        "$2b$hash",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    crate::api_tokens::create(
        pool,
        uid,
        &format!("token-{suffix}"),
        &format!("hash-{suffix}"),
        "baitai",
        None,
    )
    .await
    .unwrap()
}

async fn enqueue_one(pool: &Pool) -> i64 {
    enqueue(
        pool,
        "blog/photo.png",
        Some("blog"),
        "local",
        "avif",
        80,
        None,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn enqueue_then_claim_transitions_to_processing() {
    let pool = test_database().await;
    let tid = make_token(&pool, "a").await;
    let id = enqueue_one(&pool).await;

    let claimed = claim_next(&pool, tid, LEASE, &[])
        .await
        .unwrap()
        .expect("a job");
    assert_eq!(claimed.id, id);
    assert_eq!(claimed.status, "processing");
    assert_eq!(claimed.claimed_by, Some(tid));
    assert_eq!(claimed.media_filename, "blog/photo.png");
    assert_eq!(claimed.backend, "local");
    assert_eq!(claimed.kind, "avif");
}

#[tokio::test]
async fn claim_returns_none_when_empty() {
    let pool = test_database().await;
    let tid = make_token(&pool, "b").await;
    assert!(claim_next(&pool, tid, LEASE, &[]).await.unwrap().is_none());
}

#[tokio::test]
async fn count_pending_for_user_counts_only_unfinished_attributed_jobs() {
    // Backs the per-user enqueue quota: the count must include a user's
    // pending AND processing (in-flight) jobs, exclude finished ones, and
    // never leak across users or count unattributed/system jobs.
    let pool = test_database().await;
    let token = make_token(&pool, "cpfu").await;

    // Uploaders who still own their files, so a claim does not fail their jobs.
    let alice = fixture::user(&pool, "alice", false).await;
    let bob = fixture::user(&pool, "bob", false).await;
    fixture::media(&pool, "a1.png", Some(alice), false).await;
    fixture::media(&pool, "a2.png", Some(alice), false).await;
    fixture::media(&pool, "b1.png", Some(bob), false).await;

    // Alice: two jobs; Bob: one; plus one unattributed (system) job.
    enqueue_attributed(
        &pool,
        "a1.png",
        None,
        "local",
        "avif",
        80,
        None,
        Some(alice),
    )
    .await
    .unwrap();
    enqueue_attributed(
        &pool,
        "a2.png",
        None,
        "local",
        "avif",
        80,
        None,
        Some(alice),
    )
    .await
    .unwrap();
    enqueue_attributed(&pool, "b1.png", None, "local", "avif", 80, None, Some(bob))
        .await
        .unwrap();
    enqueue(&pool, "sys.png", None, "local", "avif", 80, None)
        .await
        .unwrap();

    // Pending jobs count; the unattributed job counts for nobody.
    assert_eq!(count_pending_for_user(&pool, alice).await.unwrap(), 2);
    assert_eq!(count_pending_for_user(&pool, bob).await.unwrap(), 1);
    assert_eq!(count_pending_for_user(&pool, 999).await.unwrap(), 0);

    // Claim the oldest job (Alice's a1) → it becomes 'processing'. An
    // in-flight job still counts: it's tying up a worker.
    let claimed = claim_next(&pool, token, LEASE, &[])
        .await
        .unwrap()
        .expect("a claimable job");
    assert_eq!(
        claimed.media_filename, "a1.png",
        "oldest job (Alice's a1) is claimed first"
    );
    assert_eq!(
        count_pending_for_user(&pool, alice).await.unwrap(),
        2,
        "processing (in-flight) still counts toward the quota"
    );

    // Finishing the claimed job drops it from the count.
    mark_done(&pool, claimed.id).await.unwrap();
    assert_eq!(
        count_pending_for_user(&pool, alice).await.unwrap(),
        1,
        "done jobs no longer count"
    );
    assert_eq!(
        count_pending_for_user(&pool, bob).await.unwrap(),
        1,
        "Bob unaffected"
    );
}

#[tokio::test]
async fn count_pending_for_creator_key_counts_in_flight_and_never_cross_counts_users() {
    // Backs the per-submit-key control-plane ceiling. The count must include a
    // key's in-flight (pending + processing) jobs, exclude finished ones, and
    // — crucially — never cross-count with the per-user `created_by` column,
    // since submit-key ids and user ids live in separate id spaces.
    let pool = test_database().await;
    let token = make_token(&pool, "cpfck").await;

    // A key whose owner reaches the files, so a claim does not fail its jobs.
    let owner = fixture::user(&pool, "key-owner", true).await;
    let (key, _) = fixture::submit_key(&pool, owner, &[], true).await;
    let user_same_numeric_id = key; // same number, different id space

    // Two jobs attributed to submit KEY 7 (created_by_key), and one to USER 7
    // (created_by) — the user job must be invisible to the per-key count.
    enqueue_with_refs(
        &pool,
        "k1.png",
        None,
        "local",
        "avif",
        80,
        None,
        None,
        Some(key),
        None,
        None,
    )
    .await
    .unwrap();
    enqueue_with_refs(
        &pool,
        "k2.png",
        None,
        "local",
        "avif",
        80,
        None,
        None,
        Some(key),
        None,
        None,
    )
    .await
    .unwrap();
    enqueue_attributed(
        &pool,
        "u1.png",
        None,
        "local",
        "avif",
        80,
        None,
        Some(user_same_numeric_id),
    )
    .await
    .unwrap();

    // Key 7 sees only its own two jobs; the user-7 job is invisible to it, and
    // the per-user count sees only the user job, not the key jobs.
    assert_eq!(count_pending_for_creator_key(&pool, key).await.unwrap(), 2);
    assert_eq!(
        count_pending_for_user(&pool, user_same_numeric_id)
            .await
            .unwrap(),
        1
    );

    // Claim the oldest key job → processing still counts (it ties up a worker).
    let claimed = claim_next(&pool, token, LEASE, &[])
        .await
        .unwrap()
        .expect("a job");
    assert_eq!(claimed.media_filename, "k1.png");
    assert_eq!(
        count_pending_for_creator_key(&pool, key).await.unwrap(),
        2,
        "processing (in-flight) still counts toward the ceiling"
    );

    // Finishing it drops it from the count.
    mark_done(&pool, claimed.id).await.unwrap();
    assert_eq!(
        count_pending_for_creator_key(&pool, key).await.unwrap(),
        1,
        "done jobs no longer count"
    );
}

#[tokio::test]
async fn enqueue_with_refs_persists_and_legacy_is_null() {
    let pool = test_database().await;
    let id = enqueue_with_refs(
        &pool,
        "blog/cat.png",
        Some("blog"),
        "local",
        "avif",
        80,
        None,
        Some(7),
        None,
        Some("/media-cap/readcap"),
        Some(r#"[{"format":"avif","url":"/media-cap/writecap"}]"#),
    )
    .await
    .unwrap();
    let row = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(row.download_url.as_deref(), Some("/media-cap/readcap"));
    assert_eq!(
        row.outputs_json.as_deref(),
        Some(r#"[{"format":"avif","url":"/media-cap/writecap"}]"#)
    );

    // The legacy enqueue path leaves the refs NULL (claim-time minting).
    let id2 = enqueue(&pool, "b.png", None, "local", "avif", 80, None)
        .await
        .unwrap();
    let row2 = get(&pool, id2).await.unwrap().unwrap();
    assert!(row2.download_url.is_none());
    assert!(row2.outputs_json.is_none());
}

#[tokio::test]
async fn a_claimed_job_is_not_reclaimed_while_lease_is_fresh() {
    let pool = test_database().await;
    let tid1 = make_token(&pool, "c1").await;
    let tid2 = make_token(&pool, "c2").await;
    enqueue_one(&pool).await;
    let first = claim_next(&pool, tid1, LEASE, &[]).await.unwrap();
    assert!(first.is_some());
    // Second claim finds nothing — the only job is processing with a fresh lease.
    let second = claim_next(&pool, tid2, LEASE, &[]).await.unwrap();
    assert!(
        second.is_none(),
        "fresh-lease processing job must not be reclaimed"
    );
}

#[tokio::test]
async fn a_stale_processing_job_is_reclaimed() {
    let pool = test_database().await;
    let tid1 = make_token(&pool, "d1").await;
    let tid2 = make_token(&pool, "d2").await;
    let id = enqueue_one(&pool).await;
    let _ = claim_next(&pool, tid1, LEASE, &[]).await.unwrap().unwrap();

    // Backdate claimed_at well past the lease window to simulate a dead worker.
    let stale = sakka_content::dates::now_seconds() - LEASE - 100;
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET claimed_at=$1, progress=90 WHERE id=$2",
    ))
    .bind(stale)
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();

    let reclaimed = claim_next(&pool, tid2, LEASE, &[])
        .await
        .unwrap()
        .expect("reclaim");
    assert_eq!(reclaimed.id, id);
    assert_eq!(reclaimed.claimed_by, Some(tid2));
    assert_eq!(reclaimed.progress, 0);
}

#[tokio::test]
async fn an_old_claim_cannot_finish_after_the_same_token_reclaims_a_job() {
    let pool = test_database().await;
    let worker = make_token(&pool, "shared-claim").await;
    let id = enqueue_one(&pool).await;
    let first = claim_next(&pool, worker, LEASE, &[])
        .await
        .unwrap()
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET claimed_at=$1 WHERE id=$2",
    ))
    .bind(1_i64)
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    let second = claim_next(&pool, worker, LEASE, &[])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.claimed_by, second.claimed_by);
    assert_ne!(first.claim_token, second.claim_token);
    assert!(!first.complete().await.unwrap());
    assert_eq!(get(&pool, id).await.unwrap().unwrap().status, "processing");
}

#[tokio::test]
async fn mark_failed_requeues_until_max_then_fails_terminally() {
    let pool = test_database().await;
    let tid = make_token(&pool, "e").await;
    let id = enqueue_one(&pool).await;

    // Attempt 1 → back to pending.
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "pending");
    assert_eq!(j.attempts, 1);
    assert_eq!(j.last_error.as_deref(), Some("boom"));
    assert!(j.claimed_by.is_none());

    // Attempt 2 → pending. Attempt 3 → terminal failed.
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_failed(&pool, id, "boom", MAX_ATTEMPTS).await.unwrap();

    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "failed");
    assert_eq!(j.attempts, 3);
}

#[tokio::test]
async fn mark_done_sets_done_and_progress() {
    let pool = test_database().await;
    let tid = make_token(&pool, "f").await;
    let id = enqueue_one(&pool).await;
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_done(&pool, id).await.unwrap();
    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "done");
    assert_eq!(j.progress, 100);
    assert!(j.completed_at.is_some());
}

#[tokio::test]
async fn set_progress_only_affects_processing_jobs() {
    let pool = test_database().await;
    let tid = make_token(&pool, "g").await;
    let id = enqueue_one(&pool).await;
    // Pending job: set_progress is a no-op.
    set_progress(&pool, id, 50).await.unwrap();
    assert_eq!(get(&pool, id).await.unwrap().unwrap().progress, 0);
    // Processing job: progress sticks.
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    set_progress(&pool, id, 50).await.unwrap();
    assert_eq!(get(&pool, id).await.unwrap().unwrap().progress, 50);
}

#[tokio::test]
async fn enqueue_persists_params_json() {
    let pool = test_database().await;
    let id = enqueue(
        &pool,
        "clip.mp4",
        Some("blog"),
        "local",
        "video",
        0,
        Some("{\"crf\":23}"),
    )
    .await
    .unwrap();
    let row = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(row.params_json.as_deref(), Some("{\"crf\":23}"));
    assert_eq!(row.kind, "video");
}

mod admission;
mod backfill;
mod fence;
mod fixture;
mod hub;
mod lifecycle;
mod variant_persistence;

// --- New tests for mark_failed_detailed and error_log ---

#[tokio::test]
async fn mark_failed_detailed_appends_ordered_attempts() {
    let pool = test_database().await;
    let tid = make_token(&pool, "mfd1").await;
    let id = enqueue_one(&pool).await;

    // Attempt 1
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_failed_detailed(&pool, id, "boom 1", "transcode", Some(1), "log one", 5)
        .await
        .unwrap();

    // Attempt 2
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_failed_detailed(&pool, id, "boom 2", "transcode", Some(2), "log two", 5)
        .await
        .unwrap();

    // Attempt 3
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_failed_detailed(&pool, id, "boom 3", "transcode", Some(3), "log three", 5)
        .await
        .unwrap();

    let j = get(&pool, id).await.unwrap().unwrap();
    let entries: Vec<AttemptFailure> =
        serde_json::from_str(j.error_log.as_deref().unwrap()).unwrap();

    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].attempt, 1);
    assert_eq!(entries[1].attempt, 2);
    assert_eq!(entries[2].attempt, 3);
    assert_eq!(entries[0].stage, "transcode");
    assert_eq!(entries[0].summary, "boom 1");
    assert_eq!(entries[0].exit_code, Some(1));
    assert_eq!(entries[1].summary, "boom 2");
    assert_eq!(entries[1].exit_code, Some(2));
    assert_eq!(entries[2].summary, "boom 3");
    assert_eq!(entries[2].exit_code, Some(3));
    assert!(entries[0].at > 0);
    assert!(entries[1].at > 0);
    assert!(entries[2].at > 0);
}

#[tokio::test]
async fn mark_failed_detailed_caps_entries_and_log() {
    let pool = test_database().await;
    let tid = make_token(&pool, "mfd2").await;
    let id = enqueue_one(&pool).await;

    // Use max_attempts=10 so the job stays requeueable for all 6 attempts.
    let big_log = "x".repeat(ERROR_LOG_MAX_LOG_BYTES + 1000);
    for i in 1u64..=6 {
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed_detailed(&pool, id, &format!("err {i}"), "encode", None, &big_log, 10)
            .await
            .unwrap();
    }

    let j = get(&pool, id).await.unwrap().unwrap();
    let entries: Vec<AttemptFailure> =
        serde_json::from_str(j.error_log.as_deref().unwrap()).unwrap();

    // Should have kept only the last 5 (attempts 2–6).
    assert_eq!(entries.len(), ERROR_LOG_MAX_ENTRIES);
    assert_eq!(
        entries[0].attempt, 2,
        "oldest retained entry should be attempt 2"
    );
    assert_eq!(
        entries[ERROR_LOG_MAX_ENTRIES - 1].attempt,
        6,
        "newest entry should be attempt 6"
    );

    // Each stored log must be at most ERROR_LOG_MAX_LOG_BYTES bytes.
    for entry in &entries {
        assert!(
            entry.log.len() <= ERROR_LOG_MAX_LOG_BYTES,
            "log exceeds cap: {} bytes",
            entry.log.len()
        );
        // The tail was kept — last char of big_log is 'x'.
        assert!(entry.log.ends_with('x'), "tail should be preserved");
    }
}

#[tokio::test]
async fn mark_failed_still_terminal_after_max() {
    // Mirrors the existing terminal test but via mark_failed_detailed,
    // and additionally checks that error_log has entries.
    let pool = test_database().await;
    let tid = make_token(&pool, "mfd3").await;
    let id = enqueue_one(&pool).await;

    // Drive to terminal (MAX_ATTEMPTS = 3).
    for _ in 0..MAX_ATTEMPTS {
        claim_next(&pool, tid, LEASE, &[]).await.unwrap();
        mark_failed_detailed(
            &pool,
            id,
            "crash",
            "probe",
            Some(127),
            "stderr",
            MAX_ATTEMPTS,
        )
        .await
        .unwrap();
    }

    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "failed");
    assert_eq!(j.attempts, MAX_ATTEMPTS);
    assert!(j.error_log.is_some(), "error_log should be populated");

    let entries: Vec<AttemptFailure> =
        serde_json::from_str(j.error_log.as_deref().unwrap()).unwrap();
    assert_eq!(entries.len(), MAX_ATTEMPTS as usize);
}

#[tokio::test]
async fn retry_clears_error_log() {
    let pool = test_database().await;
    let tid = make_token(&pool, "rcl").await;
    let id = enqueue_one(&pool).await;

    // Drive to terminal failed with error_log populated.
    claim_next(&pool, tid, LEASE, &[]).await.unwrap();
    mark_failed_detailed(&pool, id, "oops", "upload", None, "log text", 1)
        .await
        .unwrap();

    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "failed");
    assert!(
        j.error_log.is_some(),
        "error_log should be Some before retry"
    );

    // retry clears the log.
    let reset = retry(&pool, id).await.unwrap();
    assert!(reset);

    let j = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(j.status, "pending");
    assert!(
        j.error_log.is_none(),
        "error_log should be None after retry"
    );
}

// --- Kind-filter tests ---

#[tokio::test]
async fn claim_filters_by_kind() {
    let pool = test_database().await;
    let tid = make_token(&pool, "kf").await;
    let _vid = enqueue(&pool, "a.mp4", None, "local", "video", 0, None)
        .await
        .unwrap();
    let bid = enqueue(&pool, "b.blend", None, "local", "blender", 0, None)
        .await
        .unwrap();
    // a blender-only worker skips the (older) video job and claims the blender one
    let j = claim_next(&pool, tid, LEASE, &["blender".to_string()])
        .await
        .unwrap()
        .expect("a job");
    assert_eq!(j.id, bid);
    assert_eq!(j.kind, "blender");
}

#[tokio::test]
async fn claim_video_only_worker_skips_blender() {
    let pool = test_database().await;
    let tid = make_token(&pool, "vo").await;
    enqueue(&pool, "b.blend", None, "local", "blender", 0, None)
        .await
        .unwrap();
    // only a blender job exists; a video-only worker claims nothing
    assert!(
        claim_next(&pool, tid, LEASE, &["video".to_string()])
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn claim_empty_kinds_claims_anything() {
    let pool = test_database().await;
    let tid = make_token(&pool, "any").await;
    let id = enqueue(&pool, "b.blend", None, "local", "blender", 0, None)
        .await
        .unwrap();
    assert_eq!(
        claim_next(&pool, tid, LEASE, &[])
            .await
            .unwrap()
            .unwrap()
            .id,
        id
    );
}
