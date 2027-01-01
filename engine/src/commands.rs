//! Site scaffolding, theme maintenance and token CLI commands.

#[cfg(feature = "serve")]
mod server;
#[cfg(all(test, feature = "serve"))]
pub(crate) use server::enroll_account;
#[cfg(feature = "serve")]
pub use server::{password_audit, reset_password, setup, setup_totp};
#[cfg(feature = "serve")]
mod baitai_key;
#[cfg(feature = "serve")]
pub use baitai_key::{baitai_key, submit_key_warnings};
#[cfg(feature = "serve")]
mod operator;
#[cfg(feature = "serve")]
pub use operator::operator;
mod starter_files;

#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use include_dir::{Dir, include_dir};

use crate::builder::BASE_THEME;
use crate::cli::{NewKind, SetupTokenAction, TokenAction};
use crate::project_lock::ordinary;
use sakka_content::config::SiteConfig;

/// The settings file at the root of a site and of the scaffold.
const SETTINGS: &str = "sakka.toml";

/// All scaffold files embedded at compile time. Adding files to the folders of
/// `scaffold/` automatically includes them — no Rust code changes.
static SCAFFOLD: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/scaffold");

/// Fails outside a project folder, which is the one with `sakka.toml`.
#[cfg(any(unix, feature = "serve"))]
pub(crate) fn require_settings(project_dir: &Path) -> Result<()> {
    let settings = project_dir.join("sakka.toml");
    if !settings.is_file() {
        return Err(anyhow!(
            "{} not found. Run this command in the project folder.",
            settings.display()
        ));
    }
    Ok(())
}

pub fn init(project_dir: &Path, name: Option<String>) -> Result<()> {
    std::fs::create_dir_all(project_dir)?;
    let _sources = crate::project_lock::source(project_dir)?;
    // A folder with settings is a site. Its settings, content, library and other
    // themes belong to the user, and so does the choice to delete them.
    let settings = project_dir.join(SETTINGS);
    let present = starter_files::read_settings(&settings)?;
    if let (Some(text), Some(name)) = (&present, &name) {
        let table: toml::Table = text
            .parse()
            .with_context(|| format!("Failed to read {}", settings.display()))?;
        if table.get("title").and_then(toml::Value::as_str) != Some(name) {
            return Err(anyhow!(
                "There is already a site in {}. Run `sakka init` without `--name` to replace \
                 its default theme and built-in addons.",
                project_dir.display()
            ));
        }
    }

    // Always overwrite the default theme and the built-in addons from the
    // scaffold. They are immutable: users who want customization should create
    // a new theme via `sakka new theme`. This ensures they stay in sync with
    // the binary and get bug fixes / new partials.
    restore_default_theme(project_dir)?;
    restore_builtin_addons(project_dir)?;

    // Write sakka.typ stub so tinymist (Typst LSP) can resolve #import "sakka.typ"
    // Uses LSP-specific stub without html.elem for proper type checking.
    overwrite(
        &project_dir.join("sakka.typ"),
        sakka_content::compiler::typst_compiler::SAKKA_HELPERS_LSP.as_bytes(),
    )?;

    if present.is_some() {
        println!(
            "Replaced the default theme, the built-in addons and sakka.typ in {}",
            project_dir.display()
        );
        return Ok(());
    }

    starter_files::add(&SCAFFOLD, project_dir)?;
    let site_name = name.unwrap_or_else(|| {
        project_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("My Blog")
            .to_string()
    });
    // The settings come last because they make the folder a site. If a run stops
    // before this, the next one writes what is missing.
    let template = SCAFFOLD
        .get_file(SETTINGS)
        .and_then(|file| file.contents_utf8())
        .ok_or_else(|| anyhow!("Scaffold missing {SETTINGS}"))?;
    let title = toml::Value::from(site_name.as_str()).to_string();
    starter_files::write_settings(&settings, &template.replace("\"{{site_name}}\"", &title))?;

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
    let themes = project_dir.join("themes");
    refuse_link(&themes)?;
    restore_default_theme_at(&themes.join(BASE_THEME))
}

/// Populate a staged theme without requiring a second project directory.
pub(crate) fn restore_default_theme_at(target: &Path) -> Result<()> {
    let default_theme_scaffold = SCAFFOLD
        .get_dir(format!("themes/{BASE_THEME}"))
        .ok_or_else(|| anyhow!("Scaffold missing themes/{BASE_THEME} directory"))?;

    extract_dir_overwrite(default_theme_scaffold, target, true)?;
    Ok(())
}

