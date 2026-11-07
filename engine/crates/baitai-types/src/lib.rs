//! Versioned control-plane DTOs for the baitai worker contract
//! (`/api/v1/baitai`). Shared by the engine (serializes) and the
//! `baitai` worker (deserializes). These are WIRE types — keep them
//! stable; within v1 make additive changes only.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod encoding;

/// Which heavy variant a job produces. `Avif`/`Jxl` are image variants;
/// `Video` triggers an ffmpeg transcode to a web-safe MP4 (optionally AV1);
/// `Blender` renders a single frame from a self-contained `.blend` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Avif,
    Jxl,
    Video,
    Blender,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Avif => "avif",
            JobKind::Jxl => "jxl",
            JobKind::Video => "video",
            JobKind::Blender => "blender",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "avif" => Some(JobKind::Avif),
            "jxl" => Some(JobKind::Jxl),
            "video" => Some(JobKind::Video),
            "blender" => Some(JobKind::Blender),
            _ => None,
        }
    }
}

/// Per-job video transcoding parameters. Snapshotted at enqueue time from the
/// instance settings so the worker has a stable spec even if settings change
/// mid-flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VideoParams {
    /// Re-encode even if already MP4/H.264 to normalise container/codec.
    pub normalize: bool,
    /// Apply size-optimising CRF encode (vs. copy-through).
    pub optimize: bool,
    /// CRF quality (lower = better; H.264 typical 18–28, AV1 typical 30–50).
    pub crf: u8,
    /// Encode with libsvtav1 instead of libx264 when true.
    pub av1: bool,
    /// Maximum output height in pixels; 0 = unlimited.
    pub max_height: u32,
}

/// Per-job Blender render parameters, snapshotted into params_json. Spike scope:
/// a single frame of a self-contained .blend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BlenderParams {
    pub frame: i64,
    pub format: String,
    #[serde(default)]
    pub engine: Option<String>,
}

/// A claimed job handed to the worker. `download_url` and `variants` are paths
/// relative to the Sakka API base (the worker joins them with `--sakka-url`),
/// which keeps a future signed-absolute-URL swap transparent to the worker.
///
/// `variants` lists the format slots the worker must produce and upload,
/// e.g. `["/v1/baitai/jobs/1/variant/mp4", "/v1/baitai/jobs/1/variant/av1"]`
/// for a dual-encode video job. The worker uploads each variant in order;
/// only after all succeed does it POST `/complete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Job {
    pub id: i64,
    /// Worker claim authority. Rotates on each lease claim in both the hub and
    /// Sakka's direct worker API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_token: Option<String>,
    pub media_filename: String,
    pub kind: JobKind,
    /// Encoder quality on a 1–100 scale (the engine clamps before enqueue).
    /// Used by AVIF; JXL ignores it in v1.
    pub quality: u8,
    /// Video transcoding parameters; `None` for image jobs. Additive — image
    /// jobs omit this field and deserialize cleanly via `#[serde(default)]`.
    #[serde(default)]
    pub video: Option<VideoParams>,
    /// Blender render parameters; `None` for non-Blender jobs. Additive —
    /// other job kinds omit this field and deserialize cleanly via `#[serde(default)]`.
    #[serde(default)]
    pub blender: Option<BlenderParams>,
    /// Capability URL to GET the source bytes from (the signed cap carries the
    /// server-side path + a read scope + expiry; no login required).
    pub download_url: String,
    /// Ordered outputs this job must produce. Video jobs with av1=true carry two
    /// entries (`mp4` + `av1`); all other jobs carry exactly one.
    pub outputs: Vec<JobOutput>,
}

/// One output slot of a job: the format to produce and the capability URL to
/// PUT it to. The format is explicit (the cap URL does not encode it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobOutput {
    /// Format slug: `"mp4"` | `"av1"` | `"avif"` | `"jxl"` | `"png"` | `"jpeg"`.
    pub format: String,
    /// Capability URL to PUT the produced variant to (the server-side path is
    /// baked into the signed cap, so the worker cannot redirect the write).
    pub url: String,
}

/// Response to `GET /v1/baitai/jobs/next`: a job, or `None` when idle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NextJobResponse {
    pub job: Option<Job>,
}

/// Worker → engine: incremental progress (0–100) for a claimed job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressRequest {
    pub percent: u8,
}

/// Worker → engine: the job failed.
///
/// `error` is a concise human-readable summary (no stack traces). The remaining
/// fields are optional diagnostics added in the same wire version; old senders
/// that omit them still deserialize correctly via `#[serde(default)]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FailRequest {
    /// Concise human summary of the failure (unchanged from v1 baseline).
    pub error: String,
    /// Pipeline stage that failed: `"probe"` | `"download"` | `"transcode"` |
    /// `"encode"` | `"upload"`. Callers that don't set this field default to `None`.
    #[serde(default)]
    pub stage: Option<String>,
    /// Exit code reported by the external tool (ffmpeg, etc.), if any.
    #[serde(default)]
    pub exit_code: Option<i64>,
    /// Full captured tool stderr (the server caps to 8 KB before persisting).
    /// Empty string or absent when no tool stderr was captured.
    #[serde(default)]
    pub log: Option<String>,
}

