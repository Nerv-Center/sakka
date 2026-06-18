//! Video processing via ffmpeg CLI.
//!
//! Provides ffmpeg detection, thumbnail extraction, and video transcoding.
//! Transcoding normalises uploaded video to MP4/H.264 (or AV1), size-optimises
//! at a configurable CRF, and optionally caps output resolution.

use std::process::{Command, Stdio};

use anyhow::{Context, Result};

/// The three distinct outcomes of a transcode call, separated so callers can
/// distinguish "not installed" from "installed but failed" and access the
/// captured stderr for diagnostics.
#[derive(Debug)]
pub enum TranscodeOutcome {
    /// ffmpeg produced output bytes.
    Produced(Vec<u8>),
    /// ffmpeg is not present on PATH — no encode was attempted.
    ToolMissing,
    /// ffmpeg ran but exited non-zero. Contains the exit code (if the OS
    /// reported one) and the full captured stderr for "why it failed".
    Failed { exit_code: Option<i32>, stderr: String },
}

/// Check whether ffmpeg is available on PATH.
pub fn is_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Check whether ffprobe is available on PATH.
pub fn is_probe_available() -> bool {
    Command::new("ffprobe")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Extract a thumbnail frame from a video file at the given timestamp.
///
/// Returns JPEG bytes for the frame, or `None` if ffmpeg is unavailable
/// or the extraction fails. Intended for generating poster images in the
/// media library.
///
/// `timestamp` is in seconds (e.g. `1.0` = 1 second in).
pub fn extract_thumbnail(source: &[u8], timestamp: f64) -> Result<Option<Vec<u8>>> {
    if !is_available() {
        return Ok(None);
    }

    // Use random suffix to avoid collisions under concurrency.
    let id = rand::random::<u64>();
    let tmp_dir = std::env::temp_dir();
    let input = tmp_dir.join(format!("sakka_ffmpeg_in_{id}"));
    let output = tmp_dir.join(format!("sakka_ffmpeg_thumb_{id}.jpg"));

    std::fs::write(&input, source)?;

    let status = Command::new("ffmpeg")
        .args(["-y", "-i"])
        .arg(&input)
        .args(["-ss", &format!("{timestamp:.2}")])
        .args(["-frames:v", "1"])
        .args(["-q:v", "2"]) // JPEG quality (2 = high)
        .arg(&output)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Failed to run ffmpeg")?;

    if let Err(e) = std::fs::remove_file(&input) { eprintln!("temp cleanup failed for {}: {e}", &input.display()); }

    if !status.success() {
        if let Err(e) = std::fs::remove_file(&output) { eprintln!("temp cleanup failed for {}: {e}", &output.display()); }
        return Ok(None);
    }

    let thumb_bytes = std::fs::read(&output)?;
    if let Err(e) = std::fs::remove_file(&output) { eprintln!("temp cleanup failed for {}: {e}", &output.display()); }

    Ok(Some(thumb_bytes))
}

/// Options for a single video transcode.
#[derive(Debug, Clone, Copy)]
pub struct VideoOpts {
    pub crf: u8,
    /// 0 = no downscale.
    pub max_height: u32,
    /// Produce AV1 (libsvtav1) instead of H.264.
    pub av1: bool,
}

/// Transcode `source` to MP4 (H.264 by default, AV1 if `opts.av1`), size-optimised
/// at `opts.crf`, downscaled to `opts.max_height` if set. Blocking; call from
/// `spawn_blocking` or a worker thread.
///
/// Returns a [`TranscodeOutcome`] distinguishing three cases:
/// - [`TranscodeOutcome::ToolMissing`]: ffmpeg not found on PATH.
/// - [`TranscodeOutcome::Failed`]: ffmpeg ran but exited non-zero; includes the
///   captured stderr and exit code for caller diagnostics.
/// - [`TranscodeOutcome::Produced`]: ffmpeg succeeded; contains the output bytes.
///
/// Genuine I/O errors (cannot write temp file, cannot spawn process) are returned
/// as `Err(...)`. ffmpeg args are passed as an array, not a shell string — no
/// command injection. Temp files are removed on all paths (success, encode
/// failure, I/O error).
pub fn transcode(source: &[u8], src_name: &str, opts: &VideoOpts) -> Result<TranscodeOutcome> {
    if !is_available() {
        return Ok(TranscodeOutcome::ToolMissing);
    }

    let id = rand::random::<u64>();
    let dir = std::env::temp_dir();
    // Preserve the source extension so ffmpeg demuxes correctly.
    let ext = src_name.rsplit('.').next().unwrap_or("bin");
    let input = dir.join(format!("baitai_in_{id}.{ext}"));
    let output = dir.join(format!("baitai_out_{id}.mp4"));

    std::fs::write(&input, source)?;

    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-i"]).arg(&input);

    if opts.max_height > 0 {
        // Cap height to max_height AND force even dims (libx264/yuv420p requires
        // width%2==0 && height%2==0). Single-quotes around the height expression
        // protect the comma inside min() from ffmpeg's filtergraph parser.
        cmd.args(["-vf", &format!("scale=-2:'trunc(min(ih,{})/2)*2'", opts.max_height)]);
    } else if !opts.av1 {
        // No cap, but H.264 still needs even dimensions — round both down to even
        // without any resize. libsvtav1 accepts odd dims so AV1 skips this.
        cmd.args(["-vf", "scale='trunc(iw/2)*2':'trunc(ih/2)*2'"]);
    }
    // AV1 with no cap: no scale filter (libsvtav1 handles odd dimensions natively).

    if opts.av1 {
        cmd.args(["-c:v", "libsvtav1", "-crf", &opts.crf.to_string(), "-preset", "8"]);
    } else {
        cmd.args([
            "-c:v", "libx264",
            "-crf", &opts.crf.to_string(),
            "-preset", "medium",
            "-pix_fmt", "yuv420p",
        ]);
    }

    cmd.args(["-c:a", "aac", "-movflags", "+faststart"]).arg(&output);

    // Capture stderr so we can surface it on failure. Video data goes to the
    // temp output file — stdout is kept null (ffmpeg reports progress to stderr).
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());

    // Use .output() (not .status()) to collect stderr.
    let output_res = cmd.output();
    // Always remove the input regardless of outcome.
    let _ = std::fs::remove_file(&input);
    let out = output_res.context("Failed to spawn ffmpeg transcode")?;

    if !out.status.success() {
        let _ = std::fs::remove_file(&output);
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        return Ok(TranscodeOutcome::Failed {
            exit_code: out.status.code(),
            stderr,
        });
    }

    let read_res = std::fs::read(&output);
    let _ = std::fs::remove_file(&output); // always remove output
    Ok(TranscodeOutcome::Produced(read_res?))
}

