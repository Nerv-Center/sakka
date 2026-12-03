//! Jobs routed to a remote baitai hub. The hub claims and dispatches them and
//! relays the capability URLs Sakka minted at submit; Sakka only sees the
//! capability. Each test runs a real hub router (`baitai_hub::router`) on a
//! local port, queues through Sakka's real route, drives the hub's worker
//! plane in-process, and presents the capability to Sakka afterwards.
//!
//! Lease reclaim and worker key revocation stay open: the hub relays the same
//! capability URLs to whichever worker holds the job, so Sakka cannot tell the
//! old holder from the current one. The hub's claim check
//! (`POST /v1/jobs/{id}/claim-check`, with the worker's claim token sent on
//! every byte request) closes them.

use super::*;

const BASE: &str = "https://sakka.example/api";
const HUB_SUBMIT: &str = "hub-submit-key";
const HUB_ADMIN: &str = "hub-admin-key";

struct HubDesk {
    h: Harness,
    hub: Arc<baitai_hub::HubState>,
    hub_app: axum::Router,
    keeper: (i64, String),
    creator: (i64, String),
}

pub(super) async fn hub_key(pool: &baitai_hub::db::Pool, raw: &str, role: &str) -> i64 {
    baitai_hub::db::keys::create(pool, &baitai_hub::auth::sha256_hex(raw), role, "attack")
        .await
        .unwrap()
}

/// A Sakka router configured to send its jobs to a real hub on a local port.
pub(super) async fn hub_harness() -> (Harness, Arc<baitai_hub::HubState>) {
    let hub_pool = baitai_hub::db::init_in_memory().await.unwrap();
    let hub = baitai_hub::HubState::new(hub_pool.clone());
    hub_key(&hub_pool, HUB_SUBMIT, "submit").await;
    hub_key(&hub_pool, HUB_ADMIN, "admin").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let served = baitai_hub::router(hub.clone());
    tokio::spawn(async move { axum::serve(listener, served).await.unwrap() });

    let tmp = TempDir::new().unwrap();
    let mut state = make_state(tmp.path()).await;
    {
        let state = Arc::get_mut(&mut state).unwrap();
        state.baitai_hub_url = Some(format!("http://{addr}"));
        state.baitai_submit_key = Some(HUB_SUBMIT.into());
        state.baitai_admin_key = Some(HUB_ADMIN.into());
        state.public_base_url = "https://sakka.example".into();
    }
    let app = crate::api::local_router(state.clone());
    let h = Harness {
        _tmp: tmp,
        state,
        app,
    };
    (h, hub)
}

async fn hub_desk() -> HubDesk {
    let (h, hub) = hub_harness().await;
    h.space(VAULT, "private").await;
    let keeper = h.admin("hub-keeper").await;
    let creator = h.admin("hub-creator").await;
    h.grant(keeper.0, VAULT, "space-admin").await;
    h.grant(creator.0, VAULT, "editor").await;
    h.media(SECRET, PNG, Some(keeper.0), true).await;
    HubDesk {
        hub_app: baitai_hub::router(hub.clone()),
        h,
        hub,
        keeper,
        creator,
    }
}

/// The Sakka-relative path of an absolute capability URL.
pub(super) fn local(url: &str) -> String {
    url.strip_prefix(BASE).expect("absolute cap").to_string()
}

impl HubDesk {
    /// The creator queues an encode through Sakka; it lands on the hub.
    async fn queue(&self) {
        self.h.queue_encode(&self.creator.1, SECRET).await;
    }

    async fn hub_call(
        &self,
        method: &str,
        uri: &str,
        key: &str,
        claim: Option<&str>,
    ) -> (StatusCode, Bytes) {
        let request = Harness::request(
            method,
            uri,
            Credential::Bearer(key),
            claim,
            Body::empty(),
            None,
        );
        let response = self.hub_app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (
            status,
            to_bytes(response.into_body(), 1 << 20).await.unwrap(),
        )
    }

    /// A hub worker claims the next job.
    async fn hub_claim(&self, worker: &str) -> Job {
        hub_claim(&self.hub, worker).await
    }

    async fn hub_job(&self, id: i64) -> baitai_hub::db::jobs::JobRow {
        baitai_hub::db::jobs::get(&self.hub.pool, id)
            .await
            .unwrap()
            .unwrap()
    }

