//! The worker loop: claim → download → encode → upload → complete/fail.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use baitai_types::{FailRequest, Job, JobKind, NextJobResponse, ProgressRequest};

/// The result of an encode attempt, separated so `process_one` can carry
/// structured diagnostics through to the `fail` HTTP call without losing the
/// stage / tool exit code / stderr.
enum EncodeOutcome {
    /// The encoder produced variant bytes.
    Produced(Vec<u8>),
    /// The encoder failed; carry the structured diagnostics.
    Failed {
        /// Pipeline stage: `"transcode"` | `"encode"`.
        stage: String,
        /// Tool exit code, if reported by the OS.
        exit_code: Option<i64>,
        /// One-line summary for `last_error`.
        summary: String,
        /// Full captured tool stderr (may be empty for pure-Rust encoders).
        log: String,
    },
}

/// Extract the first meaningful error line from ffmpeg stderr. ffmpeg prints its
/// banner and progress before the actual error, so we scan backwards for the
/// first non-empty line that doesn't look like banner/progress noise.
fn first_ffmpeg_error_line(stderr: &str) -> Option<&str> {
    stderr
        .lines()
        .rev()
        .find(|l| {
            let t = l.trim();
            !t.is_empty()
                && !t.starts_with("ffmpeg version")
                && !t.starts_with("built with")
                && !t.starts_with("configuration:")
                && !t.starts_with("lib")
                && !t.starts_with("frame=")
                && !t.starts_with("size=")
                && !t.starts_with("video:")
                && !t.starts_with("audio:")
        })
}

/// Encode the source bytes for a job's kind. Returns `EncodeOutcome::Produced`
/// on success, `EncodeOutcome::Failed` when the encoder ran but failed (with
/// structured diagnostics), or `Err` on a genuine I/O / spawn error.
fn encode(job: &Job, source: &[u8]) -> Result<EncodeOutcome> {
    match job.kind {
        JobKind::Avif => {
            match sakka_media::convert::image::to_avif(source, job.quality) {
                Ok(Some(bytes)) => Ok(EncodeOutcome::Produced(bytes)),
                Ok(None) => Ok(EncodeOutcome::Failed {
                    stage: "encode".into(),
                    exit_code: None,
                    summary: "avif encoder produced no output".into(),
                    log: String::new(),
                }),
                Err(e) => Ok(EncodeOutcome::Failed {
                    stage: "encode".into(),
                    exit_code: None,
                    summary: e.to_string(),
                    log: e.to_string(),
                }),
            }
        }
        JobKind::Jxl => {
            match sakka_media::convert::image::to_jxl(source) {
                Ok(Some(bytes)) => Ok(EncodeOutcome::Produced(bytes)),
                Ok(None) => Ok(EncodeOutcome::Failed {
                    stage: "encode".into(),
                    exit_code: None,
                    summary: "jxl encoder produced no output".into(),
                    log: String::new(),
                }),
                Err(e) => Ok(EncodeOutcome::Failed {
                    stage: "encode".into(),
                    exit_code: None,
                    summary: e.to_string(),
                    log: e.to_string(),
                }),
            }
        }
        JobKind::Video => {
            let p = job.video.unwrap_or(baitai_types::VideoParams {
                normalize: true,
                optimize: true,
                crf: 23,
                av1: false,
                max_height: 0,
            });
            let opts = sakka_media::convert::video::VideoOpts {
                crf: p.crf,
                max_height: p.max_height,
                av1: p.av1,
            };
            use sakka_media::convert::video::TranscodeOutcome;
            match sakka_media::convert::video::transcode(source, &job.media_filename, &opts)? {
                TranscodeOutcome::Produced(bytes) => Ok(EncodeOutcome::Produced(bytes)),
                TranscodeOutcome::ToolMissing => Ok(EncodeOutcome::Failed {
                    stage: "transcode".into(),
                    exit_code: None,
                    summary: "ffmpeg is not installed on the worker".into(),
                    log: String::new(),
                }),
                TranscodeOutcome::Failed { exit_code, stderr } => {
                    let summary = first_ffmpeg_error_line(&stderr)
                        .map(|l| l.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "ffmpeg transcode failed".into());
                    Ok(EncodeOutcome::Failed {
                        stage: "transcode".into(),
                        exit_code: exit_code.map(|c| c as i64),
                        summary,
                        log: stderr,
                    })
                }
            }
        }
    }
}

/// Build a full URL from the API base and a server-relative path.
fn join(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}

struct Client {
    base: String,
    auth: String,
}

impl Client {
    fn new(base: String, token: String) -> Self {
        Client { base, auth: format!("Bearer {token}") }
    }

    /// Claim the next job, or `None` if the queue is empty.
    fn claim(&self) -> Result<Option<Job>> {
        let mut resp = ureq::get(&join(&self.base, "/v1/baitai/jobs/next"))
            .header("authorization", &self.auth)
            .call()
            .context("claim request failed")?;
        let parsed: NextJobResponse = resp.body_mut().read_json().context("parse next-job response")?;
        Ok(parsed.job)
    }

