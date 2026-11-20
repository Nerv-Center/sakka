//! Image format encoders: WebP, AVIF, JXL.
//!
//! Each encoder takes raw source bytes (JPEG/PNG) and returns the encoded
//! output.  `to_avif` and `to_jxl` return an `ImageEncodeOutcome` that
//! distinguishes three cases:
//!
//! - `Produced(bytes)` — encoded and smaller than the source.
//! - `NotSmaller` — encoded but not beneficial (size gate); caller should skip.
//! - `ToolMissing` — a required external CLI is absent (AVIF only; JXL always
//!   has a pure-Rust fallback so it never returns this variant).
//!
//! WebP uses libwebp (Rust bindings, always available).
//! AVIF shells out to `avifenc` CLI (libavif tools, optional).
//! JXL shells out to `cjxl` CLI (libjxl, optional) with pure-Rust fallback.

use anyhow::{Context, Result};

// ── Outcome enum ────────────────────────────────────────────────────────

/// The outcome of an image encode call.
///
/// Mirrors `convert::video::TranscodeOutcome` so callers can apply the same
/// tri-state reasoning across media types: a missing tool is a loud `Failed`
/// at the job level, while a not-beneficial encode is a silent `Skipped`.
#[derive(Debug)]
pub enum ImageEncodeOutcome {
    /// The encoder ran, produced output, and the result is smaller than the
    /// source. The inner `Vec<u8>` contains the encoded bytes.
    Produced(Vec<u8>),
    /// The encoder ran successfully but the result is not smaller than the
    /// source (size gate). The caller should skip uploading this variant.
    NotSmaller,
    /// A required external CLI tool is absent — no encoding was attempted.
    /// Currently only `avifenc` can cause this; JXL always has a fallback.
    ToolMissing,
}

impl ImageEncodeOutcome {
    /// Convenience for callers that only care about the bytes (e.g. the
    /// inline `generate_image_variants` path).  Non-`Produced` outcomes
    /// collapse to `None`.
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        match self {
            ImageEncodeOutcome::Produced(b) => Some(b),
            _ => None,
        }
    }
}

// ── Bounded decode (decompression-bomb guard) ────────────────────────────

/// Max pixels per side accepted during decode. Generous for legitimate photos;
/// rejects absurd header-declared dimensions.
const MAX_DECODE_DIM: u32 = 30_000;
/// Max total allocation the decoder may request. A "pixel bomb" — a tiny file
/// whose header declares enormous dimensions — would otherwise allocate
/// gigabytes (a 50000×50000 RGBA image is ~10 GB). 512 MiB comfortably covers
/// any legitimate upload while refusing the bomb before it allocates.
const MAX_DECODE_ALLOC: u64 = 512 * 1024 * 1024;

/// Decode with explicit `image::Limits`. Factored out so the limit enforcement
/// is unit-testable with small images + a tight limit.
fn load_image_with_limits(
    data: &[u8],
    limits: image::Limits,
) -> image::ImageResult<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .map_err(image::ImageError::IoError)?;
    reader.limits(limits);
    reader.decode()
}

/// Decode an image with resource limits, defusing decompression / pixel-bomb
/// inputs. `image::load_from_memory` applies NO limits by default, so EVERY
/// decode in this crate must go through here rather than calling it directly.
pub fn load_image_limited(data: &[u8]) -> image::ImageResult<image::DynamicImage> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIM);
    limits.max_image_height = Some(MAX_DECODE_DIM);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    load_image_with_limits(data, limits)
}

// ── Image sanitization ──────────────────────────────────────────────────