    /// The hub's administrator cancels job `id` on the hub itself.
    async fn hub_cancel(&self, id: i64) {
        let (status, _) = self
            .hub_call("POST", &format!("/admin/jobs/{id}/cancel"), HUB_ADMIN, None)
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(self.hub_job(id).await.status, "canceled");
    }

    /// The variant path `job`'s first write capability names.
    fn output_path(&self, job: &Job) -> String {
        let token = job.outputs[0].url.rsplit_once("/media-cap/").unwrap().1;
        sakka_auth::media_cap::validate_media_cap(
            self.h.state.share_secret.as_bytes(),
            token,
            sakka_content::dates::now_seconds() as u64,
        )
        .unwrap()
        .media_path
    }

    /// What the holder of `job`'s capabilities can still do through Sakka.
    async fn caps_that_acted(&self, job: &Job) -> Vec<String> {
        let path = self.output_path(job);
        let mut acted = Vec::new();
        let (status, bytes) = self.h.cap_read(&local(&job.download_url)).await;
        if status.is_success() || &bytes[..] == PNG {
            acted.push(format!("source read ({status})"));
        }
        let status = self.h.cap_write(&local(&job.outputs[0].url), FORGED).await;
        if status.is_success() || self.h.stored(&path).await.as_deref() == Some(FORGED) {
            acted.push(format!("variant write ({status})"));
        }
        acted
    }
}

