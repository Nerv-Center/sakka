//! Confine theme file paths and copy or enumerate theme directories.
//! These helpers perform synchronous filesystem work; callers choose its runtime.

use crate::api::{
    ApiError,
    themes::{ThemeFile, ThemeFileKind},
};
use crate::commands::copy_dir_recursive;
use std::path::PathBuf;

/// Resolve a theme file path safely, preventing directory traversal.
pub(super) fn resolve_theme_file(
    project_dir: &std::path::Path,
    theme: &str,
    file_path: &str,
) -> Result<PathBuf, ApiError> {
    if file_path.contains("..")
        || file_path.contains('\0')
        || file_path.starts_with('/')
        || file_path.starts_with('\\')
    {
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

/// Copy a theme from source to target, filtering files based on theme type.
///
/// - `"full"` — copies everything (default behavior)
/// - `"homepage"` — only base.html, home.html, home partials, and static/
/// - `"content"` — everything except home.html and home partials
pub(super) fn copy_theme_filtered(
    src: &std::path::Path,
    dst: &std::path::Path,
    theme_type: &str,
) -> anyhow::Result<()> {
    if theme_type == "full" {
        return copy_dir_recursive(src, dst);
    }

    std::fs::create_dir_all(dst)?;

    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }

        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let src_path = entry.path();
        let dst_path = dst.join(&name);

        if ft.is_dir() {
            if name_str == "static" {
                // Always copy static/ (CSS, JS, fonts)
                copy_dir_recursive(&src_path, &dst_path)?;
            } else if name_str == "partials" {
                // Filter partials based on theme type
                std::fs::create_dir_all(&dst_path)?;
                for partial in std::fs::read_dir(&src_path)? {
                    let partial = partial?;
                    if partial.file_type()?.is_symlink() {
                        continue;
                    }
                    let pname = partial.file_name();
                    let pname_str = pname.to_string_lossy();
                    let include = match theme_type {
                        "homepage" => pname_str.starts_with("home_"),
                        "content" => !pname_str.starts_with("home_"),
                        _ => true,
                    };
                    if include {
                        let pdst = dst_path.join(&pname);
                        if partial.file_type()?.is_dir() {
                            copy_dir_recursive(&partial.path(), &pdst)?;
                        } else {
                            std::fs::copy(partial.path(), pdst)?;
                        }
                    }
                }
            } else {
                copy_dir_recursive(&src_path, &dst_path)?;
            }
        } else {
            // Filter top-level templates
            let include = match theme_type {
                "homepage" => matches!(name_str.as_ref(), "base.html" | "home.html"),
                "content" => name_str.as_ref() != "home.html",
                _ => true,
            };
            if include {
                std::fs::copy(&src_path, &dst_path)?;
            }
        }
    }

    Ok(())
}