// ── Admin / UI contract (admin plane) ──────────────────────────────────────
// Read + push DTOs for `/api/admin/baitai/*`, shared so any client — Sakka's Vue
// admin today, a standalone baitai-ui (e.g. Leptos) tomorrow — consumes one
// source of truth. `BaitaiJobsResponse`/`BaitaiJobView` (and the types nested
// inside them) carry `JsonSchema` and validate against the generated TypeBox
// contract. `BaitaiEvent` stays serde-only: it has no `client.ts` `request()`
// caller to validate against (the queue page consumes it off a raw
// `EventSource`, not a fetch response run through the schema pipeline).

/// A live job-state change pushed to admins over SSE (`GET /api/admin/baitai/events`).
/// Just enough for the queue UI to patch a row's `progress` in place, or to
/// refetch the enriched list on a status transition / newly-seen job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaitaiEvent {
    pub job_id: i64,
    pub status: String,
    pub progress: i64,
}

/// Lifecycle status of a job as the admin queue sees it. `sakka_db::baitai_jobs`
/// is the sole writer of the `status` column, and every write site sets one of
/// these five literals (`enqueue` → `pending`; `claim_next` → `processing`;
/// `mark_done` → `done`; `mark_failed_detailed` → `pending` or `failed`;
/// `cancel` → `canceled`; `retry` → `pending`) — no code path ever writes an
/// arbitrary string, so the wire vocabulary is genuinely closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Pending,
    Processing,
    Done,
    Failed,
    Canceled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Pending => "pending",
            JobStatus::Processing => "processing",
            JobStatus::Done => "done",
            JobStatus::Failed => "failed",
            JobStatus::Canceled => "canceled",
        }
    }

    /// Parse a status string from `baitai_jobs.status`. Returns `None` for a
    /// value outside the five known lifecycle states.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "processing" => Some(Self::Processing),
            "done" => Some(Self::Done),
            "failed" => Some(Self::Failed),
            "canceled" => Some(Self::Canceled),
            _ => None,
        }
    }
}

/// One per-attempt failure record stored in `baitai_jobs.error_log` as a JSON
/// array. `sakka_db::baitai_jobs::mark_failed_detailed` is the sole writer;
/// `sakka_db::baitai_jobs::AttemptFailure` re-exports this type so storage code
/// and the admin wire contract share one definition.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AttemptFailure {
    pub attempt: i64,
    pub at: i64,
    /// "probe" | "download" | "transcode" | "encode" | "upload"
    pub stage: String,
    pub exit_code: Option<i64>,
    pub summary: String,
    /// Captured tool stderr tail (may be empty).
    pub log: String,
}

/// Parsed video source metadata surfaced on `BaitaiJobView.source_specs`. Mirrors
/// the shape `sakka_media::convert::video::VideoProbe` writes into
/// `media.probe_json` at upload time (both sides agree on the JSON shape, not a
/// shared Rust type) — this crate stays free of `sakka-media`'s media-codec
/// dependencies so the standalone worker and hub binaries stay lightweight.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct VideoSourceSpecs {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_secs: f64,
}

/// One job as the admin queue sees it (`GET /api/admin/baitai/jobs`). The enriched
/// row; deliberately omits internal columns (claimed_by, quality, raw params_json).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BaitaiJobView {
    pub id: i64,
    pub media_filename: String,
    pub space: Option<String>,
    pub backend: String,
    /// "avif" | "jxl" | "video" | "blender" in practice, but modeled as an open
    /// string: unlike `status`, a corrupted/unrecognised row is an anticipated
    /// case (see `next_job`'s own defense against it), not one construction
    /// site closes out.
    pub kind: String,
    pub status: JobStatus,
    pub progress: i64,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    /// Unix ts when last claimed (`None` = never claimed / cleared on retry).
    pub claimed_at: Option<i64>,
    /// Parsed params for any kind (video: crf/av1…; blender: frame/format/engine);
    /// the UI renders generically. `None` when absent/unparseable. Genuinely
    /// free-form: the shape is kind-dependent, so this stays JSON rather than a
    /// discriminated union the UI would just re-flatten for generic display.
    pub params: Option<serde_json::Value>,
    /// Server-derived variant path for this job's kind + params; `None` if unknown.
    pub output_path: Option<String>,
    /// Admin-only output links; public `.variants/` paths remain inaccessible.
    #[serde(default)]
    pub outputs: Vec<BaitaiJobOutputView>,
    /// Per-attempt failure array (parsed from the stored JSON); `None` if none.
    pub error_log: Option<Vec<AttemptFailure>>,
    /// Parsed media `probe_json` for video jobs (codec/res/fps/duration); `None` otherwise.
    pub source_specs: Option<VideoSourceSpecs>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BaitaiJobOutputView {
    pub format: String,
    pub path: String,
    pub url: String,
}

