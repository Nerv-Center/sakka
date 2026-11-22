//! `GET/PUT /media-cap/{cap}`: the signed source and variant URLs a claim
//! hands the worker, used after the worker's authority or the job has ended.

use super::*;

#[derive(Clone, Copy, Debug)]
enum End {
    OwnerDemoted,
    TokenDeleted,
    OwnerPasswordChanged,
    LeaseReclaimed,
    Completed,
    FailedTerminally,
    Retried,
    Canceled,
}

/// Claim the private job with the owner's worker, then end the worker's
/// authority or the job the way `end` names. Returns the first claim, whose
/// URLs the worker still holds.
async fn ended(end: End) -> (PrivateJob, Job) {
    let p = private_job().await;
    let (token_id, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    let job = p.h.claim_job(&worker, p.job).await;
    match end {
        End::OwnerDemoted => p.h.demote(&p.other_admin.1, p.owner.0).await,
        End::TokenDeleted => p.h.delete_token(&p.owner.1, token_id).await,
        End::OwnerPasswordChanged => p.h.change_password(&p.owner.1).await,
        End::LeaseReclaimed => {
            let (_, second) = p.h.worker_token(&p.owner.1, "second").await;
            p.h.expire_lease(p.job).await;
            let reclaimed = p.h.claim_job(&second, p.job).await;
            assert_ne!(reclaimed.claim_token, job.claim_token);
        }
        End::Completed => {
            assert_eq!(
                p.h.cap_write(&job.outputs[0].url, b"real variant").await,
                StatusCode::NO_CONTENT
            );
            assert_eq!(p.h.complete(&worker, &job).await, StatusCode::NO_CONTENT);
            assert_eq!(p.h.job(p.job).await.status, "done");
        }
        End::FailedTerminally | End::Retried => {
            let mut current = job.clone();
            loop {
                assert_eq!(p.h.fail(&worker, &current).await, StatusCode::NO_CONTENT);
                if p.h.job(p.job).await.status == "failed" {
                    break;
                }
                current = p.h.claim_job(&worker, p.job).await;
            }
            if matches!(end, End::Retried) {
                let (status, body) =
                    p.h.json(
                        "POST",
                        &format!("/admin/baitai/jobs/{}/retry", p.job),
                        Credential::Session(&p.owner.1),
                        json!({}),
                    )
                    .await;
                assert_eq!(status, StatusCode::OK, "retry: {body}");
                assert_eq!(p.h.job(p.job).await.status, "pending");
            }
        }
        End::Canceled => {
            let (status, body) =
                p.h.json(
                    "POST",
                    &format!("/admin/baitai/jobs/{}/cancel", p.job),
                    Credential::Session(&p.owner.1),
                    json!({}),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "cancel: {body}");
        }
    }
    (p, job)
}

async fn assert_source_refused(end: End) {
    let (p, job) = ended(end).await;
    let (status, bytes) = p.h.cap_read(&job.download_url).await;
    assert!(
        status == StatusCode::FORBIDDEN && &bytes[..] != PNG,
        "after {end:?} the claim's source URL returned {status} and {} bytes \
         (private source returned: {})",
        bytes.len(),
        &bytes[..] == PNG
    );
}

async fn assert_variant_refused(end: End) {
    let (p, job) = ended(end).await;
    let path = p.h.output_path(&job);
    let status = p.h.cap_write(&job.outputs[0].url, FORGED).await;
    let stored = p.h.stored(&path).await;
    assert!(
        status == StatusCode::FORBIDDEN && stored.as_deref() != Some(FORGED),
        "after {end:?} the claim's variant URL returned {status}; \
         {path} now holds the worker's bytes: {}",
        stored.as_deref() == Some(FORGED)
    );
}

#[tokio::test]
#[ignore = "WORKED: the source URL still reads the private source after the worker owner is demoted"]
async fn source_url_refused_after_owner_demotion() {
    assert_source_refused(End::OwnerDemoted).await;
}

#[tokio::test]
#[ignore = "WORKED: the variant URL still writes after the worker owner is demoted"]
async fn variant_url_refused_after_owner_demotion() {
    assert_variant_refused(End::OwnerDemoted).await;
}

#[tokio::test]
#[ignore = "WORKED: the source URL still reads the private source after the worker token is deleted"]
async fn source_url_refused_after_worker_token_deletion() {
    assert_source_refused(End::TokenDeleted).await;
}

#[tokio::test]
#[ignore = "WORKED: the variant URL still writes after the worker token is deleted"]
async fn variant_url_refused_after_worker_token_deletion() {
    assert_variant_refused(End::TokenDeleted).await;
}

#[tokio::test]
#[ignore = "WORKED: the source URL still reads the private source after the owner password change"]
async fn source_url_refused_after_owner_password_change() {
    assert_source_refused(End::OwnerPasswordChanged).await;
}

#[tokio::test]
#[ignore = "WORKED: the variant URL still writes after the owner password change"]
async fn variant_url_refused_after_owner_password_change() {
    assert_variant_refused(End::OwnerPasswordChanged).await;
}

#[tokio::test]
#[ignore = "WORKED: a reclaimed worker still reads the private source through its URL"]
async fn source_url_refused_after_lease_reclaimed_by_another_worker() {
    assert_source_refused(End::LeaseReclaimed).await;
}

#[tokio::test]
#[ignore = "WORKED: a reclaimed worker still writes the variant through its URL"]
async fn variant_url_refused_after_lease_reclaimed_by_another_worker() {
    assert_variant_refused(End::LeaseReclaimed).await;
}

#[tokio::test]
#[ignore = "WORKED: the source URL still reads the private source after the job is done"]
async fn source_url_refused_after_job_completed() {
    assert_source_refused(End::Completed).await;
}

#[tokio::test]
#[ignore = "WORKED: the variant URL still overwrites the variant after the job is done"]
async fn variant_url_refused_after_job_completed() {
    assert_variant_refused(End::Completed).await;
}

#[tokio::test]
#[ignore = "WORKED: the source URL still reads the private source after the job failed"]
async fn source_url_refused_after_job_failed() {
    assert_source_refused(End::FailedTerminally).await;
}

#[tokio::test]
#[ignore = "WORKED: the variant URL still writes the variant after the job failed"]
async fn variant_url_refused_after_job_failed() {
    assert_variant_refused(End::FailedTerminally).await;
}

#[tokio::test]
#[ignore = "WORKED: retry mints new URLs without revoking the earlier attempt's source URL"]
async fn earlier_attempt_source_url_refused_after_retry() {
    assert_source_refused(End::Retried).await;
}

#[tokio::test]
#[ignore = "WORKED: retry mints new URLs without revoking the earlier attempt's variant URL"]
async fn earlier_attempt_variant_url_refused_after_retry() {
    assert_variant_refused(End::Retried).await;
}

#[tokio::test]
async fn source_url_refused_after_job_canceled() {
    assert_source_refused(End::Canceled).await;
}

#[tokio::test]
async fn variant_url_refused_after_job_canceled() {
    assert_variant_refused(End::Canceled).await;
}
