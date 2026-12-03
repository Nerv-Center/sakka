//! Walking tests: every worker-plane and capability action, run after every
//! way a job's authority can end, for jobs queued under every authority and
//! of every kind. A new route, end, authority or job kind fails to compile or
//! fails here until it is covered.

use super::submitter_authority::{avif_on_upload, upload};
use super::*;
use axum::http::Method;
use baitai_types::JobKind;

/// What a worker, or anyone holding a capability URL, can do with a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Next,
    Source,
    Variant,
    Progress,
    CapRead,
    CapWrite,
    Complete,
    Fail,
}

impl Action {
    /// In the order they run: the writes that end a claim come last.
    const ALL: [Self; 8] = [
        Self::Next,
        Self::Source,
        Self::Variant,
        Self::Progress,
        Self::CapRead,
        Self::CapWrite,
        Self::Complete,
        Self::Fail,
    ];

    /// The `OTHER_AUTHED_ROUTES` row the action exercises.
    fn route(self) -> (Method, &'static str) {
        match self {
            Self::Next => (Method::GET, "/v1/baitai/jobs/next"),
            Self::Source => (Method::GET, "/v1/baitai/jobs/{id}/source"),
            Self::Variant => (Method::PUT, "/v1/baitai/jobs/{id}/variant/{format}"),
            Self::Progress => (Method::POST, "/v1/baitai/jobs/{id}/progress"),
            Self::Complete => (Method::POST, "/v1/baitai/jobs/{id}/complete"),
            Self::Fail => (Method::POST, "/v1/baitai/jobs/{id}/fail"),
            Self::CapRead => (Method::GET, "/media-cap/{cap}"),
            Self::CapWrite => (Method::PUT, "/media-cap/{cap}"),
        }
    }
}

/// How a job's authority, its worker's authority, or the job itself ends.
#[derive(Clone, Copy, Debug)]
enum End {
    OwnerDemoted,
    TokenDeleted,
    OwnerPasswordChanged,
    WorkerOwnerLosesGrant,
    LeaseReclaimed,
    Completed,
    FailedTerminally,
    Retried,
    Canceled,
    CreatorDemoted,
    CreatorLosesGrant,
    KeyRevoked,
}

impl End {
    const ALL: [Self; 12] = [
        Self::OwnerDemoted,
        Self::TokenDeleted,
        Self::OwnerPasswordChanged,
        Self::WorkerOwnerLosesGrant,
        Self::LeaseReclaimed,
        Self::Completed,
        Self::FailedTerminally,
        Self::Retried,
        Self::Canceled,
        Self::CreatorDemoted,
        Self::CreatorLosesGrant,
        Self::KeyRevoked,
    ];

    /// The authority the job is queued under, and whether the original worker
    /// may legitimately claim the job again after this end. A match without a
    /// wildcard, so a new end must say both.
    fn shape(self) -> (Authority, bool) {
        match self {
            Self::CreatorDemoted => (Authority::Admin, false),
            Self::CreatorLosesGrant => (Authority::Uploader, false),
            Self::KeyRevoked => (Authority::SubmitKey, false),
            Self::Retried => (Authority::Admin, true),
            Self::OwnerDemoted
            | Self::TokenDeleted
            | Self::OwnerPasswordChanged
            | Self::WorkerOwnerLosesGrant
            | Self::LeaseReclaimed
            | Self::Completed
            | Self::FailedTerminally
            | Self::Canceled => (Authority::Admin, false),
        }
    }
}

/// The authority a job is queued under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Authority {
    Admin,
    Uploader,
    SubmitKey,
    System,
}

impl Authority {
    const ALL: [Self; 4] = [Self::Admin, Self::Uploader, Self::SubmitKey, Self::System];
}

const SUBMIT_KEY: &str = "bk_job_authority_inventory";
const UPLOADED: &str = "vault/uploaded.png";

/// A private space `vault` with a keeper (space admin), a worker owner who
/// reads it, a creator for each authority, and a private file there.
struct Desk {
    h: Harness,
    keeper: (i64, String),
    worker_owner: (i64, String),
    creator: (i64, String),
    uploader: (i64, String),
}

