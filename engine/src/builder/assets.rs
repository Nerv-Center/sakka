//! Copies, transforms, and compresses generated assets without changing build policy.

use anyhow::Result;
use std::path::Path;

/// Version injected reader assets after theme overlays, transforms and hooks.
/// Hash each final file once; keep compressed HTML generation after this pass.
pub(super) fn version_page_controls(output_dir: &Path, base_url: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut replacements = Vec::new();
    for (asset, prefix, suffix) in [
        ("reader.js", "<script src=\"", "\" defer></script>"),
        (
            "page-controls.css",
            "<link rel=\"stylesheet\" href=\"",
            "\">",
        ),
    ] {
        let bytes = match std::fs::read(output_dir.join("static").join(asset)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let digest: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let url = format!("{base_url}/static/{asset}");
        replacements.push((
            format!("{prefix}{url}{suffix}"),
            format!("{prefix}{url}?v={digest}{suffix}"),
        ));
    }
    if replacements.is_empty() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(output_dir) {
        let entry = entry?;
        if !entry.file_type().is_file() || entry.path().extension().is_none_or(|ext| ext != "html")
        {
            continue;
        }
        let original = std::fs::read_to_string(entry.path())?;
        let mut html = original.clone();
        for (old, new) in &replacements {
            html = html.replace(old, new);
        }
        if html != original {
            std::fs::write(entry.path(), html)?;
        }
    }
    Ok(())
}

/// Copy the requested themes' static assets into the output tree and append
/// each theme's generated identity layer.
///
/// Each theme gets its own `static/themes/{name}/` directory; the default theme
/// also copies to `static/` for backward compat. The public build passes only
/// themes used by rendered pages; editor previews build their requested theme
/// into a short-lived private directory.
///
/// Inheritance: a theme that declares `inherits = "base"` in `theme.toml` gets
/// its ancestors' `static/` copied first, then its own `static/` overlaid (child
/// files win); a child without its own `static/` still gets the base assets.
/// Token CSS is emitted as base+delta so overridden tokens take effect, and the
/// theme's `identity.css` and `identity/*.css` join the `theme` layer (both via
/// [`inject_theme_identity`]).
pub(super) fn copy_theme_static_assets(
    themes_dir: &Path,
    output_dir: &Path,
    default_theme: &str,
    theme_names: &[&str],
) -> Result<()> {
    for &theme_name in theme_names {
        let directories =
            match sakka_content::render::templates::theme_directories(themes_dir, theme_name) {
                Ok(directories) => directories,
                Err(error) if theme_name != default_theme => {
                    eprintln!("ERROR: static assets for theme '{theme_name}' excluded: {error}");
                    continue;
                }
                Err(error) => return Err(error),
            };
        let sources: Vec<_> = directories
            .iter()
            .map(|directory| directory.join("static"))
            .filter(|directory| directory.is_dir())
            .collect();
        if sources.is_empty() {
            continue;
        }

        // Per-theme namespaced output path.
        let out_themed = output_dir.join("static").join("themes").join(theme_name);
        // Base first, then child overlay (child files win over base).
        for source in &sources {
            copy_dir_recursive(source, &out_themed)?;
        }

        // Default theme also copies to /static/ root for backward compat.
        if theme_name == default_theme {
            let out_static = output_dir.join("static");
            for source in &sources {
                copy_dir_recursive(source, &out_static)?;
            }
        }

        // Auto-generate @font-face rules from font files and append them to
        // the output style.css.  This means themes never need hardcoded
        // @font-face blocks — just drop a .woff2 in static/fonts/.
        let font_css = generate_font_faces(&out_themed.join("fonts"))?;
        let mut outputs = vec![out_themed];
        if theme_name == default_theme {
            outputs.push(output_dir.join("static"));
        }
        // One stylesheet request per page: inline the local imports before
        // fonts and tokens are appended after the theme's rules.
        let bundled = bundle_theme_style(&directories, &sources, theme_name, !font_css.is_empty())?;
        for out in &outputs {
            match &bundled {
                Some(css) if font_css.is_empty() => std::fs::write(out.join("style.css"), css)?,
                Some(css) => std::fs::write(out.join("style.css"), format!("{css}\n{font_css}"))?,
                None => inject_font_faces(out)?,
            }
            inject_theme_identity(themes_dir, theme_name, out)?;
        }
    }
    Ok(())
}

/// The stylesheets vanilla-base's templates used to link, with those templates.
/// Its entry stylesheet imports them now, so a theme with its own entry that
/// still uses one of those templates would lose the sheet: the build adds it.
const SHEETS_ONCE_LINKED: &[(&str, &[&str])] = &[
    ("contact-icons.css", &["base.html"]),
    ("card-animations.css", &["base.html"]),
    ("highlight.min.css", &["post.html", "wiki_page.html"]),
];

/// The theme's `style.css` with its local imports inlined, read from the last
/// of `sources` (its `static/` folders, root first) that has one. With
/// `strip_faces`, the file's own `@font-face` rules are dropped first, as
/// generated ones replace them; faces in the files it imports stay. Rules the
/// file keeps outside any layer are put in the `theme` layer, and so are the
/// [`SHEETS_ONCE_LINKED`] it did not read, after its rules, where their links
/// came. When an import is missing, circular or too large, the file is returned
/// with its imports as written, and the browser resolves them as before bundling
/// existed. None when no folder has a `style.css`.
///
/// `directories` are the theme's folders, root first, and `sources` the `static/`
/// folders among them.
fn bundle_theme_style(
    directories: &[std::path::PathBuf],
    sources: &[std::path::PathBuf],
    theme_name: &str,
    strip_faces: bool,
) -> Result<Option<String>> {
    // The same file the copy published: a symlinked style.css was skipped.
    let Some(entry_dir) = sources.iter().rev().find(|source| {
        std::fs::symlink_metadata(source.join("style.css")).is_ok_and(|meta| meta.is_file())
    }) else {
        return Ok(None);
    };
    use sakka_content::render::theme_css;
    use sakka_css::layering::THEME_LAYER;
    let mut css = theme_css::read_inside(entry_dir, "style.css")?;
    if strip_faces {
        css = strip_font_face_blocks(&css);
    }
    // Copies of the base theme keep rules outside any layer: older ones all of
    // them, newer ones the overrides appended after the layered rules. Outside
    // a layer they would beat the theme's tokens, the site's settings and the
    // saved theme edits, so they go into the theme layer.
    let css = sakka_css::layering::wrap_loose_rules(&css, THEME_LAYER);

    let read = std::cell::RefCell::new(std::collections::HashSet::new());
    let load = |path: &str| {
        read.borrow_mut().insert(path.to_owned());
        theme_css::read_from_chain(sources, path)
    };
    let mut published = match sakka_css::imports::inline_local_imports(&css, THEME_LAYER, &load) {
        Ok(bundled) => bundled,
        Err(error) => {
            tracing::warn!("theme '{theme_name}': style.css published unbundled: {error}");
            // The browser still loads what the entry imports itself.
            read.borrow_mut()
                .extend(sakka_css::imports::local_import_paths(&css, "style.css"));
            sakka_css::imports::layer_unlayered_imports(&css, THEME_LAYER)
        }
    };
    for (sheet, templates) in SHEETS_ONCE_LINKED {
        if !read.borrow().contains(*sheet)
            && templates
                .iter()
                .any(|template| template_comes_from_base_theme(directories, template))
            && let Some(rules) = theme_css::read_from_chain(sources, sheet)
        {
            let rules = sakka_css::layering::without_html_markers(&rules);
            published.push_str(&format!("\n@layer {THEME_LAYER} {{\n{rules}\n}}\n"));
        }
    }
    Ok(Some(sakka_css::layering::declare_layer_order(&published)))
}

/// Whether `template` resolves to vanilla-base's copy in the theme chain
/// `directories`, root first: no theme after it overrides the template.
fn template_comes_from_base_theme(directories: &[std::path::PathBuf], template: &str) -> bool {
    directories
        .iter()
        .rev()
        .find(|directory| directory.join(template).is_file())
        .is_some_and(|directory| {
            directory
                .file_name()
                .is_some_and(|name| name == crate::builder::BASE_THEME)
        })
}

pub(super) fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        // Skip symlinks — prevents traversal outside the source directory.
        if ft.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

// ── Static asset minification ─────────────────────────────────────────
// Walks the output static directory and minifies .js and .css files
// in-place. Source files in themes/ remain readable; only output is minified.

pub(super) fn minify_static_assets(static_dir: &Path) -> Result<()> {
    if !static_dir.exists() {
        return Ok(());
    }
    minify_static_dir(static_dir)?;
    Ok(())
}

/// Pre-compress static assets with Brotli and Gzip for zero-cost serving.
///
/// tower-http's ServeDir with `.precompressed_br()` / `.precompressed_gzip()`
/// will serve `file.br` or `file.gz` when the client accepts it, avoiding
/// any runtime compression overhead.
pub(super) fn precompress_static_assets(output_dir: &Path) -> Result<()> {
    let extensions = ["html", "css", "js", "json", "svg", "xml", "txt"];
    let min_size = 1024; // Small files need compression only when replacing existing variants.

    for entry in walkdir::WalkDir::new(output_dir) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !extensions.contains(&ext) {
            continue;
        }
        let data = std::fs::read(path)?;
        if data.len() < min_size
            && !path.with_extension(format!("{ext}.br")).try_exists()?
            && !path.with_extension(format!("{ext}.gz")).try_exists()?
        {
            continue;
        }
        write_precompressed_variants(path, &data)?;
    }
    Ok(())
}

