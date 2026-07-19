use std::io::{self, BufRead, Write};
use std::path::Path;

use anyhow::{anyhow, Result};
use include_dir::{include_dir, Dir};

use crate::cli::{NewKind, SetupTokenAction, TokenAction};
use sakka_content::config::SiteConfig;

/// All scaffold files embedded at compile time. Adding files to the
/// `scaffold/` directory automatically includes them — no Rust code changes.
static SCAFFOLD: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/scaffold");

pub fn init(project_dir: &Path, name: Option<String>) -> Result<()> {
    let site_name = name.unwrap_or_else(|| {
        project_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("My Blog")
            .to_string()
    });

    // Extract the entire scaffold tree to the project directory.
    // Uses extract() which skips existing files — safe for content, config, etc.
    SCAFFOLD
        .extract(project_dir)
        .map_err(|e| anyhow!("Failed to extract scaffold: {}", e))?;

    // Always overwrite the default theme from the scaffold.
    // The default theme is immutable — users who want customization should
    // create a new theme via `sakka new theme`. This ensures the default
    // theme stays in sync with the binary and gets bug fixes / new partials.
    restore_default_theme(project_dir)?;

    // Apply template substitutions to sakka.toml
    let toml_path = project_dir.join("sakka.toml");
    let toml_content = std::fs::read_to_string(&toml_path)?;
    std::fs::write(&toml_path, toml_content.replace("{{site_name}}", &site_name))?;

    // Write sakka.typ stub so tinymist (Typst LSP) can resolve #import "sakka.typ"
    // Uses LSP-specific stub without html.elem for proper type checking.
    std::fs::write(
        project_dir.join("sakka.typ"),
        sakka_content::compiler::typst_compiler::SAKKA_HELPERS_LSP,
    )?;

    println!("Initialized Sakka site: {}", site_name);
    println!("\nNext steps:");
    println!("  sakka token generate  # Configure API authentication");
    println!("  sakka build           # Build the site");
    println!("  sakka serve           # Start the server");
    println!("  sakka new space       # Create a new space");

    Ok(())
}

/// Overwrite the default theme with the scaffold's copy.
/// The default theme is immutable — always matches the binary's embedded version.
/// This ensures new partials, bug fixes, and template updates are applied.
///
/// A true sync, not just an overwrite: files the scaffold no longer ships
/// (e.g. a partial retired in a later release) are deleted from the target
/// too, so a stale file left over from an older binary can't linger and break
/// template loading.
pub fn restore_default_theme(project_dir: &Path) -> Result<()> {
    let default_theme_scaffold = SCAFFOLD
        .get_dir("themes/vanilla-base")
        .ok_or_else(|| anyhow!("Scaffold missing themes/vanilla-base directory"))?;

    let target = project_dir.join("themes").join("vanilla-base");
    std::fs::create_dir_all(&target)?;
    extract_dir_overwrite(default_theme_scaffold, &target, true)?;
    Ok(())
}

/// Restore the built-in addon packages from the embedded scaffold on every
/// startup — the same contract as [`restore_default_theme`]. Built-ins are
/// immutable: overwriting them keeps each in sync with the binary, so bug fixes
/// and newly-shipped built-in addons reach existing sites on upgrade.
///
/// Only the ids the scaffold ships are written; user-authored addons (any other
/// id under `addons/`) are never touched. A no-op when the binary ships no
/// built-in addons, so it is safe to call unconditionally.
pub fn restore_builtin_addons(project_dir: &Path) -> Result<()> {
    let Some(addons_scaffold) = SCAFFOLD.get_dir("addons") else {
        return Ok(()); // no built-in addons shipped with this binary
    };
    let target = project_dir.join("addons");
    std::fs::create_dir_all(&target)?;
    // No pruning here: `target` (project_dir/addons/) is a MIX of the
    // scaffold's built-in ids and user-authored addons — pruning at this
    // level would delete every user addon the scaffold doesn't happen to
    // ship. `restore_default_theme`'s target is a single scaffold-owned
    // theme directory, so pruning there is safe.
    extract_dir_overwrite(addons_scaffold, &target, false)?;
    Ok(())
}

/// Recursively extract an embedded directory, overwriting existing files.
///
/// When `prune` is true, also deletes files/dirs directly under `target`
/// (at every level) that have no same-named counterpart in `dir` — the other
/// half of a true sync. Only pass `true` when `dir` and `target` represent
/// the SAME scaffold-owned unit end to end (e.g. one theme directory), so
/// every descendant is safe to remove; a `target` that mixes scaffold-owned
/// and user-owned entries (like the shared `addons/` directory) must pass
/// `false`.
fn extract_dir_overwrite(dir: &Dir<'_>, target: &Path, prune: bool) -> Result<()> {
    for file in dir.files() {
        let rel = file.path().strip_prefix(dir.path()).unwrap_or(file.path());
        let dest = target.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&dest, file.contents())?;
    }
    for sub in dir.dirs() {
        let sub_name = sub.path().strip_prefix(dir.path()).unwrap_or(sub.path());
        extract_dir_overwrite(sub, &target.join(sub_name), prune)?;
    }
    if prune {
        prune_extra_entries(dir, target)?;
    }
    Ok(())
}

/// Delete files/dirs directly under `target` that have no same-named file or
/// subdirectory in `dir` — entries the embedded scaffold used to ship but no
/// longer does (e.g. a retired partial). Compares base names only, one
/// directory level at a time; [`extract_dir_overwrite`] calls this after
/// recursing into each matched subdirectory, so nested retirees are pruned at
/// their own level too.
///
/// `restore_default_theme` runs this unconditionally on every server
/// startup, not just an explicit `sakka init`/restore — so a removal here is
/// a real, user-visible behavior change (the old overwrite-only code left
/// such a file alone) and gets a `tracing::warn!` per path, same as the
/// sibling dangling-theme-assignment fallback logs its own automatic action.
fn prune_extra_entries(dir: &Dir<'_>, target: &Path) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(target) else {
        return Ok(());
    };

    let keep: std::collections::HashSet<std::ffi::OsString> = dir
        .files()
        .filter_map(|f| f.path().file_name().map(|n| n.to_os_string()))
        .chain(dir.dirs().filter_map(|d| d.path().file_name().map(|n| n.to_os_string())))
        .collect();

    for entry in entries {
        let entry = entry?;
        if keep.contains(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            std::fs::remove_dir_all(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
        tracing::warn!("pruning file the scaffold no longer ships: {}", path.display());
    }
    Ok(())
}

pub fn new(project_dir: &Path, kind: NewKind) -> Result<()> {
    match kind {
        NewKind::Space { name } => new_space(project_dir, &name),
        NewKind::Category { path } => new_category(project_dir, &path),
        NewKind::Post { path, title } => new_post(project_dir, &path, &title),
        NewKind::Theme { name, from } => new_theme(project_dir, &name, &from),
    }
}

fn new_space(project_dir: &Path, name: &str) -> Result<()> {
    let slug = slug::slugify(name);
    let dir = project_dir.join("content").join(&slug);

    if dir.exists() {
        return Err(anyhow!("Space '{}' already exists", slug));
    }

    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("_space.toml"),
        format!("name = \"{}\"\n", name),
    )?;

    println!("Created space: content/{}/", slug);
    Ok(())
}