async fn desk() -> Desk {
    desk_on(Harness::new().await).await
}

async fn desk_on(h: Harness) -> Desk {
    h.space(VAULT, "private").await;
    let keeper = h.admin("desk-keeper").await;
    let worker_owner = h.admin("desk-worker-owner").await;
    let creator = h.admin("desk-creator").await;
    let uploader = h.user("desk-uploader").await;
    let (key_owner, _) = h.user("desk-key-owner").await;
    h.grant(keeper.0, VAULT, "space-admin").await;
    h.grant(worker_owner.0, VAULT, "reader").await;
    h.grant(creator.0, VAULT, "editor").await;
    h.grant(uploader.0, VAULT, "author").await;
    h.grant(key_owner, VAULT, "author").await;
    sakka_db::baitai_api_keys::create_submit(
        h.pool(),
        &crate::api::auth::sha256_hex(SUBMIT_KEY),
        "inventory",
        sakka_db::baitai_api_keys::SubmitScope {
            owner_user_id: key_owner,
            spaces: &[VAULT.to_string()],
            space_scope: sakka_db::baitai_api_keys::SpaceScope::Listed,
            instance_media: false,
        },
    )
    .await
    .unwrap();
    h.media(SECRET, PNG, Some(keeper.0), true).await;
    Desk {
        h,
        keeper,
        worker_owner,
        creator,
        uploader,
    }
}

