//! Space scope of a media filename: `{space}/name.ext` belongs to `space`,
//! anything else is unscoped. Shared by media storage and the job store, which
//! records the scope a job's source belongs to.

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