/// `GET /api/admin/baitai/jobs` response: recent jobs + an encoder-online flag.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BaitaiJobsResponse {
    pub jobs: Vec<BaitaiJobView>,
    pub encoder_online: bool,
}

// ── Control plane (clients submit jobs + read status) ────────────────────────

/// A job submitted via the control plane (`POST /v1/baitai/submit`). `params` is
/// kind-specific (VideoParams/BlenderParams) as raw JSON, validated server-side;
/// `None` for image kinds that take no params.
///
/// There is deliberately NO `backend` field: the mint authority derives the
/// backend from the media row alone, so a submit-key holder cannot steer a
/// capability onto a different backend. (The standalone hub's wire type is
/// `HubSubmit`, which DOES carry `backend` because the client there has already
/// minted the caps and the hub only relays them — the two paths are independent.)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSubmit {
    pub kind: JobKind,
    pub media_filename: String,
    pub space: Option<String>,
    pub params: Option<serde_json::Value>,
}

/// Response to a successful `POST /v1/baitai/submit`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitResponse {
    pub job_id: i64,
}

/// Job status from `GET /v1/baitai/status/{id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobStatusView {
    pub id: i64,
    pub kind: String,
    pub status: String,
    pub progress: i64,
    pub last_error: Option<String>,
}

/// A job submitted to the standalone hub (`POST {hub}/v1/jobs`). Unlike
/// `JobSubmit` (the in-tree control plane, which derives refs server-side), the
/// CLIENT has already minted the capability refs (`download_url` + `outputs`),
/// so the hub stores them verbatim — it never mints. Shared by Sakka (the
/// submitter) and the hub (the receiver).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubSubmit {
    pub kind: JobKind,
    pub media_filename: String,
    pub space: Option<String>,
    pub backend: String,
    pub quality: i64,
    pub params: Option<serde_json::Value>,
    pub download_url: String,
    pub outputs: Vec<JobOutput>,
}

/// One job as the hub's admin plane returns it (`GET {hub}/admin/jobs`). The
/// JOB-PLANE projection the hub owns — including the raw `params` and per-attempt
/// `error_log` it stores — but NOT byte-plane derivations like the variant
/// `output_path` (the proxying client owns the byte plane and layers those on
/// when mapping to `BaitaiJobView`). Shared by the hub (serializes) and Sakka's
/// admin proxy (deserializes), so the wire shape can't drift between them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubAdminJob {
    pub id: i64,
    pub media_filename: String,
    pub space: Option<String>,
    pub backend: String,
    pub kind: String,
    pub status: String,
    pub progress: i64,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub claimed_at: Option<i64>,
    pub params: Option<serde_json::Value>,
    pub error_log: Option<serde_json::Value>,
}

/// `GET {hub}/admin/jobs` response: recent jobs + the encoder-online flag.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubAdminJobsResponse {
    pub jobs: Vec<HubAdminJob>,
    pub encoder_online: bool,
}

#[cfg(test)]
mod control_dto_tests {
    use super::*;

    #[test]
    fn job_submit_round_trips_minimal() {
        let j = JobSubmit {
            kind: JobKind::Avif,
            media_filename: "blog/cat.png".into(),
            space: Some("blog".into()),
            params: None,
        };
        let s = serde_json::to_string(&j).unwrap();
        let back: JobSubmit = serde_json::from_str(&s).unwrap();
        assert_eq!(back.media_filename, "blog/cat.png");
        assert_eq!(back.kind, JobKind::Avif);
    }

    #[test]
    fn status_view_round_trips() {
        let v = JobStatusView {
            id: 7,
            kind: "video".into(),
            status: "processing".into(),
            progress: 42,
            last_error: None,
        };
        let s = serde_json::to_string(&v).unwrap();
        let back: JobStatusView = serde_json::from_str(&s).unwrap();
        assert_eq!(back.id, 7);
        assert_eq!(back.progress, 42);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_params_round_trip() {
        let p = VideoParams {
            normalize: true,
            optimize: true,
            crf: 23,
            av1: false,
            max_height: 0,
        };
        let j = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<VideoParams>(&j).unwrap(), p);
        // A video Job carries Some(params); an image Job carries None.
        let job = Job {
            id: 1,
            claim_token: None,
            media_filename: "c.mp4".into(),
            kind: JobKind::Video,
            quality: 0,
            video: Some(p),
            blender: None,
            download_url: "/media-cap/readcap".into(),
            outputs: vec![JobOutput {
                format: "mp4".into(),
                url: "/media-cap/writecap".into(),
            }],
        };
        assert_eq!(
            serde_json::from_value::<Job>(serde_json::to_value(&job).unwrap()).unwrap(),
            job
        );
    }

