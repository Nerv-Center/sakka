//! The cap authority: Sakka derives a job's output paths and mints its
//! capability refs (a source read cap + a write cap per output). Local jobs
//! get theirs at claim, bound to that claim (`next_job`); a job sent to a
//! remote hub gets them at submit, bound to Sakka's record of the job, since
//! the hub claims it.
//!
//! This centralizes the variant-path scheme + cap minting on the Sakka side,
//! where it belongs once baitai is a separate process (baitai never holds
//! Sakka's signing secret).

use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode};
use baitai_types::{BlenderParams, JobKind, JobOutput, VideoParams};
use sakka_auth::media_cap::{CapOp, MediaCapPayload, create_media_cap};
use sakka_db::baitai_jobs::{Admission, Admit, JobAuthority, JobRoute, Revocation};
use sakka_media as media;

use crate::{
    api::{ApiError, auth::AuthUser},
    serve::AppState,
};

/// Cap TTL. A hub job's caps are minted at submit, so this must cover the
/// worst-case queue wait plus the lease window. A local job's caps also end
/// when its claim does. Tunable.
pub const SUBMIT_CAP_TTL_SECS: i64 = 6 * 3600;

/// Server-derived storage path for a job's variant of `fmt`. `frame` is used
/// only for blender. `None` for a `(kind, fmt)` pair outside the allow-list.
pub(crate) fn variant_path(
    kind: JobKind,
    media_filename: &str,
    fmt: &str,
    frame: i64,
) -> Option<String> {
    match (kind, fmt) {
        (JobKind::Avif, "avif") => Some(media::convert::image_variant_paths(media_filename).avif),
        (JobKind::Jxl, "jxl") => Some(media::convert::image_variant_paths(media_filename).jxl),
        (JobKind::Video, "mp4") | (JobKind::Video, "av1") => Some(
            media::convert::video::video_variant_path(media_filename, fmt),
        ),
        (JobKind::Blender, "png") | (JobKind::Blender, "jpeg") => Some(
            media::convert::blender::blender_variant_path(media_filename, frame, fmt),
        ),
        _ => None,
    }
}

/// The `(format, variant_path)` outputs a job produces. `params_json` carries
/// `VideoParams` (av1 → dual mp4+av1) / `BlenderParams` (format + frame); image
/// kinds ignore it.
pub(crate) fn derive_outputs(
    kind: JobKind,
    media_filename: &str,
    params_json: Option<&str>,
) -> Vec<(String, String)> {
    // Manual jobs add server-authored metadata to the legacy flat parameter
    // object. Workers can keep reading VideoParams/BlenderParams unchanged.
    let value = params_json.and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
    let variant_id = if let Some(raw) = value
        .as_ref()
        .and_then(|p| p.get(baitai_types::encoding::ENCODING_METADATA_KEY))
    {
        let Ok(metadata) =
            serde_json::from_value::<baitai_types::encoding::EncodingMetadata>(raw.clone())
        else {
            return Vec::new();
        };
        if metadata.validate().is_err() {
            return Vec::new();
        }
        Some(metadata.variant_id)
    } else {
        None
    };
    let (fmt_slots, frame): (Vec<String>, i64) = match kind {
        JobKind::Video => {
            let av1 = params_json
                .and_then(|s| serde_json::from_str::<VideoParams>(s).ok())
                .is_some_and(|p| p.av1);
            let slots = if av1 {
                vec!["mp4".into(), "av1".into()]
            } else {
                vec!["mp4".into()]
            };
            (slots, 1)
        }
        JobKind::Blender => {
            let p = params_json.and_then(|s| serde_json::from_str::<BlenderParams>(s).ok());
            let fmt = p
                .as_ref()
                .map(|p| p.format.clone())
                .unwrap_or_else(|| "png".into());
            let frame = p.map(|p| p.frame).unwrap_or(1);
            (vec![fmt], frame)
        }
        _ => (vec![kind.as_str().to_string()], 1),
    };
    fmt_slots
        .into_iter()
        .filter_map(|fmt| {
            variant_path(kind, media_filename, &fmt, frame).map(|path| {
                let path = match (&variant_id, path.rsplit_once('.')) {
                    (Some(id), Some((stem, extension))) => {
                        format!("{stem}.encode-{id}.{extension}")
                    }
                    _ => path,
                };
                (fmt, path)
            })
        })
        .collect()
}

