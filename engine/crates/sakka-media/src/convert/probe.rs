//! Media type detection from filename extension.

/// Broad classification of media files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    Other,
}

/// Detect the media kind from a filename extension.
pub fn detect(filename: &str) -> MediaKind {
    let lower = filename.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");

    match ext {
        // Images
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "jxl"
        | "bmp" | "tiff" | "tif" | "ico" | "svg" => MediaKind::Image,

        // Video
        "mp4" | "webm" | "mkv" | "mov" | "avi" | "flv" | "wmv"
        | "m4v" | "ogv" | "3gp" => MediaKind::Video,

        // Audio
        "mp3" | "ogg" | "wav" | "flac" | "aac" | "m4a" | "wma"
        | "opus" => MediaKind::Audio,

        _ => MediaKind::Other,
    }
}

/// Check whether a source image can be converted to modern formats.
/// Only raster formats with broad decoder support qualify.
pub fn is_image_convertible(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
}

/// Check whether a video file can be processed by ffmpeg.
pub fn is_video_convertible(filename: &str) -> bool {
    matches!(detect(filename), MediaKind::Video)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_images() {
        assert_eq!(detect("photo.jpg"), MediaKind::Image);
        assert_eq!(detect("PHOTO.JPEG"), MediaKind::Image);
        assert_eq!(detect("image.png"), MediaKind::Image);
        assert_eq!(detect("anim.gif"), MediaKind::Image);
        assert_eq!(detect("icon.svg"), MediaKind::Image);
        assert_eq!(detect("modern.avif"), MediaKind::Image);
        assert_eq!(detect("modern.webp"), MediaKind::Image);
    }

    #[test]
    fn detect_video() {
        assert_eq!(detect("clip.mp4"), MediaKind::Video);
        assert_eq!(detect("screen.webm"), MediaKind::Video);
        assert_eq!(detect("MOVIE.MKV"), MediaKind::Video);
    }

    #[test]
    fn detect_audio() {
        assert_eq!(detect("song.mp3"), MediaKind::Audio);
        assert_eq!(detect("track.flac"), MediaKind::Audio);
        assert_eq!(detect("voice.ogg"), MediaKind::Audio);
    }

    #[test]
    fn detect_other() {
        assert_eq!(detect("doc.pdf"), MediaKind::Other);
        assert_eq!(detect("font.woff2"), MediaKind::Other);
        assert_eq!(detect("archive.zip"), MediaKind::Other);
        assert_eq!(detect("noext"), MediaKind::Other);
    }

    #[test]
    fn convertible_images() {
        assert!(is_image_convertible("photo.jpg"));
        assert!(is_image_convertible("PHOTO.JPEG"));
        assert!(is_image_convertible("image.png"));
        assert!(!is_image_convertible("icon.svg"));
        assert!(!is_image_convertible("photo.webp"));
        assert!(!is_image_convertible("video.mp4"));
    }

    #[test]
    fn convertible_video() {
        assert!(is_video_convertible("clip.mp4"));
        assert!(is_video_convertible("screen.webm"));
        assert!(!is_video_convertible("photo.jpg"));
        assert!(!is_video_convertible("doc.pdf"));
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn detect_never_panics(s in "\\PC*") {
                let _ = detect(&s);
            }

            #[test]
            fn is_image_convertible_never_panics(s in "\\PC*") {
                let _ = is_image_convertible(&s);
            }

            #[test]
            fn is_image_convertible_only_jpeg_png(ext in "[a-z]{1,5}") {
                let name = format!("file.{}", ext);
                let expected = ["jpg", "jpeg", "png"].contains(&ext.as_str());
                prop_assert_eq!(is_image_convertible(&name), expected,
                    "ext={} expected={}", ext, expected);
            }
        }
    }
}
