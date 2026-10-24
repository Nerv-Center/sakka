//! A theme's `style.css` as the build publishes it: the file with its local
//! layered `@import`s inlined (see [`sakka_css::imports`]).
//!
//! The builder writes this text to `/static/style.css`, and everything that
//! reads a theme's stylesheet from source, such as the marker-block readers,
//! the editor previews and the OG image colours, reads the same text, so a
//! theme split across files reads like one file. Imports resolve across the
//! theme's inheritance chain the way the builder overlays `static/`: a file in
//! a later (child) folder wins. Remote and unlayered imports are left for the
//! browser.

use std::path::{Path, PathBuf};

use anyhow::Context as _;

/// The `style.css` in `static_dir` with its local imports inlined. `chain` is
/// the theme's `static/` folders, root first, as the builder overlays them;
/// an imported path is read from the last folder that has it.
///
/// Files are read only where they resolve inside their folder: like the
/// builder's copy, which skips symlinks, a link cannot pull in a file from
/// outside the theme.
///
/// Fails when `style.css` cannot be read, or with an
/// [`ImportError`](sakka_css::imports::ImportError) when an import is
/// missing or circular.
pub fn read_bundled_theme_css(static_dir: &Path, chain: &[PathBuf]) -> anyhow::Result<String> {
    let css = read_inside(static_dir, "style.css")
        .with_context(|| format!("reading {}", static_dir.join("style.css").display()))?;
    Ok(inline_theme_imports(&css, chain)?)
}

/// `css`, a theme's `style.css` text, with its local imports inlined from
/// `chain` as [`read_bundled_theme_css`] does.
pub fn inline_theme_imports(
    css: &str,
    chain: &[PathBuf],
) -> Result<String, sakka_css::imports::ImportError> {
    let load = |path: &str| {
        chain
            .iter()
            .rev()
            .find_map(|folder| read_inside(folder, path).ok())
    };
    sakka_css::imports::inline_local_imports(css, &load)
}

/// The text of `folder/path`, which must resolve to a file inside `folder`.
pub fn read_inside(folder: &Path, path: &str) -> std::io::Result<String> {
    let root = folder.canonicalize()?;
    let file = folder.join(path).canonicalize()?;
    if !file.starts_with(&root) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "the file resolves outside the theme folder",
        ));
    }
    std::fs::read_to_string(file)
}

/// The bundled text of `theme`'s own `static/style.css`, or None when the
/// theme has no such file. When bundling fails the file is returned as
/// written, so a reader still sees every rule the theme wrote itself.
pub fn read_theme_style(themes_dir: &Path, theme: &str) -> Option<String> {
    let static_dir = themes_dir.join(theme).join("static");
    let chain: Vec<PathBuf> = crate::render::templates::theme_directories(themes_dir, theme)
        .map(|folders| {
            folders
                .into_iter()
                .map(|folder| folder.join("static"))
                .filter(|folder| folder.is_dir())
                .collect()
        })
        .unwrap_or_else(|_| vec![static_dir.clone()]);
    match read_bundled_theme_css(&static_dir, &chain) {
        Ok(css) => Some(css),
        Err(error) => {
            let css = read_inside(&static_dir, "style.css").ok()?;
            eprintln!("WARNING: theme {theme}: style.css read without its imports: {error:#}");
            Some(css)
        }
    }
}

#[cfg(test)]
mod tests;