/// The job and source a set of caps is minted for.
pub(crate) struct CapSource<'a> {
    pub job_id: i64,
    /// SHA-256 of the claim token; `None` for a job a remote hub claims,
    /// whose `job_id` is Sakka's record of it.
    pub claim_digest: Option<[u8; 32]>,
    pub backend: &'a str,
    pub media_filename: &'a str,
    pub source_version: &'a str,
}

impl CapSource<'_> {
    /// The payload of a cap for `op` on `media_path`, expiring at `expires_at`.
    pub(crate) fn payload(&self, media_path: &str, op: CapOp, expires_at: u64) -> MediaCapPayload {
        MediaCapPayload {
            job_id: self.job_id,
            claim_digest: self.claim_digest,
            source_filename: self.media_filename.to_string(),
            source_version: self.source_version.to_string(),
            backend: self.backend.to_string(),
            media_path: media_path.to_string(),
            op,
            expires_at,
        }
    }
}

/// Mint a source read cap + a write cap per output, valid for `ttl_secs`.
/// Returns `(download_url, outputs)` as `/media-cap/{cap}` refs.
/// `base` prefixes every cap URL: `""` for the in-tree byte plane (relative
/// `/media-cap/{cap}`, resolved against the worker's own base) or an absolute
/// origin like `https://sakka.example/api` when a remote worker must reach
/// Sakka's media-cap endpoint across hosts.
pub(crate) fn mint_job_refs(
    secret: &[u8],
    base: &str,
    source: &CapSource<'_>,
    kind: JobKind,
    params_json: Option<&str>,
    ttl_secs: i64,
) -> (String, Vec<JobOutput>) {
    let expiry = (sakka_content::dates::now_seconds() + ttl_secs).max(0) as u64;
    let read_cap = create_media_cap(
        secret,
        &source.payload(source.media_filename, CapOp::Read, expiry),
    );
    let download_url = format!("{base}/media-cap/{read_cap}");
    let outputs = derive_outputs(kind, source.media_filename, params_json)
        .into_iter()
        .map(|(format, path)| {
            let write_cap = create_media_cap(secret, &source.payload(&path, CapOp::Write, expiry));
            JobOutput {
                format,
                url: format!("{base}/media-cap/{write_cap}"),
            }
        })
        .collect();
    (download_url, outputs)
}

impl<'a> CapSource<'a> {
    /// Caps for the job a remote hub runs for `record`: bound to the record,
    /// since no local claim stands for the job.
    pub(crate) fn for_hub_record(
        record: &'a sakka_db::baitai_jobs::JobRow,
    ) -> anyhow::Result<Self> {
        let source_version = record.source_version.as_deref().ok_or_else(|| {
            anyhow::anyhow!("hub job record {} has no source revision", record.id)
        })?;
        Ok(Self {
            job_id: record.id,
            claim_digest: None,
            backend: &record.backend,
            media_filename: &record.media_filename,
            source_version,
        })
    }
}

/// What a caller asks [`submit`] to queue, and under whose authority.
pub(crate) struct JobRequest<'a> {
    pub authority: JobAuthority,
    /// Hash of the presented credential; `None` only for `System`.
    pub presented: Option<&'a str>,
    pub kind: JobKind,
    pub quality: i64,
    pub params_json: Option<&'a str>,
    /// Requeue this failed job instead of queueing a new one.
    pub retry_of: Option<i64>,
}

/// Admit the job and, when a remote hub is configured, send it to the hub with
/// submit-time caps. The single enqueue path for every caller (upload, manual
/// encode, render, retry, control-plane submit). The job store rechecks the
/// presented credential, the creator's reach to the source and its in-flight
/// limit in the write that queues it, for hub jobs too: Sakka's record of a
/// hub job is written before the hub sees it, gets the hub's id once the hub
/// accepts, and is marked failed in the same request when the hub does not.
///
/// The backend is derived from `media_row` (its authoritative storage backend),
/// never a caller-supplied string: minting a cap for any `(backend, path)`
/// other than the row's real one would let a submitter read or overwrite a
/// same-named object on a different backend.
pub(crate) async fn submit(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    request: JobRequest<'_>,
) -> anyhow::Result<Admit> {
    let expected_version =
        prepare_source(state, media_row, request.kind, request.params_json).await?;
    // Opt-in cutover: with a remote hub configured, the job runs there.
    // Unset (the default): the in-tree queue.
    #[cfg(feature = "serve")]
    let hub = state
        .baitai_hub_url
        .as_deref()
        .zip(state.baitai_submit_key.as_deref());
    #[cfg(not(feature = "serve"))]
    let hub: Option<(&str, &str)> = None;
    let route = match hub {
        Some(_) => JobRoute::Hub,
        None => JobRoute::Local,
    };
    let outcome = sakka_db::baitai_jobs::admit(
        &state.pool,
        Admission {
            authority: request.authority,
            presented: request.presented,
            media_filename: &media_row.filename,
            backend: &media_row.backend,
            kind: request.kind.as_str(),
            quality: request.quality,
            params_json: request.params_json,
            expected_version: expected_version.as_deref(),
            retry_of: request.retry_of,
            route,
        },
    )
    .await?;
    #[cfg(feature = "serve")]
    if let (Admit::Admitted(id), Some((hub_url, submit_key))) = (outcome, hub)
        && let Err(error) = dispatch_to_hub(state, &request, id, hub_url, submit_key).await
    {
        sakka_db::baitai_jobs::end_hub_record(
            &state.pool,
            id,
            sakka_db::baitai_jobs::HubEnd::Failed,
            Some("the hub did not accept the job"),
        )
        .await?;
        return Err(error);
    }
    Ok(outcome)
}

