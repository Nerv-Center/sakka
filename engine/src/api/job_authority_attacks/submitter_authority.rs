//! Work queued by a user who then loses the authority it was queued under:
//! manual encodes, Blender renders and upload follow-up encodes.

use super::*;

/// Run the job the way the shipped worker does: claim, write each output
/// through its URL, complete. Returns what landed, or `None` when the claim
/// handed out nothing.
async fn worker_runs(h: &Harness, worker: &str, id: i64) -> Option<(StatusCode, bool, String)> {
    let (status, job) = h.claim(worker).await;
    assert_eq!(status, StatusCode::OK);
    let job = job?;
    assert_eq!(job.id, id);
    let path = h.output_path(&job);
    let wrote = h.cap_write(&job.outputs[0].url, FORGED).await;
    let completed = h.complete(worker, &job).await;
    let landed = h.stored(&path).await.as_deref() == Some(FORGED);
    Some((
        completed,
        landed,
        format!(
            "variant write {wrote}, complete {completed}, job {}, {path} written: {landed}",
            h.job(id).await.status
        ),
    ))
}

fn assert_nothing_landed(outcome: Option<(StatusCode, bool, String)>, what: &str) {
    if let Some((completed, landed, detail)) = outcome {
        assert!(
            !completed.is_success() && !landed,
            "{what}: the queued work still ran: {detail}"
        );
    }
}

/// `vault` has a keeper (space admin, owns the worker) and an author who
/// queues the work.
struct Vault {
    h: Harness,
    keeper: (i64, String),
    author: (i64, String),
    worker: String,
}

async fn vault() -> Vault {
    let h = Harness::new().await;
    h.space(VAULT, "private").await;
    let keeper = h.admin("vault-keeper").await;
    let author = h.admin("vault-author").await;
    h.grant(keeper.0, VAULT, "space-admin").await;
    h.grant(author.0, VAULT, "author").await;
    let (_, worker) = h.worker_token(&keeper.1, "keeper-worker").await;
    Vault {
        h,
        keeper,
        author,
        worker,
    }
}

#[tokio::test]
#[ignore = "WORKED: an encode queued before losing the space grant still completes"]
async fn manual_encode_does_not_land_after_submitter_loses_space_grant() {
    let v = vault().await;
    v.h.media(SECRET, PNG, Some(v.keeper.0), true).await;
    let job = v.h.queue_encode(&v.author.1, SECRET).await;
    v.h.remove_grant(&v.keeper.1, VAULT, v.author.0).await;

    let outcome = worker_runs(&v.h, &v.worker, job).await;
    assert_nothing_landed(outcome, "submitter removed from the private space");
}

#[tokio::test]
#[ignore = "WORKED: a demoted administrator's queued encode still completes"]
async fn manual_encode_does_not_land_after_submitter_demoted() {
    let v = vault().await;
    v.h.media(SECRET, PNG, Some(v.keeper.0), true).await;
    let job = v.h.queue_encode(&v.author.1, SECRET).await;
    v.h.demote(&v.keeper.1, v.author.0).await;

    let outcome = worker_runs(&v.h, &v.worker, job).await;
    assert_nothing_landed(outcome, "submitter demoted from administrator");
}

