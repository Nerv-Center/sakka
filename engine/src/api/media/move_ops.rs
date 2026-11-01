use std::collections::HashSet;
use std::path::Path as StdPath;
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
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

/// Scoped destinations are writes to their space, regardless of the caller's
/// instance-wide admin role. Root media remains an instance-admin operation.
async fn require_destination_write(
    state: &Arc<AppState>,
    user: &AuthUser,
    filename: &str,
) -> Result<(), ApiError> {
    if let Some(space) = sakka_media::scoped_prefix(filename) {
        crate::api::require_space_write(&state.pool, user, space).await?;
    }
    Ok(())
}

async fn writable_reference_spaces(
    state: &Arc<AppState>,
    user: &AuthUser,
) -> Result<HashSet<String>, ApiError> {
    Ok(sakka_db::permissions::list_for_user(&state.pool, user.id)
        .await?
        .into_iter()
        .filter(|permission| sakka_db::permissions::is_write_role(&permission.role))
        .map(|permission| permission.space_slug)
        .collect())
}

fn may_rewrite_reference(
    content_dir: &StdPath,
    path: &StdPath,
    writable_spaces: &HashSet<String>,
) -> bool {
    path.strip_prefix(content_dir)
        .ok()
        .and_then(|relative| relative.components().next())
        .and_then(|component| component.as_os_str().to_str())
        .is_some_and(|space| writable_spaces.contains(space))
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
fn update_media_references(
    project_dir: &StdPath,
    old_name: &str,
    new_name: &str,
    writable_spaces: &HashSet<String>,
) {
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
        if !path.is_file() || !may_rewrite_reference(&content_dir, path, writable_spaces) {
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
fn bulk_update_media_references(
    project_dir: &StdPath,
    renames: &[BulkMoveEntry],
    writable_spaces: &HashSet<String>,
) {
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
        if !path.is_file() || !may_rewrite_reference(&content_dir, path, writable_spaces) {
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
    headers: HeaderMap,
    Json(body): Json<MoveMediaRequest>,
) -> Result<Json<MoveMediaResponse>, ApiError> {
    if body.from == body.to {
        return Err(ApiError::bad_request(
            "Source and destination are the same".to_string(),
        ));
    }

    let writable_spaces = writable_reference_spaces(&state, &auth_user).await?;

    let mut claim = super::operations::claim_current(
        &state,
        &auth_user,
        &headers,
        &[body.from.clone(), body.to.clone()],
        false,
        sakka_db::media::uploads::MutationPurpose::Move {
            destination: &body.to,
        },
    )
    .await?;
    // Check the current source under the held filename claim. Admin status
    // alone must not move private bytes into a space the caller can read.
    let db_row = sakka_db::media::find(&state.pool, &body.from).await?;
    if let Err(error) = crate::api::access::require_media_filename_read(
        &state,
        &auth_user,
        &body.from,
        db_row.as_ref(),
    )
    .await
    {
        claim.finish().await?;
        return Err(error);
    }
    if let Err(error) = require_destination_write(&state, &auth_user, &body.to).await {
        claim.finish().await?;
        return Err(error);
    }
    if sakka_db::media::find(&state.pool, &body.to)
        .await?
        .is_some()
    {
        claim.finish().await?;
        return Err(ApiError::conflict("destination media already exists"));
    }
    // Look up which backend holds this file
    let backend_name = db_row
        .as_ref()
        .map(|r| r.backend.as_str())
        .unwrap_or(&state.default_backend);
    let media_backend = state
        .backend(backend_name)
        .ok_or_else(|| ApiError::internal(format!("Backend '{}' not found", backend_name)))?;

    let entry = media_backend.rename(&body.from, &body.to).await?;
    // No old derivative may become public if the source name is reused.
    super::operations::delete_variants(media_backend.as_ref(), &body.from).await?;

    // Update the DB: delete old row, insert new one with same metadata
    if let Some(old_row) = db_row {
        let probe = old_row.probe_json.clone();
        let mut tx = claim.transaction().await?;
        sakka_db::media::delete(&mut **tx, &body.from).await?;
        sakka_db::media::upsert(
            &mut **tx,
            &sakka_db::media::MediaRow {
                filename: body.to.clone(),
                content_type: old_row.content_type,
                size: old_row.size,
                sha256: old_row.sha256,
                uploaded_at: old_row.uploaded_at,
                uploaded_by: old_row.uploaded_by,
                backend: old_row.backend,
                is_private: old_row.is_private || claim.retained(),
                probe_json: None,
            },
        )
        .await?;
        if let Some(probe) = probe {
            sakka_db::media::set_probe_json(&mut **tx, &body.to, &probe).await?;
        }
        claim.release(&mut tx, true).await?;
        tx.commit().await?;
        claim.committed();
    } else {
        claim.finish().await?;
    }

    // Update references in content files (covers, inline helpers, etc.)
    // Runs in spawn_blocking because it walks the entire content tree.
    let proj = state.project_dir.clone();
    let from = body.from.clone();
    let to = body.to.clone();
    tokio::task::spawn_blocking(move || {
        update_media_references(&proj, &from, &to, &writable_spaces)
    })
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
    Extension(auth_user): Extension<AuthUser>,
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

    let writable_spaces = writable_reference_spaces(&state, &auth_user).await?;

    let mut moved = Vec::new();
    let mut failed = Vec::new();
    // DB row migrations (old filename → new row) deferred until after the rename
    // loop so they commit in a single transaction rather than holding a write
    // lock across the slow filesystem/object-store rename I/O.
    let mut db_moves: Vec<(String, sakka_db::media::MediaRow)> = Vec::new();
    let mut claims = Vec::new();

    // Read each row after claiming its name so backend selection cannot use a
    // stale snapshot from before another storage operation completed.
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

        let claim = match super::operations::claim(
            &state,
            &auth_user,
            &[filename.clone(), new_name.clone()],
            false,
        )
        .await
        {
            Ok(claim) => claim,
            Err(error) => {
                failed.push(BulkDeleteFailure {
                    filename: filename.clone(),
                    error: error.1,
                });
                continue;
            }
        };
        // Look up which backend holds this file
        let db_row = sakka_db::media::find(&state.pool, filename).await?;
        if let Err(error) = crate::api::access::require_media_filename_read(
            &state,
            &auth_user,
            filename,
            db_row.as_ref(),
        )
        .await
        {
            claim.finish().await?;
            failed.push(BulkDeleteFailure {
                filename: filename.clone(),
                error: error.1,
            });
            continue;
        }
        if let Err(error) = require_destination_write(&state, &auth_user, &new_name).await {
            claim.finish().await?;
            failed.push(BulkDeleteFailure {
                filename: filename.clone(),
                error: error.1,
            });
            continue;
        }
        if sakka_db::media::find(&state.pool, &new_name)
            .await?
            .is_some()
        {
            claim.finish().await?;
            failed.push(BulkDeleteFailure {
                filename: filename.clone(),
                error: "destination media already exists".into(),
            });
            continue;
        }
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
                if let Err(error) =
                    super::operations::delete_variants(media_backend.as_ref(), filename).await
                {
                    failed.push(BulkDeleteFailure {
                        filename: filename.clone(),
                        error: format!("variant cleanup failed: {error}"),
                    });
                    continue;
                }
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
                            is_private: old_row.is_private || claim.retained(),
                            probe_json: old_row.probe_json,
                        },
                    ));
                }
                moved.push(BulkMoveEntry {
                    from: filename.clone(),
                    to: new_name,
                });
                claims.push(claim);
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
        let result: anyhow::Result<()> = async {
            let mut tx = state.pool.begin().await?;
            for claim in &claims {
                claim.verify(&mut tx).await?;
            }
            for (old, row) in &db_moves {
                sakka_db::media::delete(&mut *tx, old).await?;
                sakka_db::media::upsert(&mut *tx, row).await?;
                if let Some(probe) = &row.probe_json {
                    sakka_db::media::set_probe_json(&mut *tx, &row.filename, probe).await?;
                }
            }
            for claim in &claims {
                claim.release(&mut tx, true).await?;
            }
            tx.commit().await?;
            Ok(())
        }
        .await;
        if let Err(e) = result {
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
            for claim in &mut claims {
                claim.committed();
            }
        }
    }
    if db_moves.is_empty() {
        for claim in claims {
            claim.finish().await?;
        }
    }

    // Update content references for all successfully moved files in one pass
    if !moved.iter().all(|m| m.from == m.to) {
        let proj = state.project_dir.clone();
        let moved_clone = moved.clone();
        tokio::task::spawn_blocking(move || {
            bulk_update_media_references(&proj, &moved_clone, &writable_spaces)
        })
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
    let candidates: Vec<sakka_db::media::MediaRow> = if body.filenames.is_empty() {
        sakka_db::media::list_by_backend(&state.pool, &body.source)
            .await
            .map_err(|e| ApiError::internal(format!("Failed to list files: {e}")))?
    } else {
        // One query for all requested filenames instead of a `find` per name.
        let found = sakka_db::media::find_many(&state.pool, &body.filenames)
            .await
            .map_err(|e| ApiError::internal_fault(format!("DB lookup failed: {e}")))?;
        // Preserve request order; keep only rows actually on the source backend.
        // Files missing or on a different backend are silently skipped.
        body.filenames
            .iter()
            .filter_map(|name| found.get(name))
            .filter(|row| row.backend == body.source)
            .cloned()
            .collect()
    };

    // An all-files migration and its dry run must not reveal private media
    // names or sizes to an admin who lacks read access to their spaces.
    let mut files = Vec::with_capacity(candidates.len());
    for row in candidates {
        match crate::api::access::require_media_filename_read(
            &state,
            &auth_user,
            &row.filename,
            Some(&row),
        )
        .await
        {
            Ok(()) => files.push(row),
            Err(error) if error.0 == axum::http::StatusCode::NOT_FOUND => {}
            Err(error) => return Err(error),
        }
    }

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
        if sakka_media::local_identity::validate(dst.as_ref(), &row.filename)
            .await
            .is_err()
        {
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: "invalid local media filename".into(),
            });
            continue;
        }
        let mut claim = match super::operations::claim(
            &state,
            &auth_user,
            std::slice::from_ref(&row.filename),
            false,
        )
        .await
        {
            Ok(claim) => claim,
            Err(error) => {
                failed.push(BulkDeleteFailure {
                    filename: row.filename.clone(),
                    error: error.1,
                });
                continue;
            }
        };
        let Some(current) = sakka_db::media::find(&state.pool, &row.filename).await? else {
            claim.finish().await?;
            continue;
        };
        if current.backend != body.source {
            claim.finish().await?;
            continue;
        }
        let row = &current;
        if let Err(error) = crate::api::access::require_media_filename_read(
            &state,
            &auth_user,
            &row.filename,
            Some(row),
        )
        .await
        {
            claim.finish().await?;
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: error.1,
            });
            continue;
        }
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
        if let Err(e) = dst
            .upload_new(&row.filename, &data, &row.content_type)
            .await
        {
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: format!("upload failed: {e}"),
            });
            continue;
        }

        if let Err(error) =
            super::operations::copy_variants(src.as_ref(), dst.as_ref(), &row.filename).await
        {
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: format!("variant copy failed: {error}"),
            });
            continue;
        }

        // Finish every storage effect while the filename remains claimed.
        if body.delete_source {
            if let Err(error) =
                super::operations::delete_variants(src.as_ref(), &row.filename).await
            {
                failed.push(BulkDeleteFailure {
                    filename: row.filename.clone(),
                    error: format!("source variant cleanup failed: {error}"),
                });
                continue;
            }
            if let Err(error) = src.delete(&row.filename).await {
                failed.push(BulkDeleteFailure {
                    filename: row.filename.clone(),
                    error: format!("source delete failed: {error}"),
                });
                continue;
            }
        }

        // Update DB to point to new backend
        let metadata_result: anyhow::Result<()> = async {
            let mut tx = claim.transaction().await?;
            sakka_db::media::upsert(
                &mut **tx,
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
            .await?;
            if claim.retained() {
                sakka_db::media::set_visibility(&mut **tx, &row.filename, true).await?;
            }
            if let Some(probe) = &row.probe_json {
                sakka_db::media::set_probe_json(&mut **tx, &row.filename, probe).await?;
            }
            if !body.delete_source {
                claim.retain_replica(&mut tx).await?;
            }
            claim.release(&mut tx, true).await?;
            tx.commit().await?;
            Ok(())
        }
        .await;
        if let Err(e) = metadata_result {
            // Keep both bytes and authority: a superseding recovery or a
            // failed commit must not trigger an unguarded destructive rollback.
            failed.push(BulkDeleteFailure {
                filename: row.filename.clone(),
                error: format!("DB update failed: {e}"),
            });
            continue;
        }
        claim.committed();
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
mod tests;
