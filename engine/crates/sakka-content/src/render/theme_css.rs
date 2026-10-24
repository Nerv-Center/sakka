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
/// Fails when `style.css` cannot be read, or with an
/// [`ImportError`](sakka_css::imports::ImportError) when an import is
/// missing or circular.
pub fn read_bundled_theme_css(static_dir: &Path, chain: &[PathBuf]) -> anyhow::Result<String> {
    let entry = static_dir.join("style.css");
    let css =
        std::fs::read_to_string(&entry).with_context(|| format!("reading {}", entry.display()))?;
    let load = |path: &str| {
        chain
            .iter()
            .rev()
            .find_map(|folder| std::fs::read_to_string(folder.join(path)).ok())
    };
    Ok(sakka_css::imports::inline_local_imports(&css, &load)?)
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
            let css = std::fs::read_to_string(static_dir.join("style.css")).ok()?;
            eprintln!("WARNING: theme {theme}: style.css read without its imports: {error:#}");
            Some(css)
        }
    }
}

#[cfg(test)]
mod tests;
