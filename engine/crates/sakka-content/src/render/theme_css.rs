//! A theme's `style.css` as the build publishes it: the file with its local
//! layered `@import`s inlined (see [`sakka_css::imports`]).
//!
//! The builder writes this text to `/static/style.css`, and everything that
//! reads a theme's stylesheet from source, such as the marker-block readers,
//! the editor previews and the OG image colours, reads the same text, so a
//! theme split across files reads like one file. Imports resolve across the
//! theme's inheritance chain the way the builder overlays `static/`: a file in
//! a later (child) folder wins. An import with no layer takes the `theme` layer,
//! so it ranks with the theme for every reader, as it does on the published
//! page. Remote imports are left for the browser.
//!
//! Also reads a theme's structural skin, which may be split the same way:
//! [`read_identity_css`].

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
    let load = |path: &str| read_from_chain(chain, path);
    sakka_css::imports::inline_local_imports(css, sakka_css::layering::THEME_LAYER, &load)
}

/// The text of `path` from the last of `chain` that has it.
pub fn read_from_chain(chain: &[PathBuf], path: &str) -> Option<String> {
    chain
        .iter()
        .rev()
        .find_map(|folder| read_inside(folder, path).ok())
}

/// The text of `folder/path`, which must resolve to a file inside `folder`,
/// without a UTF-8 byte order mark: left in place it joins the first selector.
pub fn read_inside(folder: &Path, path: &str) -> std::io::Result<String> {
    let root = folder.canonicalize()?;
    let file = folder.join(path).canonicalize()?;
    if !file.starts_with(&root) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "the file resolves outside the theme folder",
        ));
    }
    let mut text = std::fs::read_to_string(file)?;
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    Ok(text)
}

/// A theme's structural skin as one text: `identity.css`, then each `.css` file
/// directly in `identity/` in name order. None when the theme has neither.
///
/// Files are read through [`read_inside`], so a link cannot pull in a file from
/// outside the theme: one that resolves outside is an error, as is any other
/// failure except a missing `identity.css` or `identity/`.
pub fn read_identity_css(theme_dir: &Path) -> anyhow::Result<Option<String>> {
    let reading = |file: &str| format!("reading {}", theme_dir.join(file).display());
    let mut texts = Vec::new();
    match read_inside(theme_dir, "identity.css") {
        Ok(text) => texts.push(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| reading("identity.css")),
    }
    let mut names = Vec::new();
    match std::fs::read_dir(theme_dir.join("identity")) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.with_context(|| reading("identity"))?;
                if entry
                    .file_type()
                    .with_context(|| reading("identity"))?
                    .is_dir()
                    || entry.path().extension().and_then(|e| e.to_str()) != Some("css")
                {
                    continue;
                }
                let name = entry.file_name();
                let name = name
                    .to_str()
                    .with_context(|| format!("{}: the name is not UTF-8", name.display()))?;
                names.push(format!("identity/{name}"));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| reading("identity")),
    }
    names.sort();
    for name in &names {
        texts.push(read_inside(theme_dir, name).with_context(|| reading(name))?);
    }
    Ok((!texts.is_empty()).then(|| texts.join("\n")))
}

/// The bundled text of `theme`'s own `static/style.css`, or None when the
/// theme has no such file. When bundling fails the file is returned as
/// written, so a reader still sees every rule the theme wrote itself.
pub fn read_theme_style(themes_dir: &Path, theme: &str) -> Option<String> {
    let static_dir = themes_dir.join(theme).join("static");
    let chain = static_chain(themes_dir, theme);
    match read_bundled_theme_css(&static_dir, &chain) {
        Ok(css) => Some(css),
        Err(error) => {
            let css = read_inside(&static_dir, "style.css").ok()?;
            eprintln!("WARNING: theme {theme}: style.css read without its imports: {error:#}");
            Some(css)
        }
    }
}

/// The bundled text of the stylesheet `theme` publishes: its own `style.css`,
/// or with none its nearest ancestor's, with imports resolved across the
/// theme's chain so the theme's own parts win. When bundling fails the entry is
/// returned as written. None when the chain has no stylesheet.
pub fn read_published_style(themes_dir: &Path, theme: &str) -> Option<String> {
    let static_dir = themes_dir.join(theme).join("static");
    if !style_files(&static_dir).ok()?.is_empty() {
        return read_theme_style(themes_dir, theme);
    }
    let entry = inherited_style(themes_dir, theme).ok()??;
    match inline_theme_imports(&entry, &static_chain(themes_dir, theme)) {
        Ok(css) => Some(css),
        Err(error) => {
            eprintln!("WARNING: theme {theme}: style.css read without its imports: {error:#}");
            Some(entry)
        }
    }
}

