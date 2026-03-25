//! Image format encoders: WebP, JXL.
//!
//! Each encoder takes raw source bytes (JPEG/PNG) and returns the encoded
//! output, or `None` if the result would be larger than the original.

use anyhow::{Context, Result};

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

    let tmp_dir = std::env::temp_dir();
    let input = tmp_dir.join("sakka_jxl_in");
    let output = tmp_dir.join("sakka_jxl_out.jxl");

    std::fs::write(&input, source)?;

    let status = Command::new("cjxl")
        .arg(&input)
        .arg(&output)
        .args(["--quality", "80", "--effort", "7"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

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
    fn webp_rejects_invalid_input() {
        let result = to_webp(b"not an image", 80.0);
        assert!(result.is_err());
    }
}
