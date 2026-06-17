//! Versioned control-plane DTOs for the media convert contract
//! (`/api/v1/convert`). Shared by the engine (serializes) and the
//! `sakka-convert` worker (deserializes). These are WIRE types — keep them
//! stable; within v1 make additive changes only.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which heavy variant a job produces. Increment 1 enqueues only `Avif`/`Jxl`;
/// `Video` exists in the contract but is not enqueued or processed until
/// Increment 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Avif,
    Jxl,
    Video,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Avif => "avif",
            JobKind::Jxl => "jxl",
            JobKind::Video => "video",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "avif" => Some(JobKind::Avif),
            "jxl" => Some(JobKind::Jxl),
            "video" => Some(JobKind::Video),
            _ => None,
        }
    }
}

/// A claimed job handed to the worker. `download_url`/`upload_url` are paths
/// relative to the Sakka API base (the worker joins them with `--sakka-url`),
/// which keeps a future signed-absolute-URL swap transparent to the worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConvertJob {
    pub id: i64,
    pub media_filename: String,
    pub kind: JobKind,
    /// Encoder quality on a 1–100 scale (the engine clamps before enqueue).
    /// Used by AVIF; JXL ignores it in v1.
    pub quality: u8,
    pub download_url: String,
    pub upload_url: String,
}

/// Response to `GET /v1/convert/jobs/next`: a job, or `None` when idle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NextJobResponse {
    pub job: Option<ConvertJob>,
}

/// Worker → engine: incremental progress (0–100) for a claimed job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgressRequest {
    pub percent: u8,
}

/// Worker → engine: the job failed; `error` is a concise human-readable message (no stack traces).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FailRequest {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn convert_job_serializes_with_expected_fields() {
        let job = ConvertJob {
            id: 7,
            media_filename: "blog/photo.png".into(),
            kind: JobKind::Avif,
            quality: 80,
            download_url: "/v1/convert/jobs/7/source".into(),
            upload_url: "/v1/convert/jobs/7/variant/avif".into(),
        };
        let v: serde_json::Value = serde_json::to_value(&job).unwrap();
        assert_eq!(v["kind"], "avif");
        assert_eq!(v["media_filename"], "blog/photo.png");
        let back: ConvertJob = serde_json::from_value(v).unwrap();
        assert_eq!(back, job);
    }
}