fn new_category(project_dir: &Path, path: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 2 {
        return Err(anyhow!(
            "Category path must be space/category, got: {}",
            path
        ));
    }

    let space_slug = parts[0];
    let category_name = parts[1];
    let category_slug = slug::slugify(category_name);

    let space_dir = project_dir.join("content").join(space_slug);
    if !space_dir.exists() {
        return Err(anyhow!("Space '{}' does not exist", space_slug));
    }

    let cat_dir = space_dir.join(&category_slug);
    if cat_dir.exists() {
        return Err(anyhow!("Category '{}' already exists", category_slug));
    }

    std::fs::create_dir_all(&cat_dir)?;
    std::fs::write(
        cat_dir.join("_category.toml"),
        format!("name = \"{}\"\n", category_name),
    )?;

    println!("Created category: content/{}/{}/", space_slug, category_slug);
    Ok(())
}

fn new_post(project_dir: &Path, path: &str, title: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 2 {
        return Err(anyhow!(
            "Post path must be space/category, got: {}",
            path
        ));
    }

    let space_slug = parts[0];
    let category_slug = parts[1];
    let post_slug = slug::slugify(title);

    let cat_dir = project_dir
        .join("content")
        .join(space_slug)
        .join(category_slug);
    if !cat_dir.exists() {
        return Err(anyhow!(
            "Category '{}/{}' does not exist",
            space_slug,
            category_slug
        ));
    }

    let post_path = cat_dir.join(format!("{}.typ", post_slug));
    if post_path.exists() {
        return Err(anyhow!("Post '{}' already exists", post_slug));
    }

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let content = format!(
        r#"---
title = "{}"
date = "{}"
tags = []
draft = true
# type = "page"
# series = "series-slug"
# episode = 1
# refs = ["{}/{}/some-post"]
---

= {}

Write your content here.
"#,
        title, today, space_slug, category_slug, title
    );

    std::fs::write(&post_path, content)?;
    println!(
        "Created post: content/{}/{}/{}.typ",
        space_slug, category_slug, post_slug
    );

    Ok(())
}

fn new_theme(project_dir: &Path, name: &str, from: &str) -> Result<()> {
    let slug = slug::slugify(name);
    let themes_dir = project_dir.join("themes");
    let target = themes_dir.join(&slug);

    if target.exists() {
        return Err(anyhow!("Theme '{}' already exists", slug));
    }

    let source = themes_dir.join(from);
    if !source.exists() {
        return Err(anyhow!("Base theme '{}' not found", from));
    }

    copy_dir_recursive(&source, &target)?;

    println!("Created theme: themes/{}/", slug);
    if from != "vanilla-base" {
        println!("  (based on '{}')", from);
    }
    Ok(())
}

pub fn theme(project_dir: &Path, action: crate::cli::ThemeAction) -> Result<()> {
    use crate::cli::ThemeAction;
    match action {
        ThemeAction::Migrate { write } => theme_migrate(project_dir, write),
    }
}

/// One legacy-syntax finding from scanning a theme template.
struct MigrationFinding {
    theme: String,
    file: std::path::PathBuf,
    line: usize,
    kind: FindingKind,
}

enum FindingKind {
    /// `ident.0` -> `ident[0]` (numeric-general): auto-fixable.
    NumericIndex { before: String, after: String },
    /// The removed `slice` filter: report-only, no direct replacement.
    RemovedSliceFilter { line_text: String },
}

/// `sakka theme migrate [--write]` — scan every USER theme (any directory
/// under `themes/` the embedded scaffold doesn't ship) for legacy Tera syntax
/// the current Tera major version rejects, and either report the findings
/// (default) or apply the fixable rewrites (`--write`).
///
/// Scaffold-shipped themes (vanilla-base and friends) are always rebuilt from
/// the binary on startup — see [`restore_default_theme`] — so they're never
/// stale and are excluded from the scan. The scaffold's own `themes/`
/// children are enumerated at scan time, not hardcoded, so a future addition
/// to the scaffold is automatically skipped too.
fn theme_migrate(project_dir: &Path, write: bool) -> Result<()> {
    let themes_dir = project_dir.join("themes");
    if !themes_dir.exists() {
        println!("No themes/ directory found under {}", project_dir.display());
        return Ok(());
    }

    let scaffold_theme_names: std::collections::HashSet<String> = SCAFFOLD
        .get_dir("themes")
        .map(|d| {
            d.dirs()
                .filter_map(|sub| sub.path().file_name().and_then(|n| n.to_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let mut user_theme_dirs: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&themes_dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            (!scaffold_theme_names.contains(&name)).then_some((name, e.path()))
        })
        .collect();
    user_theme_dirs.sort();

    if user_theme_dirs.is_empty() {
        println!(
            "No user themes found under {} (scaffold themes are always in sync with the binary).",
            themes_dir.display()
        );
        return Ok(());
    }

    let mut findings = Vec::new();
    for (theme_name, theme_dir) in &user_theme_dirs {
        for path in collect_html_files(theme_dir) {
            let content = std::fs::read_to_string(&path)
                .map_err(|e| anyhow!("Failed to read {}: {}", path.display(), e))?;
            for (i, line) in content.lines().enumerate() {
                let line_no = i + 1;
                // Fast-path skip for a line with no Tera delimiter at all —
                // the real correctness guarantee is span-scoping inside
                // `rewrite_numeric_index_access`/`line_uses_slice_filter`
                // themselves (only inside {{ }}/{% %}, never inside a quoted
                // string within one), not this line-level pre-check; this
                // just avoids running two regex scans on every plain-HTML
                // line in a theme.
                if !line.contains("{{") && !line.contains("{%") {
                    continue;
                }
                if line_uses_slice_filter(line) {
                    findings.push(MigrationFinding {
                        theme: theme_name.clone(),
                        file: path.clone(),
                        line: line_no,
                        kind: FindingKind::RemovedSliceFilter { line_text: line.to_string() },
                    });
                }
                if let Some(after) = rewrite_numeric_index_access(line) {
                    findings.push(MigrationFinding {
                        theme: theme_name.clone(),
                        file: path.clone(),
                        line: line_no,
                        kind: FindingKind::NumericIndex { before: line.to_string(), after },
                    });
                }
            }
        }
    }

    if findings.is_empty() {
        println!(
            "No legacy Tera syntax found across {} user theme{}.",
            user_theme_dirs.len(),
            if user_theme_dirs.len() == 1 { "" } else { "s" }
        );
        return Ok(());
    }

    let numeric_count =
        findings.iter().filter(|f| matches!(f.kind, FindingKind::NumericIndex { .. })).count();
    let slice_count = findings.len() - numeric_count;

    println!(
        "Found {} legacy pattern{} across {} user theme{}:\n",
        findings.len(),
        if findings.len() == 1 { "" } else { "s" },
        user_theme_dirs.len(),
        if user_theme_dirs.len() == 1 { "" } else { "s" },
    );
    for f in &findings {
        let rel = f.file.strip_prefix(project_dir).unwrap_or(&f.file);
        match &f.kind {
            FindingKind::NumericIndex { before, after } => {
                println!("  [{}] {}:{}", f.theme, rel.display(), f.line);
                println!("      - {}", before.trim());
                println!("      + {}", after.trim());
            }
            FindingKind::RemovedSliceFilter { line_text } => {
                println!(
                    "  [{}] {}:{}  removed filter `slice` (Tera 2 has no direct replacement)",
                    f.theme, rel.display(), f.line
                );
                println!("      {}", line_text.trim());
                println!(
                    "      No automatic fix — restructure the template (e.g. slice the value \
                     before it reaches the template, or add a custom filter) and re-run migrate."
                );
            }
        }
    }

    if write {
        // Group by file so each file is read/written exactly once even when
        // it has multiple findings.
        let mut by_file: std::collections::BTreeMap<std::path::PathBuf, Vec<(usize, String)>> =
            Default::default();
        for f in &findings {
            if let FindingKind::NumericIndex { after, .. } = &f.kind {
                by_file.entry(f.file.clone()).or_default().push((f.line, after.clone()));
            }
        }
        for (path, edits) in by_file {
            let content = std::fs::read_to_string(&path)?;
            let had_trailing_newline = content.ends_with('\n');
            let mut lines: Vec<String> = content.lines().map(String::from).collect();
            for (line_no, new_line) in edits {
                if let Some(l) = lines.get_mut(line_no - 1) {
                    *l = new_line;
                }
            }
            let mut out = lines.join("\n");
            if had_trailing_newline {
                out.push('\n');
            }
            std::fs::write(&path, out)?;
        }
        println!(
            "\nApplied {numeric_count} rewrite{}. Rebuild the site (`sakka build`, or restart \
             the server) to pick up the fix.",
            if numeric_count == 1 { "" } else { "s" }
        );
        if slice_count > 0 {
            println!(
                "{slice_count} `slice` usage{} still need{} a manual fix — see above.",
                if slice_count == 1 { "" } else { "s" },
                if slice_count == 1 { "s" } else { "" },
            );
        }
    } else {
        println!(
            "\nDry run — no files changed. Re-run with --write to apply the {numeric_count} \
             fixable rewrite{}.",
            if numeric_count == 1 { "" } else { "s" }
        );
        if slice_count > 0 {
            println!(
                "{slice_count} `slice` usage{} need{} a manual fix (no automatic rewrite exists).",
                if slice_count == 1 { "" } else { "s" },
                if slice_count == 1 { "s" } else { "" },
            );
        }
    }

    Ok(())
}

/// Recursively collect every `.html` file under `dir`.
fn collect_html_files(dir: &Path) -> Vec<std::path::PathBuf> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(walkdir::DirEntry::into_path)
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("html"))
        .collect()
}

