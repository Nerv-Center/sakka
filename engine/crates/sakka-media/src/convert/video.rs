//! Video processing via ffmpeg CLI.
//!
//! Provides ffmpeg detection and thumbnail extraction. Full transcoding
//! is out of scope for now — this module establishes the interface.

use std::process::{Command, Stdio};

use anyhow::{Context, Result};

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
}
