//! Unauthenticated capability media endpoints (presigned-URL style).
//!
//! `GET/PUT /media-cap/{cap}`: the `cap` (a signed [`sakka_auth::media_cap`]
//! token) names one job claim and one canonical source revision. A cap acts
//! only while that claim is live (`LiveClaim`), and the claim is proven again
//! at every point the source is checked. The byte plane rejects changed or
//! uncertain sources even before token expiry. Dispatch mints the refs per
//! claim. Output writes authenticate and acquire shared admission before
//! buffering, then retain that admission through owned storage completion.
//!
//! A cap without a claim digest was minted for a job a remote hub runs, and
//! names Sakka's record of that job. The hub relays it to whichever worker
//! holds the job, so the request must carry that worker's claim token in the
//! `x-baitai-claim` header. It acts while the record's creator holds its
//! authority and the hub answers that the token is the job's current claim
//! (`super::hub_jobs`), checked again wherever a local claim is.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use sakka_auth::media_cap::{CapOp, MediaCapPayload, create_media_cap, validate_media_cap};
use sakka_db::baitai_jobs::{JobRow, LiveClaim, Presented, claim_digest};

use super::ApiError;
use crate::serve::AppState;

/// Capability body cap (matches the media upload route + the worker variant cap).
pub(super) const MAX_CAP_BODY_BYTES: usize = 55 * 1024 * 1024;

