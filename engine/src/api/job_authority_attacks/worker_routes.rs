//! `/v1/baitai/jobs/{id}/{source,variant,progress,complete,fail}`: the
//! worker's job routes, used by a worker that no longer holds the job.

use super::*;

/// Call every job route for `job` as `worker` presenting `claim`, and return
/// the routes that did what they were asked.
async fn routes_that_acted(h: &Harness, worker: &str, job: &Job, claim: &str) -> Vec<String> {
    let id = job.id;
    let before = h.job(id).await;
    let path = h.output_path(job);
    let mut acted = Vec::new();

    let (status, bytes) = h
        .worker_call(
            "GET",
            &format!("/v1/baitai/jobs/{id}/source"),
            worker,
            claim,
            Body::empty(),
            None,
        )
        .await;
    if status.is_success() || &bytes[..] == PNG {
        acted.push(format!("source read ({status})"));
    }

    let (status, _) = h
        .worker_call(
            "PUT",
            &format!("/v1/baitai/jobs/{id}/variant/avif"),
            worker,
            claim,
            Body::from(FORGED.to_vec()),
            None,
        )
        .await;
    if status.is_success() || h.stored(&path).await.as_deref() == Some(FORGED) {
        acted.push(format!("variant write ({status})"));
    }

    let (status, _) = h
        .worker_call(
            "POST",
            &format!("/v1/baitai/jobs/{id}/progress"),
            worker,
            claim,
            Body::from(json!({"percent": 42}).to_string()),
            Some("application/json"),
        )
        .await;
    if status.is_success() || h.job(id).await.progress != before.progress {
        acted.push(format!("progress ({status})"));
    }

    let (status, _) = h
        .worker_call(
            "POST",
            &format!("/v1/baitai/jobs/{id}/complete"),
            worker,
            claim,
            Body::empty(),
            None,
        )
        .await;
    if status.is_success() || (h.job(id).await.status == "done" && before.status != "done") {
        acted.push(format!("complete ({status})"));
    }

    let (status, _) = h
        .worker_call(
            "POST",
            &format!("/v1/baitai/jobs/{id}/fail"),
            worker,
            claim,
            Body::from(json!({"error": "forged failure"}).to_string()),
            Some("application/json"),
        )
        .await;
    if status.is_success() || h.job(id).await.attempts != before.attempts {
        acted.push(format!("fail ({status})"));
    }
    acted
}

#[tokio::test]
async fn job_routes_refuse_worker_whose_lease_was_reclaimed() {
    let p = private_job().await;
    let (_, first) = p.h.worker_token(&p.owner.1, "first").await;
    let (_, second) = p.h.worker_token(&p.owner.1, "second").await;
    let job = p.h.claim_job(&first, p.job).await;
    p.h.expire_lease(p.job).await;
    p.h.claim_job(&second, p.job).await;

    let acted = routes_that_acted(&p.h, &first, &job, job.claim_token.as_deref().unwrap()).await;
    assert!(acted.is_empty(), "stale worker still acted: {acted:?}");
}

#[tokio::test]
async fn job_routes_refuse_worker_of_demoted_owner() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    let job = p.h.claim_job(&worker, p.job).await;
    p.h.demote(&p.other_admin.1, p.owner.0).await;

    let acted = routes_that_acted(&p.h, &worker, &job, job.claim_token.as_deref().unwrap()).await;
    assert!(
        acted.is_empty(),
        "demoted owner's worker still acted: {acted:?}"
    );
}

#[tokio::test]
async fn job_routes_refuse_deleted_worker_token() {
    let p = private_job().await;
    let (token_id, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    let job = p.h.claim_job(&worker, p.job).await;
    p.h.delete_token(&p.owner.1, token_id).await;

    let acted = routes_that_acted(&p.h, &worker, &job, job.claim_token.as_deref().unwrap()).await;
    assert!(acted.is_empty(), "deleted token still acted: {acted:?}");
}

#[tokio::test]
async fn job_routes_refuse_worker_after_job_canceled() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    let job = p.h.claim_job(&worker, p.job).await;
    let (status, body) =
        p.h.json(
            "POST",
            &format!("/admin/baitai/jobs/{}/cancel", p.job),
            Credential::Session(&p.owner.1),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let acted = routes_that_acted(&p.h, &worker, &job, job.claim_token.as_deref().unwrap()).await;
    assert!(
        acted.is_empty(),
        "worker acted on a canceled job: {acted:?}"
    );
    assert_eq!(p.h.job(p.job).await.status, "canceled");
}

#[tokio::test]
async fn job_routes_refuse_worker_after_job_completed() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    let job = p.h.claim_job(&worker, p.job).await;
    assert_eq!(p.h.complete(&worker, &job).await, StatusCode::NO_CONTENT);

    let acted = routes_that_acted(&p.h, &worker, &job, job.claim_token.as_deref().unwrap()).await;
    assert!(
        acted.is_empty(),
        "worker acted on a completed job: {acted:?}"
    );
}

/// Another worker presents the holder's job id and, at worst, the holder's
/// leaked claim token.
#[tokio::test]
async fn job_routes_refuse_another_workers_job_even_with_its_claim_token() {
    let p = private_job().await;
    let (_, holder) = p.h.worker_token(&p.owner.1, "holder").await;
    let (_, intruder) = p.h.worker_token(&p.owner.1, "intruder").await;
    let job = p.h.claim_job(&holder, p.job).await;

    let acted = routes_that_acted(&p.h, &intruder, &job, job.claim_token.as_deref().unwrap()).await;
    assert!(
        acted.is_empty(),
        "intruder acted on another worker's job: {acted:?}"
    );
    let row = p.h.job(p.job).await;
    assert_eq!(row.status, "processing");
    assert_eq!(row.claim_token, job.claim_token);
}

#[tokio::test]
async fn disabling_the_token_owner_ends_its_worker_access() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "encoder").await;
    let job = p.h.claim_job(&worker, p.job).await;

    p.h.set_disabled(&p.other_admin.1, p.owner.0, true).await;
    assert_eq!(p.h.claim(&worker).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(p.h.complete(&worker, &job).await, StatusCode::UNAUTHORIZED);

    p.h.set_disabled(&p.other_admin.1, p.owner.0, false).await;
    assert_eq!(p.h.claim(&worker).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(p.h.job(p.job).await.status, "processing");
}