    #[test]
    fn job_kind_round_trips_through_json() {
        for k in [JobKind::Avif, JobKind::Jxl, JobKind::Video] {
            let json = serde_json::to_string(&k).unwrap();
            let back: JobKind = serde_json::from_str(&json).unwrap();
            assert_eq!(k, back);
            assert_eq!(JobKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(serde_json::to_string(&JobKind::Avif).unwrap(), "\"avif\"");
    }

    /// Old workers send only `{ "error": "..." }`. New fields must deserialize
    /// to `None` / default so the server never panics on partial payloads.
    #[test]
    fn fail_request_backward_compat_missing_optional_fields() {
        let old_payload = r#"{"error":"encoder produced no output"}"#;
        let req: FailRequest = serde_json::from_str(old_payload).unwrap();
        assert_eq!(req.error, "encoder produced no output");
        assert!(req.stage.is_none());
        assert!(req.exit_code.is_none());
        assert!(req.log.is_none());
    }

    /// New workers send all fields; they must round-trip cleanly.
    #[test]
    fn fail_request_full_round_trip() {
        let req = FailRequest {
            error: "ffmpeg transcode failed".into(),
            stage: Some("transcode".into()),
            exit_code: Some(1),
            log: Some("ffmpeg: invalid data found when processing input".into()),
        };
        let json = serde_json::to_string(&req).unwrap();
        let back: FailRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back, req);
        // Verify the JSON contains the expected keys.
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["stage"], "transcode");
        assert_eq!(v["exit_code"], 1i64);
    }

    #[test]
    fn job_serializes_with_expected_fields() {
        let job = Job {
            id: 7,
            claim_token: None,
            media_filename: "blog/photo.png".into(),
            kind: JobKind::Avif,
            quality: 80,
            video: None,
            blender: None,
            download_url: "/media-cap/readcap".into(),
            outputs: vec![JobOutput {
                format: "avif".into(),
                url: "/media-cap/writecap".into(),
            }],
        };
        let v: serde_json::Value = serde_json::to_value(&job).unwrap();
        assert_eq!(v["kind"], "avif");
        assert_eq!(v["media_filename"], "blog/photo.png");
        // outputs must serialize as an array of {format, url}
        assert!(v["outputs"].is_array(), "outputs must be a JSON array");
        assert_eq!(v["outputs"][0]["format"], "avif");
        assert_eq!(v["outputs"][0]["url"], "/media-cap/writecap");
        let back: Job = serde_json::from_value(v).unwrap();
        assert_eq!(back, job);
    }

    #[test]
    fn job_variants_round_trip_dual_video() {
        // A video job with av1=true must carry two variant URLs.
        let vp = VideoParams {
            normalize: true,
            optimize: true,
            crf: 28,
            av1: true,
            max_height: 0,
        };
        let job = Job {
            id: 42,
            claim_token: None,
            media_filename: "media/clip.mkv".into(),
            kind: JobKind::Video,
            quality: 0,
            video: Some(vp),
            blender: None,
            download_url: "/media-cap/readcap".into(),
            outputs: vec![
                JobOutput {
                    format: "mp4".into(),
                    url: "/media-cap/cap-mp4".into(),
                },
                JobOutput {
                    format: "av1".into(),
                    url: "/media-cap/cap-av1".into(),
                },
            ],
        };
        let json = serde_json::to_string(&job).unwrap();
        let back: Job = serde_json::from_str(&json).unwrap();
        assert_eq!(back, job);
        assert_eq!(
            back.outputs.len(),
            2,
            "dual-encode job must carry two outputs"
        );
        assert_eq!(back.outputs[0].format, "mp4");
        assert_eq!(back.outputs[1].format, "av1");
    }

    #[test]
    fn blender_kind_and_params_round_trip() {
        assert_eq!(JobKind::parse("blender"), Some(JobKind::Blender));
        assert_eq!(JobKind::Blender.as_str(), "blender");
        let p = BlenderParams {
            frame: 7,
            format: "png".into(),
            engine: Some("CYCLES".into()),
        };
        let s = serde_json::to_string(&p).unwrap();
        let back: BlenderParams = serde_json::from_str(&s).unwrap();
        assert_eq!(back.frame, 7);
        assert_eq!(back.format, "png");
        assert_eq!(back.engine.as_deref(), Some("CYCLES"));
    }
}

/// Fresh capability references supplied when explicitly retrying a failed hub
/// job. The immutable job specification remains stored on the existing row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RetryJobRefs {
    pub download_url: String,
    pub outputs: Vec<JobOutput>,
}