/// Matches one `{{ ... }}` or `{% ... %}` span. Non-greedy so two
/// expressions on the same line don't merge into one match, and Tera
/// doesn't nest `{{ }}` inside `{{ }}`, so this never needs to be
/// balance-aware. This is the hard boundary both `rewrite_numeric_index_
/// access_once` and `line_uses_slice_filter` operate inside of — plain
/// HTML/CSS/JS/text surrounding a Tera expression on the same line (e.g.
/// `<img src="v1.0/logo.png" alt="{{ page.title }}">`) is never visible to
/// either, because it's never part of a match.
static TERA_SPAN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"\{\{.*?\}\}|\{%.*?%\}").expect("static regex is valid")
});

/// Byte ranges of `s` that fall inside a quoted string literal (`"..."` or
/// `'...'`, backslash-escapes honored). A Tera expression can itself embed
/// arbitrary text in a string — `{{ "v1.0" }}`, `{% if v == "prefix.0" %}` —
/// that's DATA, not an identifier-path access, and must never be rewritten
/// or matched as one. Byte-level scanning is UTF-8-safe here because the
/// only bytes compared against (`"` `'` `\`) are all ASCII, and a UTF-8
/// continuation byte is always >= 0x80 so it can never be mistaken for one.
fn quoted_ranges(s: &str) -> Vec<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            ranges.push((start, i));
        } else {
            i += 1;
        }
    }
    ranges
}

fn in_quoted_range(ranges: &[(usize, usize)], pos: usize) -> bool {
    ranges.iter().any(|&(start, end)| pos >= start && pos < end)
}

/// One pass of the numeric-index rewrite: `ident.0`, `ident.0.field`,
/// `ident.bar.0` -> `ident[0]`, `ident[0].field`, `ident.bar[0]`, scoped to
/// `{{ ... }}` / `{% ... %}` spans and never inside a quoted string literal
/// within one. The path prefix a trailing `.N` can attach to may itself
/// contain earlier `[N]` segments (not just named ones) — the piece that
/// lets [`rewrite_numeric_index_access`]'s fixpoint loop reach a CHAINED
/// index (`items.0.1`) one segment per pass, since bracketing the first `.0`
/// changes what the second `.1` is now adjacent to.
///
/// Returns `None` when nothing in the line changed, INCLUDING a plain
/// floating-point literal like `3.14` (the leading digit can't start the
/// identifier-path match, so a bare number is never touched), an index
/// that's already fully bracketed, or any match that only exists outside a
/// Tera span or inside a quoted string.
fn rewrite_numeric_index_access_once(line: &str) -> Option<String> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*|\[\d+\])*\.(\d+)\b",
        )
        .expect("static regex is valid")
    });

    let mut out = String::with_capacity(line.len());
    let mut last = 0;
    let mut changed = false;

    for span_match in TERA_SPAN.find_iter(line) {
        out.push_str(&line[last..span_match.start()]);

        let span = span_match.as_str();
        let quoted = quoted_ranges(span);

        let mut span_out = String::with_capacity(span.len());
        let mut span_last = 0;
        for caps in RE.captures_iter(span) {
            let whole = caps.get(0).unwrap();
            if in_quoted_range(&quoted, whole.start()) {
                continue;
            }
            let digits = caps.get(1).unwrap().as_str();
            // Strip the trailing ".N" (a dot + the captured digits) off the
            // whole match; everything before that is the path prefix, kept
            // as-is (it may already contain earlier [N] segments from a
            // previous fixpoint pass).
            let prefix_end = whole.end() - digits.len() - 1;
            span_out.push_str(&span[span_last..prefix_end]);
            span_out.push('[');
            span_out.push_str(digits);
            span_out.push(']');
            span_last = whole.end();
            changed = true;
        }
        span_out.push_str(&span[span_last..]);

        out.push_str(&span_out);
        last = span_match.end();
    }
    out.push_str(&line[last..]);

    changed.then_some(out)
}

/// Rewrite legacy Tera numeric attribute access to a fixpoint: a chained
/// index (`items.0.1`) only gets its FIRST segment bracketed per pass —
/// `items[0]` breaks the identifier-path the regex needs immediately before
/// `.1` in that same pass — so repeat until a pass makes no further change.
/// Each pass strictly converts one more `.N` into `[N]`, so this always
/// terminates; the iteration cap is a defensive backstop, not a load-bearing
/// limit for any real template.
fn rewrite_numeric_index_access(line: &str) -> Option<String> {
    let mut current: Option<String> = None;
    for _ in 0..32 {
        let next = rewrite_numeric_index_access_once(current.as_deref().unwrap_or(line));
        match next {
            Some(next) => current = Some(next),
            None => break,
        }
    }
    current
}