/// The theme's `static/` folders, root first, as the builder overlays them.
fn static_chain(themes_dir: &Path, theme: &str) -> Vec<PathBuf> {
    crate::render::templates::theme_directories(themes_dir, theme)
        .map(|folders| {
            folders
                .into_iter()
                .map(|folder| folder.join("static"))
                .filter(|folder| folder.is_dir())
                .collect()
        })
        .unwrap_or_else(|_| vec![themes_dir.join(theme).join("static")])
}

/// Why a theme's style files could not be worked out for a write.
#[derive(Debug)]
pub enum StyleWriteError {
    /// What the theme inherits cannot be told; the text says what to do. It
    /// holds no paths, so it can be shown to the admin.
    Inheritance(String),
    /// A file could not be read.
    Io(std::io::Error),
}

impl std::fmt::Display for StyleWriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Inheritance(message) => f.write_str(message),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for StyleWriteError {}

impl From<std::io::Error> for StyleWriteError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// A marker-block edit to one file of a theme's own `static/` folder.
#[derive(Debug, PartialEq, Eq)]
pub struct StyleBlockEdit {
    /// The file, relative to `static/`, such as `style/cards.css`.
    pub file: String,
    /// The file's new text.
    pub css: String,
}

/// Write the `/* >>> <kind>:<key> */` block into the theme's own `static/`
/// folder, where the theme's stylesheet keeps it, so the edit replaces the
/// rules that apply instead of adding a second copy:
///
/// 1. the first of `style.css` and the files it imports (in import order)
///    that holds the block: the block is replaced there;
/// 2. else the imported file that holds the blocks of this kind
///    (`style/cards.css`, `style/sections.css`): the block is appended;
/// 3. else `style.css`: the block is appended inside `@layer theme { }`, so
///    it ranks with the theme's other rules rather than above them all.
///
/// A theme without a `style.css` of its own publishes its nearest ancestor's.
/// A theme's file replaces that one in the build, so a new `style.css` starts
/// from the ancestor's text as written: the block follows its imports and layer
/// order, and the imports keep resolving across the theme's chain. A file the
/// theme already has is never merged with an ancestor's.
pub fn upsert_style_block(
    themes_dir: &Path,
    theme: &str,
    kind: &str,
    key: &str,
    body: &str,
) -> Result<StyleBlockEdit, StyleWriteError> {
    use crate::render::card_blocks::upsert_block;
    let (open, close) = markers(kind, key);
    let files = own_style_files(themes_dir, theme)?;
    if let Some((file, css)) = files.iter().find(|(_, css)| holds(css, &open, &close)) {
        return Ok(StyleBlockEdit {
            file: file.clone(),
            css: upsert_block(css, &open, &close, body),
        });
    }
    let home = match kind {
        "sakka-card" => Some("style/cards.css"),
        "sakka-section" => Some("style/sections.css"),
        _ => None,
    };
    if let Some((file, css)) = files.iter().find(|(file, _)| Some(file.as_str()) == home) {
        return Ok(StyleBlockEdit {
            file: file.clone(),
            css: upsert_block(css, &open, &close, body),
        });
    }
    let css = files
        .into_iter()
        .next()
        .map(|(_, css)| css)
        .unwrap_or_default();
    let separator = match css.as_str() {
        "" => "",
        css if css.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    Ok(StyleBlockEdit {
        file: "style.css".into(),
        css: format!("{css}{separator}@layer theme {{\n{open}\n{body}\n{close}\n}}\n"),
    })
}

/// Remove the `/* >>> <kind>:<key> */` block from the first file of the
/// theme's own stylesheet that holds it, as [`upsert_style_block`] finds it.
/// None when no file holds it, which includes a block only the chain supplies:
/// with no `style.css` of the theme's own, the ancestor's text that stands in
/// for it in [`own_style_files`] is not searched, so a removal never creates
/// one.
///
/// A theme with no `style.css` of its own finds its parts through the ancestor's
/// entry. If that file exists but cannot be read, the removal fails. If the
/// parent does not resolve, there is no entry to follow: the removal is not
/// refused, since it cannot hide inherited rules, but it returns None and a
/// block in one of the theme's own part files stays there.
pub fn remove_style_block(
    themes_dir: &Path,
    theme: &str,
    kind: &str,
    key: &str,
) -> std::io::Result<Option<StyleBlockEdit>> {
    let (open, close) = markers(kind, key);
    let files = match own_style_files(themes_dir, theme) {
        Ok(files) => files,
        Err(StyleWriteError::Inheritance(_)) => Vec::new(),
        Err(StyleWriteError::Io(error)) => return Err(error),
    };
    let has_entry = read_inside(&themes_dir.join(theme).join("static"), "style.css").is_ok();
    Ok(files
        .into_iter()
        .filter(|(file, _)| has_entry || file != "style.css")
        .find(|(_, css)| holds(css, &open, &close))
        .map(|(file, css)| StyleBlockEdit {
            css: crate::render::card_blocks::remove_block(&css, &open, &close),
            file,
        }))
}

fn markers(kind: &str, key: &str) -> (String, String) {
    (
        format!("/* >>> {kind}:{key} */"),
        format!("/* <<< {kind}:{key} */"),
    )
}

fn holds(css: &str, open: &str, close: &str) -> bool {
    crate::render::card_blocks::extract_block(css, open, close).is_some()
}

/// `(path, text)` of the files [`upsert_style_block`] edits for `theme`: its own
/// `style.css` and the parts it imports, or with no `style.css` the text of its
/// nearest ancestor's, standing in for the file a first write creates, and the
/// parts of it the theme overrides. Readers use the same list, so an editor
/// always sees what a save would replace.
pub fn own_style_files(
    themes_dir: &Path,
    theme: &str,
) -> Result<Vec<(String, String)>, StyleWriteError> {
    let static_dir = themes_dir.join(theme).join("static");
    let files = style_files(&static_dir)?;
    if !files.is_empty() {
        return Ok(files);
    }
    Ok(inherited_style(themes_dir, theme)?
        .map(|inherited| style_files_from(&static_dir, inherited))
        .unwrap_or_default())
}

/// `(path, text)` of `static_dir/style.css` and the files of the same folder
/// it imports locally, depth first in import order (the order their rules
/// take in the bundle, imports aside). Empty when there is no `style.css`.
fn style_files(static_dir: &Path) -> std::io::Result<Vec<(String, String)>> {
    match read_inside(static_dir, "style.css") {
        Ok(css) => Ok(style_files_from(static_dir, css)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// `(path, text)` of `style.css`, whose text is `entry`, and the files of
/// `static_dir` it imports locally, as in [`style_files`].
fn style_files_from(static_dir: &Path, entry: String) -> Vec<(String, String)> {
    /// More files than any theme splits into; stops a pathological tree.
    const MAX_FILES: usize = 256;
    let mut pending: Vec<String> = sakka_css::imports::local_import_paths(&entry, "style.css");
    pending.reverse();
    let mut files = vec![("style.css".to_owned(), entry)];
    while let Some(path) = pending.pop() {
        if files.len() == MAX_FILES || files.iter().any(|(seen, _)| *seen == path) {
            continue;
        }
        // An import the theme's own folder lacks is not its to edit.
        let Ok(css) = read_inside(static_dir, &path) else {
            continue;
        };
        let imports = sakka_css::imports::local_import_paths(&css, &path);
        pending.extend(imports.into_iter().rev());
        files.push((path, css));
    }
    files
}

/// The text, as written, of the `style.css` the build would publish for `theme`
/// if the theme had none: its nearest ancestor's. A symlinked file is passed
/// over, as the build's copy skips it. None when the theme has no parent or no
/// ancestor has a `style.css`.
///
/// An error when what the theme inherits cannot be told: a parent that does not
/// resolve, a manifest that cannot be read or fails validation, or a stylesheet
/// that exists but cannot be read. Writing only the block then would hide the inherited rules.
fn inherited_style(themes_dir: &Path, theme: &str) -> Result<Option<String>, StyleWriteError> {
    use crate::render::manifest::ThemeManifest;
    // theme_directories reads a malformed manifest as "no parent", so each one
    // on the way is loaded strictly.
    let manifest = |folder: &Path| {
        ThemeManifest::load(folder).map_err(|error| {
            eprintln!("WARNING: theme {theme}: {error:#}");
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            StyleWriteError::Inheritance(format!(
                "The theme.toml of theme '{name}' cannot be read or is not valid. \
                 Correct the file and save again."
            ))
        })
    };
    let has_parent = manifest(&themes_dir.join(theme))?.is_some_and(|m| m.inherits.is_some());
    if !has_parent {
        return Ok(None);
    }
    let chain =
        crate::render::templates::theme_directories(themes_dir, theme).map_err(|error| {
            eprintln!("WARNING: theme {theme}: {error:#}");
            StyleWriteError::Inheritance(format!(
                "Theme '{theme}' inherits a theme that is not installed or not valid. \
             Install that theme, or correct the inherits line in its theme.toml."
            ))
        })?;
    for folder in chain.iter().rev().skip(1) {
        manifest(folder)?;
        let static_dir = folder.join("static");
        match std::fs::symlink_metadata(static_dir.join("style.css")) {
            Ok(meta) if meta.is_file() => return Ok(Some(read_inside(&static_dir, "style.css")?)),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