/// Variant path for a transcoded video. `format` is `"mp4"` or `"av1"`.
///
/// - `("clip.mkv", "mp4")` → `".variants/clip.mkv.mp4"`
/// - `("blog/clip.mkv", "mp4")` → `"blog/.variants/clip.mkv.mp4"`
/// - `("blog/clip.mkv", "av1")` → `"blog/.variants/clip.mkv.av1.mp4"`
///
/// The path is derived from the filename inside `VARIANTS_DIR` — traversal-safe,
/// matching the `image_variant_paths` convention.
pub fn video_variant_path(filename: &str, format: &str) -> String {
    let ext = if format == "av1" { "av1.mp4" } else { "mp4" };
    if let Some((dir, name)) = filename.rsplit_once('/') {
        format!("{}/{}/{}.{}", dir, super::VARIANTS_DIR, name, ext)
    } else {
        format!("{}/{}.{}", super::VARIANTS_DIR, filename, ext)
    }
}

/// Variant path for a video thumbnail.
/// E.g. `"clip.mp4"` → `".variants/clip.mp4.thumb.jpg"`
pub fn thumbnail_path(filename: &str) -> String {
    if let Some((dir, name)) = filename.rsplit_once('/') {
        format!("{}/{}/{}.thumb.jpg", dir, super::VARIANTS_DIR, name)
    } else {
        format!("{}/{}.thumb.jpg", super::VARIANTS_DIR, filename)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_detection_does_not_panic() {
        // Just ensure the detection doesn't crash — result depends on environment
        let _ = is_available();
        let _ = is_probe_available();
    }

    #[test]
    fn thumbnail_path_flat() {
        assert_eq!(thumbnail_path("clip.mp4"), ".variants/clip.mp4.thumb.jpg");
    }

    #[test]
    fn thumbnail_path_scoped() {
        assert_eq!(
            thumbnail_path("blog/intro.webm"),
            "blog/.variants/intro.webm.thumb.jpg"
        );
    }

    #[test]
    fn extract_thumbnail_no_ffmpeg_returns_none() {
        // If ffmpeg isn't installed, should return Ok(None), not error
        if !is_available() {
            let result = extract_thumbnail(b"not a video", 0.0).unwrap();
            assert!(result.is_none());
        }
    }

    // ── video_variant_path ───────────────────────────────────────────

    #[test]
    fn video_variant_path_flat_mp4() {
        assert_eq!(video_variant_path("clip.mkv", "mp4"), ".variants/clip.mkv.mp4");
    }

    #[test]
    fn video_variant_path_flat_av1() {
        assert_eq!(video_variant_path("clip.mkv", "av1"), ".variants/clip.mkv.av1.mp4");
    }

    #[test]
    fn video_variant_path_scoped_mp4() {
        assert_eq!(
            video_variant_path("blog/intro.webm", "mp4"),
            "blog/.variants/intro.webm.mp4"
        );
    }

    #[test]
    fn video_variant_path_scoped_av1() {
        assert_eq!(
            video_variant_path("blog/intro.webm", "av1"),
            "blog/.variants/intro.webm.av1.mp4"
        );
    }

    // ── transcode (ffmpeg-gated) ─────────────────────────────────────

    #[test]
    fn transcode_handles_odd_dimensions_h264() {
        if !is_available() { return; }
        // Generate a 63x63 (odd×odd) source clip. testsrc may reject odd sizes in
        // some builds, so generate 64x64 and crop to 63x63 to guarantee odd input.
        let tmp = std::env::temp_dir().join(format!("sm_odd_{}.mkv", rand::random::<u64>()));
        let ok = std::process::Command::new("ffmpeg")
            .args([
                "-y", "-f", "lavfi", "-i", "testsrc=duration=1:size=64x64:rate=10",
                "-vf", "crop=63:63",
                "-pix_fmt", "yuv420p",
            ])
            .arg(&tmp)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok { let _ = std::fs::remove_file(&tmp); return; }
        let src = std::fs::read(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        // odd 63×63, no cap, H.264 → must produce output (not ToolMissing/Failed)
        let out = transcode(&src, "odd.mkv", &VideoOpts { crf: 28, max_height: 0, av1: false })
            .unwrap();
        assert!(
            matches!(out, TranscodeOutcome::Produced(ref b) if !b.is_empty()),
            "odd-dimension H.264 transcode must produce output, got: {out:?}"
        );
    }

    #[test]
    fn transcode_normalizes_to_mp4_when_ffmpeg_present() {
        if !is_available() { return; } // ffmpeg-gated: skip cleanly when absent
        // Generate a 1-second tiny test clip with ffmpeg's testsrc, then transcode it.
        let tmp = std::env::temp_dir().join(format!("sm_src_{}.mkv", rand::random::<u64>()));
        let ok = std::process::Command::new("ffmpeg")
            .args(["-y","-f","lavfi","-i","testsrc=duration=1:size=64x64:rate=10","-pix_fmt","yuv420p"])
            .arg(&tmp).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
            .status().map(|s| s.success()).unwrap_or(false);
        if !ok { let _ = std::fs::remove_file(&tmp); return; }
        let src = std::fs::read(&tmp).unwrap(); let _ = std::fs::remove_file(&tmp);
        let opts = VideoOpts { crf: 28, max_height: 0, av1: false };
        let out = transcode(&src, "in.mkv", &opts).unwrap();
        assert!(
            matches!(out, TranscodeOutcome::Produced(ref b) if !b.is_empty()),
            "transcode should produce MP4 bytes"
        );
    }

    /// Feed deliberately invalid bytes so ffmpeg errors at demux. Verifies that
    /// a real ffmpeg failure returns `Failed` with captured stderr and an exit
    /// code rather than `Produced` or `ToolMissing`.
    #[test]
    fn transcode_invalid_input_returns_failed_with_stderr() {
        if !is_available() { return; } // ffmpeg-gated: skip when absent

        // A file named ".mkv" whose content is clearly not a Matroska stream
        // causes ffmpeg to fail at demux and exit non-zero.
        let garbage: &[u8] = b"THIS IS NOT A VIDEO FILE\xFF\xFE\x00\x01";
        let opts = VideoOpts { crf: 28, max_height: 0, av1: false };
        let out = transcode(garbage, "bad.mkv", &opts).unwrap();

        match out {
            TranscodeOutcome::Failed { exit_code, stderr } => {
                assert!(
                    exit_code.is_some(),
                    "ffmpeg demux failure must report an exit code"
                );
                assert!(
                    !stderr.is_empty(),
                    "ffmpeg demux failure must produce stderr output"
                );
                // ffmpeg always prints its own invocation + error on stderr; sanity-check
                // that we captured something meaningful (not just whitespace).
                assert!(
                    stderr.len() > 10,
                    "captured stderr too short: {:?}",
                    &stderr[..stderr.len().min(200)]
                );
            }
            TranscodeOutcome::Produced(_) => {
                panic!("garbage input must not produce output");
            }
            TranscodeOutcome::ToolMissing => {
                panic!("is_available() was true but outcome was ToolMissing");
            }
        }
    }
}
