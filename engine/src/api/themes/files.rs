//! Find installed themes, confine theme file paths and enumerate theme
//! directories. All but [`require_installed`] perform synchronous filesystem
//! work; callers choose its runtime.

use crate::api::{
    ApiError,
    themes::{ThemeFile, ThemeFileKind},
};
use crate::serve::AppState;
use sakka_content::identifier::is_file_name;
use std::path::PathBuf;

/// Refuse a theme that has no folder spelled exactly `name`. A filesystem that
/// ignores letter case opens another theme's folder under such a name, and the
/// checks for the built-in theme and for themes in use compare the spelling.
pub(super) async fn require_installed(state: &AppState, name: &str) -> Result<(), ApiError> {
    if crate::site_themes::theme_exists(&state.project_dir.join("themes"), name).await {
        Ok(())
    } else {
        Err(ApiError::not_found(format!("Theme '{name}' not found")))
    }
}

/// What separates the parts of a theme file path. Outside Windows a backslash
/// is part of a name, which [`is_file_name`] refuses.
pub(super) const SEPARATORS: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };

/// Resolve a theme file path safely, preventing directory traversal.
pub(super) fn resolve_theme_file(
    project_dir: &std::path::Path,
    theme: &str,
    file_path: &str,
) -> Result<PathBuf, ApiError> {
    if file_path.contains("..") || file_path.split(SEPARATORS).any(|part| !is_file_name(part)) {
        return Err(ApiError::bad_request(format!(
            "Invalid file path: '{}'",
            file_path
        )));
    }

    let theme_dir = project_dir.join("themes").join(theme);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{}' not found", theme)));
    }

    let resolved = theme_dir.join(file_path);

    // Ensure resolved path is still inside theme_dir.
    // Fail closed: if canonicalization fails (symlink loop, missing parent),
    // reject the request rather than falling back to an unchecked path.
    let canonical_theme = theme_dir
        .canonicalize()
        .map_err(|_| ApiError::bad_request("Cannot resolve theme directory"))?;

    // For new files the full path may not exist yet — canonicalize the
    // parent directory (which must exist) and re-append the filename.
    let file_name = resolved
        .file_name()
        .ok_or_else(|| ApiError::bad_request("Missing filename"))?;
    let parent = resolved
        .parent()
        .ok_or_else(|| ApiError::bad_request("Invalid path"))?;
    let canonical_parent = parent
        .canonicalize()
        .map_err(|_| ApiError::bad_request("Cannot resolve parent directory"))?;
    let canonical_file = canonical_parent.join(file_name);

    if !canonical_file.starts_with(&canonical_theme) {
        return Err(ApiError::bad_request("Path escapes theme directory"));
    }

    Ok(resolved)
}

pub(super) fn collect_files_recursive(
    base: &std::path::Path,
    dir: &std::path::Path,
    files: &mut Vec<ThemeFile>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.starts_with('.')
        {
            continue;
        }

        if path.is_dir() {
            collect_files_recursive(base, &path, files);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(base)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let kind = if rel_str.starts_with("static/") {
                ThemeFileKind::Static
            } else {
                ThemeFileKind::Template
            };
            files.push(ThemeFile {
                path: rel_str,
                kind,
            });
        }
    }
}
