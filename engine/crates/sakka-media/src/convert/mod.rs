//! Media conversion pipeline.
//!
//! Converts uploaded media to modern formats for optimal delivery.
//! Image variants are stored alongside originals in a `.variants/`
//! subdirectory; the server uses content negotiation (`Accept` header)
//! to serve the best format the browser supports.
//!
//! # Modules
//! - [`probe`] — detect media kind from filename
//! - [`image`] — image encoders (WebP, JXL)
//! - [`video`] — ffmpeg detection + thumbnail extraction

pub mod blender;
pub mod confine;
pub mod image;
pub mod probe;
pub mod video;

pub use image::sanitize_image;
pub use probe::{MediaKind, is_image_convertible, is_video_convertible};

/// The directory name inside media/ where variants are stored.
pub const VARIANTS_DIR: &str = ".variants";

// ── Subprocess timeouts ────────────────────────────────────────────────────
// External encode/render tools run on untrusted, user-uploaded bytes — a crafted
// file must not hang or peg a worker forever. Generous (the goal is killing true
// runaways, not tight limits) and tunable.
pub(crate) const IMAGE_ENCODE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);
pub(crate) const VIDEO_ENCODE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1800);
pub(crate) const BLENDER_RENDER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1800);
// ffprobe reads container/stream metadata only — it should be fast. A crafted
// file must not hang it, so it is bounded (it was previously unbounded).
pub(crate) const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Run a prepared `cmd` with a hard `timeout`, killing it if it overruns, under
/// per-subprocess confinement (`confine`; `None` = deliberately unconfined —
/// sandbox mode Off or a documented best-effort degradation, never a default).
/// stdout is discarded; stderr is captured to `stderr_path` (a temp file
/// the caller owns — a file instead of a pipe avoids the buffer-deadlock a
/// chatty tool would hit while we block on the wait). Returns `Ok(None)` when
/// the tool overran the timeout and was killed; the caller maps that to its own
/// failure outcome. Returns `Err` when confinement is `enforced` but the kernel
/// cannot establish it (the job fails closed rather than running open).
pub(crate) fn run_with_timeout(
    cmd: std::process::Command,
    timeout: std::time::Duration,
    stderr_path: &std::path::Path,
    confine: Option<&confine::ConfineSpec>,
) -> std::io::Result<Option<std::process::Output>> {
    spawn_timed(cmd, timeout, stderr_path, confine, false)
}

/// Like [`run_with_timeout`] but also captures the child's stdout into the
/// returned [`Output::stdout`] (via a temp file, mirroring the stderr handling).
/// Used by `probe`, which parses ffprobe's JSON from stdout.
///
/// [`Output::stdout`]: std::process::Output::stdout
pub(crate) fn run_with_timeout_capturing_stdout(
    cmd: std::process::Command,
    timeout: std::time::Duration,
    stderr_path: &std::path::Path,
    confine: Option<&confine::ConfineSpec>,
) -> std::io::Result<Option<std::process::Output>> {
    spawn_timed(cmd, timeout, stderr_path, confine, true)
}

fn spawn_timed(
    mut cmd: std::process::Command,
    timeout: std::time::Duration,
    stderr_path: &std::path::Path,
    confine: Option<&confine::ConfineSpec>,
    capture_stdout: bool,
) -> std::io::Result<Option<std::process::Output>> {
    use wait_timeout::ChildExt;

    // Confine the child in the PARENT before spawning. In `enforced` mode with no
    // kernel landlock this returns Err, so the untrusted tool fails closed rather
    // than running unconfined.
    if let Some(spec) = confine {
        confine::apply_confinement(&mut cmd, spec)?;
    }

    let stderr_file = std::fs::File::create(stderr_path)?;
    cmd.stderr(stderr_file);

    // stdout: captured to a temp file when requested (probe needs the JSON),
    // otherwise discarded. A file (not a pipe) avoids a buffer-deadlock while we
    // block on wait, matching the stderr handling.
    let stdout_capture = if capture_stdout {
        let p = std::env::temp_dir().join(format!("baitai_stdout_{}.tmp", rand::random::<u64>()));
        cmd.stdout(std::fs::File::create(&p)?);
        Some(p)
    } else {
        cmd.stdout(std::process::Stdio::null());
        None
    };

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            // Clean up the stdout temp on spawn failure (the `?` paths below are
            // covered by the trailing cleanup, but an early spawn error is not).
            if let Some(p) = &stdout_capture {
                let _ = std::fs::remove_file(p);
            }
            return Err(e);
        }
    };
    let result = match child.wait_timeout(timeout)? {
        Some(status) => {
            let stderr = std::fs::read(stderr_path).unwrap_or_default();
            let stdout = match &stdout_capture {
                Some(p) => std::fs::read(p).unwrap_or_default(),
                None => Vec::new(),
            };
            Ok(Some(std::process::Output {
                status,
                stdout,
                stderr,
            }))
        }
        None => {
            let _ = child.kill();
            let _ = child.wait();
            Ok(None)
        }
    };
    if let Some(p) = &stdout_capture {
        let _ = std::fs::remove_file(p);
    }
    result
}