/// Write Brotli + Gzip variants of `data` alongside `path` (`path.ext.br` /
/// `path.ext.gz`). Shared by the full precompression pass and the
/// post-injection refresh so both use identical codec settings.
pub(super) fn write_precompressed_variants(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let br_path = path.with_extension(format!("{ext}.br"));
    let mut file = std::fs::File::create(&br_path)?;
    let mut reader = brotli::CompressorReader::new(std::io::Cursor::new(data), 4096, 6, 22);
    std::io::copy(&mut reader, &mut file)?;
    file.flush()?;
    let gz_path = path.with_extension(format!("{ext}.gz"));
    let file = std::fs::File::create(&gz_path)?;
    let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::new(6));
    encoder.write_all(data)?;
    encoder.finish()?;
    Ok(())
}

/// Refresh a rewritten file's precompressed variants — but only those that
/// already exist, mirroring whatever `precompress_static_assets` chose to
/// compress. Without this, `ServeDir`'s `.precompressed_br()` /
/// `.precompressed_gzip()` keeps serving the pre-rewrite bytes (e.g. page HTML
/// from before background/decoration script injection) to every client that
/// accepts compression — which is every real browser.
#[cfg(feature = "serve")]
pub(super) fn refresh_precompressed_variants(path: &Path, data: &[u8]) -> Result<()> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let br = path.with_extension(format!("{ext}.br"));
    let gz = path.with_extension(format!("{ext}.gz"));
    if br.exists() || gz.exists() {
        write_precompressed_variants(path, data)?;
    }
    Ok(())
}

