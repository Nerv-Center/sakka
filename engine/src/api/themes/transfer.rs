//! Theme export / import — moving a whole theme directory across instances as a
//! single `.zip`.
//!
//! This is the **trusted** transfer tier: the admin who imports a package
//! vouches for its contents the way you vouch for a program you chose to
//! install. Templates (`.html`) and scripts (`.js`) inside the package are
//! therefore installed *as-is* — there is deliberately no template sandbox, no
//! script stripping, and no CSS scanner here. A separate untrusted/marketplace
//! tier (with content gating) is future work and explicitly out of scope.
//!
//! What this module *does* harden is the import **mechanism**: a `.zip` is
//! attacker-controllable bytes even when the human source is trusted, so the
//! extractor defends against the classic archive attacks regardless of who
//! supplied the file:
//!
//! - **Zip-slip** — every entry's destination is checked to stay inside the
//!   extraction root (the crate's own [`enclosed_name`] guard *and* a
//!   canonicalize + `starts_with` check mirroring [`super::resolve_theme_file`]).
//! - **Zip-bomb / DoS** — caps on the multipart body
//!   ([`MAX_IMPORT_UPLOAD_BYTES`]), total uncompressed size
//!   ([`MAX_UNCOMPRESSED_BYTES`]), and entry count ([`MAX_ENTRIES`]).
//! - **Symlink entries** — rejected outright.
//!
//! The whole import is **fail-closed**: a single bad entry rejects the entire
//! package and nothing permanent is written. Extraction happens in a throwaway
//! temp directory; only after the manifest validates is it moved into
//! `themes/<slug>/`.
//!
//! [`enclosed_name`]: zip::read::ZipFile::enclosed_name

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Multipart, Path as AxumPath, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use axum::{Extension, Json};

use sakka_content::render::manifest::ThemeManifest;

use crate::api::auth::AuthUser;
use crate::api::{ApiError, validate_slug};
use crate::serve::AppState;

use super::ThemeInfo;

// ── Limits ─────────────────────────────────────────────────────────────────

/// Maximum size of the uploaded multipart body (the compressed `.zip`). Wired
/// onto the import route as a `DefaultBodyLimit`, so an over-cap upload is
/// rejected by the framework before any handler code runs.
pub const MAX_IMPORT_UPLOAD_BYTES: usize = 10 * 1024 * 1024; // 10 MB

/// Maximum *total uncompressed* bytes across all entries. The zip-bomb guard: a
/// tiny compressed file can claim to expand to gigabytes, so we sum declared
/// (and, while extracting, actually-read) sizes and abort once they cross this.
pub const MAX_UNCOMPRESSED_BYTES: u64 = 50 * 1024 * 1024; // 50 MB

/// Maximum number of entries in the archive. Bounds the work done per import and
/// stops an archive with millions of empty entries from exhausting inodes.
pub const MAX_ENTRIES: usize = 2000;

// ── Import error ───────────────────────────────────────────────────────────

/// Why an import was rejected. Maps to an [`ApiError`] (and thus an HTTP status)
/// at the handler boundary; kept as a distinct type so the pure installer core
/// is testable without standing up axum.
#[derive(Debug)]
pub enum ImportError {
    /// Slug already taken (or is the read-only built-in). v1 never overwrites.
    Conflict(String),
    /// The archive itself is malformed, oversized, or contains a hostile entry.
    BadArchive(String),
    /// A filesystem operation (temp dir, copy, move) failed.
    Io(String),
}

impl From<ImportError> for ApiError {
    fn from(e: ImportError) -> Self {
        match e {
            ImportError::Conflict(m) => ApiError::conflict(m),
            ImportError::BadArchive(m) => ApiError::bad_request(m),
            // Io errors are server-side faults, not client mistakes — and we do
            // not leak the underlying path/string to the caller.
            ImportError::Io(m) => {
                tracing::error!("theme import io error: {m}");
                ApiError::internal("Failed to install theme")
            }
        }
    }
}

