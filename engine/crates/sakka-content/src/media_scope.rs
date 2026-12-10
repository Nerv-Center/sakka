//! Media filename scope, cover sources and variant-row lookup order. Shared by
//! storage, the job store, and readers of media and content.

/// Check if a filename uses a space-scoped path: `{space-slug}/filename.ext`.
/// Allows exactly one level of nesting where the prefix is a valid slug
/// (lowercase alphanumeric, hyphens, underscores — no dots, no spaces).
pub fn is_scoped_path(name: &str) -> bool {
    let Some((prefix, rest)) = name.split_once('/') else {
        return false;
    };
    // Prefix must be a valid slug: non-empty, alphanumeric + hyphens + underscores.
    // Reject _meta (handled by is_meta_path) and any prefix starting with '_'.
    if prefix.is_empty()
        || prefix.starts_with('_')
        || !prefix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return false;
    }
    // Rest must be a simple filename: non-empty, no slashes, no backslashes,
    // no null bytes, doesn't start with '.'
    if rest.is_empty()
        || rest.contains('/')
        || rest.contains('\\')
        || rest.contains('\0')
        || rest.starts_with('.')
    {
        return false;
    }
    true
}

/// Extract the space prefix from a scoped path, if any.
/// Returns `Some("blog")` for `"blog/photo.png"`, `None` for `"photo.png"`.
pub fn scoped_prefix(name: &str) -> Option<&str> {
    if is_scoped_path(name) {
        name.split_once('/').map(|(prefix, _)| prefix)
    } else {
        None
    }
}

/// A name in the `_meta/` system folder, which allows subdirectories.
pub fn is_meta_path(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("_meta/") else {
        return false;
    };
    !rest.is_empty()
        && !rest.contains(['\\', '\0'])
        && rest
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

/// Map a media path to the media-row filename candidates the privacy gate must
/// check, in priority order.
///
/// For a `.avif`/`.webp`/`.jxl` path the **literal path comes first**: such a
/// file can be an uploaded ORIGINAL carrying its own (possibly `is_private`)
/// media row, not only a variant derived from a `.png`/`.jpg` original. If the
/// literal path is omitted, the gate looks up only the `.png`/`.jpg` originals,
/// misses the real row for an uploaded `.webp`/`.avif` original, and falls
/// through to serve it with no privacy check. The `.png`/`.jpg` candidates
/// follow for the derived-variant case (the source extension isn't recoverable
/// from a variant alone). Callers try each in turn and stop at the first row.
///
/// For any other path, returns a single-element vec with the path itself.
pub fn canonical_filename_for_variant(path: &str) -> Vec<String> {
    let lower = path.to_ascii_lowercase();
    for variant_ext in &[".avif", ".webp", ".jxl"] {
        if lower.ends_with(variant_ext) {
            let stem = &path[..path.len() - variant_ext.len()];
            return vec![
                path.to_string(),
                format!("{}.png", stem),
                format!("{}.jpg", stem),
            ];
        }
    }
    vec![path.to_string()]
}

/// Where a cover named `name` comes from, for a page in `page_space`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSource<'a> {
    /// A file of the page's own space.
    OwnSpace,
    /// A file of another space, named here.
    OtherSpace(&'a str),
    /// A plain file name without a space.
    PlainName,
    /// A file in the unscoped metadata folder.
    Meta,
    /// Any other name: more path parts, `..`, a leading dot, or empty.
    Unusable,
}

/// The source of the cover `name` for a page in `page_space`. A page shows
/// a cover of its own space, of a space anyone can read, a plain name or a
/// file in the metadata folder;
/// the caller decides whether an [`CoverSource::OtherSpace`] is readable by
/// everyone.
pub fn cover_source<'a>(name: &'a str, page_space: &str) -> CoverSource<'a> {
    match scoped_prefix(name) {
        Some(space) if space == page_space => CoverSource::OwnSpace,
        Some(space) => CoverSource::OtherSpace(space),
        None if is_meta_path(name) => CoverSource::Meta,
        None if !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0']) => {
            CoverSource::PlainName
        }
        None => CoverSource::Unusable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legacy_meta_cover_has_an_usable_source() {
        assert_eq!(
            cover_source("_meta/covers/wiki.jpg", "wiki"),
            CoverSource::Meta
        );
    }

    #[test]
    fn cover_source_names_where_a_cover_comes_from() {
        assert_eq!(cover_source("blog/a.png", "blog"), CoverSource::OwnSpace);
        assert_eq!(
            cover_source("wiki/a.png", "blog"),
            CoverSource::OtherSpace("wiki")
        );
        assert_eq!(cover_source("a.png", "blog"), CoverSource::PlainName);
        assert_eq!(
            cover_source("_meta/categories/icon.png", "blog"),
            CoverSource::Meta
        );
        for name in ["blog/../wiki/a.png", ".hidden.png", ""] {
            assert_eq!(
                cover_source(name, "blog"),
                CoverSource::Unusable,
                "{name:?}"
            );
        }
    }
}

#[cfg(test)]
mod canonical_variant_tests {
    use super::canonical_filename_for_variant;

    #[test]
    fn original_returned_as_is_for_png() {
        assert_eq!(
            canonical_filename_for_variant("notes/cover.png"),
            vec!["notes/cover.png".to_string()]
        );
    }

    #[test]
    fn original_returned_as_is_for_jpg() {
        assert_eq!(
            canonical_filename_for_variant("blog/photo.jpg"),
            vec!["blog/photo.jpg".to_string()]
        );
    }

    #[test]
    fn avif_variant_returns_literal_then_png_and_jpg_candidates() {
        // Literal first so an uploaded `.avif` ORIGINAL's own (private) row is
        // found by the gate; the .png/.jpg originals follow for true variants.
        assert_eq!(
            canonical_filename_for_variant("notes/cover.avif"),
            vec![
                "notes/cover.avif".to_string(),
                "notes/cover.png".to_string(),
                "notes/cover.jpg".to_string(),
            ]
        );
    }

    #[test]
    fn webp_variant_returns_literal_then_png_and_jpg_candidates() {
        assert_eq!(
            canonical_filename_for_variant("blog/photo.webp"),
            vec![
                "blog/photo.webp".to_string(),
                "blog/photo.png".to_string(),
                "blog/photo.jpg".to_string(),
            ]
        );
    }

    #[test]
    fn jxl_variant_returns_literal_then_png_and_jpg_candidates() {
        assert_eq!(
            canonical_filename_for_variant("notes/cover.jxl"),
            vec![
                "notes/cover.jxl".to_string(),
                "notes/cover.png".to_string(),
                "notes/cover.jpg".to_string(),
            ]
        );
    }

    #[test]
    fn unscoped_variant_resolves() {
        assert_eq!(
            canonical_filename_for_variant("photo.avif"),
            vec![
                "photo.avif".to_string(),
                "photo.png".to_string(),
                "photo.jpg".to_string(),
            ]
        );
    }

    #[test]
    fn unknown_extension_returned_as_is() {
        assert_eq!(
            canonical_filename_for_variant("notes/doc.pdf"),
            vec!["notes/doc.pdf".to_string()]
        );
    }
}