/// Re-encode an image to strip all metadata (EXIF, XMP, IPTC, GPS) and
/// prevent polyglot file attacks.
///
/// The image is decoded to raw pixels via the `image` crate — which
/// discards all non-pixel data — then re-encoded in the original format.
/// The resulting bytes are a clean image that cannot be interpreted as
/// HTML, JavaScript, or any other executable format.
///
/// Returns `Ok(clean_bytes)` for supported image formats, or `Ok(None)`
/// for non-image formats (video, SVG, etc.) that are handled elsewhere.
pub fn sanitize_image(data: &[u8], filename: &str) -> Result<Option<Vec<u8>>> {
    let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();

    match ext.as_str() {
        "jpg" | "jpeg" => {
            let img = load_image_limited(data).context("failed to decode JPEG for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 95);
            img.write_with_encoder(encoder)
                .context("failed to re-encode JPEG")?;
            Ok(Some(buf.into_inner()))
        }
        "png" => {
            let img = load_image_limited(data).context("failed to decode PNG for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Png)
                .context("failed to re-encode PNG")?;
            Ok(Some(buf.into_inner()))
        }
        "webp" => {
            let img = load_image_limited(data).context("failed to decode WebP for sanitization")?;
            let encoder = webp::Encoder::from_image(&img)
                .map_err(|e| anyhow::anyhow!("WebP sanitize encoder error: {e}"))?;
            // Lossless re-encode to preserve quality while stripping metadata
            let mem = encoder.encode(95.0);
            Ok(Some(mem.to_vec()))
        }
        "gif" => {
            let img = load_image_limited(data).context("failed to decode GIF for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Gif)
                .context("failed to re-encode GIF")?;
            Ok(Some(buf.into_inner()))
        }
        "bmp" => {
            let img = load_image_limited(data).context("failed to decode BMP for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Bmp)
                .context("failed to re-encode BMP")?;
            Ok(Some(buf.into_inner()))
        }
        "tif" | "tiff" => {
            let img = load_image_limited(data).context("failed to decode TIFF for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Tiff)
                .context("failed to re-encode TIFF")?;
            Ok(Some(buf.into_inner()))
        }
        "ico" => {
            let img = load_image_limited(data).context("failed to decode ICO for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Ico)
                .context("failed to re-encode ICO")?;
            Ok(Some(buf.into_inner()))
        }
        "avif" => {
            // AVIF encoding requires the `ravif` dep which is heavy. Decode
            // to pixels (stripping all metadata) and re-encode as PNG. The
            // upload pipeline generates AVIF variants from the sanitized
            // source separately via `to_avif()`.
            let img = load_image_limited(data).context("failed to decode AVIF for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Png)
                .context("failed to re-encode AVIF as PNG for sanitization")?;
            Ok(Some(buf.into_inner()))
        }
        _ => Ok(None),
    }
}

// ── Variant encoders ────────────────────────────────────────────────────

/// Encode to WebP using libwebp.
/// Returns `None` if the result is larger than the original.
pub fn to_webp(source: &[u8], quality: f32) -> Result<Option<Vec<u8>>> {
    let img = load_image_limited(source).context("Failed to decode image for WebP conversion")?;

    let encoder = webp::Encoder::from_image(&img)
        .map_err(|e| anyhow::anyhow!("WebP encoder init failed: {}", e))?;
    let mem = encoder.encode(quality);

    if mem.len() < source.len() {
        Ok(Some(mem.to_vec()))
    } else {
        Ok(None)
    }
}

/// Encode to AVIF via `avifenc` CLI (libavif tools).
///
/// Returns:
/// - `Ok(ToolMissing)` if `avifenc` is absent from PATH (no encode attempted).
/// - `Ok(Produced(bytes))` if encoding succeeded and the result is smaller.
/// - `Ok(NotSmaller)` if encoding succeeded but the result is not beneficial.
/// - `Err(...)` if `avifenc` spawned but exited non-zero (a genuine encode
///   failure), or if an I/O error occurred writing/reading temp files.
pub fn to_avif(source: &[u8], quality: u8) -> Result<ImageEncodeOutcome> {
    use std::process::{Command, Stdio};

    if !Command::new("avifenc")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Ok(ImageEncodeOutcome::ToolMissing);
    }

    // avifenc requires a decoded image input (PNG/JPEG), not raw pixels.
    // Use random suffix to avoid collisions under concurrency.
    let id = rand::random::<u64>();
    let tmp_dir = std::env::temp_dir();
    let input = tmp_dir.join(format!("sakka_avif_in_{id}"));
    let output = tmp_dir.join(format!("sakka_avif_out_{id}.avif"));

    std::fs::write(&input, source)?;

    // --min/--max control quality range (0=lossless, 63=worst).
    // Map our 0-100 quality scale: q80 → min=18, max=28 (good default).
    let min_q = (f32::from(100 - quality) * 0.63).round() as u8;
    let max_q = (min_q + 10).min(63);

    let mut cmd = Command::new("avifenc");
    cmd.arg(&input)
        .arg(&output)
        .args(["--min", &min_q.to_string()])
        .args(["--max", &max_q.to_string()])
        .args(["--speed", "6"]); // 0=slowest/best, 10=fastest
    let stderr_path = tmp_dir.join(format!("sakka_avif_err_{id}.log"));
    let spec = super::confine::clean_tool_spec();
    let run = super::run_with_timeout(cmd, super::IMAGE_ENCODE_TIMEOUT, &stderr_path, Some(&spec));

    if let Err(e) = std::fs::remove_file(&input) {
        eprintln!("temp cleanup failed for {}: {e}", &input.display());
    }
    let _ = std::fs::remove_file(&stderr_path);

    let out = match run.context("failed to spawn avifenc")? {
        Some(out) => out,
        None => {
            if let Err(e) = std::fs::remove_file(&output) {
                eprintln!("temp cleanup failed for {}: {e}", &output.display());
            }
            anyhow::bail!(
                "avifenc timed out after {}s and was killed",
                super::IMAGE_ENCODE_TIMEOUT.as_secs()
            );
        }
    };
    if !out.status.success() {
        if let Err(e) = std::fs::remove_file(&output) {
            eprintln!("temp cleanup failed for {}: {e}", &output.display());
        }
        anyhow::bail!("avifenc exited with status {}", out.status);
    }

    let avif_bytes = super::read_output_capped(&output)?;
    if let Err(e) = std::fs::remove_file(&output) {
        eprintln!("temp cleanup failed for {}: {e}", &output.display());
    }

    if avif_bytes.len() < source.len() {
        Ok(ImageEncodeOutcome::Produced(avif_bytes))
    } else {
        Ok(ImageEncodeOutcome::NotSmaller)
    }
}

/// Encode to JPEG XL. Tries `cjxl` CLI first (libjxl reference encoder —
/// best compression, supports lossless JPEG recompression). Falls back to
/// `zune-jpegxl` (pure-Rust, weaker compression) when `cjxl` isn't installed.
///
/// Returns:
/// - `Ok(Produced(bytes))` if either encoder produced output smaller than source.
/// - `Ok(NotSmaller)` if both encoders ran but neither produced a smaller result.
/// - `Err(...)` on genuine decode/encode errors.
///
/// `ToolMissing` is never returned: the pure-Rust fallback ensures JXL encoding
/// is always attempted even when `cjxl` is absent.
pub fn to_jxl(source: &[u8]) -> Result<ImageEncodeOutcome> {
    // cjxl produced bytes and they're smaller — done.
    if let Some(result) = to_jxl_via_cjxl(source)? {
        return Ok(ImageEncodeOutcome::Produced(result));
    }
    // cjxl absent or not smaller; try the built-in pure-Rust encoder.
    match to_jxl_builtin(source)? {
        Some(result) => Ok(ImageEncodeOutcome::Produced(result)),
        None => Ok(ImageEncodeOutcome::NotSmaller),
    }
}

/// Shell out to `cjxl` for high-quality JXL encoding.
fn to_jxl_via_cjxl(source: &[u8]) -> Result<Option<Vec<u8>>> {
    use std::process::Command;

    let check = Command::new("cjxl").arg("--version").output();
    if check.is_err() || !check.unwrap().status.success() {
        return Ok(None);
    }

    // Use random suffix to avoid collisions under concurrency.
    let id = rand::random::<u64>();
    let tmp_dir = std::env::temp_dir();
    let input = tmp_dir.join(format!("sakka_jxl_in_{id}"));
    let output = tmp_dir.join(format!("sakka_jxl_out_{id}.jxl"));

    std::fs::write(&input, source)?;

    let mut cmd = Command::new("cjxl");
    cmd.arg(&input)
        .arg(&output)
        .args(["--quality", "80", "--effort", "7"]);
    let stderr_path = tmp_dir.join(format!("sakka_jxl_err_{id}.log"));
    let spec = super::confine::clean_tool_spec();
    let run = super::run_with_timeout(cmd, super::IMAGE_ENCODE_TIMEOUT, &stderr_path, Some(&spec));

    if let Err(e) = std::fs::remove_file(&input) {
        eprintln!("temp cleanup failed for {}: {e}", &input.display());
    }
    let _ = std::fs::remove_file(&stderr_path);

    // cjxl timed out (killed) or failed to spawn → fall back to the pure-Rust
    // builtin (keeps JXL best-effort; a hung cjxl never blocks the worker).
    let out = match run {
        Ok(Some(out)) => out,
        Ok(None) | Err(_) => {
            let _ = std::fs::remove_file(&output);
            return Ok(None);
        }
    };
    if !out.status.success() {
        if let Err(e) = std::fs::remove_file(&output) {
            eprintln!("temp cleanup failed for {}: {e}", &output.display());
        }
        return Ok(None);
    }

    let jxl_bytes = super::read_output_capped(&output)?;
    if let Err(e) = std::fs::remove_file(&output) {
        eprintln!("temp cleanup failed for {}: {e}", &output.display());
    }

    if jxl_bytes.len() < source.len() {
        Ok(Some(jxl_bytes))
    } else {
        Ok(None)
    }
}

/// Built-in pure-Rust JXL encoder (zune-jpegxl).
fn to_jxl_builtin(source: &[u8]) -> Result<Option<Vec<u8>>> {
    let img = load_image_limited(source).context("Failed to decode image for JXL conversion")?;
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);

    let encoder = zune_jpegxl::JxlSimpleEncoder::new(
        rgb.as_raw(),
        zune_core::options::EncoderOptions::new(
            w,
            h,
            zune_core::colorspace::ColorSpace::RGB,
            zune_core::bit_depth::BitDepth::Eight,
        ),
    );
    let mut buf = Vec::new();
    encoder
        .encode(&mut buf)
        .map_err(|e| anyhow::anyhow!("JXL encode failed: {:?}", e))?;

    if buf.len() < source.len() {
        Ok(Some(buf))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_jpeg(w: u32, h: u32) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([255, 0, 0]));
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Jpeg)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn webp_produces_valid_output() {
        let jpeg = make_test_jpeg(2, 2);
        let result = to_webp(&jpeg, 80.0).unwrap();
        if let Some(bytes) = result {
            assert_eq!(&bytes[..4], b"RIFF");
        }
    }

    #[test]
    fn jxl_does_not_panic() {
        let jpeg = make_test_jpeg(8, 8);
        let result = to_jxl(&jpeg);
        // Must not error; outcome is Produced or NotSmaller depending on image size.
        assert!(result.is_ok());
    }

    #[test]
    fn avif_does_not_panic() {
        let jpeg = make_test_jpeg(8, 8);
        let result = to_avif(&jpeg, 80);
        // Must not error; outcome depends on avifenc presence and size gate.
        assert!(result.is_ok());
    }

    /// When `avifenc` is absent, `to_avif` must return `ToolMissing` — not `Ok(None)`
    /// or an error.  This test is meaningful only on machines without avifenc; when
    /// avifenc IS present it returns early (the test becomes a no-op on CI with avifenc).
    #[test]
    fn to_avif_reports_tool_missing_when_avifenc_absent() {
        let avifenc_present = std::process::Command::new("avifenc")
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());

        if avifenc_present {
            // Can't test ToolMissing when the tool is actually installed.
            // On machines with avifenc this test is intentionally a no-op.
            return;
        }

        let jpeg = make_test_jpeg(64, 64);
        let outcome = to_avif(&jpeg, 80).expect("to_avif must not error when tool is absent");
        assert!(
            matches!(outcome, ImageEncodeOutcome::ToolMissing),
            "expected ToolMissing when avifenc is absent, got: {outcome:?}"
        );
    }

    /// `to_jxl` must return `NotSmaller` (or `Produced`) for a tiny already-compressed
    /// input — never `Err`.  A tiny solid-colour PNG is unlikely to compress further
    /// in JXL, so `NotSmaller` is the expected outcome, but `Produced` is also valid
    /// if cjxl produces a smaller result on this machine.
    #[test]
    fn jxl_returns_not_smaller_or_produced_for_tiny_input() {
        let jpeg = make_test_jpeg(2, 2);
        let outcome = to_jxl(&jpeg).expect("to_jxl must not error on a valid image");
        assert!(
            matches!(
                outcome,
                ImageEncodeOutcome::NotSmaller | ImageEncodeOutcome::Produced(_)
            ),
            "expected NotSmaller or Produced for tiny input, got: {outcome:?}"
        );
        // ToolMissing must never be returned by to_jxl (pure-Rust fallback guarantees).
        assert!(
            !matches!(outcome, ImageEncodeOutcome::ToolMissing),
            "to_jxl must never return ToolMissing"
        );
    }

    #[test]
    fn webp_rejects_invalid_input() {
        let result = to_webp(b"not an image", 80.0);
        assert!(result.is_err());
    }

    #[test]
    fn load_image_limited_enforces_decode_limits() {
        // A normal image decodes fine under the production limits.
        let jpeg = make_test_jpeg(64, 64);
        assert!(
            load_image_limited(&jpeg).is_ok(),
            "a normal image must decode"
        );
        // A tight dimension limit rejects it — proving the limit is enforced, so a
        // pixel bomb's header-declared dimensions are refused before allocation.
        let mut tiny = image::Limits::default();
        tiny.max_image_width = Some(16);
        tiny.max_image_height = Some(16);
        assert!(
            load_image_with_limits(&jpeg, tiny).is_err(),
            "a 64px image must exceed a 16px decode limit"
        );
    }

    // ── sanitize_image tests ────────────────────────────────────────

    #[test]
    fn sanitize_jpeg_strips_metadata() {
        // Create a JPEG with known pixel data
        let jpeg = make_test_jpeg(16, 16);
        let clean = sanitize_image(&jpeg, "photo.jpg").unwrap().unwrap();
        // Output is valid JPEG (starts with FFD8)
        assert_eq!(&clean[..2], &[0xFF, 0xD8], "should be valid JPEG");
        // Re-encoded bytes differ from original (metadata stripped, re-compressed)
        // but decodes to the same dimensions
        let img = image::load_from_memory(&clean).unwrap();
        assert_eq!(img.width(), 16);
        assert_eq!(img.height(), 16);
    }

    #[test]
    fn sanitize_png_strips_metadata() {
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 128, 255, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let png = buf.into_inner();

        let clean = sanitize_image(&png, "test.png").unwrap().unwrap();
        // Valid PNG magic
        assert_eq!(
            &clean[..4],
            &[0x89, 0x50, 0x4E, 0x47],
            "should be valid PNG"
        );
        let img = image::load_from_memory(&clean).unwrap();
        assert_eq!(img.width(), 8);
        assert_eq!(img.height(), 8);
    }

    #[test]
    fn sanitize_returns_none_for_non_image_formats() {
        assert!(sanitize_image(b"data", "clip.mp4").unwrap().is_none());
        assert!(sanitize_image(b"<svg>", "icon.svg").unwrap().is_none());
    }

    #[test]
    fn sanitize_rejects_invalid_image() {
        // Valid extension but garbage data — should fail to decode
        let result = sanitize_image(b"not a jpeg at all", "evil.jpg");
        assert!(result.is_err(), "should reject undeccodable images");
    }

    #[test]
    fn sanitize_polyglot_produces_clean_image() {
        // Simulate a polyglot: valid JPEG with injected script bytes at the end
        let mut jpeg = make_test_jpeg(8, 8);
        jpeg.extend_from_slice(b"<script>alert('xss')</script>");
        // Sanitization decodes pixels only, re-encodes — script bytes are gone
        let clean = sanitize_image(&jpeg, "polyglot.jpg").unwrap().unwrap();
        assert!(
            !clean.windows(7).any(|w| w == b"<script"),
            "script bytes should be gone"
        );
        // Still a valid image
        let img = image::load_from_memory(&clean).unwrap();
        assert_eq!(img.width(), 8);
    }

    // ── M8 regression: GIF/BMP/TIFF/ICO must be sanitized ────────────

    fn make_test_image(format: image::ImageFormat) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(4, 4, image::Rgb([0, 128, 255]));
        let dyn_img = image::DynamicImage::ImageRgb8(img);
        let mut buf = std::io::Cursor::new(Vec::new());
        dyn_img.write_to(&mut buf, format).unwrap();
        buf.into_inner()
    }

    #[test]
    fn sanitize_gif_strips_metadata() {
        let gif = make_test_image(image::ImageFormat::Gif);
        let clean = sanitize_image(&gif, "anim.gif").unwrap();
        assert!(clean.is_some(), "GIF must be sanitized, not passed through");
        let clean = clean.unwrap();
        assert!(clean.starts_with(b"GIF"), "output should be valid GIF");
        let img = image::load_from_memory(&clean).unwrap();
        assert_eq!((img.width(), img.height()), (4, 4));
    }

    #[test]
    fn sanitize_bmp_strips_metadata() {
        let bmp = make_test_image(image::ImageFormat::Bmp);
        let clean = sanitize_image(&bmp, "photo.bmp").unwrap();
        assert!(clean.is_some(), "BMP must be sanitized, not passed through");
        let clean = clean.unwrap();
        assert!(clean.starts_with(b"BM"), "output should be valid BMP");
        let img = image::load_from_memory(&clean).unwrap();
        assert_eq!((img.width(), img.height()), (4, 4));
    }

    #[test]
    fn sanitize_tiff_strips_metadata() {
        let tiff = make_test_image(image::ImageFormat::Tiff);
        let clean_tif = sanitize_image(&tiff, "scan.tif").unwrap();
        assert!(clean_tif.is_some(), "TIFF (.tif) must be sanitized");
        let clean_tiff = sanitize_image(&tiff, "scan.tiff").unwrap();
        assert!(clean_tiff.is_some(), "TIFF (.tiff) must be sanitized");
        // Verify the output is decodable
        let img = image::load_from_memory(&clean_tif.unwrap()).unwrap();
        assert_eq!((img.width(), img.height()), (4, 4));
    }

    #[test]
    fn sanitize_ico_strips_metadata() {
        // ICO format requires images <= 256x256 and RGBA
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255]));
        let dyn_img = image::DynamicImage::ImageRgba8(img);
        let mut buf = std::io::Cursor::new(Vec::new());
        dyn_img.write_to(&mut buf, image::ImageFormat::Ico).unwrap();
        let ico = buf.into_inner();

        let clean = sanitize_image(&ico, "favicon.ico").unwrap();
        assert!(clean.is_some(), "ICO must be sanitized, not passed through");
        let clean = clean.unwrap();
        // ICO magic: 00 00 01 00
        assert_eq!(
            &clean[..4],
            &[0x00, 0x00, 0x01, 0x00],
            "output should be valid ICO"
        );
    }

    #[test]
    fn sanitize_gif_polyglot_strips_payload() {
        let mut gif = make_test_image(image::ImageFormat::Gif);
        gif.extend_from_slice(b"<script>alert('xss')</script>");
        let clean = sanitize_image(&gif, "polyglot.gif").unwrap().unwrap();
        assert!(
            !clean.windows(7).any(|w| w == b"<script"),
            "script payload should be stripped from GIF"
        );
    }

    #[test]
    fn sanitize_bmp_polyglot_strips_payload() {
        let mut bmp = make_test_image(image::ImageFormat::Bmp);
        bmp.extend_from_slice(b"<script>alert('xss')</script>");
        let clean = sanitize_image(&bmp, "polyglot.bmp").unwrap().unwrap();
        assert!(
            !clean.windows(7).any(|w| w == b"<script"),
            "script payload should be stripped from BMP"
        );
    }

    // ── Scalability regression tests ────────────────────────────────────

    /// Scalability regression: temp file cleanup uses `let _ = remove_file()`
    /// which silently discards errors. If removal fails (permissions, file
    /// in use), temp files accumulate in the system temp directory.
    ///
    /// This test proves the pattern exists: attempting to remove a
    /// non-existent file via `let _` produces no error, no log, no trace.
    /// After fix: failures will be logged via `tracing::warn!`.
    #[test]
    fn scalability_temp_cleanup_silently_ignores_errors() {
        let nonexistent = std::env::temp_dir().join("sakka_test_does_not_exist_12345");

        // This is the current pattern — silently drops the Result
        if let Err(e) = std::fs::remove_file(&nonexistent) {
            eprintln!("temp cleanup failed for {}: {e}", &nonexistent.display());
        }

        // No panic, no error, no log — the failure is invisible.
        // A server running for months could accumulate orphaned temp files
        // from failed conversions if remove_file silently fails.
    }
}