/// Send admitted hub record `id` to the hub: a new hub job, or for a retry
/// the hub job the record already names. Caps are ABSOLUTE, so the hub's
/// worker reaches Sakka's media-cap endpoint across hosts.
#[cfg(feature = "serve")]
async fn dispatch_to_hub(
    state: &Arc<AppState>,
    request: &JobRequest<'_>,
    id: i64,
    hub_url: &str,
    submit_key: &str,
) -> anyhow::Result<()> {
    let record = sakka_db::baitai_jobs::get(&state.pool, id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("admitted hub job record {id} is gone"))?;
    let base = format!("{}/api", state.public_base_url.trim_end_matches('/'));
    let (download_url, outputs) = mint_job_refs(
        state.share_secret.as_bytes(),
        &base,
        &CapSource::for_hub_record(&record)?,
        request.kind,
        request.params_json,
        SUBMIT_CAP_TTL_SECS,
    );
    if request.retry_of.is_some() {
        let admin_key = state
            .baitai_admin_key
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("retrying a hub job needs the hub admin key"))?;
        let hub_id = super::hub_jobs::hub_job_id(&record)
            .map_err(|_| anyhow::anyhow!("hub job record {id} has no hub job id"))?;
        let retried = super::baitai_client::retry_with_refs(
            hub_url,
            admin_key,
            hub_id,
            baitai_types::RetryJobRefs {
                download_url,
                outputs,
            },
        )
        .await?;
        anyhow::ensure!(retried, "the hub refused to retry job {hub_id}");
        return Ok(());
    }
    let spec = baitai_types::HubSubmit {
        kind: request.kind,
        media_filename: record.media_filename.clone(),
        space: media::scoped_prefix(&record.media_filename).map(str::to_string),
        backend: record.backend.clone(),
        quality: request.quality,
        params: request
            .params_json
            .and_then(|s| serde_json::from_str(s).ok()),
        download_url,
        outputs,
    };
    let hub_id = super::baitai_client::submit(hub_url, submit_key, spec).await?;
    anyhow::ensure!(
        sakka_db::baitai_jobs::set_hub_job_id(&state.pool, id, hub_id).await?,
        "hub job record {id} ended before the hub accepted it"
    );
    Ok(())
}

/// Queue a job as `System` and return its id. Tests that exercise the cap
/// mint and the worker plane, not admission, queue through this.
#[cfg(test)]
pub(crate) async fn submit_system(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    kind: JobKind,
    quality: i64,
    params_json: Option<&str>,
) -> anyhow::Result<i64> {
    let request = JobRequest {
        authority: JobAuthority::System,
        presented: None,
        kind,
        quality,
        params_json,
        retry_of: None,
    };
    match submit(state, media_row, request).await? {
        Admit::Admitted(id) => Ok(id),
        refused => anyhow::bail!("system job refused: {refused:?}"),
    }
}

/// The authority an administrator request queues work under: its own account
/// with the credential it presented, or `System` for the global API token.
pub(crate) fn admin_authority(
    state: &AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
) -> Result<(JobAuthority, Option<String>), ApiError> {
    if auth_user.id == 0 {
        return Ok((JobAuthority::System, None));
    }
    let presented = super::presented_credential_hash(headers, state.is_https)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?;
    Ok((JobAuthority::Admin(auth_user.id), Some(presented)))
}

