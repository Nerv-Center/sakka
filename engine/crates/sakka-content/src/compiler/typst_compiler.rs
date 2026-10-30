//! Compiles captured Typst source through explicit virtual resolvers and sanitizes HTML.
//! No resolver grants disk, package-registry or network access.

use std::path::Path;

use anyhow::{Result, anyhow};
use typst_as_lib::{TypstAsLibError, TypstEngine};

use crate::compiler::sanitize::sanitize_html;
use crate::compiler::virtual_inputs::{
    DocumentCompileInput, VirtualDataFile, validate_compile_parts,
};

/// Sakka's built-in Typst helper library, injected as a virtual file.
/// Authors use it via: #import "sakka.typ": youtube, web-img, accordion, sort-table, wikilink
pub const SAKKA_HELPERS: &str = include_str!("sakka_helpers.typ");

/// LSP-friendly stub with identical function signatures but without html.elem()
/// calls. tinymist can't resolve the Typst HTML module, so the real helpers
/// cause "unknown variable: html" errors that break all type checking.
/// This stub is used for the tinymist didOpen injection and the on-disk sakka.typ.
pub const SAKKA_HELPERS_LSP: &str = include_str!("sakka_helpers_lsp.typ");

/// Convert `[[slug]]` and `[[slug|Display Text]]` wikilink syntax into
/// Typst `html.elem` calls with a placeholder href. The builder resolves
/// the placeholders to real URLs after all content is compiled.
///
/// NOTE: The preprocessor does not skip raw/code blocks, so `[[...]]`
/// inside backtick code blocks will also be transformed. Avoid using
/// `[[` literally inside code examples if this is a concern.
pub fn preprocess_wikilinks(source: &str) -> String {
    if !source.contains("[[") {
        return source.to_string();
    }

    let mut out = String::with_capacity(source.len());
    let mut rest = source;

    while let Some(open) = rest.find("[[") {
        out.push_str(&rest[..open]);
        rest = &rest[open + 2..];

        let Some(close) = rest.find("]]") else {
            // No closing `]]` — emit `[[` literally and keep scanning
            out.push_str("[[");
            continue;
        };

        let inner = &rest[..close];
        rest = &rest[close + 2..];

        let (slug, display) = match inner.find('|') {
            Some(pipe) => {
                let s = inner[..pipe].trim();
                let d = inner[pipe + 1..].trim();
                (s, if d.is_empty() { s } else { d })
            }
            None => {
                let s = inner.trim();
                (s, s)
            }
        };

        if slug.is_empty() {
            out.push_str("[[]]");
            continue;
        }

        // Escape slug for Typst string literal (inside "...")
        let escaped_slug = slug.replace('\\', "\\\\").replace('"', "\\\"");
        // Escape display for Typst content brackets (inside [...])
        let escaped_display = display
            .replace('\\', "\\\\")
            .replace(']', "\\]")
            .replace('#', "\\#");
        out.push_str(&format!(
            "#html.elem(\"a\", attrs: (href: \"__wikilink:{}\", class: \"wikilink\"), [{}])",
            escaped_slug, escaped_display
        ));
    }

    out.push_str(rest);
    out
}

/// The default label for the spoiler reveal button (used when no DB config is set).
pub const DEFAULT_SPOILER_REVEAL_LABEL: &str = "⚠ Spoiler — click to reveal";

/// Default translations map for the spoiler reveal label.
/// Used when no custom translations are configured in the DB.
pub fn default_spoiler_labels_json() -> String {
    serde_json::json!({
        "en": DEFAULT_SPOILER_REVEAL_LABEL,
        "ja": "⚠ ネタバレ — クリックで表示",
        "fr": "⚠ Spoiler — cliquez pour révéler",
        "de": "⚠ Spoiler — klicken zum Aufdecken",
        "es": "⚠ Spoiler — haz clic para revelar",
        "ko": "⚠ 스포일러 — 클릭하여 표시",
        "zh": "⚠ 剧透 — 点击显示",
        "pt": "⚠ Spoiler — clique para revelar",
        "it": "⚠ Spoiler — clicca per rivelare",
        "ru": "⚠ Спойлер — нажмите, чтобы показать",
    })
    .to_string()
}

/// Compile a Typst document to HTML.
///
/// `lib_sources` provides additional virtual files (from `lib/`) that the
/// document can `#import`. Each entry is `(filename, content)`.
///
/// `spoiler_labels_json` is a JSON map of locale → label text, injected into
/// the compiled HTML as a data attribute. The reader-facing JS picks the
/// right label at runtime via `navigator.language`.
///
/// `media_base` is the URL prefix for media files (e.g. `/media` or an S3
/// CDN URL). It is substituted into the `media()` helper's src attribute.
pub fn compile_typst(
    typst_body: &str,
    lib_sources: &[(String, String)],
    spoiler_labels_json: &str,
    media_base: &str,
) -> Result<String> {
    compile_parts(
        typst_body,
        lib_sources,
        &[],
        spoiler_labels_json,
        media_base,
    )
}

/// Compile one captured document after validating all virtual input budgets.
/// Only supplied helper modules and CSV snapshots can resolve inside Typst.
pub fn compile_document(input: &DocumentCompileInput) -> Result<String> {
    compile_parts(
        &input.body,
        &input.modules,
        &input.data,
        &input.spoiler_labels_json,
        &input.media_base,
    )
}