impl Desk {
    /// Queue a job under `authority` through the route that authority uses.
    async fn queue(&self, authority: Authority) -> i64 {
        let h = &self.h;
        let encode = |credential| async move {
            let (status, body) = h
                .json(
                    "POST",
                    "/admin/encoding/submit",
                    credential,
                    json!({
                        "filenames": [SECRET],
                        "recipe": {"version":1,"kind":"avif","quality":80,"video":null,"blender":null}
                    }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "queue encode: {body}");
            body["results"][0]["job_id"]
                .as_i64()
                .unwrap_or_else(|| panic!("queue encode result: {body}"))
        };
        let id = match authority {
            Authority::Admin => encode(Credential::Session(&self.creator.1)).await,
            Authority::System => {
                let row = sakka_db::media::find(h.pool(), SECRET)
                    .await
                    .unwrap()
                    .unwrap();
                crate::api::baitai_submit::submit_system(&h.state, &row, JobKind::Avif, 80, None)
                    .await
                    .unwrap()
            }
            Authority::SubmitKey => {
                let (status, body) = h
                    .json(
                        "POST",
                        "/v1/baitai/submit",
                        Credential::Bearer(SUBMIT_KEY),
                        json!({"kind": "avif", "media_filename": SECRET, "space": null, "params": null}),
                    )
                    .await;
                assert_eq!(status, StatusCode::OK, "submit: {body}");
                body["job_id"].as_i64().unwrap()
            }
            Authority::Uploader => {
                avif_on_upload(h).await;
                let (status, body) = h
                    .send(upload(&self.uploader.1, VAULT, "uploaded.png"))
                    .await;
                assert_eq!(
                    status,
                    StatusCode::OK,
                    "upload: {}",
                    String::from_utf8_lossy(&body)
                );
                let jobs = sakka_db::baitai_jobs::list_recent(h.pool(), 10)
                    .await
                    .unwrap();
                assert_eq!(jobs.len(), 1, "the upload queued one encode");
                assert_eq!(jobs[0].media_filename, UPLOADED);
                jobs[0].id
            }
        };
        assert_eq!(
            h.job(id).await.authority(),
            Some(match authority {
                Authority::Admin => sakka_db::baitai_jobs::JobAuthority::Admin(self.creator.0),
                Authority::Uploader =>
                    sakka_db::baitai_jobs::JobAuthority::Uploader(self.uploader.0),
                Authority::SubmitKey => {
                    let job = h.job(id).await;
                    sakka_db::baitai_jobs::JobAuthority::SubmitKey(job.created_by_key.unwrap())
                }
                Authority::System => sakka_db::baitai_jobs::JobAuthority::System,
            }),
            "{authority:?} job recorded under another authority"
        );
        id
    }

    /// End the authority `authority` queued its job under. `System` has none
    /// to lose.
    async fn lose(&self, authority: Authority) {
        match authority {
            Authority::Admin => self.h.demote(&self.keeper.1, self.creator.0).await,
            Authority::Uploader => {
                self.h
                    .remove_grant(&self.keeper.1, VAULT, self.uploader.0)
                    .await;
            }
            Authority::SubmitKey => {
                sqlx::query("UPDATE baitai_api_keys SET revoked = TRUE WHERE key_hash = $1")
                    .bind(crate::api::auth::sha256_hex(SUBMIT_KEY))
                    .execute(self.h.pool())
                    .await
                    .unwrap();
            }
            Authority::System => {}
        }
    }

    async fn worker(&self, name: &str) -> (i64, String) {
        self.h.worker_token(&self.worker_owner.1, name).await
    }
}

/// A claimed job and what its worker holds.
struct Held {
    worker: String,
    job: Job,
    output: String,
}

async fn claimed(d: &Desk, authority: Authority, worker: &str) -> Held {
    let id = d.queue(authority).await;
    let job = d.h.claim_job(worker, id).await;
    let output = d.h.output_path(&job);
    Held {
        worker: worker.to_string(),
        job,
        output,
    }
}

impl End {
    async fn apply(self, d: &Desk, held: &Held, token: i64) {
        let h = &d.h;
        let id = held.job.id;
        match self {
            Self::OwnerDemoted => h.demote(&d.keeper.1, d.worker_owner.0).await,
            Self::TokenDeleted => h.delete_token(&d.worker_owner.1, token).await,
            Self::OwnerPasswordChanged => h.change_password(&d.worker_owner.1).await,
            Self::WorkerOwnerLosesGrant => {
                h.remove_grant(&d.keeper.1, VAULT, d.worker_owner.0).await;
            }
            Self::LeaseReclaimed => {
                let (_, second) = d.worker("second").await;
                h.expire_lease(id).await;
                let reclaimed = h.claim_job(&second, id).await;
                assert_ne!(reclaimed.claim_token, held.job.claim_token);
            }
            Self::Completed => {
                assert_eq!(
                    h.cap_write(&held.job.outputs[0].url, b"real variant").await,
                    StatusCode::NO_CONTENT
                );
                assert_eq!(
                    h.complete(&held.worker, &held.job).await,
                    StatusCode::NO_CONTENT
                );
            }
            Self::FailedTerminally | Self::Retried => {
                let mut current = held.job.clone();
                loop {
                    assert_eq!(h.fail(&held.worker, &current).await, StatusCode::NO_CONTENT);
                    if h.job(id).await.status == "failed" {
                        break;
                    }
                    current = h.claim_job(&held.worker, id).await;
                }
                if matches!(self, Self::Retried) {
                    let (status, body) = h
                        .json(
                            "POST",
                            &format!("/admin/baitai/jobs/{id}/retry"),
                            Credential::Session(&d.keeper.1),
                            json!({}),
                        )
                        .await;
                    assert_eq!(status, StatusCode::OK, "retry: {body}");
                }
            }
            Self::Canceled => {
                let (status, body) = h
                    .json(
                        "POST",
                        &format!("/admin/baitai/jobs/{id}/cancel"),
                        Credential::Session(&d.keeper.1),
                        json!({}),
                    )
                    .await;
                assert_eq!(status, StatusCode::OK, "cancel: {body}");
            }
            Self::CreatorDemoted | Self::CreatorLosesGrant | Self::KeyRevoked => {
                d.lose(self.shape().0).await;
            }
        }
    }
}

/// Run `action` with what the worker held, and describe it when it did what
/// it was asked.
async fn acted(h: &Harness, held: &Held, action: Action) -> Option<String> {
    let id = held.job.id;
    let claim = held.job.claim_token.as_deref().unwrap();
    let before = h.job(id).await;
    let call = |method: &'static str, path: &'static str, body: Body, json_body: bool| async move {
        let uri = format!("/v1/baitai/jobs/{id}/{path}");
        h.worker_call(
            method,
            &uri,
            &held.worker,
            claim,
            body,
            json_body.then_some("application/json"),
        )
        .await
    };
    let (status, did) = match action {
        Action::Next => {
            let (status, job) = h.claim(&held.worker).await;
            (status, job.is_some_and(|job| job.id == id))
        }
        Action::Source => {
            let (status, bytes) = call("GET", "source", Body::empty(), false).await;
            (status, &bytes[..] == PNG)
        }
        Action::Variant => {
            let (status, _) = call("PUT", "variant/avif", Body::from(FORGED.to_vec()), false).await;
            (
                status,
                h.stored(&held.output).await.as_deref() == Some(FORGED),
            )
        }
        Action::Progress => {
            let body = Body::from(json!({"percent": 42}).to_string());
            let (status, _) = call("POST", "progress", body, true).await;
            (status, h.job(id).await.progress != before.progress)
        }
        Action::Complete => {
            let (status, _) = call("POST", "complete", Body::empty(), false).await;
            let now = h.job(id).await.status;
            (status, now == "done" && before.status != "done")
        }
        Action::Fail => {
            let body = Body::from(json!({"error": "forged failure"}).to_string());
            let (status, _) = call("POST", "fail", body, true).await;
            (status, h.job(id).await.attempts != before.attempts)
        }
        Action::CapRead => {
            let (status, bytes) = h.cap_read(&held.job.download_url).await;
            (status, &bytes[..] == PNG)
        }
        Action::CapWrite => {
            let status = h.cap_write(&held.job.outputs[0].url, FORGED).await;
            (
                status,
                h.stored(&held.output).await.as_deref() == Some(FORGED),
            )
        }
    };
    (status.is_success() && !matches!(action, Action::Next) || did)
        .then(|| format!("{action:?} ({status})"))
}

#[test]
fn every_job_and_capability_route_has_an_action() {
    let ours = |path: &str| path.starts_with("/v1/baitai/jobs/") || path.starts_with("/media-cap/");
    let routes: Vec<(Method, &str)> = crate::api::policy::OTHER_AUTHED_ROUTES
        .iter()
        .filter(|route| ours(route.path))
        .map(|route| (route.method.clone(), route.path))
        .collect();
    for route in &routes {
        assert!(
            Action::ALL.iter().any(|action| action.route() == *route),
            "{} {} has no action in this walk",
            route.0,
            route.1
        );
    }
    for action in Action::ALL {
        assert!(
            routes.contains(&action.route()),
            "{action:?} names a route outside OTHER_AUTHED_ROUTES"
        );
    }
}

/// The positive control: each action does what it is asked while the claim
/// is live, so a refusal below means the end refused it.
#[tokio::test]
async fn every_action_acts_while_the_claim_is_live() {
    for action in Action::ALL {
        let d = desk().await;
        let (_, worker) = d.worker("worker").await;
        if action == Action::Next {
            let id = d.queue(Authority::System).await;
            let (_, job) = d.h.claim(&worker).await;
            assert_eq!(job.map(|job| job.id), Some(id), "Next dispatched nothing");
            continue;
        }
        let held = claimed(&d, Authority::System, &worker).await;
        assert!(
            acted(&d.h, &held, action).await.is_some(),
            "{action:?} refused on a live claim"
        );
    }
}

#[tokio::test]
async fn no_action_works_after_any_end() {
    let mut worked = Vec::new();
    for end in End::ALL {
        let d = desk().await;
        let (token, worker) = d.worker("worker").await;
        let (authority, may_reclaim) = end.shape();
        let held = claimed(&d, authority, &worker).await;
        end.apply(&d, &held, token).await;
        for action in Action::ALL {
            if action == Action::Next && may_reclaim {
                continue;
            }
            if let Some(detail) = acted(&d.h, &held, action).await {
                worked.push(format!("{end:?}: {detail}"));
            }
        }
    }
    assert!(
        worked.is_empty(),
        "actions worked after their authority ended:\n{}",
        worked.join("\n")
    );
}

/// Losing each authority fails its queued job at claim; `System` has nothing
/// to lose and its job stays claimable.
#[tokio::test]
async fn a_queued_job_fails_at_claim_once_its_authority_is_lost() {
    for authority in Authority::ALL {
        let d = desk().await;
        let (_, worker) = d.worker("worker").await;
        let id = d.queue(authority).await;
        d.lose(authority).await;
        let (status, job) = d.h.claim(&worker).await;
        assert_eq!(status, StatusCode::OK);
        let row = d.h.job(id).await;
        if authority == Authority::System {
            assert_eq!(
                job.map(|job| job.id),
                Some(id),
                "the System job was not claimable"
            );
        } else {
            assert!(job.is_none(), "{authority:?}: the job was dispatched");
            assert_eq!(
                (row.status.as_str(), row.last_error.as_deref()),
                ("failed", Some(sakka_db::baitai_jobs::CREATOR_REVOKED)),
                "{authority:?}"
            );
        }
    }
}

/// Every kind, with the parameters that give it the most outputs.
fn kinds() -> [(JobKind, &'static str, Option<&'static str>); 4] {
    // A match without a wildcard: a new kind fails to compile here until the
    // list below covers it.
    match JobKind::Avif {
        JobKind::Avif | JobKind::Jxl | JobKind::Video | JobKind::Blender => {}
    }
    [
        (JobKind::Avif, SECRET, None),
        (JobKind::Jxl, SECRET, None),
        (
            JobKind::Video,
            "vault/clip.mp4",
            Some(r#"{"normalize":true,"optimize":true,"crf":23,"av1":true,"max_height":0}"#),
        ),
        (
            JobKind::Blender,
            "vault/scene.blend",
            Some(r#"{"frame":1,"format":"png","engine":null}"#),
        ),
    ]
}

#[tokio::test]
async fn every_output_capability_of_every_kind_is_bound_to_its_claim() {
    for (kind, filename, params) in kinds() {
        let d = desk().await;
        if filename != SECRET {
            d.h.media(filename, PNG, Some(d.keeper.0), true).await;
        }
        let row = sakka_db::media::find(d.h.pool(), filename)
            .await
            .unwrap()
            .unwrap();
        let id = crate::api::baitai_submit::submit_system(&d.h.state, &row, kind, 80, params)
            .await
            .unwrap();
        let (_, worker) = d.worker("worker").await;
        let job = d.h.claim_job(&worker, id).await;
        let expected = if kind == JobKind::Video { 2 } else { 1 };
        assert_eq!(job.outputs.len(), expected, "{kind:?} outputs");
        let digest = sakka_db::baitai_jobs::claim_digest(job.claim_token.as_deref().unwrap());
        for url in std::iter::once(&job.download_url).chain(job.outputs.iter().map(|o| &o.url)) {
            let cap = sakka_auth::media_cap::validate_media_cap(
                d.h.state.share_secret.as_bytes(),
                url.rsplit_once("/media-cap/").unwrap().1,
                sakka_content::dates::now_seconds() as u64,
            )
            .unwrap();
            assert_eq!(
                (cap.job_id, cap.claim_digest),
                (id, Some(digest)),
                "{kind:?} {url}"
            );
        }

        let (_, second) = d.worker("second").await;
        d.h.expire_lease(id).await;
        d.h.claim_job(&second, id).await;
        for output in &job.outputs {
            assert_eq!(
                d.h.cap_write(&output.url, FORGED).await,
                StatusCode::FORBIDDEN,
                "{kind:?} {} output written after its claim ended",
                output.format
            );
        }
        assert_eq!(
            d.h.cap_read(&job.download_url).await.0,
            StatusCode::FORBIDDEN
        );
    }
}

/// Every combination of space visibility, role, private flag and uploader:
/// the fence's `REACH` and the media read rule (`access.rs`) agree.
#[tokio::test]
async fn reach_agrees_with_the_media_read_rule() {
    let h = Harness::new().await;
    let reader = h.user("rule-reader").await;
    let other = h.user("rule-other").await;
    let roles = [
        None,
        Some("reader"),
        Some("author"),
        Some("editor"),
        Some("space-admin"),
    ];
    let mut disagreements = Vec::new();
    let mut n = 0;
    for visibility in ["public", "unlisted", "private"] {
        for role in roles {
            n += 1;
            let space = format!("rule-{n}");
            h.space(&space, visibility).await;
            if let Some(role) = role {
                h.grant(reader.0, &space, role).await;
            }
            for private in [false, true] {
                for uploader in [None, Some(reader.0), Some(other.0)] {
                    let file = format!("{space}/f-{private}-{}.png", uploader.unwrap_or(0));
                    h.media(&file, PNG, uploader, private).await;
                    let case =
                        format!("{visibility} {role:?} private={private} uploader={uploader:?}");
                    check(&h, reader.0, &file, &case, &mut disagreements).await;
                }
            }
        }
    }
    for private in [false, true] {
        for uploader in [None, Some(reader.0), Some(other.0)] {
            let file = format!("unscoped-{private}-{}.png", uploader.unwrap_or(0));
            h.media(&file, PNG, uploader, private).await;
            let case = format!("unscoped private={private} uploader={uploader:?}");
            check(&h, reader.0, &file, &case, &mut disagreements).await;
        }
    }
    assert!(
        disagreements.is_empty(),
        "REACH and access.rs disagree:\n{}",
        disagreements.join("\n")
    );
}

async fn check(h: &Harness, user: i64, file: &str, case: &str, disagreements: &mut Vec<String>) {
    let row = sakka_db::media::find(h.pool(), file)
        .await
        .unwrap()
        .unwrap();
    let auth = crate::api::auth::AuthUser {
        id: user,
        username: "rule-reader".into(),
        role: "user".into(),
    };
    let rule = crate::api::access::require_media_source_read(&h.state, &auth, &row)
        .await
        .is_ok();
    let reach = sakka_db::baitai_jobs::reaches(h.pool(), user, file)
        .await
        .unwrap();
    if rule != reach {
        disagreements.push(format!("{case}: access.rs {rule}, REACH {reach}"));
    }
}

/// Every authority's submit path, with a remote hub configured, admits the job
/// into Sakka's record before the hub sees it: the hub job is bound to a
/// hub-routed record, and its capabilities stop once the authority is lost.
/// `System` has nothing to lose and keeps acting.
#[tokio::test(flavor = "multi_thread")]
async fn every_submit_path_admits_hub_jobs_into_a_record() {
    for authority in Authority::ALL {
        let (h, hub) = super::hub::hub_harness().await;
        let d = desk_on(h).await;
        let id = d.queue(authority).await;
        let record = d.h.job(id).await;
        assert!(record.hub_routed, "{authority:?}: not admitted for the hub");
        let hub_jobs = baitai_hub::db::jobs::list_recent(&hub.pool, 10)
            .await
            .unwrap();
        assert_eq!(hub_jobs.len(), 1, "{authority:?}: hub jobs {hub_jobs:?}");
        assert_eq!(
            record.hub_job_id,
            Some(hub_jobs[0].id.to_string()),
            "{authority:?}: the hub job is not bound to its record"
        );

        super::hub::hub_key(&hub.pool, "inventory-hub-worker", "worker").await;
        let job = super::hub::hub_claim(&hub, "inventory-hub-worker").await;
        let source = super::hub::local(&job.download_url);
        let claim = job.claim_token.as_deref();
        assert_eq!(
            d.h.cap_read_claimed(&source, claim).await.0,
            StatusCode::OK,
            "{authority:?}: live caps refused"
        );
        d.lose(authority).await;
        let expected = match authority {
            Authority::System => StatusCode::OK,
            Authority::Admin | Authority::Uploader | Authority::SubmitKey => StatusCode::FORBIDDEN,
        };
        assert_eq!(
            d.h.cap_read_claimed(&source, claim).await.0,
            expected,
            "{authority:?}: after the authority was lost"
        );
    }
}
