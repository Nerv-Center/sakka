//! Attacks on background work that acts after authority is gone.
//!
//! Every test drives the real router (`crate::api::router`, which merges the
//! worker plane, the control plane and the media capability routes) against a
//! migrated database, the way the submitting user, the worker and the submit
//! key holder do. Each test asserts the safe outcome, so an attack that still
//! works shows up as a failing test. Setup and assertions may use store
//! functions; the attack itself is always an HTTP request or the schedule tick
//! the server's timer runs.

use std::sync::Arc;

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Request, StatusCode};
use baitai_types::{Job, NextJobResponse};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;

mod capabilities;
mod claim;
mod hub;
mod inventory;
mod refused_schedule_reads;
mod schedules;
mod submit_keys;
mod submitter_authority;
mod worker_routes;

/// A 1x1 RGBA PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// Bytes a worker writes as its result. Any test that finds these in storage
/// has shown a write that should have been refused.
const FORGED: &[u8] = b"variant written after authority ended";

/// Where a request's credential goes.
#[derive(Clone, Copy)]
enum Credential<'a> {
    None,
    Session(&'a str),
    Bearer(&'a str),
}

/// One router and database per test.
struct Harness {
    _tmp: TempDir,
    state: Arc<AppState>,
    app: axum::Router,
}

impl Harness {
    async fn new() -> Self {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let app = crate::api::local_router(state.clone());
        Self {
            _tmp: tmp,
            state,
            app,
        }
    }

    fn pool(&self) -> &sakka_db::Pool {
        &self.state.pool
    }

    async fn space(&self, slug: &str, visibility: &str) {
        seed_space(self.pool(), &self.state.project_dir, slug, visibility).await;
    }

    async fn admin(&self, name: &str) -> (i64, String) {
        create_test_user(self.pool(), name, sakka_db::users::Role::Admin).await
    }

    async fn user(&self, name: &str) -> (i64, String) {
        create_test_user(self.pool(), name, sakka_db::users::Role::User).await
    }

    async fn grant(&self, user: i64, space: &str, role: &str) {
        grant_space_role(self.pool(), user, space, role).await;
    }

    async fn send(&self, request: Request<Body>) -> (StatusCode, Bytes) {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024 * 1024)
            .await
            .unwrap();
        (status, body)
    }

    fn request(
        method: &str,
        uri: &str,
        credential: Credential<'_>,
        claim: Option<&str>,
        body: Body,
        content_type: Option<&str>,
    ) -> Request<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        match credential {
            Credential::None => {}
            Credential::Session(token) => {
                builder = builder.header("cookie", format!("sakka_session={token}"));
            }
            Credential::Bearer(token) => {
                builder = builder.header("authorization", format!("Bearer {token}"));
            }
        }
        if let Some(claim) = claim {
            builder = builder.header("x-baitai-claim", claim);
        }
        if let Some(content_type) = content_type {
            builder = builder.header("content-type", content_type);
        }
        builder.body(body).unwrap()
    }

    async fn json(
        &self,
        method: &str,
        uri: &str,
        credential: Credential<'_>,
        body: Value,
    ) -> (StatusCode, Value) {
        let (status, bytes) = self
            .send(Self::request(
                method,
                uri,
                credential,
                None,
                Body::from(body.to_string()),
                Some("application/json"),
            ))
            .await;
        (
            status,
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned())),
        )
    }

    /// Store `bytes` in the default backend and index them as media.
    async fn media(&self, filename: &str, bytes: &[u8], owner: Option<i64>, private: bool) {
        use sha2::Digest;
        self.state
            .backend("local")
            .unwrap()
            .upload(filename, bytes, "image/png")
            .await
            .unwrap();
        sakka_db::media::upsert(
            self.pool(),
            &sakka_db::media::MediaRow {
                filename: filename.into(),
                content_type: "image/png".into(),
                size: bytes.len() as i64,
                sha256: sha2::Sha256::digest(bytes)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
                uploaded_at: 1,
                uploaded_by: owner,
                backend: "local".into(),
                is_private: private,
                probe_json: None,
            },
        )
        .await
        .unwrap();
    }

    /// The owner mints a worker token through `POST /auth/tokens`.
    async fn worker_token(&self, owner_session: &str, name: &str) -> (i64, String) {
        let (status, body) = self
            .json(
                "POST",
                "/auth/tokens",
                Credential::Session(owner_session),
                json!({"name": name, "scope": "baitai"}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "worker token: {body}");
        (
            body["id"].as_i64().unwrap(),
            body["token"].as_str().unwrap().to_string(),
        )
    }

    /// An administrator queues an AVIF encode through `POST /admin/encoding/submit`.
    async fn queue_encode(&self, session: &str, filename: &str) -> i64 {
        let (status, body) = self
            .json(
                "POST",
                "/admin/encoding/submit",
                Credential::Session(session),
                json!({
                    "filenames": [filename],
                    "recipe": {"version":1,"kind":"avif","quality":80,"video":null,"blender":null}
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "queue encode: {body}");
        body["results"][0]["job_id"]
            .as_i64()
            .unwrap_or_else(|| panic!("queue encode result: {body}"))
    }

    /// A worker polls `GET /v1/baitai/jobs/next`.
    async fn claim(&self, worker: &str) -> (StatusCode, Option<Job>) {
        let (status, bytes) = self
            .send(Self::request(
                "GET",
                "/v1/baitai/jobs/next",
                Credential::Bearer(worker),
                None,
                Body::empty(),
                None,
            ))
            .await;
        if status != StatusCode::OK {
            return (status, None);
        }
        let response: NextJobResponse = serde_json::from_slice(&bytes).unwrap();
        (status, response.job)
    }

    async fn claim_job(&self, worker: &str, id: i64) -> Job {
        let (status, job) = self.claim(worker).await;
        assert_eq!(status, StatusCode::OK);
        let job = job.expect("worker claimed a job");
        assert_eq!(job.id, id);
        job
    }

    /// Anyone holding the URL reads `GET /media-cap/{cap}`.
    async fn cap_read(&self, url: &str) -> (StatusCode, Bytes) {
        self.cap_read_claimed(url, None).await
    }

    /// As [`Self::cap_read`], with the claim token a worker sends.
    async fn cap_read_claimed(&self, url: &str, claim: Option<&str>) -> (StatusCode, Bytes) {
        self.send(Self::request(
            "GET",
            url,
            Credential::None,
            claim,
            Body::empty(),
            None,
        ))
        .await
    }

    /// Anyone holding the URL writes `PUT /media-cap/{cap}`.
    async fn cap_write(&self, url: &str, bytes: &[u8]) -> StatusCode {
        self.cap_write_claimed(url, bytes, None).await
    }

    /// As [`Self::cap_write`], with the claim token a worker sends.
    async fn cap_write_claimed(&self, url: &str, bytes: &[u8], claim: Option<&str>) -> StatusCode {
        self.send(Self::request(
            "PUT",
            url,
            Credential::None,
            claim,
            Body::from(bytes.to_vec()),
            None,
        ))
        .await
        .0
    }

    /// A worker calls one of its job routes with its claim token.
    async fn worker_call(
        &self,
        method: &str,
        uri: &str,
        worker: &str,
        claim: &str,
        body: Body,
        content_type: Option<&str>,
    ) -> (StatusCode, Bytes) {
        self.send(Self::request(
            method,
            uri,
            Credential::Bearer(worker),
            Some(claim),
            body,
            content_type,
        ))
        .await
    }

    async fn complete(&self, worker: &str, job: &Job) -> StatusCode {
        self.worker_call(
            "POST",
            &format!("/v1/baitai/jobs/{}/complete", job.id),
            worker,
            job.claim_token.as_deref().unwrap(),
            Body::empty(),
            None,
        )
        .await
        .0
    }

    async fn fail(&self, worker: &str, job: &Job) -> StatusCode {
        self.worker_call(
            "POST",
            &format!("/v1/baitai/jobs/{}/fail", job.id),
            worker,
            job.claim_token.as_deref().unwrap(),
            Body::from(json!({"error": "encoder crashed"}).to_string()),
            Some("application/json"),
        )
        .await
        .0
    }

    /// Another administrator demotes `user` through `PATCH /admin/users/{id}/role`.
    async fn demote(&self, by_session: &str, user: i64) {
        let (status, body) = self
            .json(
                "PATCH",
                &format!("/admin/users/{user}/role"),
                Credential::Session(by_session),
                json!({"role": "user"}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "demote: {body}");
    }

    /// Another administrator turns `user`'s access off or on through
    /// `PATCH /admin/users/{id}/access`.
    async fn set_disabled(&self, by_session: &str, user: i64, disabled: bool) {
        let (status, body) = self
            .json(
                "PATCH",
                &format!("/admin/users/{user}/access"),
                Credential::Session(by_session),
                json!({"disabled": disabled}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "account access: {body}");
    }

    /// The owner deletes its token through `DELETE /auth/tokens/{id}`.
    async fn delete_token(&self, owner_session: &str, token: i64) {
        let (status, body) = self
            .json(
                "DELETE",
                &format!("/auth/tokens/{token}"),
                Credential::Session(owner_session),
                Value::Null,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "delete token: {body}");
    }

    /// A space administrator removes `user` from `space` through
    /// `DELETE /admin/spaces/{space}/permissions/{user}`.
    async fn remove_grant(&self, by_session: &str, space: &str, user: i64) {
        let (status, body) = self
            .json(
                "DELETE",
                &format!("/admin/spaces/{space}/permissions/{user}"),
                Credential::Session(by_session),
                Value::Null,
            )
            .await;
        assert!(status.is_success(), "remove grant: {status} {body}");
        assert!(
            sakka_db::permissions::get(self.pool(), user, space)
                .await
                .unwrap()
                .is_none(),
            "grant still present after removal"
        );
    }

    /// The user changes its own password through `PUT /auth/password`.
    async fn change_password(&self, session: &str) {
        let (status, body) = self
            .json(
                "PUT",
                "/auth/password",
                Credential::Session(session),
                json!({"current": "test-password-xyz", "new": "Synthetic-New-Job-Password-5521!"}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "change password: {body}");
    }

    /// Move the job's claim older than the lease, as if its worker went silent.
    async fn expire_lease(&self, job: i64) {
        sqlx::query("UPDATE baitai_jobs SET claimed_at = 0 WHERE id = $1")
            .bind(job)
            .execute(self.pool())
            .await
            .unwrap();
    }

    async fn job(&self, id: i64) -> sakka_db::baitai_jobs::JobRow {
        sakka_db::baitai_jobs::get(self.pool(), id)
            .await
            .unwrap()
            .unwrap()
    }

    async fn stored(&self, path: &str) -> Option<Vec<u8>> {
        self.state.backend("local").unwrap().get(path).await.ok()
    }

    /// The variant path a job's write capability names.
    fn output_path(&self, job: &Job) -> String {
        let token = job.outputs[0].url.rsplit_once("/media-cap/").unwrap().1;
        sakka_auth::media_cap::validate_media_cap(
            self.state.share_secret.as_bytes(),
            token,
            sakka_content::dates::now_seconds() as u64,
        )
        .unwrap()
        .media_path
    }
}

/// An administrator who is a member of private space `vault` owns a private
/// file there and queues an encode for it. A second administrator exists so
/// role changes are permitted demotions.
struct PrivateJob {
    h: Harness,
    owner: (i64, String),
    other_admin: (i64, String),
    job: i64,
}

const VAULT: &str = "vault";
const SECRET: &str = "vault/secret.png";

async fn private_job() -> PrivateJob {
    let h = Harness::new().await;
    h.space(VAULT, "private").await;
    let owner = h.admin("vault-owner").await;
    let other_admin = h.admin("other-admin").await;
    h.grant(owner.0, VAULT, "space-admin").await;
    h.media(SECRET, PNG, Some(owner.0), true).await;
    let job = h.queue_encode(&owner.1, SECRET).await;
    PrivateJob {
        h,
        owner,
        other_admin,
        job,
    }
}