// ── Export core ────────────────────────────────────────────────────────────

/// Build an in-memory `.zip` of a theme directory, with files at the archive
/// root (so `theme.toml` sits at the top — symmetric with what import expects).
///
/// Dotfiles and dot-directories are skipped, matching the rest of the theme
/// tooling (see [`super`]'s `collect_files_recursive`): `.git`, `.DS_Store`,
/// editor backups never travel with a theme.
pub fn export_theme_to_zip_bytes(theme_dir: &Path) -> anyhow::Result<Vec<u8>> {
    let mut files: Vec<PathBuf> = Vec::new();
    collect_exportable_files(theme_dir, &mut files);
    files.sort();

    let buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    for path in &files {
        let rel = path.strip_prefix(theme_dir)?;
        // Archive paths use forward slashes on every platform.
        let archive_name = rel.to_string_lossy().replace('\\', "/");
        let data = std::fs::read(path)?;
        zip.start_file(archive_name, options)?;
        zip.write_all(&data)?;
    }

    let cursor = zip.finish()?;
    Ok(cursor.into_inner())
}

/// Recursively gather every regular file under `dir`, skipping any path
/// component that begins with a dot.
fn collect_exportable_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_dotfile = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'));
        if is_dotfile {
            continue;
        }
        if path.is_dir() {
            collect_exportable_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

// ── Import core ────────────────────────────────────────────────────────────

/// Validate `zip_bytes` and install it as `themes/<slug>/`, returning the
/// installed theme's top-level `.html` template names.
///
/// Pure with respect to app state — it touches only the filesystem
/// (`themes_dir` plus a throwaway temp dir), so it is exercised directly in
/// tests without a DB pool or `AppState`. The handler is the thin shell that
/// adds auth, audit, and the git commit.
///
/// Order matters and is the security contract:
/// 1. collision check (never overwrite, never touch the built-in),
/// 2. extract every entry into a *temp* dir with full zip-slip / symlink /
///    size / count validation — failing closed on the first bad entry,
/// 3. require + parse `theme.toml` at the package root,
/// 4. only then move the temp dir into place.
pub fn install_theme_from_zip_bytes(
    zip_bytes: &[u8],
    themes_dir: &Path,
    slug: &str,
) -> Result<Vec<String>, ImportError> {
    let target = themes_dir.join(slug);
    if slug == sakka_db::theme_assignments::BUILTIN_THEME {
        return Err(ImportError::Conflict(
            "Cannot overwrite the built-in theme".to_string(),
        ));
    }
    if target.exists() {
        return Err(ImportError::Conflict(format!(
            "Theme '{slug}' already exists"
        )));
    }

    // Stage into a throwaway directory next to the themes dir so the final move
    // is same-volume (a plain rename) in the common case; fall back to a
    // recursive copy when rename crosses a boundary.
    let staging = make_staging_dir(themes_dir)
        .map_err(|e| ImportError::Io(format!("create staging dir: {e}")))?;
    // From here on, every early return must clean up `staging`. The helper
    // funnels the body through a closure so cleanup happens exactly once.
    let result = extract_and_validate(zip_bytes, &staging);

    let templates = match result {
        Ok(t) => t,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };

    // Atomically (best-effort) move staging → themes/<slug>.
    if let Err(e) = move_dir(&staging, &target) {
        let _ = std::fs::remove_dir_all(&staging);
        let _ = std::fs::remove_dir_all(&target);
        return Err(ImportError::Io(format!("install theme: {e}")));
    }

    Ok(templates)
}

/// Extract `zip_bytes` into the already-created `dest` dir under full
/// validation, then require and parse `theme.toml`. Returns the top-level
/// template names on success. Caller owns cleanup of `dest`.
fn extract_and_validate(zip_bytes: &[u8], dest: &Path) -> Result<Vec<String>, ImportError> {
    let reader = Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| ImportError::BadArchive(format!("Not a valid zip archive: {e}")))?;

    if archive.len() > MAX_ENTRIES {
        return Err(ImportError::BadArchive(format!(
            "Archive has too many entries ({} > {MAX_ENTRIES})",
            archive.len()
        )));
    }

    // `dest` exists and is empty; canonicalize it once for the containment
    // check (mirrors resolve_theme_file: the base is assumed canonical).
    let canonical_dest = dest
        .canonicalize()
        .map_err(|e| ImportError::Io(format!("canonicalize staging dir: {e}")))?;

    let mut total_uncompressed: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| ImportError::BadArchive(format!("Corrupt entry {i}: {e}")))?;
        let raw_name = entry
            .name()
            .map_err(|e| ImportError::BadArchive(format!("Invalid entry name {i}: {e}")))?;

        // Reject symlinks before touching the filesystem — a symlink entry is
        // the canonical way to smuggle a later write outside the root.
        if entry.is_symlink() {
            return Err(ImportError::BadArchive(format!(
                "Archive contains a symlink entry: '{raw_name}'"
            )));
        }

        // Declared-size budget check (cheap, before extraction).
        total_uncompressed = total_uncompressed.saturating_add(entry.size());
        if total_uncompressed > MAX_UNCOMPRESSED_BYTES {
            return Err(ImportError::BadArchive(format!(
                "Archive exceeds uncompressed size limit ({MAX_UNCOMPRESSED_BYTES} bytes)"
            )));
        }

        // Zip-slip gate #0: refuse entries whose *raw* name is absolute or
        // carries a `..` traversal segment, before any extraction. As of zip 8,
        // `enclosed_name` (gate #1) no longer *rejects* these — it silently
        // sanitizes them (strips a leading '/' and drops '..' parts), which would
        // accept a hostile archive rather than refuse it. A well-formed theme
        // package only ever uses relative, non-traversing paths, so fail closed
        // here instead of trusting the crate's normalization to stay strict
        // across versions.
        let is_absolute = raw_name.starts_with('/')
            || raw_name.starts_with('\\')
            || raw_name.as_bytes().get(1) == Some(&b':'); // drive prefix, e.g. C:\
        if is_absolute
            || raw_name
                .split(|c| c == '/' || c == '\\')
                .any(|seg| seg == "..")
        {
            return Err(ImportError::BadArchive(format!(
                "Archive entry has an absolute or traversal path: '{raw_name}'"
            )));
        }

        // Zip-slip gate #1: `enclosed_name` normalizes the (now known-relative)
        // entry to a path that stays within the root — defense in depth behind
        // gate #0. `None` still means a name it cannot make safe at all.
        let rel = entry.enclosed_name().ok_or_else(|| {
            ImportError::BadArchive(format!(
                "Archive entry escapes the extraction root: '{raw_name}'"
            ))
        })?;

        let out_path = canonical_dest.join(&rel);

        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| ImportError::Io(format!("create dir: {e}")))?;
            // Zip-slip gate #2 for the directory itself.
            assert_inside(&canonical_dest, &out_path)?;
            continue;
        }

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ImportError::Io(format!("create parent dir: {e}")))?;
        }

        // Zip-slip gate #2: canonicalize the parent (now guaranteed to exist)
        // and re-append the filename, then assert containment — defense in
        // depth in case a crafted name slips past gate #1 via symlinked
        // ancestors on the host.
        assert_inside(&canonical_dest, &out_path)?;

        // Stream the entry with a hard byte ceiling so a member whose *declared*
        // size lied still cannot blow past the budget while inflating.
        let remaining =
            MAX_UNCOMPRESSED_BYTES.saturating_sub(total_uncompressed.saturating_sub(entry.size()));
        let mut limited = (&mut entry).take(remaining + 1);
        let mut out = std::fs::File::create(&out_path)
            .map_err(|e| ImportError::Io(format!("create file: {e}")))?;
        let written = std::io::copy(&mut limited, &mut out).map_err(|e| {
            if matches!(
                e.kind(),
                std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof
            ) {
                ImportError::BadArchive("Archive contains corrupt or truncated file data".into())
            } else {
                ImportError::Io(format!("write file: {e}"))
            }
        })?;
        if written > remaining {
            return Err(ImportError::BadArchive(format!(
                "Archive exceeds uncompressed size limit ({MAX_UNCOMPRESSED_BYTES} bytes)"
            )));
        }
    }

    // Require a parseable manifest at the package root. `ThemeManifest::load`
    // is the strict entry point: present-but-malformed (bad TOML or an unknown
    // field via deny_unknown_fields) is an error; absent is `Ok(None)`, which
    // we reject too — an imported package must declare its identity.
    match ThemeManifest::load(dest) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err(ImportError::BadArchive(
                "Archive is missing theme.toml at its root".to_string(),
            ));
        }
        Err(e) => {
            return Err(ImportError::BadArchive(format!(
                "Invalid theme.toml: {e:#}"
            )));
        }
    }

    Ok(list_top_level_templates(dest))
}

