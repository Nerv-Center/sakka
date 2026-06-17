//! The worker loop: claim → download → encode → upload → complete/fail.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use baitai_types::{FailRequest, Job, JobKind, NextJobResponse, ProgressRequest};

/// Encode the source bytes for a job's kind, reusing the sakka-media encoders.
/// Returns the variant bytes, or `None` if the encoder produced nothing (e.g.
/// the variant would be larger / unsupported).
fn encode(job: &Job, source: &[u8]) -> Result<Option<Vec<u8>>> {
    match job.kind {
        JobKind::Avif => Ok(sakka_media::convert::image::to_avif(source, job.quality)?),
        JobKind::Jxl => Ok(sakka_media::convert::image::to_jxl(source)?),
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
            Ok(sakka_media::convert::video::transcode(source, &job.media_filename, &opts)?)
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

    fn fail(&self, job: &Job, error: &str) -> Result<()> {
        ureq::post(&join(&self.base, &format!("/v1/baitai/jobs/{}/fail", job.id)))
            .header("authorization", &self.auth)
            .send_json(FailRequest { error: error.to_string() })
            .context("fail report failed")?;
        Ok(())
    }
}

fn process_one(client: &Client, job: &Job) {
    let outcome = (|| -> Result<()> {
        let source = client.download(job)?;
        let _ = client.progress(job, 25);
        match encode(job, &source)? {
            Some(variant) => {
                let _ = client.progress(job, 75);
                client.upload_variant(job, &variant)?;
                client.complete(job)
            }
            None => client.fail(job, "encoder produced no output"),
        }
    })();
    if let Err(e) = outcome {
        eprintln!("job {} ({}, {}) failed: {e:#}", job.id, job.kind.as_str(), job.media_filename);
        let _ = client.fail(job, &format!("{e:#}"));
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
        assert!(out.is_some(), "jxl encode should yield bytes");
        assert!(!out.unwrap().is_empty());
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
        assert!(out.is_some(), "video encode should produce MP4 bytes when ffmpeg is present");
        assert!(!out.unwrap().is_empty());
    }
}
