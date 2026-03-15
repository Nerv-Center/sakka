//! Image format conversion: JPEG/PNG → JPEG XL + WebP.
//!
//! Converted variants are stored alongside originals in a `.variants/`
//! subdirectory to keep the media dir clean.  The server uses content
//! negotiation to serve the best format the browser accepts.

use anyhow::{Context, Result};

/// Which source formats we'll convert.
pub fn is_convertible(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
}

/// Encode raw pixels to JPEG XL using zune-jpegxl.
/// Returns `None` if the result is larger than the original.
/// Encode to JPEG XL.  Tries `cjxl` CLI first (libjxl reference encoder —
/// best compression, supports lossless JPEG recompression).  Falls back to
/// `zune-jpegxl` (MIT, built-in, weaker compression) when `cjxl` isn't
/// installed.  Returns `None` if the result is larger than the original.
pub fn to_jxl(source: &[u8]) -> Result<Option<Vec<u8>>> {
    // Try cjxl first — it produces much better output and supports
    // lossless JPEG recompression (no pixel decode/re-encode needed).
    if let Some(result) = to_jxl_via_cjxl(source)? {
        return Ok(Some(result));
    }

    // Fallback: pure-Rust encoder (weaker compression, no JPEG recompression)
    to_jxl_builtin(source)
}

/// Shell out to `cjxl` for high-quality JXL encoding.
/// Returns `Ok(None)` if cjxl isn't installed or the output is larger.
fn to_jxl_via_cjxl(source: &[u8]) -> Result<Option<Vec<u8>>> {
    use std::process::{Command, Stdio};

    // Quick check: is cjxl on PATH?
    let check = Command::new("cjxl").arg("--version").output();
    if check.is_err() || !check.unwrap().status.success() {
        return Ok(None); // not installed
    }

    let tmp_dir = std::env::temp_dir();
    let input = tmp_dir.join("sakka_jxl_in");
    let output = tmp_dir.join("sakka_jxl_out.jxl");

    std::fs::write(&input, source)?;

    // cjxl auto-detects JPEG input and uses lossless recompression.
    // For non-JPEG (PNG), -q 80 gives good lossy compression.
    let status = Command::new("cjxl")
        .arg(&input)
        .arg(&output)
        .args(["--quality", "80", "--effort", "7"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    // Clean up input immediately
    let _ = std::fs::remove_file(&input);

    let Ok(status) = status else {
        return Ok(None);
    };
    if !status.success() {
        let _ = std::fs::remove_file(&output);
        return Ok(None);
    }

    let jxl_bytes = std::fs::read(&output)?;
    let _ = std::fs::remove_file(&output);

    if jxl_bytes.len() < source.len() {
        Ok(Some(jxl_bytes))
    } else {
        Ok(None)
    }
}

/// Built-in pure-Rust JXL encoder (zune-jpegxl).  Decent but not as good
/// as libjxl — no JPEG recompression, simpler entropy coding.
fn to_jxl_builtin(source: &[u8]) -> Result<Option<Vec<u8>>> {
    let img = image::load_from_memory(source)
        .context("Failed to decode image for JXL conversion")?;
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);

    let encoder = zune_jpegxl::JxlSimpleEncoder::new(
        rgb.as_raw(),
        zune_core::options::EncoderOptions::new(w, h, zune_core::colorspace::ColorSpace::RGB, zune_core::bit_depth::BitDepth::Eight),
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

/// Encode raw pixels to WebP using libwebp.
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

/// The directory name inside media/ where variants are stored.
pub const VARIANTS_DIR: &str = ".variants";

/// Given a media filename, return the variant filenames.
/// E.g. `"photo.jpg"` → `(".variants/photo.jpg.jxl", ".variants/photo.jpg.webp")`
/// For scoped paths: `"blog/photo.jpg"` → `("blog/.variants/photo.jpg.jxl", ...)`
pub fn variant_paths(filename: &str) -> (String, String) {
    if let Some((dir, name)) = filename.rsplit_once('/') {
        (
            format!("{}/{}/{}.jxl", dir, VARIANTS_DIR, name),
            format!("{}/{}/{}.webp", dir, VARIANTS_DIR, name),
        )
    } else {
        (
            format!("{}/{}.jxl", VARIANTS_DIR, filename),
            format!("{}/{}.webp", VARIANTS_DIR, filename),
        )
    }
}

/// Generate JXL and WebP variants for an image, returning the bytes for each.
/// Intended to be called from a blocking context (e.g. `spawn_blocking`).
pub fn generate_variants(source: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let jxl = to_jxl(source).ok().flatten();
    let webp = to_webp(source, 80.0).ok().flatten();
    (jxl, webp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_convertible_accepts_jpeg_png() {
        assert!(is_convertible("photo.jpg"));
        assert!(is_convertible("PHOTO.JPEG"));
        assert!(is_convertible("image.png"));
        assert!(is_convertible("image.PNG"));
    }

    #[test]
    fn is_convertible_rejects_other() {
        assert!(!is_convertible("doc.pdf"));
        assert!(!is_convertible("icon.svg"));
        assert!(!is_convertible("video.mp4"));
        assert!(!is_convertible("photo.webp"));
        assert!(!is_convertible("photo.jxl"));
    }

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

    #[test]
    fn to_webp_produces_valid_output() {
        // Create a minimal 2x2 red JPEG
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([255, 0, 0]));
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Jpeg)
            .unwrap();
        let jpeg_bytes = buf.into_inner();

        let result = to_webp(&jpeg_bytes, 80.0).unwrap();
        // Tiny images may not compress smaller, so either Some or None is OK
        if let Some(webp_bytes) = result {
            // WebP files start with RIFF
            assert_eq!(&webp_bytes[..4], b"RIFF");
        }
    }

    #[test]
    fn to_jxl_produces_valid_output() {
        // Create a minimal 8x8 red JPEG (JXL needs at least some pixels)
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0]));
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Jpeg)
            .unwrap();
        let jpeg_bytes = buf.into_inner();

        let result = to_jxl(&jpeg_bytes);
        // JXL encoding may fail or produce larger output for tiny images — that's OK
        assert!(result.is_ok());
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

            #[test]
            fn is_convertible_never_panics(s in "\\PC*") {
                let _ = is_convertible(&s);
            }

            #[test]
            fn is_convertible_only_jpeg_png(ext in "[a-z]{1,5}") {
                let name = format!("file.{}", ext);
                let expected = ["jpg", "jpeg", "png"].contains(&ext.as_str());
                prop_assert_eq!(is_convertible(&name), expected,
                    "ext={} expected={}", ext, expected);
            }
        }
    }
}