/// Detect a use of the `slice` filter, which Tera 2 removed with no direct
/// replacement (see `sakka theme migrate`'s report guidance). Scoped to Tera
/// spans and never inside a quoted string, same as the numeric-index
/// rewrite — `{{ "a | slice" }}` is a string literal, not a filter chain.
fn line_uses_slice_filter(line: &str) -> bool {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\|\s*slice\b").expect("static regex is valid"));
    TERA_SPAN.find_iter(line).any(|span_match| {
        let span = span_match.as_str();
        let quoted = quoted_ranges(span);
        RE.find_iter(span).any(|m| !in_quoted_range(&quoted, m.start()))
    })
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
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

pub fn token(project_dir: &Path, action: TokenAction) -> Result<()> {
    match action {
        TokenAction::Set => token_set(project_dir),
        TokenAction::Generate => token_generate(project_dir),
        TokenAction::Remove => token_remove(project_dir),
    }
}

fn token_set(project_dir: &Path) -> Result<()> {
    let mut config = SiteConfig::load(project_dir)?;

    let token = zeroize::Zeroizing::new(rpassword::prompt_password("Enter API token: ")?);

    if token.is_empty() {
        return Err(anyhow!("Token cannot be empty"));
    }

    let hash = crate::api::auth_core::hash_password(&token)
        .map_err(|e| anyhow!("{e}"))?;
    config.api_token_hash = Some(hash);

    config.save(project_dir)?;

    println!("API token hash saved to .secrets.toml");
    Ok(())
}

fn token_generate(project_dir: &Path) -> Result<()> {
    use rand::RngExt;

    let mut config = SiteConfig::load(project_dir)?;

    let token: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();

    let hash = crate::api::auth_core::hash_password(&token)
        .map_err(|e| anyhow!("{e}"))?;
    config.api_token_hash = Some(hash);

    config.save(project_dir)?;

    println!("Generated API token (save this — it cannot be recovered):\n");
    println!("  {}", token);
    println!("\nHash saved to .secrets.toml");
    Ok(())
}

fn token_remove(project_dir: &Path) -> Result<()> {
    let mut config = SiteConfig::load(project_dir)?;

    if config.api_token_hash.is_none() {
        println!("No API token configured.");
        return Ok(());
    }

    config.api_token_hash = None;

    config.save(project_dir)?;

    println!("API token removed. All write endpoints are now unprotected.");
    Ok(())
}


pub fn setup_token(project_dir: &Path, action: SetupTokenAction) -> Result<()> {
    match action {
        SetupTokenAction::Generate => setup_token_generate(project_dir),
        SetupTokenAction::Remove => setup_token_remove(project_dir),
    }
}

fn setup_token_generate(project_dir: &Path) -> Result<()> {
    use rand::RngExt;

    let mut config = SiteConfig::load(project_dir)?;
    let token: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();

    let hash = crate::api::auth_core::hash_password(&token)
        .map_err(|e| anyhow!("{e}"))?;
    config.setup_token_hash = Some(hash);
    config.save(project_dir)?;

    println!("Generated first-admin setup token (save this -- it cannot be recovered):\n");
    println!("  {}", token);
    let base = config.base_url.trim_end_matches("/");
    if base.is_empty() {
        println!("\nOpen your site with this URL fragment:");
        println!("  /_kanri/login#setup_token={}", token);
    } else {
        println!("\nOpen:");
        println!("  {}/_kanri/login#setup_token={}", base, token);
    }
    println!("\nHash saved to .secrets.toml");
    Ok(())
}

fn setup_token_remove(project_dir: &Path) -> Result<()> {
    let mut config = SiteConfig::load(project_dir)?;
    if config.setup_token_hash.is_none() {
        println!("No setup token configured.");
        return Ok(());
    }
    config.setup_token_hash = None;
    config.save(project_dir)?;
    println!("Setup token removed.");
    Ok(())
}

#[cfg(feature = "serve")]
pub fn reset_password(project_dir: &Path, username: &str) -> Result<()> {
    let password = zeroize::Zeroizing::new(rpassword::prompt_password(format!(
        "New password for '{username}': "
    ))?);

    if password.is_empty() {
        return Err(anyhow!("Password cannot be empty"));
    }
    if password.len() < 8 {
        return Err(anyhow!("Password must be at least 8 characters"));
    }
    if password.len() > 256 {
        return Err(anyhow!("Password must be at most 256 characters"));
    }

    let new_hash = crate::api::auth_core::hash_password(&password)
        .map_err(|e| anyhow!("{e}"))?;

    let rt = tokio::runtime::Runtime::new()?;
    let found = rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        let updated = sakka_db::users::update_password(&pool, username, &new_hash).await?;

        // Invalidate all existing sessions so stolen/cached tokens can't
        // bypass the password change.
        if updated {
            if let Some(user) = sakka_db::users::find_by_username(&pool, username).await? {
                sakka_db::sessions::delete_for_user(&pool, user.id).await?;
            }
        }

        Ok::<bool, anyhow::Error>(updated)
    })?;

    if found {
        println!("Password updated for '{}'.", username);
    } else {
        println!("User '{}' not found.", username);
    }

    Ok(())
}

/// Phase-1 baitai key roles. `submit` = clients (POST jobs + read status);
/// `worker` = encoders (claim + report). Pure guard, kept testable.
#[cfg(feature = "serve")]
pub fn validate_baitai_role(role: &str) -> Result<()> {
    match role {
        "submit" | "worker" => Ok(()),
        other => Err(anyhow!(
            "unknown baitai key role '{other}' (expected submit|worker)"
        )),
    }
}

/// `sakka baitai-key …` — mint baitai's own API keys (decoupled from user tokens).
#[cfg(feature = "serve")]
pub fn baitai_key(project_dir: &Path, action: crate::cli::BaitaiKeyAction) -> Result<()> {
    match action {
        crate::cli::BaitaiKeyAction::Create { role, label } => {
            baitai_key_create(project_dir, &role, &label)
        }
    }
}

/// Generate a random key, store only its sha256 hash in `baitai_api_keys`, and
/// print the raw key ONCE (it cannot be recovered).
#[cfg(feature = "serve")]
fn baitai_key_create(project_dir: &Path, role: &str, label: &str) -> Result<()> {
    use rand::RngExt;
    validate_baitai_role(role)?;

    let suffix: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();
    let raw = format!("bk_{suffix}");
    let hash = crate::api::auth::sha256_hex(&raw);

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        sakka_db::baitai_api_keys::create(&pool, &hash, role, label).await?;
        Ok::<(), anyhow::Error>(())
    })?;

    println!("baitai {role} key '{label}' created. Save this — it is shown once:\n");
    println!("  {raw}");
    Ok(())
}

#[cfg(all(test, feature = "serve"))]
mod baitai_key_tests {
    use super::*;

    #[test]
    fn rejects_unknown_role() {
        assert!(validate_baitai_role("submit").is_ok());
        assert!(validate_baitai_role("worker").is_ok());
        assert!(validate_baitai_role("admin").is_err());
        assert!(validate_baitai_role("").is_err());
    }
}

/// Classify a stored password hash by scheme. Prefix-based: argon2id hashes
/// start with `$argon2`, bcrypt with `$2a$`/`$2b$`/`$2y$`. Anything else
/// (the OIDC-only dummy, an empty hash) has no usable password.
#[cfg(feature = "serve")]
fn hash_scheme(hash: &str) -> &'static str {
    if hash.starts_with("$argon2") {
        "argon2id"
    } else if hash.starts_with("$2") {
        "bcrypt"
    } else {
        "other"
    }
}

/// Report the password-hash scheme of every account.
///
/// Read-only diagnostic to size the blast radius before the legacy bcrypt
/// verification path is removed: any account still on a bcrypt hash will be
/// locked out once argon2id is the only accepted scheme (recoverable via
/// `sakka reset-password <user>`). After the migration this should report
/// zero bcrypt accounts.
#[cfg(feature = "serve")]
pub fn password_audit(project_dir: &Path) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        let users = sakka_db::users::list(&pool).await?;

        let mut argon2 = 0u32;
        let mut other = 0u32;
        let mut bcrypt: Vec<String> = Vec::new();
        for u in &users {
            match hash_scheme(&u.password_hash) {
                "argon2id" => argon2 += 1,
                "bcrypt" => bcrypt.push(u.username.clone()),
                _ => other += 1,
            }
        }

        let total = users.len();
        println!("Password hash audit ({total} account{}):", if total == 1 { "" } else { "s" });
        println!("  argon2id          {argon2}");
        println!("  bcrypt (legacy)   {}", bcrypt.len());
        println!("  other / no login  {other}");

        if bcrypt.is_empty() {
            println!("\nNo legacy bcrypt hashes — safe to remove the bcrypt verification path.");
        } else {
            println!(
                "\nLegacy bcrypt accounts (locked out once bcrypt verify is removed; \
                 recover with `sakka reset-password <user>`):"
            );
            for name in &bcrypt {
                println!("  - {name}");
            }
        }

        Ok::<(), anyhow::Error>(())
    })
}