fn now_ts() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Storage content-type for a variant/source path. Explicit for the variant
/// types baitai produces; octet-stream otherwise.
fn content_type_for_path(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "avif" => "image/avif",
        "jxl" => "image/jxl",
        "webp" => "image/webp",
        "mp4" | "av1" => "video/mp4",
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// The claim token a worker sends with a byte request, if any.
fn presented_claim(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-baitai-claim")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// `GET /media-cap/{cap}` — serve the source the cap authorizes (read op only).
async fn get_cap(
    State(state): State<Arc<AppState>>,
    Path(cap): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let p = validate_media_cap(state.share_secret.as_bytes(), &cap, now_ts())
        .map_err(|_| ApiError::forbidden("invalid or expired capability"))?;
    if p.op != CapOp::Read {
        return Err(ApiError::forbidden("capability does not permit reading"));
    }
    let bound = prove_capability(&state, &p, presented_claim(&headers)).await?;
    let bytes = read_bound(&state, &bound, &p).await?;
    Ok((StatusCode::OK, bytes).into_response())
}

/// `PUT /media-cap/{cap}` — store the variant the cap authorizes (write op only).
async fn put_cap(
    State(state): State<Arc<AppState>>,
    Path(cap): Path<String>,
    request: Request,
) -> Result<StatusCode, ApiError> {
    let p = validate_media_cap(state.share_secret.as_bytes(), &cap, now_ts())
        .map_err(|_| ApiError::forbidden("invalid or expired capability"))?;
    if p.op != CapOp::Write {
        return Err(ApiError::forbidden("capability does not permit writing"));
    }
    let bound = prove_capability(&state, &p, presented_claim(request.headers())).await?;
    super::rest_of_body::read_on(&state, request, |request| {
        store_output(state.clone(), bound, p, request)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The source a job's caps are minted for, bound to its current claim.
pub(crate) fn job_source(job: &JobRow) -> Result<super::baitai_submit::CapSource<'_>, ApiError> {
    let source_version = job
        .source_version
        .as_deref()
        .ok_or_else(|| ApiError::forbidden("job has no bound source revision"))?;
    let claim = job
        .claim_token
        .as_deref()
        .ok_or_else(|| ApiError::forbidden("job is not claimed"))?;
    Ok(super::baitai_submit::CapSource {
        job_id: job.id,
        claim_digest: Some(claim_digest(claim)),
        backend: &job.backend,
        media_filename: &job.media_filename,
        source_version,
    })
}

/// The source read (`output` `None`) or the write of output slot `output`
/// that job `job`'s current claim may perform.
pub(crate) fn job_capability(
    job: &JobRow,
    output: Option<&str>,
) -> Result<MediaCapPayload, ApiError> {
    let source = job_source(job)?;
    let expires_at =
        (sakka_content::dates::now_seconds() + super::baitai_submit::SUBMIT_CAP_TTL_SECS) as u64;
    let Some(format) = output else {
        return Ok(source.payload(&job.media_filename, CapOp::Read, expires_at));
    };
    let path = job_outputs(job)?
        .into_iter()
        .find(|(slot, _)| slot == format)
        .map(|(_, path)| path)
        .ok_or_else(|| ApiError::bad_request("format is not an output of this job"))?;
    Ok(source.payload(&path, CapOp::Write, expires_at))
}

fn job_outputs(job: &JobRow) -> Result<Vec<(String, String)>, ApiError> {
    let kind = baitai_types::JobKind::parse(&job.kind)
        .ok_or_else(|| ApiError::bad_request("unrecognised job kind"))?;
    Ok(super::baitai_submit::derive_outputs(
        kind,
        &job.media_filename,
        job.params_json.as_deref(),
    ))
}

/// What a byte request acts for.
pub(crate) enum Bound {
    /// A local worker's live claim.
    Claim(LiveClaim),
    /// Sakka's record of a job a remote hub runs, and the claim token the
    /// worker presented.
    #[cfg(feature = "serve")]
    Hub { record: JobRow, claim: String },
}

/// When a hub job's claim is checked, which decides whether a claim whose
/// lease ran out may still act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClaimMoment {
    /// Before a source read, or before an output body is read: only the job's
    /// current claim. Once the lease ran out another worker may claim the job
    /// at any moment. The worker renews the lease before each upload.
    Start,
    /// After a source was read and before it is sent, or before an output
    /// already received is committed into place: the current claim, or the
    /// same claim after its lease ran out with no newer claim. A slow read or
    /// a long upload can outlive the lease.
    Commit,
}

/// Prove what a cap was minted for (a live local claim, or a hub job still
/// running), and that the cap names that job's source and one of its outputs.
async fn prove_capability(
    state: &AppState,
    p: &MediaCapPayload,
    claim: Option<String>,
) -> Result<Bound, ApiError> {
    let Some(digest) = p.claim_digest else {
        return prove_hub_capability(state, p, claim).await;
    };
    let presented = Presented::Capability {
        job: p.job_id,
        claim_digest: digest,
    };
    let claim = LiveClaim::prove(&state.pool, presented)
        .await?
        .ok_or_else(|| ApiError::forbidden("capability's job claim is no longer live"))?;
    names_its_job(claim.job(), p)?;
    Ok(Bound::Claim(claim))
}

#[cfg(feature = "serve")]
async fn prove_hub_capability(
    state: &AppState,
    p: &MediaCapPayload,
    claim: Option<String>,
) -> Result<Bound, ApiError> {
    let claim = claim
        .ok_or_else(|| ApiError::forbidden("a hub job's capability needs the worker's claim"))?;
    let record = sakka_db::baitai_jobs::prove_hub_record(&state.pool, p.job_id)
        .await?
        .ok_or_else(|| ApiError::forbidden("capability's hub job may no longer act"))?;
    names_its_job(&record, p)?;
    super::hub_jobs::require_claim(state, &record, &claim, ClaimMoment::Start).await?;
    Ok(Bound::Hub { record, claim })
}

#[cfg(not(feature = "serve"))]
async fn prove_hub_capability(
    _: &AppState,
    _: &MediaCapPayload,
    _: Option<String>,
) -> Result<Bound, ApiError> {
    Err(ApiError::forbidden(
        "capability's hub job may no longer act",
    ))
}

/// Refuse a cap that names another source, backend or output than its job.
fn names_its_job(job: &JobRow, p: &MediaCapPayload) -> Result<(), ApiError> {
    let path_allowed = match p.op {
        CapOp::Read => p.media_path == job.media_filename,
        CapOp::Write => job_outputs(job)?
            .iter()
            .any(|(_, path)| *path == p.media_path),
    };
    if !path_allowed
        || p.backend != job.backend
        || p.source_filename != job.media_filename
        || job.source_version.as_deref() != Some(p.source_version.as_str())
    {
        return Err(ApiError::forbidden("capability does not match its job"));
    }
    Ok(())
}

/// Check that what an act is for may still act, and that its source is
/// current.
///
/// This checks what ends a job: the creator's authority, the claim being the
/// current one (a lease reclaim hands out a new claim), and for a hub job the
/// hub's claim check. A local claim's lease freshness is not checked. A long
/// output upload can outlive the lease, and a job nobody else claimed in the
/// meantime is still valid, so its output must not turn into a refusal at the
/// end. For a hub job, `moment` says whether that case can arise: at
/// [`ClaimMoment::Commit`] a hub claim check that answers `stale` with reason
/// `lease_expired`, which means no newer claim, is accepted.
async fn recheck(
    state: &AppState,
    bound: &Bound,
    p: &MediaCapPayload,
    moment: ClaimMoment,
) -> Result<(), ApiError> {
    match (bound, moment) {
        (Bound::Claim(claim), _) => {
            if !claim.recheck().await? {
                return Err(ApiError::forbidden("job claim is no longer live"));
            }
        }
        #[cfg(feature = "serve")]
        (Bound::Hub { record, claim }, moment) => {
            let record = sakka_db::baitai_jobs::prove_hub_record(&state.pool, record.id)
                .await?
                .ok_or_else(|| ApiError::forbidden("capability's hub job may no longer act"))?;
            super::hub_jobs::require_claim(state, &record, claim, moment).await?;
        }
    }
    verify_source(state, p).await
}

pub(crate) async fn verify_source(state: &AppState, p: &MediaCapPayload) -> Result<(), ApiError> {
    let token = create_media_cap(state.share_secret.as_bytes(), p);
    let token_hash = super::auth::sha256_hex(&token);
    if sakka_db::media_cap_revocations::contains(&state.pool, &token_hash).await? {
        return Err(ApiError::forbidden("media capability was revoked"));
    }
    if sakka_db::media::versions::get(&state.pool, &p.source_filename)
        .await?
        .as_deref()
        != Some(p.source_version.as_str())
        || sakka_db::media::uploads::read_blocked(&state.pool, &p.source_filename).await?
    {
        return Err(ApiError::forbidden("media capability source has changed"));
    }
    let row = sakka_db::media::find(&state.pool, &p.source_filename)
        .await?
        .ok_or_else(|| ApiError::forbidden("media capability source is no longer indexed"))?;
    if row.backend != p.backend {
        return Err(ApiError::forbidden("media capability backend has changed"));
    }
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::forbidden("media capability backend is unavailable"))?;
    sakka_media::local_identity::validate(backend.as_ref(), &p.source_filename)
        .await
        .map_err(|_| ApiError::forbidden("media capability source has changed"))?;
    Ok(())
}

/// Read the source `p` names on behalf of `bound`.
pub(crate) async fn read_bound(
    state: &AppState,
    bound: &Bound,
    p: &MediaCapPayload,
) -> Result<Vec<u8>, ApiError> {
    if p.op != CapOp::Read || p.media_path != p.source_filename {
        return Err(ApiError::forbidden(
            "capability does not permit source reading",
        ));
    }
    recheck(state, bound, p, ClaimMoment::Start).await?;
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    let data = backend.get(&p.media_path).await?;
    recheck(state, bound, p, ClaimMoment::Commit).await?;
    Ok(data)
}

/// Store the output `capability` names on behalf of `bound`. What the output
/// is for is checked before the body is read, so a refused worker uploads
/// nothing, and again before the output is committed into place.
pub(crate) async fn store_output(
    state: Arc<AppState>,
    bound: Bound,
    capability: MediaCapPayload,
    request: Request,
) -> Result<(), ApiError> {
    if capability.op != CapOp::Write || !sakka_media::is_variant_path(&capability.media_path) {
        return Err(ApiError::forbidden(
            "capability does not permit variant writing",
        ));
    }
    recheck(&state, &bound, &capability, ClaimMoment::Start).await?;
    let permit = state
        .upload_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "media upload capacity is busy".into(),
            )
        })?;
    let body = axum::body::to_bytes(request.into_body(), MAX_CAP_BODY_BYTES)
        .await
        .map_err(|error| {
            if std::error::Error::source(&error)
                .is_some_and(|source| source.is::<http_body_util::LengthLimitError>())
            {
                ApiError(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "worker output is too large".into(),
                )
            } else {
                ApiError::bad_request("failed to read worker output")
            }
        })?;
    let destination = {
        let gate = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
        super::media::destination::lease_named(&state, &gate, &capability.backend).await?
    };
    tokio::spawn(async move {
        let _permit = permit;
        let _destination = destination;
        write_bound(&state, &bound, &capability, body).await
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "worker output task failed");
        ApiError::internal("worker output storage failed")
    })?
}