/// Refresh precompressed variants for the shared CSS/JS assets that are appended
/// to *after* the build's precompression pass — `style.css` receives component +
/// custom CSS, `custom.js` receives custom snippets. Only variants that already
/// exist are regenerated, so dev builds (which never precompress) stay untouched
/// while production keeps its compressed copies in sync with the served content.
#[cfg(feature = "serve")]
pub(super) async fn refresh_appended_static_variants(output_dir: &Path) -> Result<()> {
    let static_dir = output_dir.join("static");
    tokio::task::spawn_blocking(move || -> Result<()> {
        let mut targets = vec![static_dir.join("style.css"), static_dir.join("custom.js")];
        if static_dir.join("themes").try_exists()? {
            for entry in std::fs::read_dir(static_dir.join("themes"))? {
                let entry = entry?;
                let theme_style = entry.path().join("style.css");
                if theme_style.is_file() {
                    targets.push(theme_style);
                }
            }
        }
        for path in &targets {
            if path.try_exists()? {
                let data = std::fs::read(path)?;
                refresh_precompressed_variants(path, &data)?;
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| anyhow::anyhow!("static variant refresh task failed: {e}"))??;
    Ok(())
}

pub(super) fn minify_static_dir(dir: &Path) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            minify_static_dir(&path)?;
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            match ext {
                "js" => minify_js_file(&path)?,
                "css" => minify_css_file(&path)?,
                _ => {}
            }
        }
    }
    Ok(())
}

