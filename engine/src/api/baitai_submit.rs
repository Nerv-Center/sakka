//! The cap authority: Sakka derives a job's output paths and mints its
//! capability refs (a source read cap + a write cap per output) at SUBMIT time,
//! then enqueues the job carrying those refs. `next_job` relays them instead of
//! minting at claim.
//!
//! This centralizes the variant-path scheme + cap minting on the Sakka side —
//! where it belongs once baitai is a separate process (baitai never holds
//! Sakka's signing secret). In 3a it runs in-tree; in 3b it lifts into the
//! Sakka→baitai client unchanged.

use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode};
use baitai_types::{BlenderParams, JobKind, JobOutput, VideoParams};
use sakka_auth::media_cap::{CapOp, create_media_cap};
use sakka_media as media;

use crate::{
    api::{ApiError, auth::AuthUser},
    serve::AppState,
};

/// Submit-time cap TTL. Must cover worst-case queue wait + the lease window so a
/// job that waits before being claimed still has a valid cap. Tunable.
pub const SUBMIT_CAP_TTL_SECS: i64 = 6 * 3600;

enum SubmitWriter<'a> {
    Admin(&'a mut sakka_db::settings::admin_write::AdminWrite),
    Key(&'a mut sakka_db::baitai_api_keys::SubmitWrite),
}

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

/// Mint a source read cap + a write cap per output, valid for `ttl_secs`.
/// Returns `(download_url, outputs)` as `/media-cap/{cap}` refs.
/// `base` prefixes every cap URL: `""` for the in-tree byte plane (relative
/// `/media-cap/{cap}`, resolved against the worker's own base) or an absolute
/// origin like `https://sakka.example/api` when a remote worker must reach
/// Sakka's media-cap endpoint across hosts.
pub(crate) fn mint_job_refs(
    secret: &[u8],
    base: &str,
    media: &sakka_db::media::MediaRow,
    source_version: &str,
    kind: JobKind,
    params_json: Option<&str>,
    ttl_secs: i64,
) -> (String, Vec<JobOutput>) {
    let backend = media.backend.as_str();
    let media_filename = media.filename.as_str();
    let expiry = (chrono::Utc::now().timestamp() + ttl_secs).max(0) as u64;
    let read_cap = create_media_cap(
        secret,
        backend,
        media_filename,
        CapOp::Read,
        expiry,
        media_filename,
        source_version,
    );
    let download_url = format!("{base}/media-cap/{read_cap}");
    let outputs = derive_outputs(kind, media_filename, params_json)
        .into_iter()
        .map(|(format, path)| {
            let write_cap = create_media_cap(
                secret,
                backend,
                &path,
                CapOp::Write,
                expiry,
                media_filename,
                source_version,
            );
            JobOutput {
                format,
                url: format!("{base}/media-cap/{write_cap}"),
            }
        })
        .collect();
    (download_url, outputs)
}

/// Mint submit-time caps and enqueue the job carrying them. The single enqueue
/// path for every caller (upload, admin render, control-plane submit). Returns
/// the new job id.
///
/// The backend is derived from `media_row` (its authoritative storage backend),
/// never a caller-supplied string: the cap byte plane has no per-file authz and
/// bypasses the `is_private` gate, so minting a cap for any `(backend, path)`
/// other than the row's real one would let a submit-key holder read or overwrite
/// a same-named object on a different backend. Taking the row here makes a
/// mismatched backend structurally impossible at the mint authority.
///
/// `created_by` attributes the job to a Sakka user (per-user upload quota);
/// `created_by_key` attributes it to a baitai submit key (per-key control-plane
/// ceiling). Only the relevant one is set per caller; the other is `None`.
#[allow(clippy::too_many_arguments)]
pub async fn submit(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    space: Option<&str>,
    kind: JobKind,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
    created_by_key: Option<i64>,
) -> anyhow::Result<i64> {
    let source_version = prepare_source(state, media_row, kind, params_json).await?;
    submit_prepared(
        state,
        media_row,
        space,
        kind,
        quality,
        params_json,
        created_by,
        created_by_key,
        &source_version,
        None,
    )
    .await
}

/// Submit a manual encoding job with current administrator authority held at
/// acceptance. The outer error denies a revoked actor; the inner error remains
/// one per-file queue failure for the batch response.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn submit_admin(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    space: Option<&str>,
    kind: JobKind,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
    auth_user: &AuthUser,
    headers: &HeaderMap,
) -> Result<anyhow::Result<i64>, ApiError> {
    let source_version = match prepare_source(state, media_row, kind, params_json).await {
        Ok(source_version) => source_version,
        Err(error) => return Ok(Err(error)),
    };
    let mut writer =
        super::settings_scoped::begin_current_admin_write(state, auth_user, headers, false).await?;
    let result = submit_prepared(
        state,
        media_row,
        space,
        kind,
        quality,
        params_json,
        created_by,
        None,
        &source_version,
        Some(SubmitWriter::Admin(&mut writer)),
    )
    .await;
    match result {
        Ok(id) => Ok(writer.commit().await.map(|()| id)),
        Err(error) => Ok(Err(error)),
    }
}

