//! Where sakka stores the variants of a media file: beside the source, in a
//! `.variants` directory. These functions only format paths; callers validate
//! the source path before any filesystem access.

/// The directory name inside media/ where variants are stored.
pub const VARIANTS_DIR: &str = ".variants";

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

/// Variant path for a rendered Blender frame.
///
/// The path sits inside [`VARIANTS_DIR`] alongside the source `.blend`,
/// using the frame number (zero-padded to 4 digits) and the lowercased format
/// extension.
///
/// # Examples
/// ```
/// # use sakka_media::variants::blender_variant_path;
/// assert_eq!(blender_variant_path("hero.blend", 1, "png"),  ".variants/hero.blend.f0001.png");
/// assert_eq!(blender_variant_path("films/shot.blend", 12, "png"), "films/.variants/shot.blend.f0012.png");
/// ```
pub fn blender_variant_path(filename: &str, frame: i64, format: &str) -> String {
    let ext = format.to_lowercase();
    if let Some((dir, name)) = filename.rsplit_once('/') {
        format!("{}/{}/{}.f{:04}.{}", dir, VARIANTS_DIR, name, frame, ext)
    } else {
        format!("{}/{}.f{:04}.{}", VARIANTS_DIR, filename, frame, ext)
    }
}

/// Variant path for a video thumbnail.
/// E.g. `"clip.mp4"` → `".variants/clip.mp4.thumb.jpg"`
pub fn thumbnail_path(filename: &str) -> String {
    if let Some((dir, name)) = filename.rsplit_once('/') {
        format!("{}/{}/{}.thumb.jpg", dir, VARIANTS_DIR, name)
    } else {
        format!("{}/{}.thumb.jpg", VARIANTS_DIR, filename)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn blender_variant_path_flat() {
        assert_eq!(
            blender_variant_path("hero.blend", 1, "png"),
            ".variants/hero.blend.f0001.png"
        );
    }

    #[test]
    fn blender_variant_path_scoped() {
        assert_eq!(
            blender_variant_path("films/shot.blend", 12, "png"),
            "films/.variants/shot.blend.f0012.png"
        );
    }

    #[test]
    fn blender_variant_path_jpeg() {
        assert_eq!(
            blender_variant_path("renders/scene.blend", 100, "jpeg"),
            "renders/.variants/scene.blend.f0100.jpeg"
        );
    }

    #[test]
    fn blender_variant_path_format_case_insensitive() {
        // format is always lowercased in the output path
        assert_eq!(
            blender_variant_path("shot.blend", 5, "PNG"),
            ".variants/shot.blend.f0005.png"
        );
    }

    #[test]
    fn blender_variant_path_zero_padded_frame() {
        // frame 0 gets four zeros
        assert_eq!(
            blender_variant_path("a.blend", 0, "png"),
            ".variants/a.blend.f0000.png"
        );
        // large frame numbers are not truncated
        assert_eq!(
            blender_variant_path("a.blend", 9999, "png"),
            ".variants/a.blend.f9999.png"
        );
        assert_eq!(
            blender_variant_path("a.blend", 10000, "png"),
            ".variants/a.blend.f10000.png"
        );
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

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn image_variant_paths_always_contain_variants_dir(name in "[a-z]{1,20}\\.[a-z]{2,4}") {
                let ImageVariantPaths { jxl, webp, .. } = image_variant_paths(&name);
                prop_assert!(jxl.contains(VARIANTS_DIR));
                prop_assert!(webp.contains(VARIANTS_DIR));
            }

            #[test]
            fn image_variant_paths_end_with_correct_extension(name in "[a-z]{1,20}\\.[a-z]{2,4}") {
                let ImageVariantPaths { jxl, webp, .. } = image_variant_paths(&name);
                prop_assert!(jxl.ends_with(".jxl"), "jxl path: {}", jxl);
                prop_assert!(webp.ends_with(".webp"), "webp path: {}", webp);
            }

            #[test]
            fn image_variant_paths_scoped_preserve_directory(
                dir in "[a-z]{1,10}",
                file in "[a-z]{1,10}\\.[a-z]{2,4}"
            ) {
                let name = format!("{}/{}", dir, file);
                let ImageVariantPaths { jxl, webp, .. } = image_variant_paths(&name);
                prop_assert!(jxl.starts_with(&format!("{}/", dir)), "jxl: {}", jxl);
                prop_assert!(webp.starts_with(&format!("{}/", dir)), "webp: {}", webp);
            }
        }
    }
}