/// Minify a JavaScript file in-place using oxc (parse → minify → codegen).
/// Falls back to comment/whitespace stripping if oxc fails to parse.
pub(super) fn minify_js_file(path: &Path) -> Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.ends_with(".min.js") {
        return Ok(());
    }
    let source = std::fs::read(path)?;
    let source_text = std::str::from_utf8(&source)?;

    // Parse → minify → codegen via oxc
    let allocator = oxc::allocator::Allocator::default();
    // Theme assets include classic scripts. Assuming module semantics changes
    // block-function hoisting and can make mangled closures read the wrong
    // binding when the browser executes the output as a classic script.
    let source_type = oxc::span::SourceType::unambiguous();
    let ret = oxc::parser::Parser::new(&allocator, source_text, source_type).parse();

    if ret.diagnostics.is_empty() {
        let mut program = ret.program;
        let options = oxc::minifier::MinifierOptions {
            mangle: Some(oxc::mangler::MangleOptions::default()),
            compress: Some(oxc::minifier::CompressOptions::smallest()),
        };
        let min_ret = oxc::minifier::Minifier::new(options).minify(&allocator, &mut program);
        let code = oxc::codegen::Codegen::new()
            .with_options(oxc::codegen::CodegenOptions {
                minify: true,
                comments: oxc::codegen::CommentOptions::disabled(),
                ..oxc::codegen::CodegenOptions::default()
            })
            .with_scoping(min_ret.scoping)
            .build(&program)
            .code;

        if !code.is_empty() && code.len() < source.len() {
            std::fs::write(path, code.as_bytes())?;
            return Ok(());
        }
    }

    // Fallback: strip comments and collapse whitespace
    let stripped = strip_js_comments(source_text);
    if stripped.len() < source.len() {
        std::fs::write(path, stripped.as_bytes())?;
    }
    Ok(())
}

/// Strip JS comments and collapse whitespace while preserving string literals.
/// Conservative: handles `'...'`, `"..."`, and avoids breaking regex literals
/// by only treating `//` and `/*` as comments when they follow whitespace,
/// line start, or certain operator characters.
pub(super) fn strip_js_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0;

    while i < len {
        // String literals — pass through verbatim
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            out.push(bytes[i]);
            i += 1;
            while i < len && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < len {
                    out.push(bytes[i]);
                    i += 1;
                }
                out.push(bytes[i]);
                i += 1;
            }
            if i < len {
                out.push(bytes[i]);
                i += 1;
            }
            continue;
        }

        // Single-line comment
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            // Skip to end of line
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Multi-line comment
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }

        // Collapse runs of whitespace/newlines into a single space or newline.
        // Preserve at least one newline if the run contains one (for ASI safety).
        if bytes[i].is_ascii_whitespace() {
            let mut has_newline = false;
            while i < len && bytes[i].is_ascii_whitespace() {
                if bytes[i] == b'\n' {
                    has_newline = true;
                }
                i += 1;
            }
            out.push(if has_newline { b'\n' } else { b' ' });
            continue;
        }

        out.push(bytes[i]);
        i += 1;
    }

    #[allow(
        unsafe_code,
        reason = "builds the String without checking UTF-8 again; only ASCII bytes were removed or replaced"
    )]
    // SAFETY: `input` is valid UTF-8. `out` copies its bytes in order, drops
    // comment ranges that start and end at ASCII delimiters, and adds only
    // ASCII `\n` or ` `, so every multi-byte sequence stays whole.
    unsafe {
        String::from_utf8_unchecked(out)
    }
}

/// The largest CSS file [`minify_css_file`] minifies. A theme's imports are
/// inlined before this step, so the file can reach the bundler's limit,
/// [`sakka_css::imports::MAX_BUNDLE_BYTES`].
/// The parsed stylesheet takes memory in proportion to its source: about 60 to
/// 90 bytes for each byte of ordinary rules, up to 205 in the worst case
/// measured, so this limit holds it under about 205 MiB. Vanilla-base bundles
/// to about 235 KB and a child theme of it to about 275 KB.
pub(super) const MAX_MINIFIED_CSS_BYTES: u64 = 1024 * 1024;

/// Minify a CSS file in-place through sakka-css (lightningcss). Files already
/// minified (*.min.css) are skipped, and files over [`MAX_MINIFIED_CSS_BYTES`]
/// are left as written with a warning. Parse recoveries are surfaced on
/// stderr: each one names a construct browsers silently drop (an
/// early-terminated comment, a selector typo) — a build should be loud about
/// those instead of shipping the mangled bytes.
pub(super) fn minify_css_file(path: &Path) -> Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.ends_with(".min.css") {
        return Ok(());
    }
    if std::fs::metadata(path)?.len() > MAX_MINIFIED_CSS_BYTES {
        eprintln!(
            "warning: {}: CSS is over {} MiB; file left unminified",
            path.display(),
            MAX_MINIFIED_CSS_BYTES / (1024 * 1024)
        );
        return Ok(());
    }
    let source = std::fs::read_to_string(path)?;
    let result = sakka_css::minify(&source);
    for warning in &result.warnings {
        eprintln!("warning: {}: {}", path.display(), warning);
    }
    if result.css.len() < source.len() {
        std::fs::write(path, result.css.as_bytes())?;
    }
    Ok(())
}

