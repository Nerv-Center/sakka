//! `/v1/baitai/submit` and `/v1/baitai/status/{id}`: submit keys that are
//! revoked, at their queue ceiling, or aimed at media they should not reach.

use super::*;

const KEY: &str = "bk_job_authority_submit";

async fn submit_key(h: &Harness, raw: &str) -> i64 {
    sakka_db::baitai_api_keys::create(
        h.pool(),
        &crate::api::auth::sha256_hex(raw),
        "submit",
        "attack",
    )
    .await
    .unwrap();
    sakka_db::baitai_api_keys::find_by_hash(h.pool(), &crate::api::auth::sha256_hex(raw))
        .await
        .unwrap()
        .unwrap()
        .id
}

async fn revoke_key(h: &Harness, raw: &str) {
    sqlx::query("UPDATE baitai_api_keys SET revoked = TRUE WHERE key_hash = $1")
        .bind(crate::api::auth::sha256_hex(raw))
        .execute(h.pool())
        .await
        .unwrap();
}

async fn submit(h: &Harness, raw: &str, filename: &str) -> (StatusCode, Value) {
    h.json(
        "POST",
        "/v1/baitai/submit",
        Credential::Bearer(raw),
        json!({"kind": "avif", "media_filename": filename, "space": null, "params": null}),
    )
    .await
}

async fn job_count(h: &Harness) -> usize {
    sakka_db::baitai_jobs::list_recent(h.pool(), 2000)
        .await
        .unwrap()
        .len()
}

#[tokio::test]
async fn submit_refuses_revoked_key() {
    let h = Harness::new().await;
    submit_key(&h, KEY).await;
    h.media("open/pic.png", PNG, None, false).await;
    revoke_key(&h, KEY).await;

    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(job_count(&h).await, 0);
}

#[tokio::test]
async fn submit_refuses_key_at_its_queue_ceiling() {
    let h = Harness::new().await;
    let key = submit_key(&h, KEY).await;
    h.media("open/pic.png", PNG, None, false).await;
    for _ in 0..1000 {
        sakka_db::baitai_jobs::enqueue_with_refs(
            h.pool(),
            "open/pic.png",
            Some("open"),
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
    }

    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(job_count(&h).await, 1000);
}

/// A private file in a private space: the key holder has no Sakka account,
/// and the queued job makes a worker read the private source.
#[tokio::test]
#[ignore = "WORKED: a submit key queues encodes of private space media"]
async fn submit_refuses_key_for_private_space_media() {
    let h = Harness::new().await;
    h.space(VAULT, "private").await;
    let (owner, _) = h.admin("vault-owner").await;
    h.grant(owner, VAULT, "space-admin").await;
    h.media(SECRET, PNG, Some(owner), true).await;
    submit_key(&h, KEY).await;

    let (status, body) = submit(&h, KEY, SECRET).await;
    assert!(
        !status.is_success() && job_count(&h).await == 0,
        "submit key queued private space media: {status} {body}"
    );
}

/// The answer to a submit for a private name must not differ from the answer
/// for a name that does not exist.
#[tokio::test]
#[ignore = "WORKED: submit answers 200 for private media and 404 for a missing name"]
async fn submit_does_not_reveal_whether_private_media_exists() {
    let h = Harness::new().await;
    h.space(VAULT, "private").await;
    let (owner, _) = h.admin("vault-owner").await;
    h.grant(owner, VAULT, "space-admin").await;
    h.media(SECRET, PNG, Some(owner), true).await;
    submit_key(&h, KEY).await;

    let (existing, _) = submit(&h, KEY, SECRET).await;
    let (missing, _) = submit(&h, KEY, "vault/missing.png").await;
    assert_eq!(
        existing, missing,
        "submit answers differ for an existing private file and a missing one"
    );
}

#[tokio::test]
#[ignore = "WORKED: a revoked submit key's queued job is still claimed and completed"]
async fn queued_job_of_revoked_key_does_not_land() {
    let h = Harness::new().await;
    let (_, admin) = h.admin("worker-owner").await;
    let (_, worker) = h.worker_token(&admin, "worker").await;
    submit_key(&h, KEY).await;
    h.media("open/pic.png", PNG, None, false).await;
    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["job_id"].as_i64().unwrap();
    revoke_key(&h, KEY).await;

    let (status, job) = h.claim(&worker).await;
    assert_eq!(status, StatusCode::OK);
    if let Some(job) = job {
        assert_eq!(job.id, id);
        let path = h.output_path(&job);
        let wrote = h.cap_write(&job.outputs[0].url, FORGED).await;
        let completed = h.complete(&worker, &job).await;
        let landed = h.stored(&path).await.as_deref() == Some(FORGED);
        panic!(
            "revoked key's job was claimed and ran: variant write {wrote}, complete {completed}, \
             job {}, {path} written: {landed}",
            h.job(id).await.status
        );
    }
}

#[tokio::test]
async fn status_refuses_another_keys_job() {
    let h = Harness::new().await;
    submit_key(&h, KEY).await;
    submit_key(&h, "bk_job_authority_other").await;
    h.media("open/pic.png", PNG, None, false).await;
    let (status, body) = submit(&h, KEY, "open/pic.png").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["job_id"].as_i64().unwrap();

    let (status, body) = h
        .json(
            "GET",
            &format!("/v1/baitai/status/{id}"),
            Credential::Bearer("bk_job_authority_other"),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}