#[tokio::test]
#[ignore = "WORKED: a demoted administrator's queued render still completes"]
async fn blender_render_does_not_land_after_submitter_demoted() {
    let v = vault().await;
    let scene = "vault/scene.blend";
    v.h.media(scene, b"BLENDER-v300 synthetic", Some(v.keeper.0), true)
        .await;
    let (status, body) =
        v.h.json(
            "POST",
            "/admin/baitai/render",
            Credential::Session(&v.author.1),
            json!({"media_filename": scene, "frame": 1, "format": "png"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "render: {body}");
    let job = body["job_id"].as_i64().unwrap();
    v.h.demote(&v.keeper.1, v.author.0).await;

    let outcome = worker_runs(&v.h, &v.worker, job).await;
    assert_nothing_landed(outcome, "render submitter demoted from administrator");
}

async fn avif_on_upload(h: &Harness) {
    sakka_db::settings::set(h.pool(), sakka_db::settings::MEDIA_CONVERT_AVIF, "true")
        .await
        .unwrap();
    sakka_db::settings::set(h.pool(), sakka_db::settings::MEDIA_CONVERT_WEBP, "false")
        .await
        .unwrap();
}

/// `POST /media` with one PNG into `space`.
fn upload(session: &str, space: &str, filename: &str) -> Request<Body> {
    let boundary = "job-authority";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n{space}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(PNG);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Harness::request(
        "POST",
        "/media",
        Credential::Session(session),
        None,
        Body::from(body),
        Some(&format!("multipart/form-data; boundary={boundary}")),
    )
}

/// The per-user limit of 50 queued encodes holds when one user's uploads
/// arrive together.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn upload_job_quota_holds_under_concurrent_uploads() {
    let h = Harness::new().await;
    h.space("news", "public").await;
    let author = h.user("busy-author").await;
    h.grant(author.0, "news", "author").await;
    avif_on_upload(&h).await;
    h.media("news/seed.png", PNG, Some(author.0), false).await;
    let presented = crate::api::auth::sha256_hex(&author.1);
    for _ in 0..sakka_db::baitai_jobs::UPLOADER_IN_FLIGHT_LIMIT - 1 {
        let outcome = sakka_db::baitai_jobs::admit(
            h.pool(),
            sakka_db::baitai_jobs::Admission {
                authority: sakka_db::baitai_jobs::JobAuthority::Uploader(author.0),
                presented: Some(&presented),
                media_filename: "news/seed.png",
                backend: "local",
                kind: "avif",
                quality: 80,
                params_json: None,
                refs: None,
                retry_of: None,
            },
        )
        .await
        .unwrap();
        assert!(
            matches!(outcome, sakka_db::baitai_jobs::Admit::Admitted(_)),
            "{outcome:?}"
        );
    }

    // The server admits two uploads at a time; send them in concurrent pairs.
    let mut accepted = 0;
    for wave in 0..4 {
        let pair: Vec<_> = (0..2)
            .map(|n| {
                let app = h.app.clone();
                let request = upload(&author.1, "news", &format!("burst-{wave}-{n}.png"));
                tokio::spawn(async move { app.oneshot(request).await.unwrap().status() })
            })
            .collect();
        for upload in pair {
            let status = upload.await.unwrap();
            assert!(
                status == StatusCode::OK || status == StatusCode::SERVICE_UNAVAILABLE,
                "upload: {status}"
            );
            accepted += usize::from(status == StatusCode::OK);
        }
    }
    assert!(accepted >= 2, "only {accepted} uploads were accepted");
    let pending = sakka_db::baitai_jobs::count_pending_for_user(h.pool(), author.0)
        .await
        .unwrap();
    assert!(pending <= 50, "{pending} encodes queued for one user");
}

/// An author uploads an image to a space with AVIF encoding on, which queues
/// a follow-up encode attributed to the author; then loses the space grant.
#[tokio::test]
#[ignore = "WORKED: an upload encode still completes after the uploader loses the space grant"]
async fn upload_followup_encode_does_not_land_after_uploader_loses_space_grant() {
    let h = Harness::new().await;
    h.space("news", "private").await;
    let keeper = h.admin("news-keeper").await;
    let author = h.user("news-author").await;
    h.grant(keeper.0, "news", "space-admin").await;
    h.grant(author.0, "news", "author").await;
    let (_, worker) = h.worker_token(&keeper.1, "keeper-worker").await;
    avif_on_upload(&h).await;

    let (status, response) = h.send(upload(&author.1, "news", "photo.png")).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "upload: {}",
        String::from_utf8_lossy(&response)
    );
    let jobs = sakka_db::baitai_jobs::list_recent(h.pool(), 10)
        .await
        .unwrap();
    assert_eq!(jobs.len(), 1, "the upload queued one AVIF encode");
    assert_eq!(jobs[0].created_by, Some(author.0));
    h.remove_grant(&keeper.1, "news", author.0).await;

    let outcome = worker_runs(&h, &worker, jobs[0].id).await;
    assert_nothing_landed(outcome, "uploader removed from the space");
}

/// An administrator with no grant in `vault` retries a failed vault job,
/// which would mint fresh source and variant URLs for it.
#[tokio::test]
async fn retry_refuses_outsider_admin_for_private_space_job() {
    let p = private_job().await;
    let (_, worker) = p.h.worker_token(&p.owner.1, "worker").await;
    let mut job = p.h.claim_job(&worker, p.job).await;
    loop {
        assert_eq!(p.h.fail(&worker, &job).await, StatusCode::NO_CONTENT);
        if p.h.job(p.job).await.status == "failed" {
            break;
        }
        job = p.h.claim_job(&worker, p.job).await;
    }
    let before = p.h.job(p.job).await;
    let (_, outsider) = p.h.admin("outsider-admin").await;

    let (status, body) =
        p.h.json(
            "POST",
            &format!("/admin/baitai/jobs/{}/retry", p.job),
            Credential::Session(&outsider),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let after = p.h.job(p.job).await;
    assert_eq!(after.status, "failed");
    assert_eq!(after.download_url, before.download_url);
}