// ── Font-face generation ─────────────────────────────────────────────
// Scans a theme's output `fonts/` directory for font files and generates
// @font-face CSS, then prepends it to the output `style.css` (stripping
// any existing @font-face blocks to avoid duplicates).

/// Strip all `@font-face { ... }` blocks from CSS source.
/// Uses a simple state machine — no regex dependency needed.
pub(super) fn strip_font_face_blocks(css: &str) -> String {
    let mut result = String::with_capacity(css.len());
    let mut remaining = css;

    while let Some(start) = remaining.find("@font-face") {
        // Append everything before the @font-face
        result.push_str(&remaining[..start]);

        // Find the opening brace
        let after_keyword = &remaining[start..];
        let Some(brace_offset) = after_keyword.find('{') else {
            // Malformed — no opening brace, keep it as-is
            result.push_str(after_keyword);
            remaining = "";
            break;
        };

        // Find the matching closing brace
        let Some(close_offset) = after_keyword[brace_offset..].find('}') else {
            result.push_str(after_keyword);
            remaining = "";
            break;
        };

        // Skip past the block + any trailing whitespace
        let block_end = start + brace_offset + close_offset + 1;
        remaining = &remaining[block_end..];
        remaining = remaining.trim_start_matches(['\n', '\r']);
    }

    result.push_str(remaining);
    result
}

/// Generate @font-face CSS rules from font files in a directory.
pub(super) fn generate_font_faces(fonts_dir: &Path) -> Result<String> {
    use crate::font_metadata::font_meta_from_filename;

    if !fonts_dir.exists() {
        return Ok(String::new());
    }

    let mut faces = Vec::new();
    {
        for entry in std::fs::read_dir(fonts_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let filename = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
            if ext != "woff2" {
                continue;
            }

            let meta = font_meta_from_filename(&filename);
            faces.push(format!(
                "@font-face {{\n    font-family: \"{}\";\n    src: url(\"fonts/{}\") format(\"{}\");\n    font-weight: {};\n    font-display: swap;\n}}",
                meta.family, filename, meta.format, meta.weight
            ));
        }
    }

    if faces.is_empty() {
        return Ok(String::new());
    }

    faces.sort(); // deterministic output
    Ok(faces.join("\n\n") + "\n\n")
}

/// Inject auto-generated @font-face into a theme's output style.css.
pub(super) fn inject_font_faces(static_out_dir: &Path) -> Result<()> {
    let fonts_dir = static_out_dir.join("fonts");
    let font_css = generate_font_faces(&fonts_dir)?;
    if font_css.is_empty() {
        return Ok(());
    }

    let style_path = static_out_dir.join("style.css");
    if !style_path.exists() {
        return Ok(());
    }

    let existing = std::fs::read_to_string(&style_path)?;

    // Append generated fonts after removing old faces, preserving leading imports.
    let stripped = strip_font_face_blocks(&existing);
    let result = format!("{}\n{}", stripped, font_css);

    std::fs::write(&style_path, result)?;
    Ok(())
}