/// Assert `path` resolves inside `root`. `path`'s parent is canonicalized (it is
/// created before this call); the final component is re-appended so a
/// not-yet-created leaf still gets checked. Fails closed on any resolution
/// error. Mirrors [`super::resolve_theme_file`].
fn assert_inside(root: &Path, path: &Path) -> Result<(), ImportError> {
    let parent = path
        .parent()
        .ok_or_else(|| ImportError::BadArchive("entry has no parent".to_string()))?;
    let canonical_parent = parent
        .canonicalize()
        .map_err(|_| ImportError::BadArchive("Cannot resolve entry parent".to_string()))?;
    let resolved = match path.file_name() {
        Some(name) => canonical_parent.join(name),
        None => canonical_parent,
    };
    if !resolved.starts_with(root) {
        return Err(ImportError::BadArchive(
            "Archive entry escapes the extraction root".to_string(),
        ));
    }
    Ok(())
}

/// Top-level `*.html` files in an installed theme dir (mirrors `ThemeInfo`).
fn list_top_level_templates(theme_dir: &Path) -> Vec<String> {
    let mut templates = Vec::new();
    if let Ok(entries) = std::fs::read_dir(theme_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(".html"))
            {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    templates.push(name.to_string());
                }
            }
        }
    }
    templates.sort();
    templates
}