async fn write_bound(
    state: &AppState,
    bound: &Bound,
    p: &MediaCapPayload,
    body: Bytes,
) -> Result<(), ApiError> {
    recheck(state, bound, p, ClaimMoment::Commit).await?;
    let Some(mut upload) = sakka_db::media::uploads::acquire_for_version(
        &state.pool,
        &p.source_filename,
        &p.source_version,
        &p.backend,
    )
    .await?
    else {
        recheck(state, bound, p, ClaimMoment::Commit).await?;
        return Err(ApiError::conflict("file has an active operation"));
    };
    upload.storage_confirmed();
    // The last check before the output is committed into place (see
    // `recheck` for what it does and does not refuse).
    recheck(state, bound, p, ClaimMoment::Commit).await?;
    let backend = state
        .backend(&p.backend)
        .ok_or_else(|| ApiError::internal("media backend not found"))?;
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "media-cap-output-storage",
        &state.project_dir.to_string_lossy(),
    )
    .await;
    upload.storage_started();
    let result: anyhow::Result<()> = async {
        backend.delete(&p.media_path).await?;
        backend
            .upload(&p.media_path, &body, content_type_for_path(&p.media_path))
            .await?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::error!(%error, "worker output storage outcome is uncertain");
        // The original is not in doubt, and the worker needs it to try again.
        upload.record_versions().await?;
        upload.finish().await?;
        return Err(ApiError::internal("worker output storage failed"));
    }
    upload.storage_confirmed();
    upload.finish().await?;
    Ok(())
}