/// Append a theme's full identity layer to `out_dir/style.css`:
///
/// 1. **Token CSS** — if `themes_dir/<theme_name>/tokens.json` exists, emit
///    CSS custom properties via `emit_css`, in the `sakka-tokens` layer. When
///    the theme inherits another, the parent tokens are the base and the child
///    tokens are the delta so overriding tokens take precedence.
/// 2. **Structural skin** — `themes_dir/<theme_name>/identity.css`, then each
///    `identity/*.css` in name order, appended after the token block in one
///    `theme` layer block. This is the theme's component-level CSS
///    that must survive static-file overlay (i.e. it lives in the theme root,
///    not in static/).
///
/// Missing optional identity files and malformed tokens retain their existing
/// fallback behavior. Filesystem failures abort publication.
pub(super) fn inject_theme_identity(
    themes_dir: &Path,
    theme_name: &str,
    out_dir: &Path,
) -> Result<()> {
    let theme_dir = themes_dir.join(theme_name);
    let mut appended = String::new();

    // ── 1. Token CSS ──────────────────────────────────────────────────────
    if let Some(css) = theme_token_css(themes_dir, theme_name)? {
        // After the theme's layer, so the tokens beat the base theme's values.
        appended.push_str(&format!("@layer sakka-tokens {{\n{css}}}\n"));
    }

    // ── 2. Structural skin (identity.css and identity/ in theme root) ─────
    if let Some(skin_css) = sakka_content::render::theme_css::read_identity_css(&theme_dir)? {
        // Part of the theme, so the theme's tokens and the site's settings
        // still apply over it.
        appended.push_str(&format!("\n@layer theme {{\n{skin_css}\n}}\n"));
    }

    if appended.is_empty() {
        return Ok(());
    }

    let style_path = out_dir.join("style.css");
    let Some(existing) = optional_text(&style_path)? else {
        return Ok(());
    };
    std::fs::write(
        &style_path,
        format!("{existing}\n/* identity */\n{appended}"),
    )?;
    Ok(())
}

/// The CSS custom properties of a theme's `tokens.json`, with its parent's tokens
/// as the base when it inherits another. None when the theme has no tokens or
/// they cannot be emitted, which is logged. Filesystem failures are errors.
pub(super) fn theme_token_css(themes_dir: &Path, theme_name: &str) -> Result<Option<String>> {
    let theme_dir = themes_dir.join(theme_name);
    let tokens_path = theme_dir.join("tokens.json");
    let Some(theme_json) = optional_text(&tokens_path)? else {
        return Ok(None);
    };
    let inherits = sakka_content::render::templates::theme_inherits(&theme_dir);
    let base_json_opt = inherits
        .as_deref()
        .map(|name| optional_text(&themes_dir.join(name).join("tokens.json")))
        .transpose()?
        .flatten();
    let result = match base_json_opt {
        Some(ref base_json) => {
            sakka_content::render::tokens::emit_css(base_json, Some(&theme_json))
        }
        None => sakka_content::render::tokens::emit_css(&theme_json, None),
    };
    match result {
        Ok(css) => Ok(Some(css)),
        Err(e) => {
            tracing::warn!("token emit failed for {}: {}", tokens_path.display(), e);
            Ok(None)
        }
    }
}

/// Authored og-image files historically replace drawn cards. Stage their
/// captured bytes beside the destination so the filesystem resolves casing
/// and no source path is reopened after rendering.
#[derive(Default)]
pub(super) struct CardOverrides(Vec<(tempfile::TempPath, std::path::PathBuf)>);

#[cfg(feature = "serve")]
impl CardOverrides {
    pub(super) fn apply(self) -> Result<()> {
        for (captured, destination) in self.0 {
            captured.persist(destination)?;
        }
        Ok(())
    }
}

/// Copy root assets and included-space assets without changing their URL paths.
pub(super) fn copy_content_assets(
    content_dir: &Path,
    output_dir: &Path,
    included_spaces: &std::collections::HashSet<&str>,
    mut deferred: Option<&mut CardOverrides>,
) -> Result<()> {
    if !content_dir.exists() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(content_dir)
        .into_iter()
        .filter_entry(|entry| {
            (entry.depth() == 0
                || !entry.file_type().is_dir()
                || !entry.file_name().to_string_lossy().starts_with('_'))
                && (entry.depth() != 1
                    || !entry.file_type().is_dir()
                    || entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| included_spaces.contains(name)))
        })
    {
        let entry = entry?;
        let path = entry.path();

        if !path.is_file() {
            continue;
        }

        // Skip .typ files, TOML configs
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if ext == "typ" || name.starts_with('_') {
            continue;
        }

        let relative = path.strip_prefix(content_dir)?;
        let dest = output_dir.join(relative);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
            if name.eq_ignore_ascii_case("og-image.png")
                && let Some(overrides) = deferred.as_deref_mut()
            {
                let captured = tempfile::NamedTempFile::new_in(parent)?.into_temp_path();
                std::fs::copy(path, &captured)?;
                overrides.0.push((captured, dest));
                continue;
            }
        }
        std::fs::copy(path, dest)?;
    }
    Ok(())
}

fn optional_text(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}