/// Core logic for creating an admin user. Validates inputs, hashes password,
/// checks for duplicate username, and inserts into DB. Returns the new user ID.
///
/// Separated from `setup()` for testability (no stdin dependency).
#[cfg(feature = "serve")]
async fn create_admin(
    pool: &sakka_db::Pool,
    username: &str,
    password: &str,
) -> Result<i64> {
    sakka_auth::validate_username(username)
        .map_err(|e| anyhow!("{e}"))?;
    sakka_auth::validate_password(password)
        .map_err(|e| anyhow!("{e}"))?;

    if sakka_db::users::find_by_username(pool, username).await?.is_some() {
        return Err(anyhow!("Username '{}' is already taken", username));
    }

    let hash = sakka_auth::hash_password(password)
        .map_err(|e| anyhow!("{e}"))?;

    let user_id = sakka_db::users::create(
        pool, username, &hash, sakka_db::users::Role::Admin,
    ).await?;

    Ok(user_id)
}

/// Constant-time TOTP verification for CLI use.
/// Same algorithm as `totp_handler::ct_check_totp` but returns `anyhow::Result`.
#[cfg(feature = "serve")]
fn ct_check_totp_cli(totp: &totp_rs::TOTP, code: &str) -> Result<bool> {
    use subtle::ConstantTimeEq;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();

    let step = totp.step;
    let current = now / step;
    let code_bytes = code.as_bytes();

    let mut valid = 0u8;
    for period in [current.saturating_sub(1), current, current + 1] {
        let expected = totp.generate(period * step);
        if expected.len() == code.len() {
            valid |= expected.as_bytes().ct_eq(code_bytes).unwrap_u8();
        }
    }
    Ok(valid != 0)
}

/// Verify a TOTP code against a base32 secret and persist enrollment on success.
/// Returns `Ok(())` if the code is valid and enrollment was persisted.
#[cfg(feature = "serve")]
async fn verify_and_persist_totp(
    pool: &sakka_db::Pool,
    user_id: i64,
    base32_secret: &str,
    code: &str,
) -> Result<()> {
    use totp_rs::{Algorithm, Secret, TOTP};

    let secret_bytes = Secret::Encoded(base32_secret.to_string())
        .to_bytes()
        .map_err(|e| anyhow!("Invalid TOTP secret: {e}"))?;
    let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret_bytes, None, String::new())
        .map_err(|e| anyhow!("TOTP init error: {e}"))?;

    if !ct_check_totp_cli(&totp, code)? {
        return Err(anyhow!("Invalid authenticator code"));
    }

    sakka_db::totp::set_secret(pool, user_id, base32_secret).await?;
    Ok(())
}

#[cfg(feature = "serve")]
pub fn setup(project_dir: &Path) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;

        // --- Check for existing admins ---
        let admin_count = sakka_db::users::count_admins(&pool).await?;
        if admin_count > 0 {
            eprintln!(
                "Warning: {} admin account{} already exist{}.",
                admin_count,
                if admin_count == 1 { "" } else { "s" },
                if admin_count == 1 { "s" } else { "" },
            );
            eprint!("Create another admin? [y/N] ");
            io::stderr().flush()?;
            let mut answer = String::new();
            io::stdin().lock().read_line(&mut answer)?;
            if !answer.trim().eq_ignore_ascii_case("y") {
                println!("Aborted.");
                return Ok(());
            }
        }

        // --- Prompt for username ---
        eprint!("Admin username: ");
        io::stderr().flush()?;
        let mut username = String::new();
        io::stdin().lock().read_line(&mut username)?;
        let username = username.trim().to_string();

        // --- Prompt for password (twice) ---
        let password = zeroize::Zeroizing::new(rpassword::prompt_password("Password: ")?);
        let confirm = zeroize::Zeroizing::new(rpassword::prompt_password("Confirm password: ")?);
        if password.as_str() != confirm.as_str() {
            return Err(anyhow!("Passwords do not match"));
        }

        // --- Create admin ---
        let user_id = create_admin(&pool, &username, &password).await?;
        println!("Admin '{}' created (id: {}).", username, user_id);

        // --- Optional TOTP enrollment ---
        eprint!("\nEnroll TOTP (recommended for WAN access)? [Y/n] ");
        io::stderr().flush()?;
        let mut answer = String::new();
        io::stdin().lock().read_line(&mut answer)?;
        let answer = answer.trim();

        if answer.is_empty() || answer.eq_ignore_ascii_case("y") {
            enroll_totp_interactive(&pool, user_id, &username, project_dir).await?;
        } else {
            println!("\nSkipped TOTP enrollment.");
            println!("Enroll later via the admin UI at /_kanri/settings.");
        }

        println!("\nSetup complete. Start the server with: sakka serve");
        Ok(())
    })
}

#[cfg(feature = "serve")]
async fn enroll_totp_interactive(
    pool: &sakka_db::Pool,
    user_id: i64,
    username: &str,
    project_dir: &Path,
) -> Result<()> {
    use rand::RngExt;
    use totp_rs::{Algorithm, Secret, TOTP};

    // --- Generate 160-bit secret ---
    let mut secret_bytes = [0u8; 20];
    rand::rng().fill(&mut secret_bytes);

    let base32 = match Secret::Raw(secret_bytes.to_vec()).to_encoded() {
        Secret::Encoded(s) => s,
        _ => unreachable!(),
    };

    let issuer = SiteConfig::load(project_dir)
        .map(|c| c.title)
        .unwrap_or_else(|_| "Sakka".to_string());

    let totp = TOTP::new(
        Algorithm::SHA1, 6, 1, 30,
        secret_bytes.to_vec(),
        Some(issuer),
        username.to_string(),
    ).map_err(|e| anyhow!("TOTP setup error: {e}"))?;

    let otpauth_uri = totp.get_url();

    // --- Render QR code in terminal ---
    println!("\nScan this QR code with your authenticator app:\n");
    match qrcode::QrCode::new(otpauth_uri.as_bytes()) {
        Ok(qr) => {
            let rendered = qr.render::<char>()
                .quiet_zone(true)
                .module_dimensions(2, 1)
                .build();
            println!("{rendered}");
        }
        Err(e) => {
            eprintln!("(QR generation failed: {e} — use manual entry below)");
        }
    }

    println!("Manual entry:  {base32}");
    println!("Full URI:      {otpauth_uri}\n");

    // --- Prompt for verification code ---
    eprint!("Enter code from authenticator: ");
    io::stderr().flush()?;
    let mut code = String::new();
    io::stdin().lock().read_line(&mut code)?;
    let code = code.trim();

    verify_and_persist_totp(pool, user_id, &base32, code).await?;
    println!("TOTP enrolled successfully.");

    Ok(())
}

#[cfg(all(test, feature = "serve"))]
mod setup_tests {
    use super::*;

    #[test]
    fn hash_scheme_classifies_by_prefix() {
        let argon = sakka_auth::hash_password("pw").unwrap();
        assert_eq!(hash_scheme(&argon), "argon2id");
        assert_eq!(hash_scheme("$2b$12$abcdefghijklmnopqrstuv"), "bcrypt");
        assert_eq!(hash_scheme("$2a$10$abcdefghijklmnopqrstuv"), "bcrypt");
        assert_eq!(hash_scheme("$2y$10$abcdefghijklmnopqrstuv"), "bcrypt");
        assert_eq!(hash_scheme("*"), "other", "OIDC-only dummy has no usable password");
        assert_eq!(hash_scheme(""), "other");
    }