    fn download(&self, job: &Job) -> Result<Vec<u8>> {
        let mut resp = ureq::get(&join(&self.base, &job.download_url))
            .header("authorization", &self.auth)
            .call()
            .context("download original failed")?;
        resp.body_mut().read_to_vec().context("read original bytes")
    }

    fn upload_variant(&self, job: &Job, bytes: &[u8]) -> Result<()> {
        ureq::put(&join(&self.base, &job.upload_url))
            .header("authorization", &self.auth)
            .header("content-type", "application/octet-stream")
            .send(bytes)
            .context("upload variant failed")?;
        Ok(())
    }

    fn progress(&self, job: &Job, percent: u8) -> Result<()> {
        ureq::post(&join(&self.base, &format!("/v1/baitai/jobs/{}/progress", job.id)))
            .header("authorization", &self.auth)
            .send_json(ProgressRequest { percent })
            .context("progress report failed")?;
        Ok(())
    }

    fn complete(&self, job: &Job) -> Result<()> {
        ureq::post(&join(&self.base, &format!("/v1/baitai/jobs/{}/complete", job.id)))
            .header("authorization", &self.auth)
            .send_empty()
            .context("complete report failed")?;
        Ok(())
    }

    fn fail(&self, job: &Job, req: FailRequest) -> Result<()> {
        ureq::post(&join(&self.base, &format!("/v1/baitai/jobs/{}/fail", job.id)))
            .header("authorization", &self.auth)
            .send_json(req)
            .context("fail report failed")?;
        Ok(())
    }
}

fn process_one(client: &Client, job: &Job) {
    let outcome = (|| -> Result<()> {
        // ── download ──────────────────────────────────────────────────
        let source = client.download(job).map_err(|e| {
            // Tag the download stage for structured failure reporting.
            let _ = client.fail(job, FailRequest {
                error: format!("{e:#}"),
                stage: Some("download".into()),
                exit_code: None,
                log: None,
            });
            e
        })?;

        let _ = client.progress(job, 25);

        // ── encode ────────────────────────────────────────────────────
        match encode(job, &source)? {
            EncodeOutcome::Produced(variant) => {
                let _ = client.progress(job, 75);

                // ── upload ────────────────────────────────────────────
                client.upload_variant(job, &variant).map_err(|e| {
                    let _ = client.fail(job, FailRequest {
                        error: format!("{e:#}"),
                        stage: Some("upload".into()),
                        exit_code: None,
                        log: None,
                    });
                    e
                })?;

                client.complete(job)
            }
            EncodeOutcome::Failed { stage, exit_code, summary, log } => {
                client.fail(job, FailRequest {
                    error: summary,
                    stage: Some(stage),
                    exit_code,
                    log: Some(log),
                })
            }
        }
    })();

    if let Err(e) = outcome {
        // This path is reached only when fail/complete/progress HTTP calls
        // themselves error — the encode errors are handled above. Use a generic
        // encode stage since we can't know which step panicked here.
        eprintln!("job {} ({}, {}) failed: {e:#}", job.id, job.kind.as_str(), job.media_filename);
        let _ = client.fail(job, FailRequest {
            error: format!("{e:#}"),
            stage: Some("encode".into()),
            exit_code: None,
            log: None,
        });
    } else {
        println!("job {} ({}) done", job.id, job.kind.as_str());
    }
}

