//! `GET /v1/baitai/jobs/next`: who may claim which job.

use super::*;

/// The worker of an administrator with no grant in private space `vault`
/// must not receive a vault job, whose claim carries the private source URL.
#[tokio::test]
#[ignore = "WORKED: any administrator's worker claims private space jobs and reads their source"]
async fn claim_refuses_private_space_job_to_worker_of_outsider_admin() {
    let p = private_job().await;
    let (_, outsider) = p.h.admin("outsider-admin").await;
    let (_, worker) = p.h.worker_token(&outsider, "outsider-worker").await;

    let (status, job) = p.h.claim(&worker).await;
    assert_eq!(status, StatusCode::OK);
    if let Some(job) = job {
        let (read, bytes) = p.h.cap_read(&job.download_url).await;
        panic!(
            "outsider worker claimed private job {} (claim token issued); \
             its source URL returned {read} and {} bytes equal to the private source: {}",
            job.id,
            bytes.len(),
            &bytes[..] == PNG
        );
    }
    assert_eq!(p.h.job(p.job).await.status, "pending");
}

#[tokio::test]
async fn claim_refuses_deleted_worker_token() {
    let p = private_job().await;
    let (token_id, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    p.h.delete_token(&p.owner.1, token_id).await;

    let (status, job) = p.h.claim(&worker).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(job.is_none());
    assert_eq!(p.h.job(p.job).await.status, "pending");
}

#[tokio::test]
async fn claim_refuses_expired_worker_token() {
    let p = private_job().await;
    let (token_id, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    sqlx::query("UPDATE api_tokens SET expires_at = 1 WHERE id = $1")
        .bind(token_id)
        .execute(p.h.pool())
        .await
        .unwrap();

    let (status, _) = p.h.claim(&worker).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(p.h.job(p.job).await.status, "pending");
}

#[tokio::test]
async fn claim_refuses_worker_of_demoted_owner() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    p.h.demote(&p.other_admin.1, p.owner.0).await;

    let (status, _) = p.h.claim(&worker).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(p.h.job(p.job).await.status, "pending");
}

/// A password change revokes the owner's sessions; the owner's worker token is
/// a credential of the same account.
#[tokio::test]
async fn claim_refuses_worker_token_after_owner_password_change() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    p.h.change_password(&p.owner.1).await;

    let (status, job) = p.h.claim(&worker).await;
    assert!(
        status == StatusCode::UNAUTHORIZED && job.is_none(),
        "worker token claimed after its owner changed password: {status}, job {:?}",
        job.map(|job| job.id)
    );
    assert_eq!(p.h.job(p.job).await.status, "pending");
}

#[tokio::test]
async fn claim_skips_canceled_job() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    let (status, body) =
        p.h.json(
            "POST",
            &format!("/admin/baitai/jobs/{}/cancel", p.job),
            Credential::Session(&p.owner.1),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, job) = p.h.claim(&worker).await;
    assert_eq!(status, StatusCode::OK);
    assert!(job.is_none(), "a canceled job was handed to a worker");
    assert_eq!(p.h.job(p.job).await.status, "canceled");
}

#[tokio::test]
async fn claim_skips_job_another_worker_holds_under_a_live_lease() {
    let p = private_job().await;
    let (_, first) = p.h.worker_token(&p.owner.1, "first").await;
    let (_, second) = p.h.worker_token(&p.owner.1, "second").await;
    let held = p.h.claim_job(&first, p.job).await;

    let (status, job) = p.h.claim(&second).await;
    assert_eq!(status, StatusCode::OK);
    assert!(job.is_none(), "a held job was claimed by a second worker");
    assert_eq!(
        p.h.job(p.job).await.claim_token.as_deref(),
        held.claim_token.as_deref()
    );
}