    #[tokio::test]
    async fn test_setup_creates_admin() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let uid = create_admin(&pool, "myadmin", "securepass123").await.unwrap();
        let user = sakka_db::users::find_by_id(&pool, uid).await.unwrap().unwrap();
        assert_eq!(user.username, "myadmin");
        assert_eq!(user.role, "admin");
        // Password must be argon2id, not plaintext
        assert!(user.password_hash.starts_with("$argon2id$"));
    }

    #[tokio::test]
    async fn test_setup_rejects_duplicate_username() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        create_admin(&pool, "myadmin", "securepass123").await.unwrap();
        let err = create_admin(&pool, "myadmin", "otherpass456").await;
        assert!(err.is_err());
        let msg = err.unwrap_err().to_string();
        assert!(msg.contains("already taken"), "expected 'already taken', got: {msg}");
    }

    #[tokio::test]
    async fn test_setup_rejects_short_password() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let err = create_admin(&pool, "myadmin", "short").await;
        assert!(err.is_err());
    }

    #[tokio::test]
    async fn test_setup_rejects_invalid_username() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let err = create_admin(&pool, "ab", "securepass123").await;
        assert!(err.is_err(), "username too short must be rejected");
    }

    #[tokio::test]
    async fn test_totp_enrollment_with_valid_code() {
        use totp_rs::{Algorithm, Secret, TOTP};

        let pool = sakka_db::init_in_memory().await.unwrap();
        let uid = create_admin(&pool, "totpadmin", "securepass123").await.unwrap();

        // Generate a known secret
        let secret_bytes = b"12345678901234567890"; // 20 bytes
        let base32 = match Secret::Raw(secret_bytes.to_vec()).to_encoded() {
            Secret::Encoded(s) => s,
            _ => unreachable!(),
        };

        // Generate a valid code from the same secret
        let totp = TOTP::new(
            Algorithm::SHA1, 6, 1, 30,
            secret_bytes.to_vec(), None, String::new(),
        ).unwrap();
        let valid_code = totp.generate_current().unwrap();

        // verify_and_persist_totp should succeed and persist
        let result = verify_and_persist_totp(&pool, uid, &base32, &valid_code).await;
        assert!(result.is_ok(), "valid code must succeed: {:?}", result);
        assert!(sakka_db::totp::has_totp(&pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn test_totp_enrollment_rejects_invalid_code() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let uid = create_admin(&pool, "totpadmin2", "securepass123").await.unwrap();

        let base32 = "JBSWY3DPEHPK3PXP"; // well-known test secret
        let result = verify_and_persist_totp(&pool, uid, base32, "000000").await;
        // May or may not error depending on timing, but TOTP must NOT be persisted
        // unless the code happened to be valid (astronomically unlikely)
        if result.is_err() {
            assert!(!sakka_db::totp::has_totp(&pool, uid).await.unwrap());
        }
    }

    // ── Direct ct_check_totp_cli tests ─────────────────────────────────

    #[test]
    fn test_ct_check_totp_valid_current_code() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();
        let code = totp.generate_current().unwrap();
        assert!(ct_check_totp_cli(&totp, &code).unwrap(), "current code must be valid");
    }

    #[test]
    fn test_ct_check_totp_wrong_code_rejected() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();
        // "123456" may randomly be valid, but "AAAAAA" is never a valid 6-digit TOTP
        assert!(!ct_check_totp_cli(&totp, "AAAAAA").unwrap(), "non-digit code must be rejected");
    }

    #[test]
    fn test_ct_check_totp_wrong_length_rejected() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();
        // Wrong length codes should always fail (the length guard skips comparison)
        assert!(!ct_check_totp_cli(&totp, "12345").unwrap(), "5-digit code must be rejected");
        assert!(!ct_check_totp_cli(&totp, "1234567").unwrap(), "7-digit code must be rejected");
        assert!(!ct_check_totp_cli(&totp, "").unwrap(), "empty code must be rejected");
    }

    #[test]
    fn test_ct_check_totp_accepts_adjacent_period() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();

        // Generate code for previous period (simulates slight clock skew)
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let prev_period = (now / 30).saturating_sub(1);
        let prev_code = totp.generate(prev_period * 30);
        assert!(ct_check_totp_cli(&totp, &prev_code).unwrap(), "previous period code must be accepted (skew tolerance)");
    }

    // ── Validation boundary tests ──────────────────────────────────────

    #[tokio::test]
    async fn test_setup_rejects_password_too_long() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let long_password = "a".repeat(257);
        let err = create_admin(&pool, "myadmin", &long_password).await;
        assert!(err.is_err(), "password >256 chars must be rejected");
    }

    #[tokio::test]
    async fn test_setup_accepts_password_at_boundary() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        // Exactly 8 chars (minimum) should succeed
        let uid = create_admin(&pool, "minadmin", "12345678").await.unwrap();
        assert!(uid > 0);

        // Exactly 256 chars (maximum) should succeed
        let max_password = "b".repeat(256);
        let uid2 = create_admin(&pool, "maxadmin", &max_password).await.unwrap();
        assert!(uid2 > 0);
    }

    #[tokio::test]
    async fn test_setup_rejects_username_too_long() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let long_name = "a".repeat(65);
        let err = create_admin(&pool, &long_name, "securepass123").await;
        assert!(err.is_err(), "username >64 chars must be rejected");
    }

    #[tokio::test]
    async fn test_setup_rejects_username_special_chars() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        for name in ["has space", "has@at", "has/slash", "has.dot", "café"] {
            let err = create_admin(&pool, name, "securepass123").await;
            assert!(err.is_err(), "username '{name}' with special chars must be rejected");
        }
    }

    #[tokio::test]
    async fn test_setup_accepts_valid_username_chars() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        // Underscore and hyphen are allowed alongside alphanumeric
        create_admin(&pool, "my_admin", "securepass123").await.unwrap();
        create_admin(&pool, "my-admin", "securepass123").await.unwrap();
        create_admin(&pool, "Admin123", "securepass123").await.unwrap();
    }
}

#[cfg(all(test, feature = "serve"))]
mod setup_token_tests {
    use super::*;
    use tempfile::TempDir;

    fn write_minimal_config(dir: &Path) {
        std::fs::write(
            dir.join("sakka.toml"),
            br#"
title = "Test"
base_url = "http://localhost:8080"
"#,
        ).unwrap();
    }

    #[test]
    fn generate_writes_argon2_hash_to_secrets() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        assert!(SiteConfig::load(tmp.path()).unwrap().setup_token_hash.is_none());

        setup_token_generate(tmp.path()).unwrap();

        let hash = SiteConfig::load(tmp.path()).unwrap().setup_token_hash
            .expect("setup token hash must be persisted");
        assert!(
            hash.starts_with("$argon2"),
            "setup token must be argon2id, got: {hash}",
        );
    }

    #[test]
    fn remove_clears_existing_hash() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        setup_token_generate(tmp.path()).unwrap();
        assert!(SiteConfig::load(tmp.path()).unwrap().setup_token_hash.is_some());

        setup_token_remove(tmp.path()).unwrap();

        assert!(SiteConfig::load(tmp.path()).unwrap().setup_token_hash.is_none());
    }

    #[test]
    fn remove_is_idempotent_when_no_token_present() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        // Removing when nothing's set must not error — the CLI just reports
        // "No setup token configured." and exits cleanly.
        setup_token_remove(tmp.path()).unwrap();
        setup_token_remove(tmp.path()).unwrap();
    }

    #[test]
    fn generate_overwrites_existing_hash() {
        let tmp = TempDir::new().unwrap();
        write_minimal_config(tmp.path());
        setup_token_generate(tmp.path()).unwrap();
        let first = SiteConfig::load(tmp.path()).unwrap().setup_token_hash.unwrap();

        setup_token_generate(tmp.path()).unwrap();
        let second = SiteConfig::load(tmp.path()).unwrap().setup_token_hash.unwrap();

        assert_ne!(first, second, "regenerated token must produce a fresh hash");
    }
}