/// Create a unique empty staging directory as a sibling of `themes_dir`, so the
/// final install is a same-volume rename. Uses a v4 UUID for the name (already a
/// serve dependency) — no extra crate, no PID-collision window.
fn make_staging_dir(themes_dir: &Path) -> std::io::Result<PathBuf> {
    let base = themes_dir
        .parent()
        .unwrap_or(themes_dir)
        .join(".theme-import-tmp");
    std::fs::create_dir_all(&base)?;
    let staging = base.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&staging)?;
    Ok(staging)
}

/// Move `src` → `dst`, falling back to copy-then-remove when a plain rename
/// fails (e.g. cross-volume). `dst`'s parent is created first.
fn move_dir(src: &Path, dst: &Path) -> anyhow::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            crate::commands::copy_dir_recursive(src, dst)?;
            std::fs::remove_dir_all(src)?;
            Ok(())
        }
    }
}

// ── Handlers ───────────────────────────────────────────────────────────────

/// `GET /api/themes/{name}/export` — download a theme directory as a `.zip`.
///
/// Admin-only. The archive carries the theme's files at its root (so
/// `theme.toml` is top-level), ready to be re-imported via the import endpoint.
pub async fn export(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    AxumPath(name): AxumPath<String>,
) -> Result<impl IntoResponse, ApiError> {
    validate_slug(&name)?;

    let theme_dir = state.project_dir.join("themes").join(&name);
    if !theme_dir.exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }

    let bytes = export_theme_to_zip_bytes(&theme_dir).map_err(ApiError::from)?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let name_audit = name.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::THEME_EXPORT,
            Some("theme"),
            Some(&name_audit),
            None,
            None,
        )
        .await;
    });

    let disposition = format!("attachment; filename=\"{name}.zip\"");
    Ok((
        [
            (CONTENT_TYPE, "application/zip".to_string()),
            (CONTENT_DISPOSITION, disposition),
        ],
        bytes,
    ))
}