/// Restore the built-in addon packages from the embedded scaffold on every
/// startup and every `sakka init` — the same contract as
/// [`restore_default_theme`]. Built-ins are immutable: overwriting them keeps
/// each in sync with the binary, so bug fixes and newly-shipped built-in addons
/// reach existing sites on upgrade.
///
/// Only the ids the scaffold ships are written; user-authored addons (any other
/// id under `addons/`) are never touched. A no-op when the binary ships no
/// built-in addons, so it is safe to call unconditionally.
pub fn restore_builtin_addons(project_dir: &Path) -> Result<()> {
    let Some(addons_scaffold) = SCAFFOLD.get_dir("addons") else {
        return Ok(()); // no built-in addons shipped with this binary
    };
    let target = project_dir.join("addons");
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
///
/// A link in the place of `target` or of anything `dir` has is an error, as it
/// is when the server replaces these files. Behind it can be a folder of the user.
fn extract_dir_overwrite(dir: &Dir<'_>, target: &Path, prune: bool) -> Result<()> {
    refuse_link(target)?;
    std::fs::create_dir_all(target)
        .with_context(|| format!("Failed to create {}", target.display()))?;
    for file in dir.files() {
        let rel = file.path().strip_prefix(dir.path()).unwrap_or(file.path());
        overwrite(&target.join(rel), file.contents())?;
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

/// Write `contents` to `path`. A file that has them already is not written.
fn overwrite(path: &Path, contents: &[u8]) -> Result<()> {
    refuse_link(path)?;
    if std::fs::read(path).is_ok_and(|present| present == contents) {
        return Ok(());
    }
    std::fs::write(path, contents).with_context(|| format!("Failed to write {}", path.display()))
}

/// Refuse a link at `path`, and also a pipe, a device or any other special file:
/// reading one can block, and what is written to it is lost. On Windows that is
/// every reparse point. An ordinary file or folder, or nothing at all, is fine.
fn refuse_link(path: &Path) -> Result<()> {
    ordinary(path).with_context(|| format!("Failed to replace {}", path.display()))?;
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
        .chain(
            dir.dirs()
                .filter_map(|d| d.path().file_name().map(|n| n.to_os_string())),
        )
        .collect();

    for entry in entries {
        let entry = entry?;
        if keep.contains(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        removed.with_context(|| format!("Failed to delete {}", path.display()))?;
        tracing::warn!(
            "pruning file the scaffold no longer ships: {}",
            path.display()
        );
    }
    Ok(())
}

pub fn new(project_dir: &Path, kind: NewKind) -> Result<()> {
    let _sources = crate::project_lock::source(project_dir)?;
    match kind {
        NewKind::Space { name } => new_space(project_dir, &name),
        NewKind::Category { path } => new_category(project_dir, &path),
        NewKind::Post { path, title } => new_post(project_dir, &path, &title),
        NewKind::Theme { name, from } => new_theme(project_dir, &name, &from),
    }
}

/// The slug for a new space, category or post: `name` transliterated, cut to
/// fit and checked against the rule the site build applies.
fn name_slug(name: &str) -> Result<String> {
    let slug = sakka_content::identifier::slug_from_name(name);
    sakka_content::identifier::check_address_part(&slug)
        .map_err(|error| anyhow!("Slug made from '{name}' {error}"))?;
    Ok(slug)
}

/// The text of a `_space.toml` or `_category.toml` that sets only `name`.
fn name_file(name: &str) -> Result<String> {
    #[derive(serde::Serialize)]
    struct NameFile<'a> {
        name: &'a str,
    }
    Ok(toml::to_string(&NameFile { name })?)
}

fn new_space(project_dir: &Path, name: &str) -> Result<()> {
    let slug = name_slug(name)?;
    let dir = project_dir.join("content").join(&slug);

    if dir.exists() {
        return Err(anyhow!("Space '{}' already exists", slug));
    }

    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("_space.toml"), name_file(name)?)?;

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
    let category_slug = name_slug(category_name)?;

    let space_dir = project_dir.join("content").join(space_slug);
    if !space_dir.exists() {
        return Err(anyhow!("Space '{}' does not exist", space_slug));
    }

    let cat_dir = space_dir.join(&category_slug);
    if cat_dir.exists() {
        return Err(anyhow!("Category '{}' already exists", category_slug));
    }

    std::fs::create_dir_all(&cat_dir)?;
    std::fs::write(cat_dir.join("_category.toml"), name_file(category_name)?)?;

    println!(
        "Created category: content/{}/{}/",
        space_slug, category_slug
    );
    Ok(())
}

fn new_post(project_dir: &Path, path: &str, title: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 2 {
        return Err(anyhow!("Post path must be space/category, got: {}", path));
    }

    let space_slug = parts[0];
    let category_slug = parts[1];
    for (part, value) in [("Space", space_slug), ("Category", category_slug)] {
        sakka_content::identifier::check_address_part(value)
            .map_err(|error| anyhow!("{part} '{value}' {error}"))?;
    }
    let post_slug = name_slug(title)?;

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

    let today = sakka_content::dates::local_today();
    #[derive(serde::Serialize)]
    struct NewPostFrontmatter<'a> {
        title: &'a str,
        date: &'a str,
        tags: Vec<String>,
        draft: bool,
    }
    let frontmatter = toml::to_string(&NewPostFrontmatter {
        title,
        date: &today,
        tags: Vec::new(),
        draft: true,
    })?;
    let heading = if title.trim() == title
        && !title.contains("  ")
        && title
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | ',' | '!' | '?'))
    {
        title.to_owned()
    } else {
        let mut heading = String::from("#text(\"");
        for ch in title.chars() {
            match ch {
                '"' => heading.push_str(r#"\""#),
                '\\' => heading.push_str(r"\\"),
                // Wikilinks are expanded before Typst parses string literals.
                '[' => heading.push_str(r"\u{5b}"),
                ' ' => heading.push(ch),
                ch if ch.is_control() || ch.is_whitespace() => {
                    heading.push_str(&format!(r"\u{{{:x}}}", u32::from(ch)));
                }
                ch => heading.push(ch),
            }
        }
        heading.push_str("\")");
        heading
    };
    let content = format!(
        "---\n{frontmatter}# type = \"page\"\n# series = \"series-slug\"\n# episode = 1\n# refs = [\"{space_slug}/{category_slug}/some-post\"]\n---\n\n= {heading}\n\nWrite your content here.\n"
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
    if from != BASE_THEME {
        println!("  (based on '{}')", from);
    }
    Ok(())
}

pub fn theme(project_dir: &Path, action: crate::cli::ThemeAction) -> Result<()> {
    let _sources = crate::project_lock::source(project_dir)?;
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
                .filter_map(|sub| {
                    sub.path()
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(String::from)
                })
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
                        kind: FindingKind::RemovedSliceFilter {
                            line_text: line.to_string(),
                        },
                    });
                }
                if let Some(after) = rewrite_numeric_index_access(line) {
                    findings.push(MigrationFinding {
                        theme: theme_name.clone(),
                        file: path.clone(),
                        line: line_no,
                        kind: FindingKind::NumericIndex {
                            before: line.to_string(),
                            after,
                        },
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

    let numeric_count = findings
        .iter()
        .filter(|f| matches!(f.kind, FindingKind::NumericIndex { .. }))
        .count();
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
                    f.theme,
                    rel.display(),
                    f.line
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
                by_file
                    .entry(f.file.clone())
                    .or_default()
                    .push((f.line, after.clone()));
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
        regex::Regex::new(r"[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*|\[\d+\])*\.(\d+)\b")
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
            let whole = caps.get_match();
            if in_quoted_range(&quoted, whole.start()) {
                continue;
            }
            let (_, [digits]) = caps.extract();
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
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\|\s*slice\b").expect("static regex is valid")
    });
    TERA_SPAN.find_iter(line).any(|span_match| {
        let span = span_match.as_str();
        let quoted = quoted_ranges(span);
        RE.find_iter(span)
            .any(|m| !in_quoted_range(&quoted, m.start()))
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
    let _sources = crate::project_lock::source(project_dir)?;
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

    let hash = sakka_auth::hash_password(&token).map_err(|e| anyhow!("{e}"))?;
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

    let hash = sakka_auth::hash_password(&token).map_err(|e| anyhow!("{e}"))?;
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
    let _sources = crate::project_lock::source(project_dir)?;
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

    let hash = sakka_auth::hash_password(&token).map_err(|e| anyhow!("{e}"))?;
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