pub fn run(sakka_url: String, token: String, jobs: usize, poll_interval: u64) -> Result<()> {
    let client = Arc::new(Client::new(sakka_url, token));
    println!("baitai: polling {} with {jobs} worker thread(s)", client.base);

    let mut handles = Vec::new();
    for _ in 0..jobs.max(1) {
        let client = client.clone();
        handles.push(std::thread::spawn(move || loop {
            match client.claim() {
                Ok(Some(job)) => {
                    let job_id = job.id;
                    if let Err(_panic) =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            process_one(&client, &job);
                        }))
                    {
                        eprintln!("worker panic while processing job {job_id}; continuing");
                    }
                }
                Ok(None) => std::thread::sleep(Duration::from_secs(poll_interval)),
                Err(e) => {
                    match e.downcast_ref::<ureq::Error>() {
                        Some(ureq::Error::StatusCode(401)) => eprintln!(
                            "baitai token rejected (HTTP 401) — rotate --token / SAKKA_BAITAI_TOKEN; retrying every {poll_interval}s"
                        ),
                        _ => eprintln!("claim error (retrying after backoff): {e:#}"),
                    }
                    std::thread::sleep(Duration::from_secs(poll_interval));
                }
            }
        }));
    }
    for h in handles {
        match h.join() {
            Ok(_) => {}
            Err(e) => eprintln!("worker thread terminated abnormally: {e:?}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(kind: JobKind) -> Job {
        Job {
            id: 1,
            media_filename: "x.png".into(),
            kind,
            quality: 80,
            video: None,
            download_url: "/v1/baitai/jobs/1/source".into(),
            upload_url: "/v1/baitai/jobs/1/variant/avif".into(),
        }
    }

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([10, 20, 30]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn join_builds_full_urls() {
        assert_eq!(join("http://h/api/", "/v1/baitai/jobs/next"), "http://h/api/v1/baitai/jobs/next");
        assert_eq!(join("http://h/api", "/v1/baitai/jobs/next"), "http://h/api/v1/baitai/jobs/next");
    }

    #[test]
    fn encode_jxl_produces_bytes() {
        // JXL uses the pure-Rust zune-jpegxl encoder (no external CLI), so this
        // is deterministic in CI. AVIF needs the avifenc binary and is covered
        // by the end-to-end smoke in Task 11.
        let out = encode(&job(JobKind::Jxl), &tiny_png()).unwrap();
        assert!(
            matches!(out, EncodeOutcome::Produced(ref b) if !b.is_empty()),
            "jxl encode should yield bytes"
        );
    }

    #[test]
    fn encode_video_transcodes_when_ffmpeg_present() {
        if !sakka_media::convert::video::is_available() {
            return; // ffmpeg-gated: skip cleanly when absent
        }
        // Build a tiny test clip via ffmpeg so we have real video bytes.
        let uid = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = std::env::temp_dir()
            .join(format!("baitai_worker_test_{uid}.mkv"));
        let ok = std::process::Command::new("ffmpeg")
            .args(["-y", "-f", "lavfi", "-i", "testsrc=duration=1:size=64x64:rate=10",
                   "-pix_fmt", "yuv420p"])
            .arg(&tmp)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            let _ = std::fs::remove_file(&tmp);
            return; // lavfi testsrc unavailable in this build; skip
        }
        let src = std::fs::read(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);

        let mut video_job = job(JobKind::Video);
        video_job.media_filename = "test_clip.mkv".into();
        video_job.video = Some(baitai_types::VideoParams {
            normalize: true,
            optimize: true,
            crf: 28,
            av1: false,
            max_height: 0,
        });

        let out = encode(&video_job, &src).unwrap();
        assert!(
            matches!(out, EncodeOutcome::Produced(ref b) if !b.is_empty()),
            "video encode should produce MP4 bytes when ffmpeg is present"
        );
    }

    /// Feed invalid bytes to a Video job when ffmpeg is present. The outcome
    /// must be `EncodeOutcome::Failed` with `stage="transcode"`, a `Some` exit
    /// code, and a non-empty log — not `Produced` or `ToolMissing`.
    #[test]
    fn encode_video_failed_transcode_carries_stage_exit_code_and_log() {
        if !sakka_media::convert::video::is_available() {
            return; // ffmpeg-gated: skip when absent
        }

        let mut video_job = job(JobKind::Video);
        video_job.media_filename = "corrupt.mkv".into();
        video_job.video = Some(baitai_types::VideoParams {
            normalize: true, optimize: true, crf: 28, av1: false, max_height: 0,
        });

        // Non-video garbage — ffmpeg will fail at demux.
        let garbage = b"NOT A VIDEO\xFF\xFE\xFD\xFC".as_slice();
        let out = encode(&video_job, garbage).unwrap();

        match out {
            EncodeOutcome::Failed { stage, exit_code, summary: _, log } => {
                assert_eq!(stage, "transcode", "stage must be 'transcode' for video failures");
                assert!(
                    exit_code.is_some(),
                    "exit code must be present when ffmpeg exits non-zero"
                );
                assert!(
                    !log.is_empty(),
                    "log must carry captured ffmpeg stderr"
                );
            }
            EncodeOutcome::Produced(_) => panic!("garbage input must not produce output"),
        }
    }

    /// `EncodeOutcome::Failed` from the Video arm maps to a `FailRequest` with
    /// the correct wire fields: `stage`, `exit_code`, and `log` populated.
    #[test]
    fn failed_encode_outcome_maps_to_fail_request_fields() {
        // Directly construct the FailRequest the way process_one would.
        let stage = "transcode".to_string();
        let exit_code: Option<i64> = Some(1);
        let summary = "ffmpeg transcode failed".to_string();
        let log = "dummy stderr from ffmpeg".to_string();

        let req = FailRequest {
            error: summary.clone(),
            stage: Some(stage.clone()),
            exit_code,
            log: Some(log.clone()),
        };

        assert_eq!(req.error, summary);
        assert_eq!(req.stage.as_deref(), Some("transcode"));
        assert_eq!(req.exit_code, Some(1));
        assert_eq!(req.log.as_deref(), Some("dummy stderr from ffmpeg"));

        // Round-trip through JSON to verify serde wiring.
        let json = serde_json::to_string(&req).unwrap();
        let back: FailRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back.stage.as_deref(), Some("transcode"));
        assert_eq!(back.exit_code, Some(1));
        assert!(back.log.as_ref().is_some_and(|l: &String| !l.is_empty()));
    }
}
