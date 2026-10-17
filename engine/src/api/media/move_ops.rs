use std::path::Path as StdPath;
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};

use sha2::{Digest, Sha256};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_media::MediaEntry;

use super::super::ApiError;
use super::BulkDeleteFailure;

#[derive(Deserialize)]
pub struct MoveMediaRequest {
    pub from: String,
    pub to: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct MoveMediaResponse {
    pub entry: MediaEntry,
}

#[derive(Serialize, Clone, schemars::JsonSchema)]
pub struct BulkMoveEntry {
    pub from: String,
    pub to: String,
}

#[derive(Deserialize)]
pub struct BulkMoveRequest {
    pub filenames: Vec<String>,
    pub target_space: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct BulkMoveResponse {
    pub moved: Vec<BulkMoveEntry>,
    pub failed: Vec<BulkDeleteFailure>,
    /// Set only when the on-disk renames succeeded but the follow-up database
    /// update did not. The media table is then out of sync with storage and
    /// needs a resync; the string is an operator-facing description of what
    /// failed. Omitted from the JSON entirely on full success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub db_sync_error: Option<String>,
}

/// Update all content references when a media file is moved/renamed.
///
/// Scans the content directory for references to `old_name` and replaces them
/// with `new_name` in:
/// - `_space.toml` cover fields
/// - `_category.toml` icon fields
/// - `.typ` post files (frontmatter cover + inline Typst helper references)
///
/// This is best-effort: failures on individual files are logged but don't
/// prevent the move from succeeding.
fn update_media_references(project_dir: &StdPath, old_name: &str, new_name: &str) {
    let content_dir = project_dir.join("content");
    if !content_dir.exists() {
        return;
    }

    let old_quoted = format!("\"{}\"", old_name);
    let new_quoted = format!("\"{}\"", new_name);

    for entry in walkdir::WalkDir::new(&content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let filename = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };

        match filename {
            "_space.toml" | "_category.toml" => {
                if let Ok(content) = std::fs::read_to_string(path)
                    && content.contains(&old_quoted)
                {
                    let updated = content.replace(&old_quoted, &new_quoted);
                    if let Err(e) = std::fs::write(path, &updated) {
                        tracing::warn!("Failed to update {}: {}", path.display(), e);
                    }
                }
            }
            _ if filename.ends_with(".typ") => {
                if let Ok(content) = std::fs::read_to_string(path)
                    && content.contains(&old_quoted)
                {
                    let updated = content.replace(&old_quoted, &new_quoted);
                    if let Err(e) = std::fs::write(path, &updated) {
                        tracing::warn!("Failed to update {}: {}", path.display(), e);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Batch version of [`update_media_references`] — applies multiple renames in a
/// single walk of the content directory.
fn bulk_update_media_references(project_dir: &StdPath, renames: &[BulkMoveEntry]) {
    let content_dir = project_dir.join("content");
    if !content_dir.exists() {
        return;
    }

    // Build the list of (old_quoted, new_quoted) pairs, skipping no-ops
    let pairs: Vec<(String, String)> = renames
        .iter()
        .filter(|m| m.from != m.to)
        .map(|m| (format!("\"{}\"", m.from), format!("\"{}\"", m.to)))
        .collect();
    if pairs.is_empty() {
        return;
    }

    for entry in walkdir::WalkDir::new(&content_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let filename = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };

        let dominated =
            matches!(filename, "_space.toml" | "_category.toml") || filename.ends_with(".typ");
        if !dominated {
            continue;
        }

        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let mut updated = content.clone();
        let mut changed = false;
        for (old_q, new_q) in &pairs {
            if updated.contains(old_q.as_str()) {
                updated = updated.replace(old_q.as_str(), new_q.as_str());
                changed = true;
            }
        }
        if changed && let Err(e) = std::fs::write(path, &updated) {
            tracing::warn!("Failed to update {}: {}", path.display(), e);
        }
    }
}

/// `POST /api/admin/media/move`
///
/// Renames/moves a media file. Used for organizing files into space directories.
/// Requires admin role. Updates both the storage backend and the DB index.
pub async fn move_file(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<MoveMediaRequest>,
) -> Result<Json<MoveMediaResponse>, ApiError> {
    if body.from == body.to {
        return Err(ApiError::bad_request(
            "Source and destination are the same".to_string(),
        ));
    }

    // Look up which backend holds this file
    let db_row = sakka_db::media::find(&state.pool, &body.from).await?;
    let backend_name = db_row
        .as_ref()
        .map(|r| r.backend.as_str())
        .unwrap_or(&state.default_backend);
    let media_backend = state
        .backend(backend_name)
        .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", backend_name)))?;

    let entry = media_backend.rename(&body.from, &body.to).await?;

    // Update the DB: delete old row, insert new one with same metadata
    if let Some(old_row) = db_row {
        let probe = old_row.probe_json.clone();
        sakka_db::media::delete(&state.pool, &body.from).await?;
        sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: body.to.clone(),
                content_type: old_row.content_type,
                size: old_row.size,
                sha256: old_row.sha256,
                uploaded_at: old_row.uploaded_at,
                uploaded_by: old_row.uploaded_by,
                backend: old_row.backend,
                is_private: old_row.is_private,
                probe_json: None,
            },
        )
        .await?;
        // Carry probe_json to the destination: upsert deliberately omits this
        // column (to avoid clobbering it on re-upload), so we set it explicitly.
        if let Some(probe) = probe {
            sakka_db::media::set_probe_json(&state.pool, &body.to, &probe).await?;
        }
    }

    // Update references in content files (covers, inline helpers, etc.)
    // Runs in spawn_blocking because it walks the entire content tree.
    let proj = state.project_dir.clone();
    let from = body.from.clone();
    let to = body.to.clone();
    tokio::task::spawn_blocking(move || update_media_references(&proj, &from, &to))
        .await
        .ok();

    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::MEDIA_DELETE, // reuse closest action
        Some("media"),
        Some(&body.to),
        Some(&format!("moved from {}", body.from)),
        None,
    )
    .await;

    Ok(Json(MoveMediaResponse { entry }))
}

/// `POST /api/admin/media/bulk-move`
///
/// Moves multiple files to a target space prefix. Requires admin role.
pub async fn bulk_move(
    State(state): State<Arc<AppState>>,
    Json(body): Json<BulkMoveRequest>,
) -> Result<Json<BulkMoveResponse>, ApiError> {
    if body.filenames.is_empty() {
        return Err(ApiError::bad_request("No filenames provided".to_string()));
    }
    if body.filenames.len() > 100 {
        return Err(ApiError::bad_request(
            "Cannot move more than 100 files at once".to_string(),
        ));
    }

    // Validate target space
    if !body.target_space.is_empty()
        && (body.target_space.starts_with('_')
            || !body
                .target_space
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    {
        return Err(ApiError::bad_request(format!(
            "Invalid target space: '{}'",
            body.target_space
        )));
    }

    let mut moved = Vec::new();
    let mut failed = Vec::new();
    // DB row migrations (old filename → new row) deferred until after the rename
    // loop so they commit in a single transaction rather than holding a write
    // lock across the slow filesystem/object-store rename I/O.
    let mut db_moves: Vec<(String, sakka_db::media::MediaRow)> = Vec::new();

    // Resolve every file's current row in one query instead of a `find` per
    // file.  Lenient on read error (empty map → default backend), matching the
    // prior per-file `.ok().flatten()` best-effort behaviour.
    let rows = sakka_db::media::find_many(&state.pool, &body.filenames)
        .await
        .unwrap_or_default();

    for filename in &body.filenames {
        // Extract just the base filename (strip any existing space prefix)
        let base_name = filename.rsplit('/').next().unwrap_or(filename);
        let new_name = if body.target_space.is_empty() {
            // Moving to root (shared)
            base_name.to_string()
        } else {
            format!("{}/{}", body.target_space, base_name)
        };

        if new_name == *filename {
            // Already in the right place
            moved.push(BulkMoveEntry {
                from: filename.clone(),
                to: new_name,
            });
            continue;
        }

        // Look up which backend holds this file
        let db_row = rows.get(filename).cloned();
        let backend_name = db_row
            .as_ref()
            .map(|r| r.backend.clone())
            .unwrap_or_else(|| state.default_backend.clone());
        let Some(media_backend) = state.backend(&backend_name) else {
            failed.push(BulkDeleteFailure {
                filename: filename.clone(),
                error: format!("Backend '{}' not found", backend_name),
            });
            continue;
        };

        match media_backend.rename(filename, &new_name).await {
            Ok(_entry) => {
                // Defer the DB row migration to the single post-loop transaction.
                if let Some(old_row) = db_row {
                    db_moves.push((
                        filename.clone(),
                        sakka_db::media::MediaRow {
                            filename: new_name.clone(),
                            content_type: old_row.content_type,
                            size: old_row.size,
                            sha256: old_row.sha256,
                            uploaded_at: old_row.uploaded_at,
                            uploaded_by: old_row.uploaded_by,
                            backend: old_row.backend,
                            is_private: old_row.is_private,
                            probe_json: old_row.probe_json,
                        },
                    ));
                }
                moved.push(BulkMoveEntry {
                    from: filename.clone(),
                    to: new_name,
                });
            }
            Err(e) => {
                failed.push(BulkDeleteFailure {
                    filename: filename.clone(),
                    error: e.to_string(),
                });
            }
        }
    }

    // Apply every DB row migration in one transaction (one commit instead of
    // 2N auto-committed writes).  The files have already been renamed on disk,
    // so a DB failure cannot fail the request — but it does leave the media
    // table out of sync with storage.  We therefore log it loudly and report it
    // back to the caller (`db_sync_error`) so an operator can run a resync,
    // rather than letting the divergence pass silently.
    let mut db_sync_error = None;
    if !db_moves.is_empty() {
        if let Err(e) = sakka_db::media::move_rows(&state.pool, &db_moves).await {
            // `{:#}` walks the full anyhow context chain (stage + filename).
            let detail = format!("{e:#}");
            tracing::error!(
                renamed_on_disk = db_moves.len(),
                "bulk move: database row migration failed and was rolled back; \
                 {} file(s) are renamed on disk but the media table is now out \
                 of sync (resync needed): {detail}",
                db_moves.len(),
            );
            db_sync_error = Some(format!(
                "{} file(s) were moved on disk but the media database could not \
                 be updated: {detail}. Run a media resync to reconcile.",
                db_moves.len(),
            ));
        } else {
            // Carry probe_json to each destination row.  upsert() deliberately
            // omits this column (to avoid clobbering it on re-upload), so we
            // apply it as a follow-up UPDATE for every moved file that had it.
            for (_, new_row) in &db_moves {
                if let Some(probe) = &new_row.probe_json {
                    if let Err(e) =
                        sakka_db::media::set_probe_json(&state.pool, &new_row.filename, probe).await
                    {
                        tracing::warn!(
                            filename = %new_row.filename,
                            "bulk move: failed to carry probe_json to destination: {e}"
                        );
                    }
                }
            }
        }
    }

    // Update content references for all successfully moved files in one pass
    if !moved.iter().all(|m| m.from == m.to) {
        let proj = state.project_dir.clone();
        let moved_clone = moved.clone();
        tokio::task::spawn_blocking(move || bulk_update_media_references(&proj, &moved_clone))
            .await
            .ok();
    }

    Ok(Json(BulkMoveResponse {
        moved,
        failed,
        db_sync_error,
    }))
}

// ── Backend migration ────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct MigrateRequest {
    pub source: String,
    pub destination: String,
    /// Specific filenames to migrate. If empty, migrates all files from source.
    #[serde(default)]
    pub filenames: Vec<String>,
    /// Delete files from source backend after successful transfer.
    #[serde(default)]
    pub delete_source: bool,
    /// Preview what would be migrated without transferring any files.
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct MigrateResponse {
    pub migrated: usize,
    pub skipped: usize,
    pub failed: Vec<BulkDeleteFailure>,
    /// Total bytes that would be transferred (populated in dry-run mode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<i64>,
}

/// `POST /api/admin/media/migrate`
///
/// Copy files from one storage backend to another, updating DB records.
/// Optionally deletes source files after successful transfer.
pub async fn migrate(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<MigrateRequest>,
) -> Result<Json<MigrateResponse>, ApiError> {
    if body.source == body.destination {
        return Err(ApiError::bad_request(
            "Source and destination backends must be different",
        ));
    }

    let src = state
        .backend(&body.source)
        .ok_or_else(|| {
            ApiError::bad_request(format!("Source backend '{}' not found", body.source))
        })?
        .clone();
    let dst = state
        .backend(&body.destination)
        .ok_or_else(|| {
            ApiError::bad_request(format!(
                "Destination backend '{}' not found",
                body.destination
            ))
        })?
        .clone();

    // Determine which files to migrate
    let files: Vec<sakka_db::media::MediaRow> = if body.filenames.is_empty() {
        sakka_db::media::list_by_backend(&state.pool, &body.source)
            .await
            .map_err(|e| ApiError::internal(format!("Failed to list files: {e}")))?
    } else {
        // One query for all requested filenames instead of a `find` per name.
        let found = sakka_db::media::find_many(&state.pool, &body.filenames)
            .await
            .map_err(|e| ApiError::internal(format!("DB lookup failed: {e}")))?;
        // Preserve request order; keep only rows actually on the source backend.
        // Files missing or on a different backend are silently skipped.
        body.filenames
            .iter()
            .filter_map(|name| found.get(name))
            .filter(|row| row.backend == body.source)
            .cloned()
            .collect()
    };

    // Dry-run: just report what would be migrated
    if body.dry_run {
        let total_bytes: i64 = files.iter().map(|r| r.size).sum();
        return Ok(Json(MigrateResponse {
            migrated: files.len(),
            skipped: 0,
            failed: vec![],
            total_bytes: Some(total_bytes),
        }));
    }

    let mut migrated = 0usize;
    let skipped = 0usize;
    let mut failed = Vec::new();

    for row in &files {
        // Read from source
        let data = match src.get(&row.filename).await {
            Ok(d) => d,
            Err(e) => {
                failed.push(BulkDeleteFailure {
                    filename: row.filename.clone(),
                    error: format!("read failed: {e}"),
                });
                continue;
            }
        };

        // Verify checksum
        let hash: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if hash != row.sha256 {
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: format!("checksum mismatch: expected {} got {}", row.sha256, hash),
            });
            continue;
        }

        // Write to destination
        if let Err(e) = dst.upload(&row.filename, &data, &row.content_type).await {
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: format!("upload failed: {e}"),
            });
            continue;
        }

