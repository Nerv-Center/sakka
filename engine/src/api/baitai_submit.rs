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

use baitai_types::{BlenderParams, JobKind, JobOutput, VideoParams};
use sakka_auth::media_cap::{create_media_cap, CapOp};
use sakka_media as media;

use crate::serve::AppState;

/// Submit-time cap TTL. Must cover worst-case queue wait + the lease window so a
/// job that waits before being claimed still has a valid cap. Tunable.
pub const SUBMIT_CAP_TTL_SECS: i64 = 6 * 3600;

/// Server-derived storage path for a job's variant of `fmt`. `frame` is used
/// only for blender. `None` for a `(kind, fmt)` pair outside the allow-list.
pub(crate) fn variant_path(kind: JobKind, media_filename: &str, fmt: &str, frame: i64) -> Option<String> {
    match (kind, fmt) {
        (JobKind::Avif, "avif") => Some(media::convert::image_variant_paths(media_filename).avif),
        (JobKind::Jxl, "jxl") => Some(media::convert::image_variant_paths(media_filename).jxl),
        (JobKind::Video, "mp4") | (JobKind::Video, "av1") => {
            Some(media::convert::video::video_variant_path(media_filename, fmt))
        }
        (JobKind::Blender, "png") | (JobKind::Blender, "jpeg") => {
            Some(media::convert::blender::blender_variant_path(media_filename, frame, fmt))
        }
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
    let (fmt_slots, frame): (Vec<String>, i64) = match kind {
        JobKind::Video => {
            let av1 = params_json
                .and_then(|s| serde_json::from_str::<VideoParams>(s).ok())
                .is_some_and(|p| p.av1);
            let slots = if av1 { vec!["mp4".into(), "av1".into()] } else { vec!["mp4".into()] };
            (slots, 1)
        }
        JobKind::Blender => {
            let p = params_json.and_then(|s| serde_json::from_str::<BlenderParams>(s).ok());
            let fmt = p.as_ref().map(|p| p.format.clone()).unwrap_or_else(|| "png".into());
            let frame = p.map(|p| p.frame).unwrap_or(1);
            (vec![fmt], frame)
        }
        _ => (vec![kind.as_str().to_string()], 1),
    };
    fmt_slots
        .into_iter()
        .filter_map(|fmt| variant_path(kind, media_filename, &fmt, frame).map(|p| (fmt, p)))
        .collect()
}

/// Mint a source read cap + a write cap per output, valid for `ttl_secs`.
/// Returns `(download_url, outputs)` as `/media-cap/{cap}` refs.
pub(crate) fn mint_job_refs(
    secret: &[u8],
    backend: &str,
    media_filename: &str,
    kind: JobKind,
    params_json: Option<&str>,
    ttl_secs: i64,
) -> (String, Vec<JobOutput>) {
    let expiry = (chrono::Utc::now().timestamp() + ttl_secs).max(0) as u64;
    let read_cap = create_media_cap(secret, backend, media_filename, CapOp::Read, expiry);
    let download_url = format!("/media-cap/{read_cap}");
    let outputs = derive_outputs(kind, media_filename, params_json)
        .into_iter()
        .map(|(format, path)| {
            let write_cap = create_media_cap(secret, backend, &path, CapOp::Write, expiry);
            JobOutput { format, url: format!("/media-cap/{write_cap}") }
        })
        .collect();
    (download_url, outputs)
}

/// Mint submit-time caps and enqueue the job carrying them. The single enqueue
/// path for every caller (upload, admin render, control-plane submit). Returns
/// the new job id.
#[allow(clippy::too_many_arguments)]
pub async fn submit(
    state: &Arc<AppState>,
    media_filename: &str,
    space: Option<&str>,
    backend: &str,
    kind: JobKind,
    quality: i64,
    params_json: Option<&str>,
    created_by: Option<i64>,
) -> anyhow::Result<i64> {
    let (download_url, outputs) = mint_job_refs(
        state.share_secret.as_bytes(),
        backend,
        media_filename,
        kind,
        params_json,
        SUBMIT_CAP_TTL_SECS,
    );
    let outputs_json = serde_json::to_string(&outputs).ok();
    sakka_db::baitai_jobs::enqueue_with_refs(
        &state.pool,
        media_filename,
        space,
        backend,
        kind.as_str(),
        quality,
        params_json,
        created_by,
        Some(&download_url),
        outputs_json.as_deref(),
    )
    .await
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
        assert!(o[0].1.contains("/.variants/") && o[0].1.ends_with(".avif"), "got {}", o[0].1);

        // video av1=false → [mp4]
        let vp = serde_json::to_string(&VideoParams {
            normalize: true, optimize: true, crf: 23, av1: false, max_height: 0,
        }).unwrap();
        let o = derive_outputs(JobKind::Video, "m/clip.mkv", Some(&vp));
        assert_eq!(o.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["mp4"]);

        // video av1=true → [mp4, av1]
        let vp = serde_json::to_string(&VideoParams {
            normalize: true, optimize: true, crf: 28, av1: true, max_height: 0,
        }).unwrap();
        let o = derive_outputs(JobKind::Video, "m/clip.mkv", Some(&vp));
        assert_eq!(o.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["mp4", "av1"]);

        // blender → [png] with the frame encoded in the path.
        let bp = r#"{"frame":3,"format":"png","engine":null}"#;
        let o = derive_outputs(JobKind::Blender, "r/scene.blend", Some(bp));
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].0, "png");
        assert!(o[0].1.contains("f0003"), "blender path must encode the frame, got {}", o[0].1);
    }
}