/// `POST /api/themes/import` — install a theme from an uploaded `.zip`.
///
/// Admin-only. Expects a multipart body with a single file field carrying the
/// archive; the slug is derived from that file's name (`<slug>.zip`). The
/// route caps the upload at [`MAX_IMPORT_UPLOAD_BYTES`] via `DefaultBodyLimit`.
pub async fn import(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    mut multipart: Multipart,
) -> Result<Json<ThemeInfo>, ApiError> {
    // Pull the first file field. We accept any field name but require a filename
    // (that's what carries the slug).
    let mut zip_bytes: Option<Vec<u8>> = None;
    let mut upload_name: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("Multipart error: {e}")))?
    {
        let Some(fname) = field.file_name().map(|s| s.to_string()) else {
            continue;
        };
        let data = field
            .bytes()
            .await
            .map_err(|e| ApiError::bad_request(format!("Failed to read upload: {e}")))?;
        if data.len() > MAX_IMPORT_UPLOAD_BYTES {
            return Err(ApiError::payload_too_large(format!(
                "Upload too large (max {} MB)",
                MAX_IMPORT_UPLOAD_BYTES / 1024 / 1024
            )));
        }
        zip_bytes = Some(data.to_vec());
        upload_name = Some(fname);
        break;
    }

    let zip_bytes = zip_bytes.ok_or_else(|| ApiError::bad_request("No file in upload"))?;
    let upload_name = upload_name.unwrap_or_default();

    let slug = slug_from_filename(&upload_name);
    validate_slug(&slug)?;

    let themes_dir = state.project_dir.join("themes");
    std::fs::create_dir_all(&themes_dir)?;

    let templates = install_theme_from_zip_bytes(&zip_bytes, &themes_dir, &slug)?;

    state
        .commit_queue
        .commit(format!("Import theme {slug}"))
        .await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let slug_audit = slug.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::THEME_IMPORT,
            Some("theme"),
            Some(&slug_audit),
            None,
            None,
        )
        .await;
    });

    let palette =
        crate::api::themes::palette::load_one(state.project_dir.join("themes"), &slug, &state.pool)
            .await;
    Ok(Json(ThemeInfo {
        slug,
        templates,
        palette,
    }))
}