/// The answer an administrator route gives when admission refuses its job.
/// `hidden` is the not-found message for the route.
pub(crate) fn admin_refusal(outcome: Admit, hidden: &str) -> ApiError {
    match outcome {
        Admit::Revoked(Revocation::Credential) => {
            ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into())
        }
        Admit::Revoked(Revocation::Authority) => {
            ApiError::forbidden("Administrator permission required")
        }
        Admit::Hidden => ApiError::not_found(hidden),
        Admit::OverQuota => ApiError::too_many_requests(),
        Admit::Admitted(_) => ApiError::internal("admitted job reported as refused"),
    }
}

async fn prepare_source(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    kind: JobKind,
    params_json: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let media_filename = media_row.filename.as_str();

    // Refuse paths that could escape the backend even if a caller forgot to
    // validate, before minting signed caps.
    if crate::api::baitai_handler::is_unsafe_media_filename(media_filename) {
        anyhow::bail!("invalid media filename");
    }

    if derive_outputs(kind, media_filename, params_json).is_empty() {
        anyhow::bail!("invalid encoding output specification");
    }
    current_source_version(state, media_row).await
}

/// The source's current revision, `None` when it has none yet, after
/// checking that the media row still is `media_row` and its storage outcome
/// is verified. Nothing is written: admission stamps an unversioned source
/// once the credential holds, and refuses the job when the revision moved.
pub(crate) async fn current_source_version(
    state: &AppState,
    media_row: &sakka_db::media::MediaRow,
) -> anyhow::Result<Option<String>> {
    let media_filename = media_row.filename.as_str();
    let source_version = sakka_db::media::versions::get(&state.pool, media_filename).await?;
    let current = sakka_db::media::find(&state.pool, media_filename)
        .await?
        .ok_or_else(|| anyhow::anyhow!("media is no longer indexed"))?;
    anyhow::ensure!(
        current.backend == media_row.backend
            && current.sha256 == media_row.sha256
            && current.uploaded_by == media_row.uploaded_by
            && current.uploaded_at == media_row.uploaded_at
            && current.is_private == media_row.is_private,
        "media changed before job submission"
    );
    anyhow::ensure!(
        !sakka_db::media::uploads::read_blocked(&state.pool, media_filename).await?,
        "media storage outcome is not verified"
    );
    anyhow::ensure!(
        sakka_db::media::versions::get(&state.pool, media_filename).await? == source_version,
        "media changed before job submission"
    );

    Ok(source_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_outputs_per_kind() {
        // avif → one output (format avif) under a .variants/ path.
        let o = derive_outputs(JobKind::Avif, "blog/cat.png", None);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].0, "avif");
        assert!(
            o[0].1.contains("/.variants/") && o[0].1.ends_with(".avif"),
            "got {}",
            o[0].1
        );

        // video av1=false → [mp4]
        let vp = serde_json::to_string(&VideoParams {
            normalize: true,
            optimize: true,
            crf: 23,
            av1: false,
            max_height: 0,
        })
        .unwrap();
        let o = derive_outputs(JobKind::Video, "m/clip.mkv", Some(&vp));
        assert_eq!(o.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["mp4"]);

        // video av1=true → [mp4, av1]
        let vp = serde_json::to_string(&VideoParams {
            normalize: true,
            optimize: true,
            crf: 28,
            av1: true,
            max_height: 0,
        })
        .unwrap();
        let o = derive_outputs(JobKind::Video, "m/clip.mkv", Some(&vp));
        assert_eq!(
            o.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(),
            ["mp4", "av1"]
        );

        // blender → [png] with the frame encoded in the path.
        let bp = r#"{"frame":3,"format":"png","engine":null}"#;
        let o = derive_outputs(JobKind::Blender, "r/scene.blend", Some(bp));
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].0, "png");
        assert!(
            o[0].1.contains("f0003"),
            "blender path must encode the frame, got {}",
            o[0].1
        );
    }

    #[test]
    fn mint_job_refs_applies_the_base_prefix() {
        let secret = b"test-secret-bytes-for-mint-refs!";
        let media = sakka_db::media::MediaRow {
            filename: "blog/cat.png".into(),
            content_type: "image/png".into(),
            size: 0,
            sha256: String::new(),
            uploaded_at: 0,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        };
        // In-tree: empty base → relative caps.
        let (dl, outs) = mint_job_refs(
            secret,
            "",
            &CapSource {
                job_id: 7,
                claim_digest: None,
                backend: &media.backend,
                media_filename: &media.filename,
                source_version: "source-version",
            },
            JobKind::Avif,
            None,
            3600,
        );
        assert!(
            dl.starts_with("/media-cap/"),
            "relative download cap, got {dl}"
        );
        assert!(outs[0].url.starts_with("/media-cap/"));
        // Hub: absolute origin → absolute caps the cross-host worker can reach.
        let (dl, outs) = mint_job_refs(
            secret,
            "https://sakka.example/api",
            &CapSource {
                job_id: 7,
                claim_digest: None,
                backend: &media.backend,
                media_filename: &media.filename,
                source_version: "source-version",
            },
            JobKind::Avif,
            None,
            3600,
        );
        assert!(
            dl.starts_with("https://sakka.example/api/media-cap/"),
            "absolute download cap, got {dl}"
        );
        assert!(
            outs[0]
                .url
                .starts_with("https://sakka.example/api/media-cap/")
        );
    }
}

