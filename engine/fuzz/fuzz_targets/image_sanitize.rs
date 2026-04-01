//! Fuzz the image sanitizer (EXIF stripping + re-encoding).
//!
//! Feeds random bytes as if they were uploaded image files. The decoder
//! must handle malformed data gracefully — returning an error, never
//! panicking. Tests all supported image formats.

#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Each format has a different decoder path — fuzz all of them.
    let _ = sakka_media::convert::sanitize_image(data, "fuzz.jpg");
    let _ = sakka_media::convert::sanitize_image(data, "fuzz.png");
    let _ = sakka_media::convert::sanitize_image(data, "fuzz.webp");
    let _ = sakka_media::convert::sanitize_image(data, "fuzz.gif");
    let _ = sakka_media::convert::sanitize_image(data, "fuzz.bmp");
    let _ = sakka_media::convert::sanitize_image(data, "fuzz.tiff");
    let _ = sakka_media::convert::sanitize_image(data, "fuzz.ico");
});