/// The capability media routes. No auth layer — the cap self-authenticates.
/// Returns `Router<Arc<AppState>>`; state is applied when merged into the main
/// router (mirrors the other baitai sub-routers).
pub fn media_cap_routes() -> Router<Arc<AppState>> {
    Router::new().route(
        "/media-cap/{cap}",
        get(get_cap)
            .put(put_cap)
            .layer(DefaultBodyLimit::max(MAX_CAP_BODY_BYTES)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use sakka_auth::media_cap::create_media_cap;
    use tempfile::TempDir;
    use tower::ServiceExt;

    mod canceled_job;
    mod output_lock;
    mod refused_output;

    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    async fn test_state(tmp: &std::path::Path) -> Arc<AppState> {
        std::fs::write(
            tmp.join("sakka.toml"),
            "title = 'Worker test'\nbase_url = ''\n",
        )
        .unwrap();
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool).await)
    }

    async fn bound_cap(
        state: &Arc<AppState>,
        backend: &str,
        path: &str,
        op: CapOp,
        expiry: u64,
    ) -> String {
        let source = if sakka_media::is_variant_path(path) {
            "blog/cat.png"
        } else {
            path
        };
        if sakka_db::media::find(&state.pool, source)
            .await
            .unwrap()
            .is_none()
        {
            if state.backend(backend).unwrap().get(source).await.is_err() {
                state
                    .backend(backend)
                    .unwrap()
                    .upload_new(source, b"original", "image/png")
                    .await
                    .unwrap();
            }
            sakka_db::media::upsert(
                &state.pool,
                &sakka_db::media::MediaRow {
                    filename: source.into(),
                    content_type: "image/png".into(),
                    size: 8,
                    sha256: "test-source".into(),
                    uploaded_at: 1,
                    uploaded_by: None,
                    backend: backend.into(),
                    is_private: false,
                    probe_json: None,
                },
            )
            .await
            .unwrap();
        }
        sakka_db::media::versions::ensure(&state.pool, source)
            .await
            .unwrap();
        let claim = claimed_job(state, source, backend).await;
        caps_for(state, &claim, path, op, expiry)
    }

    /// A cap for `op` on `path` on behalf of job `claim`'s current claim.
    fn caps_for(
        state: &Arc<AppState>,
        claim: &sakka_db::baitai_jobs::JobRow,
        path: &str,
        op: CapOp,
        expiry: u64,
    ) -> String {
        create_media_cap(
            state.share_secret.as_bytes(),
            &MediaCapPayload {
                job_id: claim.id,
                claim_digest: Some(claim_digest(claim.claim_token.as_deref().unwrap())),
                source_filename: claim.media_filename.clone(),
                source_version: claim.source_version.clone().unwrap(),
                backend: claim.backend.clone(),
                media_path: path.into(),
                op,
                expires_at: expiry,
            },
        )
    }

    /// The AVIF job for `source` an administrator's worker holds a live claim
    /// on, claimed by the first call.
    async fn claimed_job(
        state: &Arc<AppState>,
        source: &str,
        backend: &str,
    ) -> sakka_db::baitai_jobs::JobRow {
        let held: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM baitai_jobs WHERE media_filename = $1 AND status = 'processing'",
        )
        .bind(source)
        .fetch_optional(&state.pool)
        .await
        .unwrap();
        if let Some(id) = held {
            return sakka_db::baitai_jobs::get(&state.pool, id)
                .await
                .unwrap()
                .unwrap();
        }
        if let Some(space) = sakka_content::media_scope::scoped_prefix(source) {
            sqlx::query(
                "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $1, 'public')
                 ON CONFLICT DO NOTHING",
            )
            .bind(space)
            .execute(&state.pool)
            .await
            .unwrap();
        }
        let owner = sakka_db::users::create(
            &state.pool,
            "cap-worker",
            "synthetic-hash",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        let token = sakka_db::api_tokens::create(
            &state.pool,
            owner,
            "cap-worker",
            "cap-worker-hash",
            "baitai",
            None,
        )
        .await
        .unwrap();
        sakka_db::test_support::baitai_jobs::enqueue(
            &state.pool,
            source,
            None,
            backend,
            "avif",
            80,
            None,
        )
        .await
        .unwrap();
        sakka_db::baitai_jobs::claim_next(&state.pool, token, 600, &[])
            .await
            .unwrap()
            .expect("the job is claimable")
            .job()
            .clone()
    }

    #[tokio::test]
    async fn read_cap_serves_the_source() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        state
            .backend(&backend)
            .unwrap()
            .upload("blog/cat.png", b"PNGBYTES", "image/png")
            .await
            .unwrap();
        let cap = bound_cap(&state, &backend, "blog/cat.png", CapOp::Read, now() + 3600).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        assert_eq!(&bytes[..], b"PNGBYTES");
    }

    #[tokio::test]
    async fn write_cap_stores_the_variant() {
        use crate::api::media::destination::lease::DestinationLease;
        use sakka_db::test_support::HANG_LIMIT;

        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(
            &state,
            &backend,
            "blog/.variants/cat.png.avif",
            CapOp::Write,
            now() + 3600,
        )
        .await;
        let (started, resume) = crate::api::auth::credential_race_tests::install(
            "media-cap-output-storage",
            &tmp.path().to_string_lossy(),
        );
        let write = tokio::spawn(
            crate::api::router(state.clone()).oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::from(b"AVIFBYTES".to_vec()))
                    .unwrap(),
            ),
        );
        tokio::time::timeout(HANG_LIMIT, started)
            .await
            .expect("generated output must reach its storage write")
            .unwrap();
        assert!(matches!(
            DestinationLease::exclusive(tmp.path(), &backend).await,
            Err(error) if error.status() == StatusCode::CONFLICT
        ));
        resume.send(()).unwrap();
        let res = tokio::time::timeout(HANG_LIMIT, write)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert!(
            DestinationLease::exclusive(tmp.path(), &backend)
                .await
                .is_ok()
        );
        let stored = state
            .backend(&backend)
            .unwrap()
            .get("blog/.variants/cat.png.avif")
            .await
            .unwrap();
        assert_eq!(&stored[..], b"AVIFBYTES");
    }

    #[tokio::test]
    async fn write_cap_refuses_a_backend_definition_changed_since_startup() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = 'Test'\nbase_url = 'http://localhost'\n[media.backends.local]\n\
             type = 'local'\npublic_url = 'https://storage.example'\n",
        )
        .unwrap();
        let path = "blog/.variants/cat.png.avif";
        let cap = bound_cap(&state, "local", path, CapOp::Write, now() + 3600).await;
        let res = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::from("AVIFBYTES"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        assert!(state.backend("local").unwrap().get(path).await.is_err());
    }

    #[tokio::test]
    async fn read_cap_cannot_write() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "x.avif", CapOp::Read, now() + 3600).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::from(vec![1, 2, 3]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "a read cap must not write"
        );
    }

    #[tokio::test]
    async fn write_cap_cannot_read() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "x.png", CapOp::Write, now() + 3600).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "a write cap must not read"
        );
    }

    #[tokio::test]
    async fn expired_cap_is_forbidden() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "blog/cat.png", CapOp::Read, now() - 10).await;
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{cap}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "expired cap must be rejected"
        );
    }

    #[tokio::test]
    async fn tampered_cap_is_forbidden() {
        let tmp = TempDir::new().unwrap();
        let state = test_state(tmp.path()).await;
        let backend = state.default_backend.clone();
        let cap = bound_cap(&state, &backend, "blog/cat.png", CapOp::Read, now() + 3600).await;
        let mut chars: Vec<char> = cap.chars().collect();
        let mid = chars.len() / 2;
        chars[mid] = if chars[mid] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        let res = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/media-cap/{tampered}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "tampered cap must be rejected"
        );
    }
}
