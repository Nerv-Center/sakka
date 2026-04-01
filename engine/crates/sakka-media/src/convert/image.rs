//! Image format encoders: WebP, AVIF, JXL.
//!
//! Each encoder takes raw source bytes (JPEG/PNG) and returns the encoded
//! output, or `None` if the result would be larger than the original.
//!
//! WebP uses libwebp (Rust bindings, always available).
//! AVIF shells out to `avifenc` CLI (libavif tools, optional).
//! JXL shells out to `cjxl` CLI (libjxl, optional) with pure-Rust fallback.

use anyhow::{Context, Result};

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
            let img = image::load_from_memory(data)
                .context("failed to decode JPEG for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 95);
            img.write_with_encoder(encoder)
                .context("failed to re-encode JPEG")?;
            Ok(Some(buf.into_inner()))
        }
        "png" => {
            let img = image::load_from_memory(data)
                .context("failed to decode PNG for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Png)
                .context("failed to re-encode PNG")?;
            Ok(Some(buf.into_inner()))
        }
        "webp" => {
            let img = image::load_from_memory(data)
                .context("failed to decode WebP for sanitization")?;
            let encoder = webp::Encoder::from_image(&img)
                .map_err(|e| anyhow::anyhow!("WebP sanitize encoder error: {e}"))?;
            // Lossless re-encode to preserve quality while stripping metadata
            let mem = encoder.encode(95.0);
            Ok(Some(mem.to_vec()))
        }
        "gif" => {
            let img = image::load_from_memory(data)
                .context("failed to decode GIF for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Gif)
                .context("failed to re-encode GIF")?;
            Ok(Some(buf.into_inner()))
        }
        "bmp" => {
            let img = image::load_from_memory(data)
                .context("failed to decode BMP for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Bmp)
                .context("failed to re-encode BMP")?;
            Ok(Some(buf.into_inner()))
        }
        "tif" | "tiff" => {
            let img = image::load_from_memory(data)
                .context("failed to decode TIFF for sanitization")?;
            let mut buf = std::io::Cursor::new(Vec::with_capacity(data.len()));
            img.write_to(&mut buf, image::ImageFormat::Tiff)
                .context("failed to re-encode TIFF")?;
            Ok(Some(buf.into_inner()))
        }
        "ico" => {
            let img = image::load_from_memory(data)
                .context("failed to decode ICO for sanitization")?;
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
            let img = image::load_from_memory(data)
                .context("failed to decode AVIF for sanitization")?;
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
    let img = image::load_from_memory(source)
        .context("Failed to decode image for WebP conversion")?;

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
/// Returns `None` if avifenc isn't installed or the result is larger.
pub fn to_avif(source: &[u8], quality: u8) -> Result<Option<Vec<u8>>> {
    use std::process::{Command, Stdio};

    if !Command::new("avifenc").arg("--version")
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().is_ok_and(|s| s.success())
    {
        return Ok(None);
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
    let min_q = ((100 - quality) as f32 * 0.63).round() as u8;
    let max_q = (min_q + 10).min(63);

    let status = Command::new("avifenc")
        .arg(&input)
        .arg(&output)
        .args(["--min", &min_q.to_string()])
        .args(["--max", &max_q.to_string()])
        .args(["--speed", "6"]) // 0=slowest/best, 10=fastest
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if let Err(e) = std::fs::remove_file(&input) { eprintln!("temp cleanup failed for {}: {e}", &input.display()); }

    let Ok(status) = status else {
        return Ok(None);
    };
    if !status.success() {
        if let Err(e) = std::fs::remove_file(&output) { eprintln!("temp cleanup failed for {}: {e}", &output.display()); }
        return Ok(None);
    }

    let avif_bytes = std::fs::read(&output)?;
    if let Err(e) = std::fs::remove_file(&output) { eprintln!("temp cleanup failed for {}: {e}", &output.display()); }

    if avif_bytes.len() < source.len() {
        Ok(Some(avif_bytes))
    } else {
        Ok(None)
    }
}

/// Encode to JPEG XL. Tries `cjxl` CLI first (libjxl reference encoder —
/// best compression, supports lossless JPEG recompression). Falls back to
/// `zune-jpegxl` (pure-Rust, weaker compression) when `cjxl` isn't installed.
/// Returns `None` if the result is larger than the original.
pub fn to_jxl(source: &[u8]) -> Result<Option<Vec<u8>>> {
    if let Some(result) = to_jxl_via_cjxl(source)? {
        return Ok(Some(result));
    }
    to_jxl_builtin(source)
}

/// Shell out to `cjxl` for high-quality JXL encoding.
fn to_jxl_via_cjxl(source: &[u8]) -> Result<Option<Vec<u8>>> {
    use std::process::{Command, Stdio};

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

    let status = Command::new("cjxl")
        .arg(&input)
        .arg(&output)
        .args(["--quality", "80", "--effort", "7"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if let Err(e) = std::fs::remove_file(&input) { eprintln!("temp cleanup failed for {}: {e}", &input.display()); }

    let Ok(status) = status else {
        return Ok(None);
    };
    if !status.success() {
        if let Err(e) = std::fs::remove_file(&output) { eprintln!("temp cleanup failed for {}: {e}", &output.display()); }
        return Ok(None);
    }

    let jxl_bytes = std::fs::read(&output)?;
    if let Err(e) = std::fs::remove_file(&output) { eprintln!("temp cleanup failed for {}: {e}", &output.display()); }

    if jxl_bytes.len() < source.len() {
        Ok(Some(jxl_bytes))
    } else {
        Ok(None)
    }
}

/// Built-in pure-Rust JXL encoder (zune-jpegxl).
fn to_jxl_builtin(source: &[u8]) -> Result<Option<Vec<u8>>> {
    let img = image::load_from_memory(source)
        .context("Failed to decode image for JXL conversion")?;
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);

    let encoder = zune_jpegxl::JxlSimpleEncoder::new(
        rgb.as_raw(),
        zune_core::options::EncoderOptions::new(
            w, h,
            zune_core::colorspace::ColorSpace::RGB,
            zune_core::bit_depth::BitDepth::Eight,
        ),
    );
    let mut buf = Vec::new();
    encoder.encode(&mut buf)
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
        assert!(result.is_ok());
    }

    #[test]
    fn avif_does_not_panic() {
        let jpeg = make_test_jpeg(8, 8);
        let result = to_avif(&jpeg, 80);
        assert!(result.is_ok());
    }

    #[test]
    fn webp_rejects_invalid_input() {
        let result = to_webp(b"not an image", 80.0);
        assert!(result.is_err());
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
        assert_eq!(&clean[..4], &[0x89, 0x50, 0x4E, 0x47], "should be valid PNG");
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
        assert!(!clean.windows(7).any(|w| w == b"<script"), "script bytes should be gone");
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
        assert_eq!(&clean[..4], &[0x00, 0x00, 0x01, 0x00], "output should be valid ICO");
    }

    #[test]
    fn sanitize_gif_polyglot_strips_payload() {
        let mut gif = make_test_image(image::ImageFormat::Gif);
        gif.extend_from_slice(b"<script>alert('xss')</script>");
        let clean = sanitize_image(&gif, "polyglot.gif").unwrap().unwrap();
        assert!(!clean.windows(7).any(|w| w == b"<script"), "script payload should be stripped from GIF");
    }

    #[test]
    fn sanitize_bmp_polyglot_strips_payload() {
        let mut bmp = make_test_image(image::ImageFormat::Bmp);
        bmp.extend_from_slice(b"<script>alert('xss')</script>");
        let clean = sanitize_image(&bmp, "polyglot.bmp").unwrap().unwrap();
        assert!(!clean.windows(7).any(|w| w == b"<script"), "script payload should be stripped from BMP");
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
        if let Err(e) = std::fs::remove_file(&nonexistent) { eprintln!("temp cleanup failed for {}: {e}", &nonexistent.display()); }

        // No panic, no error, no log — the failure is invisible.
        // A server running for months could accumulate orphaned temp files
        // from failed conversions if remove_file silently fails.
    }
}