fn compile_parts(
    typst_body: &str,
    lib_sources: &[(String, String)],
    data: &[VirtualDataFile],
    spoiler_labels_json: &str,
    media_base: &str,
) -> Result<String> {
    validate_compile_parts(
        typst_body,
        lib_sources,
        data,
        spoiler_labels_json,
        media_base,
    )?;
    let preprocessed = preprocess_wikilinks(typst_body);

    // Escape the JSON for embedding inside a Typst string literal.
    // The JSON is placed into a data-labels attribute on the spoiler wrapper,
    // so it only needs HTML-attribute-safe escaping (done in the Typst helper).
    let escaped_json = spoiler_labels_json
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let helpers = SAKKA_HELPERS
        .replace("__SPOILER_LABELS_JSON__", &escaped_json)
        .replace("__MEDIA_BASE__", media_base.trim_end_matches('/'));

    let mut sources: Vec<(&str, &str)> = vec![("sakka.typ", helpers.as_str())];
    for (name, content) in lib_sources {
        sources.push((name.as_str(), content.as_str()));
    }

    // External package imports (@preview/...) are intentionally disabled.
    // Only virtual helper modules and supplied CSV snapshots are available.
    // This prevents untrusted code execution via the Typst package registry.
    let builder = TypstEngine::builder()
        .main_file(preprocessed.as_str())
        .with_static_source_file_resolver(sources);
    let builder = if data.is_empty() {
        builder
    } else {
        builder.with_static_file_resolver(
            data.iter()
                .map(|file| (file.path.as_str(), file.bytes.as_slice())),
        )
    };
    let engine = builder.build();

    let result = engine.compile();

    if !result.warnings.is_empty() {
        for w in &result.warnings {
            eprintln!("  typst warning: {w:?}");
        }
    }

    let doc = result.output.map_err(format_typst_error)?;

    let html = typst_html::html(&doc, &typst_html::HtmlOptions::default()).map_err(|errs| {
        let msgs: Vec<String> = errs.iter().map(format_diagnostic).collect();
        anyhow!("{}", msgs.join("\n"))
    })?;

    let body = extract_body(&html);
    postprocess_warnings(&body);
    Ok(sanitize_html(&body))
}

/// Post-compilation warnings for patterns that indicate suboptimal output.
///
/// Separated from `compile_typst` so these checks are easy to remove or
/// adjust as typst-html matures (e.g. once native `#image()` no longer
/// emits base64, the warning below becomes obsolete and can be deleted).
fn postprocess_warnings(html: &str) {
    if html.contains("data:image/") {
        eprintln!(
            "  warning: #image() embeds images as base64, which hurts web performance. \
             Use #media() from sakka.typ instead."
        );
    }
}

/// Format a `TypstAsLibError` into a human-readable error message.
/// Extracts the `message` and optional `hints` from each `SourceDiagnostic`
/// rather than dumping the raw Rust debug representation.
fn format_typst_error(e: TypstAsLibError) -> anyhow::Error {
    match e {
        TypstAsLibError::TypstSource(diags) => {
            let msgs: Vec<String> = diags.iter().map(format_diagnostic).collect();
            anyhow!("{}", msgs.join("\n"))
        }
        TypstAsLibError::HintedString(s) => anyhow!("{}", s.message()),
        other => anyhow!("{other:?}"),
    }
}

fn format_diagnostic(d: &typst::diag::SourceDiagnostic) -> String {
    if d.hints.is_empty() {
        d.message.to_string()
    } else {
        let hints: Vec<&str> = d.hints.iter().map(|h| h.v.as_str()).collect();
        format!("{} (hint: {})", d.message, hints.join("; "))
    }
}

/// Extract the content between <body> and </body> tags.
/// Falls back to the full string if no body tags are found.
fn extract_body(html: &str) -> String {
    let start = html.find("<body>");
    let end = html.rfind("</body>");

    match (start, end) {
        (Some(s), Some(e)) => html[s + 6..e].trim().to_string(),
        _ => html.to_string(),
    }
}

/// Read all `.typ` files from `project_dir/lib/` and return `(filename, content)` pairs.
///
/// Returns an empty vec if the `lib/` directory doesn't exist.
pub fn load_lib_files(project_dir: &Path) -> Vec<(String, String)> {
    let lib_dir = project_dir.join("lib");
    if !lib_dir.is_dir() {
        return Vec::new();
    }

    let mut modules = Vec::new();
    let Ok(entries) = std::fs::read_dir(&lib_dir) else {
        return Vec::new();
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }
        let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Ok(content) = std::fs::read_to_string(&path) {
            modules.push((filename.to_string(), content));
        }
    }

    modules.sort_by(|a, b| a.0.cmp(&b.0));
    modules
}

/// Extract top-level `#let` binding names from a Typst source file.
///
/// Only bindings at column 0 (no indentation) are considered exports.
pub fn parse_exports(source: &str) -> Vec<String> {
    source
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("#let ")?;
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if name.is_empty() { None } else { Some(name) }
        })
        .collect()
}

#[cfg(test)]
mod tests;