/// Max bytes for an encoder's produced output. Aligned to the media-cap upload
/// limit (55 MiB): a larger output would be rejected by the capped upload anyway,
/// so refusing it here avoids the worker allocating gigabytes for a runaway
/// transcode/render (a huge output from a small source) before that rejection.
pub(crate) const MAX_OUTPUT_BYTES: u64 = 55 * 1024 * 1024;

/// Read a produced output file, refusing it (without reading) if it exceeds
/// `MAX_OUTPUT_BYTES`. Every encoder/render output read goes through here so a
/// runaway output can't OOM the worker.
pub(crate) fn read_output_capped(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    read_capped(path, MAX_OUTPUT_BYTES)
}

/// Inner of [`read_output_capped`] with an injectable cap (testable with small files).
fn read_capped(path: &std::path::Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let len = std::fs::metadata(path)?.len();
    if len > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("encoder output is {len} bytes, exceeds the {cap}-byte cap"),
        ));
    }
    std::fs::read(path)
}

#[cfg(test)]
mod timeout_tests {
    use std::process::Command;
    use std::time::{Duration, Instant};

    /// A process that runs for ~`secs` seconds (real exe → direct child → clean kill).
    fn sleeper(secs: &str) -> Command {
        #[cfg(windows)]
        {
            let mut c = Command::new("ping");
            c.args(["-n", secs, "127.0.0.1"]);
            c
        }
        #[cfg(not(windows))]
        {
            let mut c = Command::new("sleep");
            c.arg(secs);
            c
        }
    }
    fn quick() -> Command {
        #[cfg(windows)]
        {
            let mut c = Command::new("ping");
            c.args(["-n", "1", "127.0.0.1"]);
            c
        }
        #[cfg(not(windows))]
        {
            Command::new("true")
        }
    }