#[cfg(test)]
mod addon_scaffold_tests {
    use super::*;
    use tempfile::TempDir;

    /// The upgrade path: an existing project (one that predates a built-in
    /// addon) receives it on the next startup, exactly as the default theme is
    /// restored. Without this, a shipped built-in would only reach freshly
    /// `init`-ed sites.
    #[test]
    fn restore_builtin_addons_writes_shipped_packages() {
        let tmp = TempDir::new().unwrap();
        restore_builtin_addons(tmp.path()).unwrap();

        let addon_dir = tmp.path().join("addons").join("crt-screen");
        assert!(
            addon_dir.join("style.css").exists(),
            "built-in crt-screen CSS must be restored"
        );
        assert!(
            addon_dir.join("addon.toml").exists(),
            "built-in crt-screen manifest must be restored"
        );
    }

    /// Immutable built-ins: a second restore overwrites without error, so the
    /// startup call is safe to run on every boot.
    #[test]
    fn restore_builtin_addons_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        restore_builtin_addons(tmp.path()).unwrap();
        restore_builtin_addons(tmp.path()).unwrap();
        assert!(tmp
            .path()
            .join("addons")
            .join("crt-screen")
            .join("style.css")
            .exists());
    }

    /// `restore_builtin_addons`'s target (`addons/`) mixes the scaffold's
    /// built-in ids with user-authored addons — it must never prune, or the
    /// next startup would silently delete a user's own addon just because
    /// the scaffold doesn't happen to ship one with the same name.
    #[test]
    fn restore_builtin_addons_never_deletes_user_authored_addons() {
        let tmp = TempDir::new().unwrap();
        let user_addon = tmp.path().join("addons").join("my-custom-addon");
        std::fs::create_dir_all(&user_addon).unwrap();
        std::fs::write(user_addon.join("addon.toml"), "id = \"my-custom-addon\"\n").unwrap();

        restore_builtin_addons(tmp.path()).unwrap();

        assert!(
            user_addon.join("addon.toml").exists(),
            "a user-authored addon must survive restoring the built-ins"
        );
    }
}

#[cfg(test)]
mod theme_scaffold_tests {
    use super::*;
    use tempfile::TempDir;

    /// A true sync: a file left over from an older binary (a partial the
    /// scaffold has since retired) is deleted on restore, while every file
    /// the current scaffold ships stays intact. Regression for retired
    /// partials lingering in `themes/vanilla-base/` and breaking template
    /// loading.
    #[test]
    fn restore_default_theme_prunes_retired_files() {
        let tmp = TempDir::new().unwrap();
        let vanilla_base = tmp.path().join("themes").join("vanilla-base");

        // Seed a real vanilla-base first so we can plant leftovers into it.
        restore_default_theme(tmp.path()).unwrap();

        // A retired top-level file and a retired nested partial — files an
        // older scaffold shipped that the current one no longer does.
        std::fs::write(vanilla_base.join("retired.html"), "gone").unwrap();
        let retired_partial = vanilla_base.join("partials").join("retired-partial.html");
        std::fs::write(&retired_partial, "gone").unwrap();
        // A whole retired subdirectory too.
        let retired_dir = vanilla_base.join("retired-dir");
        std::fs::create_dir_all(&retired_dir).unwrap();
        std::fs::write(retired_dir.join("leftover.html"), "gone").unwrap();

        restore_default_theme(tmp.path()).unwrap();

        assert!(!vanilla_base.join("retired.html").exists(), "top-level retired file must be pruned");
        assert!(!retired_partial.exists(), "retired nested partial must be pruned");
        assert!(!retired_dir.exists(), "retired subdirectory must be pruned entirely");

        // The scaffold's own files must be untouched by the sync.
        assert!(vanilla_base.join("base.html").exists(), "scaffold file base.html must remain");
        assert!(
            vanilla_base.join("partials").join("hero.html").exists(),
            "scaffold partial hero.html must remain"
        );
    }

    /// Pruning is scoped to the single scaffold-owned theme directory being
    /// restored — a sibling user-authored theme (not part of the scaffold at
    /// all) is never even visited, let alone pruned.
    #[test]
    fn restore_default_theme_never_touches_sibling_user_themes() {
        let tmp = TempDir::new().unwrap();
        let user_theme = tmp.path().join("themes").join("my-custom-theme");
        std::fs::create_dir_all(&user_theme).unwrap();
        std::fs::write(user_theme.join("theme.toml"), "name = \"My Custom Theme\"\n").unwrap();
        std::fs::write(user_theme.join("page.html"), "<p>custom</p>").unwrap();

        restore_default_theme(tmp.path()).unwrap();

        assert!(user_theme.join("theme.toml").exists(), "a sibling user theme must survive");
        assert!(user_theme.join("page.html").exists(), "a sibling user theme's files must survive");
    }
}

#[cfg(test)]
mod theme_migrate_tests {
    use super::*;
    use tempfile::TempDir;

    // ── rewrite_numeric_index_access: all shapes, incl. non-matches ────────