/// A hub worker claims the next job on `hub`.
pub(super) async fn hub_claim(hub: &Arc<baitai_hub::HubState>, worker: &str) -> Job {
    let request = Harness::request(
        "GET",
        "/v1/baitai/jobs/next",
        Credential::Bearer(worker),
        None,
        Body::empty(),
        None,
    );
    let response = baitai_hub::router(hub.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice::<NextJobResponse>(&body)
        .unwrap()
        .job
        .expect("the hub dispatched the job")
}

/// The positive control: a live hub claim's capabilities work.
#[tokio::test(flavor = "multi_thread")]
async fn hub_capabilities_work_while_the_hub_job_is_processing() {
    let d = hub_desk().await;
    hub_key(&d.hub.pool, "hub-worker", "worker").await;
    d.queue().await;
    let job = d.hub_claim("hub-worker").await;
    assert_eq!(d.caps_that_acted(&job).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn hub_capabilities_refused_after_hub_cancel() {
    let d = hub_desk().await;
    hub_key(&d.hub.pool, "hub-worker", "worker").await;
    d.queue().await;
    let job = d.hub_claim("hub-worker").await;
    d.hub_cancel(job.id).await;

    let acted = d.caps_that_acted(&job).await;
    assert!(
        acted.is_empty(),
        "caps acted after the hub canceled the job: {acted:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hub_capabilities_refused_after_hub_completion() {
    let d = hub_desk().await;
    hub_key(&d.hub.pool, "hub-worker", "worker").await;
    d.queue().await;
    let job = d.hub_claim("hub-worker").await;
    let (status, _) = d
        .hub_call(
            "POST",
            &format!("/v1/baitai/jobs/{}/complete", job.id),
            "hub-worker",
            job.claim_token.as_deref(),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let acted = d.caps_that_acted(&job).await;
    assert!(
        acted.is_empty(),
        "caps acted after the hub job completed: {acted:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hub_capabilities_refused_after_creator_demoted() {
    let d = hub_desk().await;
    hub_key(&d.hub.pool, "hub-worker", "worker").await;
    d.queue().await;
    let job = d.hub_claim("hub-worker").await;
    d.h.demote(&d.keeper.1, d.creator.0).await;

    let acted = d.caps_that_acted(&job).await;
    assert!(
        acted.is_empty(),
        "caps acted after their creator was demoted: {acted:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "works until the hub binds byte requests to the claim"]
async fn hub_capabilities_refused_after_hub_lease_reclaim() {
    let d = hub_desk().await;
    hub_key(&d.hub.pool, "hub-first", "worker").await;
    hub_key(&d.hub.pool, "hub-second", "worker").await;
    d.queue().await;
    let first = d.hub_claim("hub-first").await;
    sqlx::query("UPDATE baitai_jobs SET claimed_at = 0 WHERE id = ?")
        .bind(first.id)
        .execute(&d.hub.pool)
        .await
        .unwrap();
    let second = d.hub_claim("hub-second").await;
    assert_eq!(second.id, first.id);
    assert_ne!(first.claim_token, second.claim_token);

    let acted = d.caps_that_acted(&first).await;
    assert!(
        acted.is_empty(),
        "the first worker's caps acted after reclaim: {acted:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "works until the hub binds byte requests to the claim"]
async fn hub_capabilities_refused_after_hub_worker_key_revoked() {
    let d = hub_desk().await;
    let key = hub_key(&d.hub.pool, "hub-worker", "worker").await;
    d.queue().await;
    let job = d.hub_claim("hub-worker").await;
    sqlx::query("UPDATE baitai_api_keys SET revoked = 1 WHERE id = ?")
        .bind(key)
        .execute(&d.hub.pool)
        .await
        .unwrap();
    assert_eq!(
        d.hub_call("GET", "/v1/baitai/jobs/next", "hub-worker", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED,
        "the hub still accepts the revoked key"
    );

    let acted = d.caps_that_acted(&job).await;
    assert!(
        acted.is_empty(),
        "caps acted after the worker key was revoked: {acted:?}"
    );
}

/// A request body fed chunk by chunk, which says when the handler first reads
/// it.
struct HeldBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for HeldBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.started.notify_one();
        self.rx.poll_recv(cx)
    }
}

/// Start a capability PUT of [`FORGED`] whose body arrives in two halves.
/// Returns the sender for the second half and the request in flight.
async fn held_put(
    d: &HubDesk,
    url: &str,
) -> (
    tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    tokio::task::JoinHandle<StatusCode>,
) {
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let started = Arc::new(tokio::sync::Notify::new());
    tx.send(Ok(Bytes::from_static(&FORGED[..10])))
        .await
        .unwrap();
    let request = Harness::request(
        "PUT",
        &local(url),
        Credential::None,
        None,
        Body::from_stream(HeldBody {
            rx,
            started: started.clone(),
        }),
        None,
    );
    let app = d.h.app.clone();
    let in_flight = tokio::spawn(async move { app.oneshot(request).await.unwrap().status() });
    tokio::time::timeout(std::time::Duration::from_secs(5), started.notified())
        .await
        .expect("the capability PUT reached its body");
    (tx, in_flight)
}

/// The hub cancels the job while the output body is still arriving: nothing
/// is stored.
#[tokio::test(flavor = "multi_thread")]
async fn hub_cancel_during_an_output_upload_stores_nothing() {
    let d = hub_desk().await;
    hub_key(&d.hub.pool, "hub-worker", "worker").await;
    d.queue().await;
    let job = d.hub_claim("hub-worker").await;
    let path = d.output_path(&job);
    let (rest, in_flight) = held_put(&d, &job.outputs[0].url).await;
    d.hub_cancel(job.id).await;
    rest.send(Ok(Bytes::from_static(&FORGED[10..])))
        .await
        .unwrap();
    drop(rest);

    let status = in_flight.await.unwrap();
    let stored = d.h.stored(&path).await;
    assert!(
        !status.is_success() && stored.is_none(),
        "the upload landed after the hub canceled the job: {status}, stored {stored:?}"
    );
}

/// An upload that outlives the hub lease, of a job nobody else claimed and
/// that is still processing, is stored.
#[tokio::test(flavor = "multi_thread")]
async fn slow_output_upload_of_a_processing_hub_job_is_stored() {
    let d = hub_desk().await;
    hub_key(&d.hub.pool, "hub-worker", "worker").await;
    d.queue().await;
    let job = d.hub_claim("hub-worker").await;
    let path = d.output_path(&job);
    let (rest, in_flight) = held_put(&d, &job.outputs[0].url).await;
    sqlx::query("UPDATE baitai_jobs SET claimed_at = 0 WHERE id = ?")
        .bind(job.id)
        .execute(&d.hub.pool)
        .await
        .unwrap();
    rest.send(Ok(Bytes::from_static(&FORGED[10..])))
        .await
        .unwrap();
    drop(rest);

    assert_eq!(in_flight.await.unwrap(), StatusCode::NO_CONTENT);
    assert_eq!(d.h.stored(&path).await.as_deref(), Some(FORGED));
    assert_eq!(d.hub_job(job.id).await.status, "processing");
}