/// Submit a control-plane job only while the exact submit key remains active.
/// A revoked key is an outer 401; queue or hub errors retain their existing
/// inner per-request error behavior.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn submit_key(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    space: Option<&str>,
    kind: JobKind,
    quality: i64,
    params_json: Option<&str>,
    key_id: i64,
    key_hash: &str,
    max_pending: i64,
) -> Result<anyhow::Result<i64>, ApiError> {
    use sakka_db::baitai_api_keys::BeginSubmitWrite;

    let source_version = match prepare_source(state, media_row, kind, params_json).await {
        Ok(source_version) => source_version,
        Err(error) => return Ok(Err(error)),
    };
    let mut writer =
        match sakka_db::baitai_api_keys::begin_submit_write(&state.pool, key_id, key_hash).await? {
            BeginSubmitWrite::Granted(writer) => writer,
            BeginSubmitWrite::Revoked => {
                return Err(ApiError(
                    StatusCode::UNAUTHORIZED,
                    "invalid or missing baitai submit key".into(),
                ));
            }
        };
    if writer.count_pending().await? >= max_pending {
        return Err(ApiError::too_many_requests());
    }
    let result = submit_prepared(
        state,
        media_row,
        space,
        kind,
        quality,
        params_json,
        None,
        Some(key_id),
        &source_version,
        Some(SubmitWriter::Key(&mut writer)),
    )
    .await;
    match result {
        Ok(id) => Ok(writer.commit().await.map(|()| id)),
        Err(error) => Ok(Err(error)),
    }
}

async fn prepare_source(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    kind: JobKind,
    params_json: Option<&str>,
) -> anyhow::Result<String> {
    let media_filename = media_row.filename.as_str();

    // Both submit paths prepare here before minting signed caps. Refuse paths
    // that could escape the backend even if a caller forgot to validate.
    if crate::api::baitai_handler::is_unsafe_media_filename(media_filename) {
        anyhow::bail!("invalid media filename");
    }

    if derive_outputs(kind, media_filename, params_json).is_empty() {
        anyhow::bail!("invalid encoding output specification");
    }
    current_source_version(state, media_row).await
}

#[allow(clippy::too_many_arguments)]
async fn submit_prepared(
    state: &Arc<AppState>,
    media_row: &sakka_db::media::MediaRow,
    space: Option<&str>,
    kind: JobKind,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
    created_by_key: Option<i64>,
    source_version: &str,
    writer: Option<SubmitWriter<'_>>,
) -> anyhow::Result<i64> {
    let media_filename = media_row.filename.as_str();
    let backend = media_row.backend.as_str();

    // Opt-in cutover: when a remote hub is configured, mint ABSOLUTE caps (so the
    // worker can reach Sakka's media-cap endpoint across hosts) and submit the
    // job to the hub over HTTP. Unset (the default) → the in-tree path below,
    // unchanged.
    #[cfg(feature = "serve")]
    if let (Some(hub_url), Some(submit_key)) = (
        state.baitai_hub_url.as_deref(),
        state.baitai_submit_key.as_deref(),
    ) {
        let base = format!("{}/api", state.public_base_url.trim_end_matches('/'));
        let (download_url, outputs) = mint_job_refs(
            state.share_secret.as_bytes(),
            &base,
            media_row,
            source_version,
            kind,
            params_json,
            SUBMIT_CAP_TTL_SECS,
        );
        let spec = baitai_types::HubSubmit {
            kind,
            media_filename: media_filename.to_string(),
            space: space.map(|s| s.to_string()),
            backend: backend.to_string(),
            quality,
            params: params_json.and_then(|s| serde_json::from_str(s).ok()),
            download_url,
            outputs,
        };
        return crate::api::baitai_client::submit(hub_url, submit_key, spec).await;
    }

    let (download_url, outputs) = mint_job_refs(
        state.share_secret.as_bytes(),
        "",
        media_row,
        source_version,
        kind,
        params_json,
        SUBMIT_CAP_TTL_SECS,
    );
    let outputs_json = serde_json::to_string(&outputs).ok();
    match writer {
        Some(SubmitWriter::Admin(writer)) => {
            writer
                .enqueue_encoding_job(
                    media_filename,
                    space,
                    backend,
                    kind.as_str(),
                    quality,
                    params_json,
                    created_by,
                    created_by_key,
                    Some(&download_url),
                    outputs_json.as_deref(),
                )
                .await
        }
        Some(SubmitWriter::Key(writer)) => {
            writer
                .enqueue_job(
                    media_filename,
                    space,
                    backend,
                    kind.as_str(),
                    quality,
                    params_json,
                    Some(&download_url),
                    outputs_json.as_deref(),
                )
                .await
        }
        None => {
            sakka_db::baitai_jobs::enqueue_with_refs(
                &state.pool,
                media_filename,
                space,
                backend,
                kind.as_str(),
                quality,
                params_json,
                created_by,
                created_by_key,
                Some(&download_url),
                outputs_json.as_deref(),
            )
            .await
        }
    }
}

pub(crate) async fn current_source_version(
    state: &AppState,
    media_row: &sakka_db::media::MediaRow,
) -> anyhow::Result<String> {
    let media_filename = media_row.filename.as_str();
    let source_version = sakka_db::media::versions::ensure(&state.pool, media_filename).await?;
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
        sakka_db::media::versions::get(&state.pool, media_filename)
            .await?
            .as_deref()
            == Some(source_version.as_str()),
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
            &media,
            "source-version",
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
            &media,
            "source-version",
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
        let job_id = submit(
            &state,
            &media_row,
            Some("blog"),
            JobKind::Avif,
            80,
            None,
            None,
            None,
        )
        .await
        .unwrap();

        // The job landed in the HUB's DB with absolute caps...
        let row = baitai_hub::db::jobs::get(&hub_pool, job_id)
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
        // ...and NOT in Sakka's in-tree queue.
        let sakka_jobs = sakka_db::baitai_jobs::list_recent(&pool, 10).await.unwrap();
        assert!(
            sakka_jobs.is_empty(),
            "job must not be enqueued in Sakka's in-tree queue"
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