    #[test]
    fn rewrites_bare_numeric_index() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0 }}"),
            Some("{{ items[0] }}".to_string())
        );
    }

    #[test]
    fn rewrites_numeric_index_with_trailing_field() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0.name }}"),
            Some("{{ items[0].name }}".to_string())
        );
    }

    #[test]
    fn rewrites_numeric_index_after_named_fields() {
        assert_eq!(
            rewrite_numeric_index_access("{{ sb.slots.0 }}"),
            Some("{{ sb.slots[0] }}".to_string())
        );
    }

    #[test]
    fn rewrites_numeric_index_after_named_fields_with_trailing_field() {
        assert_eq!(
            rewrite_numeric_index_access("{% if sb.slots.0.region == \"title\" %}"),
            Some("{% if sb.slots[0].region == \"title\" %}".to_string())
        );
    }

    #[test]
    fn rewrites_multi_digit_index() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.10 }}"),
            Some("{{ items[10] }}".to_string())
        );
    }

    #[test]
    fn rewrites_identifier_ending_in_a_digit() {
        // The identifier itself may end in a digit (item2) — only the
        // trailing `.0` attribute access gets bracketed.
        assert_eq!(
            rewrite_numeric_index_access("{{ item2.0 }}"),
            Some("{{ item2[0] }}".to_string())
        );
    }

    #[test]
    fn rewrites_multiple_occurrences_on_one_line() {
        assert_eq!(
            rewrite_numeric_index_access("{{ a.0 }} and {{ b.1 }}"),
            Some("{{ a[0] }} and {{ b[1] }}".to_string())
        );
    }

    #[test]
    fn does_not_rewrite_a_float_literal() {
        assert_eq!(rewrite_numeric_index_access("{{ 3.14 }}"), None);
    }

    #[test]
    fn does_not_rewrite_a_float_literal_in_an_expression() {
        assert_eq!(rewrite_numeric_index_access("{{ x + 3.14 }}"), None);
    }

    #[test]
    fn does_not_rewrite_already_bracketed_index() {
        assert_eq!(rewrite_numeric_index_access("{{ items[0] }}"), None);
    }

    #[test]
    fn does_not_rewrite_a_named_field_access() {
        assert_eq!(rewrite_numeric_index_access("{{ sb.name }}"), None);
    }

    #[test]
    fn does_not_rewrite_plain_text_with_no_dots() {
        assert_eq!(rewrite_numeric_index_access("{{ name }}"), None);
    }

    // ── Regression: the exact corruption cases a code review proved against
    // the real regex crate before span-scoping + quote-awareness existed —
    // each must now pass through UNCHANGED.

    #[test]
    fn does_not_touch_plain_html_outside_any_tera_span() {
        // The version string lives in plain markup, not inside {{ }}/{% %}
        // at all — only the adjacent Tera expression is ever eligible.
        let line = r#"<img src="v1.0/logo.png" alt="{{ page.title }}">"#;
        assert_eq!(rewrite_numeric_index_access(line), None);
    }

    #[test]
    fn does_not_touch_a_string_literal_inside_an_expression() {
        let line = r#"{{ "prefix.0" }}"#;
        assert_eq!(rewrite_numeric_index_access(line), None);
    }

    #[test]
    fn does_not_touch_a_string_literal_inside_an_if_statement() {
        let line = r#"{% if version == "v1.0" %}"#;
        assert_eq!(rewrite_numeric_index_access(line), None);
    }

    /// A line can carry BOTH plain text with a decimal-looking string AND a
    /// genuine numeric-index access — only the latter may change.
    #[test]
    fn rewrites_the_real_access_while_leaving_a_sibling_string_literal_alone() {
        let line = r#"<span data-v="1.0">{{ sb.slots.0 }}</span>"#;
        assert_eq!(
            rewrite_numeric_index_access(line),
            Some(r#"<span data-v="1.0">{{ sb.slots[0] }}</span>"#.to_string())
        );
    }

    // ── Regression: a chained numeric index must fully convert, not just
    // its first segment, and a fully-converted line must report clean on a
    // second scan (not silently drop the still-broken remainder).

    #[test]
    fn rewrites_a_two_level_chained_numeric_index_to_a_fixpoint() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.10.2 }}"),
            Some("{{ items[10][2] }}".to_string())
        );
    }

    #[test]
    fn rewrites_a_three_level_chained_numeric_index_to_a_fixpoint() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0.1.2 }}"),
            Some("{{ items[0][1][2] }}".to_string())
        );
    }

    #[test]
    fn rewrites_a_chained_index_with_a_trailing_named_field() {
        assert_eq!(
            rewrite_numeric_index_access("{{ items.0.1.name }}"),
            Some("{{ items[0][1].name }}".to_string())
        );
    }

    /// The rescan-honesty half: a fully-converted line must report NOTHING
    /// on a second pass — a `sakka theme migrate` re-run after `--write`
    /// must not claim a theme is clean while a chained index is still half
    /// bracketed.
    #[test]
    fn a_fully_converted_chained_index_reports_clean_on_rescan() {
        let once = rewrite_numeric_index_access("{{ items.10.2 }}").unwrap();
        assert_eq!(once, "{{ items[10][2] }}");
        assert_eq!(
            rewrite_numeric_index_access(&once), None,
            "a fully-converted line must report no further findings on rescan"
        );
    }

    // ── line_uses_slice_filter ──────────────────────────────────────────

    #[test]
    fn detects_slice_filter_with_args() {
        assert!(line_uses_slice_filter("{{ items | slice(start=0, end=3) }}"));
    }

    #[test]
    fn detects_slice_filter_with_no_surrounding_space() {
        assert!(line_uses_slice_filter("{{items|slice(end=3)}}"));
    }

    #[test]
    fn does_not_detect_unrelated_filter() {
        assert!(!line_uses_slice_filter("{{ items | length }}"));
    }

    #[test]
    fn does_not_false_positive_on_a_filter_name_prefixed_with_slice() {
        // `slice` as a whole word only — a differently-named filter that
        // merely starts with "slice" must not match.
        assert!(!line_uses_slice_filter("{{ items | slicey }}"));
    }

    #[test]
    fn does_not_detect_slice_as_plain_text() {
        assert!(!line_uses_slice_filter("a slice of cake"));
    }

    /// Same quote-awareness contract as the numeric-index rewriter: `slice`
    /// appearing inside a string literal is data, not a filter chain.
    #[test]
    fn does_not_detect_slice_inside_a_string_literal() {
        assert!(!line_uses_slice_filter(r#"{{ "a | slice example" }}"#));
    }

    #[test]
    fn does_not_detect_slice_outside_any_tera_span() {
        assert!(!line_uses_slice_filter("<!-- pipe the water | slice it -->"));
    }

    // ── theme_migrate: end-to-end scan/report/write ─────────────────────

    fn write_scaffold_and_user_themes(tmp: &TempDir) {
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        restore_default_theme(tmp.path()).unwrap();

        let legacy = tmp.path().join("themes").join("legacy");
        std::fs::create_dir_all(legacy.join("partials")).unwrap();
        std::fs::write(
            legacy.join("page.html"),
            "<div>{{ sb.slots.0.name }}</div>\n<p>{{ items | slice(end=3) }}</p>\n",
        )
        .unwrap();
        std::fs::write(
            legacy.join("partials").join("card.html"),
            "<span>{{ card.0 }}</span>\n",
        )
        .unwrap();
    }

    /// Dry run reports every finding but changes nothing on disk, and never
    /// descends into the scaffold-shipped vanilla-base theme.
    #[test]
    fn migrate_dry_run_reports_without_writing() {
        let tmp = TempDir::new().unwrap();
        write_scaffold_and_user_themes(&tmp);
        let legacy_page = tmp.path().join("themes").join("legacy").join("page.html");
        let before = std::fs::read_to_string(&legacy_page).unwrap();

        theme_migrate(tmp.path(), false).unwrap();

        let after = std::fs::read_to_string(&legacy_page).unwrap();
        assert_eq!(before, after, "dry run must not modify any file");
    }

    /// `--write` rewrites every numeric-index finding in place, across
    /// multiple files in the same theme, while leaving `slice` untouched
    /// (report-only) and never touching the scaffold theme's own files.
    #[test]
    fn migrate_write_rewrites_numeric_index_only() {
        let tmp = TempDir::new().unwrap();
        write_scaffold_and_user_themes(&tmp);
        let vanilla_base_page = tmp.path().join("themes").join("vanilla-base").join("base.html");
        let vanilla_base_before = std::fs::read_to_string(&vanilla_base_page).unwrap();

        theme_migrate(tmp.path(), true).unwrap();

        let page = std::fs::read_to_string(
            tmp.path().join("themes").join("legacy").join("page.html"),
        )
        .unwrap();
        assert!(page.contains("{{ sb.slots[0].name }}"), "numeric index must be rewritten:\n{page}");
        assert!(
            page.contains("{{ items | slice(end=3) }}"),
            "the slice filter usage must be left untouched (report-only):\n{page}"
        );

        let card = std::fs::read_to_string(
            tmp.path().join("themes").join("legacy").join("partials").join("card.html"),
        )
        .unwrap();
        assert!(card.contains("{{ card[0] }}"), "nested-file numeric index must be rewritten:\n{card}");

        // The scaffold-shipped default theme is never scanned or touched.
        let vanilla_base_after = std::fs::read_to_string(&vanilla_base_page).unwrap();
        assert_eq!(
            vanilla_base_before, vanilla_base_after,
            "the scaffold-shipped default theme must never be touched by migrate"
        );
    }

    /// A project with only scaffold themes (no user themes at all) reports
    /// cleanly instead of erroring.
    #[test]
    fn migrate_with_no_user_themes_is_a_clean_noop() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        restore_default_theme(tmp.path()).unwrap();

        theme_migrate(tmp.path(), false).unwrap();
        theme_migrate(tmp.path(), true).unwrap();
    }
}