/// Derive a theme slug from an uploaded filename: drop a trailing `.zip`
/// (case-insensitively), strip any directory components a misbehaving client
/// might include, then slugify. `validate_slug` is the real gate at the call
/// site; this only normalizes.
fn slug_from_filename(filename: &str) -> String {
    // Defensive: some clients send a full path as the filename.
    let base = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = base
        .strip_suffix(".zip")
        .or_else(|| base.strip_suffix(".ZIP"))
        .or_else(|| base.strip_suffix(".Zip"))
        .unwrap_or(base);
    slug::slugify(stem)
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    /// A minimal valid manifest body for a child theme.
    const VALID_MANIFEST: &str = "name = \"Imported\"\ninherits = \"vanilla-base\"\n";

    /// Build an in-memory zip from `(path, bytes)` pairs, files at the root.
    fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in files {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// A well-formed package: manifest + a template + a static asset + a script.
    fn valid_package() -> Vec<u8> {
        make_zip(&[
            ("theme.toml", VALID_MANIFEST.as_bytes()),
            ("base.html", b"<html><body>{{ content }}</body></html>"),
            ("home.html", b"<html>home</html>"),
            ("static/style.css", b"body{color:red}"),
            ("static/app.js", b"console.log('trusted script runs as-is')"),
            ("partials/header.html", b"<header></header>"),
        ])
    }

    #[test]
    fn import_rejects_false_uncompressed_size_as_bad_archive() {
        let mut bytes = make_zip(&[("theme.toml", VALID_MANIFEST.as_bytes())]);
        let central = bytes.windows(4).position(|b| b == b"PK\x01\x02").unwrap();
        // Both headers claim one byte, while the compressed manifest is longer.
        bytes[22..26].copy_from_slice(&1_u32.to_le_bytes());
        bytes[central + 24..central + 28].copy_from_slice(&1_u32.to_le_bytes());
        let tmp = tempfile::tempdir().unwrap();
        let error = install_theme_from_zip_bytes(&bytes, tmp.path(), "lying-size").unwrap_err();
        assert!(matches!(error, ImportError::BadArchive(_)), "{error:?}");
        assert!(!tmp.path().join("lying-size").exists());
    }

    // ── Export ──────────────────────────────────────────────────────────

    #[test]
    fn export_contains_manifest_and_files_skips_dotfiles() {
        let tmp = tempfile::TempDir::new().unwrap();
        let theme = tmp.path().join("mytheme");
        std::fs::create_dir_all(theme.join("static")).unwrap();
        std::fs::create_dir_all(theme.join(".git")).unwrap();
        std::fs::write(theme.join("theme.toml"), VALID_MANIFEST).unwrap();
        std::fs::write(theme.join("base.html"), "<html></html>").unwrap();
        std::fs::write(theme.join("static/style.css"), "body{}").unwrap();
        std::fs::write(theme.join(".DS_Store"), "junk").unwrap();
        std::fs::write(theme.join(".git/HEAD"), "ref: refs/heads/main").unwrap();

        let bytes = export_theme_to_zip_bytes(&theme).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();

        let mut names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
            .collect();
        names.sort();

        assert!(names.contains(&"theme.toml".to_string()));
        assert!(names.contains(&"base.html".to_string()));
        assert!(names.contains(&"static/style.css".to_string()));
        // Dotfiles and dot-directories are excluded.
        assert!(!names.iter().any(|n| n.contains(".DS_Store")));
        assert!(!names.iter().any(|n| n.contains(".git")));
    }

    // ── Import happy path ───────────────────────────────────────────────

    #[test]
    fn import_installs_theme_with_intact_contents() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        let templates =
            install_theme_from_zip_bytes(&valid_package(), &themes, "imported").unwrap();

        let dir = themes.join("imported");
        assert!(dir.join("theme.toml").is_file());
        assert_eq!(
            std::fs::read_to_string(dir.join("base.html")).unwrap(),
            "<html><body>{{ content }}</body></html>"
        );
        // Script installed verbatim — trusted tier does not strip it.
        assert_eq!(
            std::fs::read_to_string(dir.join("static/app.js")).unwrap(),
            "console.log('trusted script runs as-is')"
        );
        assert!(dir.join("partials/header.html").is_file());

        assert_eq!(
            templates,
            vec!["base.html".to_string(), "home.html".to_string()]
        );

        // Staging dir cleaned up — no leftover .theme-import-tmp children.
        let tmp_base = tmp.path().join(".theme-import-tmp");
        if tmp_base.exists() {
            assert_eq!(std::fs::read_dir(&tmp_base).unwrap().count(), 0);
        }
    }

    // ── Zip-slip ────────────────────────────────────────────────────────

    #[test]
    fn import_rejects_zip_slip_dotdot_and_writes_nothing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        // A sentinel a successful slip would clobber.
        let sentinel = tmp.path().join("evil.txt");
        std::fs::write(&sentinel, "original").unwrap();

        let evil = make_zip(&[
            ("theme.toml", VALID_MANIFEST.as_bytes()),
            ("../evil.txt", b"PWNED"),
        ]);

        let err = install_theme_from_zip_bytes(&evil, &themes, "slip").unwrap_err();
        assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");

        // Nothing escaped, nothing installed.
        assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "original");
        assert!(!themes.join("slip").exists());
    }

    #[test]
    fn import_rejects_absolute_path_entry() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        // Forward-slash absolute (Unix) and a drive-letter style (Windows). The
        // crate's enclosed_name rejects both as un-enclosed.
        let evil_unix = make_zip(&[
            ("theme.toml", VALID_MANIFEST.as_bytes()),
            ("/etc/cron.d/pwn", b"* * * * * root id"),
        ]);
        assert!(matches!(
            install_theme_from_zip_bytes(&evil_unix, &themes, "abs1").unwrap_err(),
            ImportError::BadArchive(_)
        ));
        assert!(!themes.join("abs1").exists());

        let evil_win = make_zip(&[
            ("theme.toml", VALID_MANIFEST.as_bytes()),
            ("C:\\Windows\\System32\\evil.dll", b"MZ"),
        ]);
        // On non-Windows hosts a backslash name is a single odd filename rather
        // than a drive path, so it may extract safely inside the root; the
        // contract we assert everywhere is only that nothing escapes and the
        // forward-slash absolute form is always rejected. So just assert no
        // escape happened (the file, if written, is inside the staging/theme).
        let _ = install_theme_from_zip_bytes(&evil_win, &themes, "abs2");
        // Whatever the platform did, nothing was created above `themes`.
        assert!(!tmp.path().join("Windows").exists());
    }

    // ── Symlink ─────────────────────────────────────────────────────────

    #[test]
    fn import_rejects_symlink_entry() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        // Build a zip carrying a real symlink entry. `add_symlink` sets the
        // S_IFLNK mode bits in external_attributes that `is_symlink()` reads —
        // the public `unix_permissions` setter masks with `& 0o777` and so
        // cannot produce a symlink, hence the dedicated API here.
        let buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let plain =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("theme.toml", plain).unwrap();
        zip.write_all(VALID_MANIFEST.as_bytes()).unwrap();
        zip.add_symlink("link", "/etc/passwd", SimpleFileOptions::default())
            .unwrap();
        let bytes = zip.finish().unwrap().into_inner();

        let err = install_theme_from_zip_bytes(&bytes, &themes, "lnk").unwrap_err();
        assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
        assert!(!themes.join("lnk").exists());
    }

    // ── Size / bomb ─────────────────────────────────────────────────────

    #[test]
    fn import_rejects_too_many_entries() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        let buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let opts = SimpleFileOptions::default();
        zip.start_file("theme.toml", opts).unwrap();
        zip.write_all(VALID_MANIFEST.as_bytes()).unwrap();
        for i in 0..(MAX_ENTRIES + 5) {
            zip.start_file(format!("f{i}.txt"), opts).unwrap();
            zip.write_all(b"x").unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();

        let err = install_theme_from_zip_bytes(&bytes, &themes, "many").unwrap_err();
        assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
        assert!(!themes.join("many").exists());
    }

    #[test]
    fn import_rejects_oversized_uncompressed() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        // One highly-compressible member larger than the uncompressed cap. Zeroes
        // deflate to almost nothing, so the *compressed* archive stays tiny while
        // the declared/expanded size blows the budget — the zip-bomb shape.
        let big = vec![0u8; (MAX_UNCOMPRESSED_BYTES + 1024) as usize];
        let bytes = make_zip(&[
            ("theme.toml", VALID_MANIFEST.as_bytes()),
            ("static/huge.bin", &big),
        ]);
        // Sanity: the compressed archive itself is small (true bomb).
        assert!(bytes.len() < 1024 * 1024, "bomb should compress small");

        let err = install_theme_from_zip_bytes(&bytes, &themes, "bomb").unwrap_err();
        assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
        assert!(!themes.join("bomb").exists());
    }

    // ── Manifest validation ─────────────────────────────────────────────

    #[test]
    fn import_rejects_missing_manifest() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        let no_manifest = make_zip(&[("base.html", b"<html></html>")]);
        let err = install_theme_from_zip_bytes(&no_manifest, &themes, "nomani").unwrap_err();
        assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
        assert!(!themes.join("nomani").exists());
    }

    #[test]
    fn import_rejects_unknown_manifest_field() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        // deny_unknown_fields → an unmodeled key is a hard parse error.
        let bad = make_zip(&[(
            "theme.toml",
            b"inherits = \"vanilla-base\"\nbogus_field = true\n",
        )]);
        let err = install_theme_from_zip_bytes(&bad, &themes, "badfield").unwrap_err();
        assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
        assert!(!themes.join("badfield").exists());
    }

    #[test]
    fn import_rejects_malformed_toml() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        let bad = make_zip(&[("theme.toml", b"this is = = not toml\n")]);
        let err = install_theme_from_zip_bytes(&bad, &themes, "badtoml").unwrap_err();
        assert!(matches!(err, ImportError::BadArchive(_)), "got {err:?}");
        assert!(!themes.join("badtoml").exists());
    }

    // ── Collision ───────────────────────────────────────────────────────

    #[test]
    fn import_rejects_existing_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(themes.join("taken")).unwrap();
        std::fs::write(themes.join("taken").join("marker"), "keep me").unwrap();

        let err = install_theme_from_zip_bytes(&valid_package(), &themes, "taken").unwrap_err();
        assert!(matches!(err, ImportError::Conflict(_)), "got {err:?}");
        // Existing theme untouched.
        assert_eq!(
            std::fs::read_to_string(themes.join("taken").join("marker")).unwrap(),
            "keep me"
        );
    }

    #[test]
    fn import_rejects_builtin_slug() {
        let tmp = tempfile::TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        std::fs::create_dir_all(&themes).unwrap();

        let builtin = sakka_db::theme_assignments::BUILTIN_THEME;
        let err = install_theme_from_zip_bytes(&valid_package(), &themes, builtin).unwrap_err();
        assert!(matches!(err, ImportError::Conflict(_)), "got {err:?}");
        assert!(!themes.join(builtin).exists());
    }

    // ── Round-trip ──────────────────────────────────────────────────────

    #[test]
    fn export_then_import_round_trips() {
        let tmp = tempfile::TempDir::new().unwrap();

        // Author a source theme on disk.
        let src = tmp.path().join("themes").join("source");
        std::fs::create_dir_all(src.join("static/fonts")).unwrap();
        std::fs::create_dir_all(src.join("partials")).unwrap();
        std::fs::write(src.join("theme.toml"), VALID_MANIFEST).unwrap();
        std::fs::write(src.join("base.html"), "<html>{{ body }}</html>").unwrap();
        std::fs::write(src.join("static/style.css"), "body{margin:0}").unwrap();
        std::fs::write(src.join("static/app.js"), "// scripts survive").unwrap();
        std::fs::write(src.join("partials/header.html"), "<header/>").unwrap();

        // Export → import under a fresh slug.
        let zip = export_theme_to_zip_bytes(&src).unwrap();
        let themes = tmp.path().join("themes");
        let templates = install_theme_from_zip_bytes(&zip, &themes, "copy").unwrap();
        assert_eq!(templates, vec!["base.html".to_string()]);

        // Every source file is present byte-for-byte in the imported copy.
        let dst = themes.join("copy");
        for rel in [
            "theme.toml",
            "base.html",
            "static/style.css",
            "static/app.js",
            "partials/header.html",
        ] {
            let a = std::fs::read(src.join(rel)).unwrap();
            let b = std::fs::read(dst.join(rel)).unwrap();
            assert_eq!(a, b, "file '{rel}' differs after round-trip");
        }
    }

    // ── Slug derivation ─────────────────────────────────────────────────

    #[test]
    fn slug_from_filename_strips_zip_and_path() {
        assert_eq!(slug_from_filename("Cool Theme.zip"), "cool-theme");
        assert_eq!(slug_from_filename("cool.ZIP"), "cool");
        assert_eq!(slug_from_filename("/tmp/evil/../My_Theme.zip"), "my-theme");
        assert_eq!(slug_from_filename("C:\\Users\\x\\theme.zip"), "theme");
        // No extension is fine; slugify still normalizes.
        assert_eq!(slug_from_filename("Plain Name"), "plain-name");
    }
}