    #[test]
    fn read_capped_refuses_oversized_output() {
        let path =
            std::env::temp_dir().join(format!("sakka_cap_test_{}.bin", rand::random::<u64>()));
        std::fs::write(&path, vec![0u8; 100]).unwrap();
        assert!(
            super::read_capped(&path, 1024).is_ok(),
            "a file under the cap reads"
        );
        assert!(
            super::read_capped(&path, 10).is_err(),
            "a file over the cap is refused without reading it"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn kills_an_overrunning_process_promptly() {
        let p = std::env::temp_dir().join(format!("sakka_to_kill_{}.log", rand::random::<u64>()));
        let start = Instant::now();
        let res = super::run_with_timeout(sleeper("30"), Duration::from_secs(1), &p, None).unwrap();
        let _ = std::fs::remove_file(&p);
        assert!(
            res.is_none(),
            "an overrunning process must time out -> None"
        );
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "must return ~at the timeout, not wait for the process"
        );
    }

    #[test]
    fn returns_output_for_a_quick_process() {
        let p = std::env::temp_dir().join(format!("sakka_to_ok_{}.log", rand::random::<u64>()));
        let out = super::run_with_timeout(quick(), Duration::from_secs(30), &p, None)
            .unwrap()
            .expect("a quick process finishes within the timeout -> Some");
        let _ = std::fs::remove_file(&p);
        assert!(out.status.success(), "exit 0 -> success");
    }
}

/// Which image formats to generate variants for.
#[derive(Debug, Clone)]
pub struct ConvertConfig {
    pub webp_enabled: bool,
    pub webp_quality: f32,
    pub avif_enabled: bool,
    pub avif_quality: u8,
    pub jxl_enabled: bool,
    pub generate_video_thumbnails: bool,
}

impl Default for ConvertConfig {
    fn default() -> Self {
        Self {
            webp_enabled: true,
            webp_quality: 80.0,
            avif_enabled: false, // requires avifenc CLI
            avif_quality: 80,
            jxl_enabled: false, // no browser support
            generate_video_thumbnails: true,
        }
    }
}

/// Result of variant generation for an image upload.
#[derive(Debug, Default)]
pub struct ImageVariants {
    pub webp: Option<Vec<u8>>,
    pub avif: Option<Vec<u8>>,
    pub jxl: Option<Vec<u8>>,
}

/// Generate image variants according to the config.
/// Intended to be called from a blocking context (e.g. `spawn_blocking`).
pub fn generate_image_variants(source: &[u8], config: &ConvertConfig) -> ImageVariants {
    let mut variants = ImageVariants::default();

    if config.webp_enabled {
        variants.webp = image::to_webp(source, config.webp_quality).ok().flatten();
    }
    if config.avif_enabled {
        variants.avif = image::to_avif(source, config.avif_quality)
            .ok()
            .and_then(|o| o.into_bytes());
    }
    if config.jxl_enabled {
        variants.jxl = image::to_jxl(source).ok().and_then(|o| o.into_bytes());
    }

    variants
}

/// Given a media filename, return the variant filenames for image formats.
/// E.g. `"photo.jpg"` → `{webp: ".variants/photo.jpg.webp", avif: "...", jxl: "..."}`
pub fn image_variant_paths(filename: &str) -> ImageVariantPaths {
    let (dir, name) = if let Some((d, n)) = filename.rsplit_once('/') {
        (Some(d), n)
    } else {
        (None, filename)
    };

    let make_path = |ext: &str| -> String {
        match dir {
            Some(d) => format!("{d}/{VARIANTS_DIR}/{name}.{ext}"),
            None => format!("{VARIANTS_DIR}/{name}.{ext}"),
        }
    };

    ImageVariantPaths {
        webp: make_path("webp"),
        avif: make_path("avif"),
        jxl: make_path("jxl"),
    }
}

/// Paths to image format variants.
#[derive(Debug, Clone)]
pub struct ImageVariantPaths {
    pub webp: String,
    pub avif: String,
    pub jxl: String,
}

impl ImageVariantPaths {
    /// Return all paths as a vec for iteration (e.g. cleanup on delete).
    pub fn all(&self) -> Vec<&str> {
        vec![&self.webp, &self.avif, &self.jxl]
    }
}

// ── Backward compatibility shims ──────────────────────────────────────
// These preserve the old `convert::is_convertible`, `convert::variant_paths`,
// and `convert::generate_variants` signatures so callers don't need to
// change in this commit. They delegate to the new modular API.

/// Check if a source file can have image variants generated.
/// Alias for [`probe::is_image_convertible`].
pub fn is_convertible(filename: &str) -> bool {
    is_image_convertible(filename)
}

/// Return `(jxl_path, webp_path)` for a filename.
/// Alias for [`image_variant_paths`] unpacked as a tuple.
pub fn variant_paths(filename: &str) -> (String, String) {
    let p = image_variant_paths(filename);
    (p.jxl, p.webp)
}

/// Generate JXL + WebP variants using default config.
/// Alias for [`generate_image_variants`] with defaults, returned as tuple.
pub fn generate_variants(source: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let config = ConvertConfig::default();
    let v = generate_image_variants(source, &config);
    (v.jxl, v.webp)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── variant_paths ────────────────────────────────────────────────

    #[test]
    fn variant_paths_flat() {
        let (jxl, webp) = variant_paths("photo.jpg");
        assert_eq!(jxl, ".variants/photo.jpg.jxl");
        assert_eq!(webp, ".variants/photo.jpg.webp");
    }

    #[test]
    fn variant_paths_scoped() {
        let (jxl, webp) = variant_paths("blog/header.png");
        assert_eq!(jxl, "blog/.variants/header.png.jxl");
        assert_eq!(webp, "blog/.variants/header.png.webp");
    }

    // ── image_variant_paths (structured) ─────────────────────────────

    #[test]
    fn image_variant_paths_flat() {
        let p = image_variant_paths("photo.jpg");
        assert_eq!(p.jxl, ".variants/photo.jpg.jxl");
        assert_eq!(p.webp, ".variants/photo.jpg.webp");
    }

    #[test]
    fn image_variant_paths_scoped() {
        let p = image_variant_paths("wiki/diagram.png");
        assert_eq!(p.jxl, "wiki/.variants/diagram.png.jxl");
        assert_eq!(p.webp, "wiki/.variants/diagram.png.webp");
    }

    // ── ConvertConfig ────────────────────────────────────────────────

    #[test]
    fn default_config_enables_webp_only() {
        let cfg = ConvertConfig::default();
        assert!(cfg.webp_enabled);
        assert!(!cfg.jxl_enabled); // no browser support
        assert_eq!(cfg.webp_quality, 80.0);
    }

    // ── generate_image_variants ──────────────────────────────────────

    #[test]
    fn generate_with_nothing_enabled_returns_empty() {
        let cfg = ConvertConfig {
            webp_enabled: false,
            jxl_enabled: false,
            ..Default::default()
        };
        let jpeg = make_test_jpeg(8, 8);
        let v = generate_image_variants(&jpeg, &cfg);
        assert!(v.jxl.is_none());
        assert!(v.webp.is_none());
    }

    #[test]
    fn generate_with_webp_enabled() {
        let cfg = ConvertConfig {
            webp_enabled: true,
            jxl_enabled: false,
            ..Default::default()
        };
        let jpeg = make_test_jpeg(64, 64);
        let v = generate_image_variants(&jpeg, &cfg);
        assert!(v.jxl.is_none());
        // WebP may or may not be smaller — just check it didn't error
    }

    // ── backward compat shims ────────────────────────────────────────

    #[test]
    fn compat_is_convertible() {
        assert!(is_convertible("photo.jpg"));
        assert!(!is_convertible("doc.pdf"));
    }

    #[test]
    fn compat_variant_paths() {
        let (jxl, webp) = variant_paths("test.png");
        assert!(jxl.ends_with(".jxl"));
        assert!(webp.ends_with(".webp"));
    }

    // ── helpers ──────────────────────────────────────────────────────

    fn make_test_jpeg(w: u32, h: u32) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = ::image::RgbImage::from_pixel(w, h, ::image::Rgb([255, 0, 0]));
        ::image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, ::image::ImageFormat::Jpeg)
            .unwrap();
        buf.into_inner()
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn variant_paths_always_contain_variants_dir(name in "[a-z]{1,20}\\.[a-z]{2,4}") {
                let (jxl, webp) = variant_paths(&name);
                prop_assert!(jxl.contains(VARIANTS_DIR));
                prop_assert!(webp.contains(VARIANTS_DIR));
            }

            #[test]
            fn variant_paths_end_with_correct_extension(name in "[a-z]{1,20}\\.[a-z]{2,4}") {
                let (jxl, webp) = variant_paths(&name);
                prop_assert!(jxl.ends_with(".jxl"), "jxl path: {}", jxl);
                prop_assert!(webp.ends_with(".webp"), "webp path: {}", webp);
            }

            #[test]
            fn variant_paths_scoped_preserve_directory(
                dir in "[a-z]{1,10}",
                file in "[a-z]{1,10}\\.[a-z]{2,4}"
            ) {
                let name = format!("{}/{}", dir, file);
                let (jxl, webp) = variant_paths(&name);
                prop_assert!(jxl.starts_with(&format!("{}/", dir)), "jxl: {}", jxl);
                prop_assert!(webp.starts_with(&format!("{}/", dir)), "webp: {}", webp);
            }
        }
    }
}