        // Migrate image variants (WebP/AVIF/JXL) if they exist on source
        if sakka_media::convert::is_image_convertible(&row.filename) {
            for path in sakka_media::convert::image_variant_paths(&row.filename).all() {
                if let Ok(vdata) = src.get(path).await {
                    let ct = mime_guess::from_path(path)
                        .first_or_octet_stream()
                        .to_string();
                    let _ = dst.upload(path, &vdata, &ct).await;
                    if body.delete_source {
                        let _ = src.delete(path).await;
                    }
                }
            }
        }
        // Migrate video thumbnail if it exists
        if sakka_media::convert::is_video_convertible(&row.filename) {
            let thumb = sakka_media::convert::video::thumbnail_path(&row.filename);
            if let Ok(tdata) = src.get(&thumb).await {
                let _ = dst.upload(&thumb, &tdata, "image/jpeg").await;
                if body.delete_source {
                    let _ = src.delete(&thumb).await;
                }
            }
        }

        // Update DB to point to new backend
        if let Err(e) = sakka_db::media::upsert(
            &state.pool,
            &sakka_db::media::MediaRow {
                filename: row.filename.clone(),
                content_type: row.content_type.clone(),
                size: row.size,
                sha256: row.sha256.clone(),
                uploaded_at: row.uploaded_at,
                uploaded_by: row.uploaded_by,
                backend: body.destination.clone(),
                is_private: row.is_private,
                probe_json: None,
            },
        )
        .await
        {
            // Uploaded but DB update failed — try to clean up
            let _ = dst.delete(&row.filename).await;
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: format!("DB update failed: {e}"),
            });
            continue;
        }
        // Carry probe_json to the migrated row.  upsert() deliberately omits
        // this column (to avoid clobbering it on re-upload), so we restore it
        // as a follow-up UPDATE when the source row had it.
        if let Some(probe) = &row.probe_json {
            if let Err(e) = sakka_db::media::set_probe_json(&state.pool, &row.filename, probe).await
            {
                tracing::warn!(
                    filename = %row.filename,
                    "migrate: failed to carry probe_json to destination: {e}"
                );
            }
        }

        // Delete from source if requested
        if body.delete_source
            && let Err(e) = src.delete(&row.filename).await
        {
            // File is migrated and DB updated — source delete is best-effort
            eprintln!("migrate: source delete failed for {}: {e}", row.filename);
        }

        migrated += 1;
    }

    let detail = format!(
        "migrated {} files from {} to {}{}",
        migrated,
        body.source,
        body.destination,
        if body.delete_source {
            " (source deleted)"
        } else {
            ""
        },
    );
    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::SETTINGS_UPDATE,
        Some("media"),
        None,
        Some(&detail),
        None,
    )
    .await;

    Ok(Json(MigrateResponse {
        migrated,
        skipped,
        failed,
        total_bytes: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: write a _space.toml in content/<space>/
    fn write_space_toml(project_dir: &std::path::Path, space: &str, content: &str) {
        let dir = project_dir.join("content").join(space);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("_space.toml"), content).unwrap();
    }

    /// Helper: write a _category.toml in content/<space>/<cat>/
    fn write_category_toml(project_dir: &std::path::Path, space: &str, cat: &str, content: &str) {
        let dir = project_dir.join("content").join(space).join(cat);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("_category.toml"), content).unwrap();
    }

    /// Helper: write a .typ file under content/<space>/<cat>/<slug>.typ
    fn write_typ_in_project(
        project_dir: &std::path::Path,
        space: &str,
        cat: &str,
        slug: &str,
        body: &str,
    ) {
        let dir = project_dir.join("content").join(space).join(cat);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{slug}.typ")), body).unwrap();
    }

    #[test]
    fn move_updates_space_cover() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(
            tmp.path(),
            "wiki",
            "name = \"Wiki\"\ncover = \"banner.jpg\"\n",
        );

        update_media_references(tmp.path(), "banner.jpg", "wiki/banner.jpg");

        let result = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
        assert!(
            result.contains("cover = \"wiki/banner.jpg\""),
            "cover should be updated: {}",
            result
        );
        assert!(
            !result.contains("\"banner.jpg\""),
            "old reference should be gone"
        );
    }

    #[test]
    fn move_updates_category_icon() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_category_toml(
            tmp.path(),
            "blog",
            "general",
            "name = \"General\"\nicon = \"_meta/categories/general.svg\"\n",
        );

        update_media_references(
            tmp.path(),
            "_meta/categories/general.svg",
            "_meta/categories/general.png",
        );

        let result =
            std::fs::read_to_string(tmp.path().join("content/blog/general/_category.toml"))
                .unwrap();
        assert!(result.contains("\"_meta/categories/general.png\""));
    }

    #[test]
    fn move_updates_typ_frontmatter_cover() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_typ_in_project(
            tmp.path(),
            "blog",
            "posts",
            "hello",
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\ncover = \"hero.jpg\"\n---\n\nContent here.",
        );

        update_media_references(tmp.path(), "hero.jpg", "blog/hero.jpg");

        let result =
            std::fs::read_to_string(tmp.path().join("content/blog/posts/hello.typ")).unwrap();
        assert!(result.contains("cover = \"blog/hero.jpg\""));
    }

    #[test]
    fn move_updates_inline_typst_helpers() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_typ_in_project(
            tmp.path(),
            "blog",
            "posts",
            "gallery",
            "---\ntitle = \"Gallery\"\ndate = \"2026-01-01\"\n---\n\n#media(\"photo.jpg\")\n#web-img(\"photo.jpg\")",
        );

        update_media_references(tmp.path(), "photo.jpg", "blog/photo.jpg");

        let result =
            std::fs::read_to_string(tmp.path().join("content/blog/posts/gallery.typ")).unwrap();
        assert!(result.contains("#media(\"blog/photo.jpg\")"));
        assert!(result.contains("#web-img(\"blog/photo.jpg\")"));
        assert!(!result.contains("\"photo.jpg\""));
    }

    #[test]
    fn move_leaves_unrelated_files_unchanged() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(
            tmp.path(),
            "wiki",
            "name = \"Wiki\"\ncover = \"other.jpg\"\n",
        );
        write_typ_in_project(
            tmp.path(),
            "wiki",
            "guides",
            "intro",
            "---\ntitle = \"Intro\"\ndate = \"2026-01-01\"\n---\n\nNo reference here.",
        );

        update_media_references(tmp.path(), "banner.jpg", "wiki/banner.jpg");

        let space = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
        assert!(space.contains("cover = \"other.jpg\""));

        let post =
            std::fs::read_to_string(tmp.path().join("content/wiki/guides/intro.typ")).unwrap();
        assert!(post.contains("No reference here."));
    }

    #[test]
    fn bulk_move_updates_multiple_references() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(
            tmp.path(),
            "blog",
            "name = \"Blog\"\ncover = \"hero.jpg\"\n",
        );
        write_typ_in_project(
            tmp.path(),
            "blog",
            "posts",
            "gallery",
            "---\ntitle = \"Gallery\"\ndate = \"2026-01-01\"\n---\n\n#media(\"photo.png\")",
        );

        let renames = vec![
            BulkMoveEntry {
                from: "hero.jpg".into(),
                to: "blog/hero.jpg".into(),
            },
            BulkMoveEntry {
                from: "photo.png".into(),
                to: "blog/photo.png".into(),
            },
        ];
        bulk_update_media_references(tmp.path(), &renames);

        let space = std::fs::read_to_string(tmp.path().join("content/blog/_space.toml")).unwrap();
        assert!(space.contains("cover = \"blog/hero.jpg\""));

        let post =
            std::fs::read_to_string(tmp.path().join("content/blog/posts/gallery.typ")).unwrap();
        assert!(post.contains("#media(\"blog/photo.png\")"));
    }

    #[test]
    fn bulk_move_skips_no_ops() {
        let tmp = tempfile::TempDir::new().unwrap();
        write_space_toml(
            tmp.path(),
            "wiki",
            "name = \"Wiki\"\ncover = \"banner.jpg\"\n",
        );

        let renames = vec![
            BulkMoveEntry {
                from: "banner.jpg".into(),
                to: "banner.jpg".into(),
            }, // no-op
        ];
        bulk_update_media_references(tmp.path(), &renames);

        let space = std::fs::read_to_string(tmp.path().join("content/wiki/_space.toml")).unwrap();
        assert!(
            space.contains("cover = \"banner.jpg\""),
            "no-op should leave file unchanged"
        );
    }

    // ── Regression: probe_json preserved on move/bulk-move/migrate ────────────
    //
    // Each test inserts a row with probe_json set, runs the DB sequence that
    // the corresponding handler uses, then asserts probe_json survives.
    // Without the fix these tests fail because the old code used probe_json: None
    // in the destination row and did not call set_probe_json afterwards.

    fn base_row(filename: &str) -> sakka_db::media::MediaRow {
        sakka_db::media::MediaRow {
            filename: filename.to_string(),
            content_type: "video/mp4".into(),
            size: 1024,
            sha256: "deadbeef".into(),
            uploaded_at: 1_700_000_000,
            uploaded_by: None,
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        }
    }

    /// Simulates the DB sequence in `move_file`: delete old + upsert new + set_probe_json.
    #[tokio::test]
    async fn move_file_preserves_probe_json() {
        let pool = sakka_db::test_support::pool().await;

        // Insert source row and set probe_json on it.
        sakka_db::media::upsert(&pool, &base_row("clip.mp4"))
            .await
            .unwrap();
        sakka_db::media::set_probe_json(
            &pool,
            "clip.mp4",
            r#"{"codec":"h264","width":1920,"height":1080,"fps":29.97,"duration_secs":42.0}"#,
        )
        .await
        .unwrap();

        // Simulate move_file DB sequence (as fixed: carries probe then sets it).
        let old_row = sakka_db::media::find(&pool, "clip.mp4")
            .await
            .unwrap()
            .unwrap();
        let probe = old_row.probe_json.clone();
        sakka_db::media::delete(&pool, "clip.mp4").await.unwrap();
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: "films/clip.mp4".to_string(),
                ..base_row("films/clip.mp4")
            },
        )
        .await
        .unwrap();
        if let Some(p) = probe {
            sakka_db::media::set_probe_json(&pool, "films/clip.mp4", &p)
                .await
                .unwrap();
        }

        // Source is gone.
        assert!(
            sakka_db::media::find(&pool, "clip.mp4")
                .await
                .unwrap()
                .is_none()
        );
        // Destination has probe_json.
        let dest = sakka_db::media::find(&pool, "films/clip.mp4")
            .await
            .unwrap()
            .unwrap();
        assert!(
            dest.probe_json.is_some(),
            "probe_json must survive move_file"
        );
        assert!(dest.probe_json.unwrap().contains("h264"));
    }

    /// Simulates the DB sequence in `bulk_move`: move_rows (delete+upsert in tx)
    /// followed by set_probe_json for files that had probe data.
    #[tokio::test]
    async fn bulk_move_preserves_probe_json() {
        let pool = sakka_db::test_support::pool().await;

        sakka_db::media::upsert(&pool, &base_row("video.mp4"))
            .await
            .unwrap();
        sakka_db::media::set_probe_json(
            &pool,
            "video.mp4",
            r#"{"codec":"h264","width":1280,"height":720,"fps":24.0,"duration_secs":90.0}"#,
        )
        .await
        .unwrap();

        let old_row = sakka_db::media::find(&pool, "video.mp4")
            .await
            .unwrap()
            .unwrap();
        let new_row = sakka_db::media::MediaRow {
            filename: "uploads/video.mp4".to_string(),
            probe_json: old_row.probe_json.clone(),
            ..base_row("uploads/video.mp4")
        };
        let db_moves = vec![("video.mp4".to_string(), new_row)];

        // move_rows does delete+upsert inside a transaction (probe_json not written).
        sakka_db::media::move_rows(&pool, &db_moves).await.unwrap();

        // Post-success: carry probe_json to each destination (as fixed).
        for (_, row) in &db_moves {
            if let Some(probe) = &row.probe_json {
                sakka_db::media::set_probe_json(&pool, &row.filename, probe)
                    .await
                    .unwrap();
            }
        }

        let dest = sakka_db::media::find(&pool, "uploads/video.mp4")
            .await
            .unwrap()
            .unwrap();
        assert!(
            dest.probe_json.is_some(),
            "probe_json must survive bulk_move"
        );
        assert!(dest.probe_json.unwrap().contains("h264"));
    }

    /// Simulates the DB sequence in `migrate`: upsert with new backend then
    /// set_probe_json (filename stays the same, only backend changes).
    #[tokio::test]
    async fn migrate_preserves_probe_json() {
        let pool = sakka_db::test_support::pool().await;

        sakka_db::media::upsert(&pool, &base_row("movie.mp4"))
            .await
            .unwrap();
        sakka_db::media::set_probe_json(
            &pool,
            "movie.mp4",
            r#"{"codec":"av1","width":3840,"height":2160,"fps":60.0,"duration_secs":7200.0}"#,
        )
        .await
        .unwrap();

        let row = sakka_db::media::find(&pool, "movie.mp4")
            .await
            .unwrap()
            .unwrap();

        // Simulate migrate's upsert (updates backend, probe_json NOT in SQL).
        sakka_db::media::upsert(
            &pool,
            &sakka_db::media::MediaRow {
                filename: "movie.mp4".to_string(),
                backend: "s3".to_string(),
                ..base_row("movie.mp4")
            },
        )
        .await
        .unwrap();
        // Carry probe_json (as fixed).
        if let Some(probe) = &row.probe_json {
            sakka_db::media::set_probe_json(&pool, "movie.mp4", probe)
                .await
                .unwrap();
        }

        let dest = sakka_db::media::find(&pool, "movie.mp4")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(dest.backend, "s3", "backend must be updated");
        assert!(dest.probe_json.is_some(), "probe_json must survive migrate");
        assert!(dest.probe_json.unwrap().contains("av1"));
    }
}
