//! Theme export / import — moving a whole theme directory across instances as a
//! single `.zip`, with the theme's settings from the database in
//! [`settings::SETTINGS_FILE`] at the archive root.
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
use axum::http::HeaderMap;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use axum::{Extension, Json};

use sakka_content::identifier::is_windows_alias;
use sakka_content::render::manifest::ThemeManifest;

use crate::api::auth::AuthUser;
use crate::api::{ApiError, validate_new_file_name, validate_slug};
use crate::serve::AppState;

use super::ThemeInfo;

mod settings;

use sakka_db::theme_configs::ThemeConfigRow;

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
/// root (so `theme.toml` sits at the top — symmetric with what import expects),
/// plus `settings_file` (the theme's stored settings, from
/// [`settings::to_file`]) as [`settings::SETTINGS_FILE`] when given.
///
/// Dotfiles and dot-directories are skipped, matching the rest of the theme
/// tooling (see [`super`]'s `collect_files_recursive`): `.git`, `.DS_Store`,
/// editor backups never travel with a theme. A settings file in the folder
/// (left by an older importer) is skipped too: the database is the source.
pub fn export_theme_to_zip_bytes(
    theme_dir: &Path,
    settings_file: Option<&[u8]>,
) -> anyhow::Result<Vec<u8>> {
    let mut files: Vec<PathBuf> = Vec::new();
    collect_exportable_files(theme_dir, &mut files);
    let stale_settings = theme_dir.join(settings::SETTINGS_FILE);
    files.retain(|path| *path != stale_settings);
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
    if let Some(file) = settings_file {
        zip.start_file(settings::SETTINGS_FILE, options)?;
        zip.write_all(file)?;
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

/// What an import installed.
#[derive(Debug)]
pub struct InstalledTheme {
    /// The theme's top-level `.html` template names.
    pub templates: Vec<String>,
    /// The settings from the archive's [`settings::SETTINGS_FILE`], for the
    /// caller to store; empty when the archive has none.
    pub settings: Vec<ThemeConfigRow>,
}

/// Validate `zip_bytes` and install its files as `themes/<slug>/`, returning
/// the installed theme's top-level `.html` template names and the settings the
/// archive carries (which this function does not store).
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
/// 3. require + parse `theme.toml` at the package root, and parse the settings
///    file when there is one (taking it out of the theme folder),
/// 4. only then move the temp dir into place.
#[cfg(test)]
pub fn install_theme_from_zip_bytes(
    zip_bytes: &[u8],
    themes_dir: &Path,
    slug: &str,
) -> Result<InstalledTheme, ImportError> {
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

    let installed = match result {
        Ok(installed) => installed,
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

    Ok(installed)
}

/// Extract `zip_bytes` into the already-created `dest` dir under full
/// validation, then require and parse `theme.toml` and take out and parse the
/// settings file. Caller owns cleanup of `dest`.
fn extract_and_validate(zip_bytes: &[u8], dest: &Path) -> Result<InstalledTheme, ImportError> {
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
        if is_absolute || raw_name.split(['/', '\\']).any(|seg| seg == "..") {
            return Err(ImportError::BadArchive(format!(
                "Archive entry has an absolute or traversal path: '{raw_name}'"
            )));
        }

        // Windows opens a device or another entry under some names, and a
        // stream of another file under a name with a colon. A theme package is
        // copied between systems, so it is refused on every host.
        if raw_name
            .split(['/', '\\'])
            .any(|name| name != "." && (is_windows_alias(name) || name.contains(':')))
        {
            return Err(ImportError::BadArchive(format!(
                "Rename '{raw_name}' in the archive. The name is reserved, contains a colon, \
                 or ends in a dot or space."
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

        // The settings file is parsed into memory, so it gets its own, much
        // smaller cap, checked before it is written out.
        if rel == Path::new(settings::SETTINGS_FILE)
            && entry.size() > settings::MAX_FILE_BYTES as u64
        {
            return Err(ImportError::BadArchive(format!(
                "{} is too large ({} bytes, the limit is {})",
                settings::SETTINGS_FILE,
                entry.size(),
                settings::MAX_FILE_BYTES
            )));
        }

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

    let settings_path = dest.join(settings::SETTINGS_FILE);
    let settings = if settings_path.is_file() {
        // An entry can understate its size; check what was written before
        // reading it into memory.
        let len = std::fs::metadata(&settings_path)
            .map_err(|e| ImportError::Io(format!("read settings: {e}")))?
            .len();
        if len > settings::MAX_FILE_BYTES as u64 {
            return Err(ImportError::BadArchive(format!(
                "{} is too large ({len} bytes, the limit is {})",
                settings::SETTINGS_FILE,
                settings::MAX_FILE_BYTES
            )));
        }
        let bytes = std::fs::read(&settings_path)
            .map_err(|e| ImportError::Io(format!("read settings: {e}")))?;
        std::fs::remove_file(&settings_path)
            .map_err(|e| ImportError::Io(format!("remove settings file: {e}")))?;
        settings::from_file(&bytes).map_err(ImportError::BadArchive)?
    } else {
        Vec::new()
    };

    Ok(InstalledTheme {
        templates: list_top_level_templates(dest),
        settings,
    })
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
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                templates.push(name.to_string());
            }
        }
    }
    templates.sort();
    templates
}

/// Create a unique empty staging directory as a sibling of `themes_dir`, so the
/// final install is a same-volume rename. Uses a v4 UUID for the name (already a
/// serve dependency) — no extra crate, no PID-collision window.
#[cfg(test)]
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
#[cfg(test)]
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

/// `POST /api/themes/{name}/export` — download a theme directory as a `.zip`.
///
/// Admin-only. The archive carries the theme's files at its root (so
/// `theme.toml` is top-level) and its stored settings, ready to be re-imported
/// via the import endpoint.
///
/// A POST because each export writes an audit row: the origin check refuses
/// a session POST from another origin, so a page there cannot add rows in the
/// operator's name, which it could with a GET.
///
/// The audit row is written in a transaction that rechecks the credential
/// and the operator role, so an export whose session ended or whose operator
/// was removed while it ran writes nothing and sends no archive.
pub async fn export(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    AxumPath(name): AxumPath<String>,
) -> Result<impl IntoResponse, ApiError> {
    validate_slug(&name)?;

    super::files::require_installed(&state, &name).await?;
    let theme_dir = state.project_dir.join("themes").join(&name);

    let mut settings = sakka_db::theme_configs::get_all(&state.pool, &name).await?;
    settings.retain(|(scope, _, _)| settings::is_theme_wide(scope));
    // Fail clearly, before building the archive, when the settings exceed
    // what an import accepts.
    let settings_file = if settings.is_empty() {
        None
    } else {
        Some(settings::to_file(&settings).map_err(ApiError::conflict)?)
    };
    let bytes = tokio::task::spawn_blocking(move || {
        export_theme_to_zip_bytes(&theme_dir, settings_file.as_deref())
    })
    .await?
    .map_err(ApiError::from)?;

    // The row is written before the archive leaves; a failed insert answers
    // 500 instead of an export with no trace.
    let mut authority =
        crate::api::settings_scoped::begin_current_admin_write(&state, &auth_user, &headers, true)
            .await?;
    authority
        .audit(
            sakka_db::audit::actions::THEME_EXPORT,
            Some("theme"),
            Some(&name),
            None,
        )
        .await?;
    authority.commit().await?;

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
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<ThemeInfo>, ApiError> {
    // Consume the complete upload before admitting a mutation. Retain the
    // first file field and drain other fields without buffering them.
    let mut zip_bytes: Option<Vec<u8>> = None;
    let mut upload_name: Option<String> = None;

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("Multipart error: {e}")))?
    {
        if zip_bytes.is_none()
            && let Some(fname) = field.file_name().map(str::to_owned)
        {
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
        } else {
            while field
                .chunk()
                .await
                .map_err(|e| ApiError::bad_request(format!("Failed to read upload: {e}")))?
                .is_some()
            {}
        }
    }

    let zip_bytes = zip_bytes.ok_or_else(|| ApiError::bad_request("No file in upload"))?;
    let upload_name = upload_name.unwrap_or_default();

    let slug = slug_from_filename(&upload_name);
    validate_new_file_name(&slug)?;

    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut authority = crate::api::settings_scoped::begin_current_admin_write(
            &state, &auth_user, &headers, true,
        )
        .await?;
        let themes_dir = state.project_dir.join("themes");
        let target = themes_dir.join(&slug);
        if slug == sakka_db::theme_assignments::BUILTIN_THEME || target.exists() {
            return Err(ImportError::Conflict(format!("Theme '{slug}' already exists")).into());
        }
        operation
            .enlist(authority.record_filesystem_mutation(operation.id()).await?)
            .await?;
        let staging = operation.stage_directory().await?;
        let installed = tokio::task::spawn_blocking({
            let staging = staging.clone();
            move || extract_and_validate(&zip_bytes, &staging)
        })
        .await??;
        authority
            .replace_theme_configs(&slug, &installed.settings)
            .await?;
        operation.install_tree(&target, &staging, false).await?;
        authority
            .audit(
                sakka_db::audit::actions::THEME_IMPORT,
                Some("theme"),
                Some(&slug),
                None,
            )
            .await?;
        operation.finish(authority.commit().await).await?;

        state
            .commit_queue
            .commit(format!("Import theme {slug}"))
            .await;
        let build_id = super::catalog::start_site_rebuild(&state);

        let _sources =
            crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
        let palette = crate::api::themes::palette::load_one(
            state.project_dir.join("themes"),
            &slug,
            &state.pool,
        )
        .await;
        Ok(Json(ThemeInfo {
            slug,
            templates: installed.templates,
            palette,
            build_id,
        }))
    })
    .await
}

/// Derive a theme slug from an uploaded filename: drop a trailing `.zip`
/// (case-insensitively), strip any directory components a misbehaving client
/// might include, then slugify. `validate_new_file_name` is the real gate at
/// the call site; this only normalizes.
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
mod inflight_tests;
#[cfg(test)]
mod tests;