#[cfg(all(test, feature = "serve"))]
mod hub_cutover_tests {
    use super::*;
    use std::sync::Arc;

    /// With a hub configured, `submit()` routes the job to the HUB (over HTTP)
    /// with ABSOLUTE caps — not into Sakka's in-tree queue.
    #[tokio::test(flavor = "multi_thread")]
    async fn submit_routes_to_the_hub_when_configured() {
        // Spawn a real hub on an ephemeral port with a submit key.
        let hub_pool = baitai_hub::db::init_in_memory().await.unwrap();
        let hub_state = baitai_hub::HubState::new(hub_pool.clone());
        let raw = "sub-key";
        baitai_hub::db::keys::create(
            &hub_pool,
            &baitai_hub::auth::sha256_hex(raw),
            "submit",
            "sakka",
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, baitai_hub::router(hub_state))
                .await
                .unwrap();
        });

        // A Sakka AppState configured to use the hub.
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let mut st = crate::serve::test_app_state(tmp.path(), pool.clone()).await;
        st.baitai_hub_url = Some(format!("http://{addr}"));
        st.baitai_submit_key = Some(raw.to_string());
        st.public_base_url = "https://sakka.example".to_string();
        let state = Arc::new(st);

        let media_row = sakka_db::media::MediaRow {
            filename: "blog/cat.png".into(),
            content_type: "image/png".into(),
            size: 3,
            sha256: "abc".into(),
            uploaded_at: 1_000_000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        };
        sakka_db::media::upsert(&state.pool, &media_row)
            .await
            .unwrap();
        let Admit::Admitted(record_id) = submit(
            &state,
            &media_row,
            JobRequest {
                authority: JobAuthority::System,
                presented: None,
                kind: JobKind::Avif,
                quality: 80,
                params_json: None,
                retry_of: None,
            },
        )
        .await
        .unwrap() else {
            panic!("hub submit was refused");
        };

        // Sakka keeps a record the local queue never claims, naming the hub
        // job...
        let record = sakka_db::baitai_jobs::get(&pool, record_id)
            .await
            .unwrap()
            .unwrap();
        assert!(record.hub_routed);
        let hub_job_id: i64 = record
            .hub_job_id
            .as_deref()
            .expect("the record names the hub job")
            .parse()
            .unwrap();
        // ...and the job landed in the HUB's DB with absolute caps.
        let row = baitai_hub::db::jobs::get(&hub_pool, hub_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.media_filename, "blog/cat.png");
        assert!(
            row.download_url
                .as_deref()
                .unwrap()
                .starts_with("https://sakka.example/api/media-cap/"),
            "absolute cap expected, got {:?}",
            row.download_url
        );
    }
}

#[cfg(test)]
mod encoding_output_tests {
    use super::*;
    #[test]
    fn manual_encoding_variants_are_distinct_and_legacy_paths_are_stable() {
        let params = |id: &str| {
            serde_json::json!({
            "normalize":true,"optimize":true,"crf":23,"av1":false,"max_height":720,
            "_encoding":{"version":1,"variant_id":id,"source_sha256":"a".repeat(64),"preset":null}
        }).to_string()
        };
        let first = derive_outputs(
            JobKind::Video,
            "blog/movie.mp4",
            Some(&params(&"1".repeat(32))),
        );
        let second = derive_outputs(
            JobKind::Video,
            "blog/movie.mp4",
            Some(&params(&"2".repeat(32))),
        );
        let legacy = derive_outputs(JobKind::Video, "blog/movie.mp4", None);
        assert_ne!(first, second, "one-off encodes need distinct output paths");
        assert_ne!(first, legacy);
        assert_eq!(legacy[0].1, "blog/.variants/movie.mp4.mp4");
        assert!(sakka_media::is_variant_path(&first[0].1));
        assert!(
            derive_outputs(
                JobKind::Video,
                "blog/movie.mp4",
                Some(&params("../../escape"))
            )
            .is_empty()
        );
    }
}
