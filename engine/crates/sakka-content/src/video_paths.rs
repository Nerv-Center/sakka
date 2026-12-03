//! Stable output paths shared by video rendering and transcoding.
//! Callers validate media paths before filesystem access.

/// Variant path for a transcoded video. `format` is `"mp4"` or `"av1"`.
///
/// - `("clip.mkv", "mp4")` → `".variants/clip.mkv.mp4"`
/// - `("blog/clip.mkv", "mp4")` → `"blog/.variants/clip.mkv.mp4"`
/// - `("blog/clip.mkv", "av1")` → `"blog/.variants/clip.mkv.av1.mp4"`
///
/// Places the variant beside its source in a `.variants` directory. This only
/// formats a path; callers must validate the source before filesystem access.
pub fn video_variant_path(filename: &str, format: &str) -> String {
    let ext = if format == "av1" { "av1.mp4" } else { "mp4" };
    if let Some((dir, name)) = filename.rsplit_once('/') {
        format!("{dir}/.variants/{name}.{ext}")
    } else {
        format!(".variants/{filename}.{ext}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_variant_path_flat_mp4() {
        assert_eq!(
            video_variant_path("clip.mkv", "mp4"),
            ".variants/clip.mkv.mp4"
        );
    }

    #[test]
    fn video_variant_path_flat_av1() {
        assert_eq!(
            video_variant_path("clip.mkv", "av1"),
            ".variants/clip.mkv.av1.mp4"
        );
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
}
