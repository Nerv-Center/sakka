//! Media relocation retains storage claims; source references commit separately.
mod old_name;
mod reencode;
mod references;
mod storage_copy;
#[cfg(test)]
use references::{bulk_update_media_references, update_media_references};
use std::collections::HashMap;
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use sha2::{Digest, Sha256};

use crate::api::auth::AuthUser;
use crate::api::media_config::MediaBackendDefinitions;
use crate::mutation_store::recovery;
use crate::serve::AppState;
use sakka_db::media::MediaRow;
use sakka_media::MediaEntry;

use super::super::ApiError;
use super::BulkDeleteFailure;
use super::destination::{lease::DestinationLease, lease_named, require_available};
use storage_copy::StorageCopy;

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
    let lease = recovery::read(&state.project_dir, &state.pool).await?;
    crate::api::mutation::run_owned(move_file_owned(state, auth_user, headers, body, lease)).await
}

/// [`move_file`], under `lease` from its first check to the claim's
/// resolution. The reference update takes the project gate itself.
async fn move_file_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    body: MoveMediaRequest,
    lease: crate::mutation_store::ReadGate,
) -> Result<Json<MoveMediaResponse>, ApiError> {
    if body.from == body.to {
        return Err(ApiError::bad_request(
            "Source and destination are the same".to_string(),
        ));
    }
    super::validation::require_allowed_extension(&body.to)?;
    super::validation::require_storable_name(&body.to)?;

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
    claim.storage_confirmed();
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
        claim.finish_unchanged().await?;
        return Err(error);
    }
    if let Err(error) = require_destination_write(&state, &auth_user, &body.to).await {
        claim.finish_unchanged().await?;
        return Err(error);
    }
    if sakka_db::media::find(&state.pool, &body.to)
        .await?
        .is_some()
    {
        claim.finish_unchanged().await?;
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

    let presenting_hash = super::operations::presenting_hash(&state, &auth_user, &headers)?;
    let destination = match lease_named(&state, &lease, backend_name).await {
        Ok(destination) => destination,
        Err(error) => {
            claim.finish_unchanged().await?;
            return Err(error);
        }
    };
    let storage = backend_name.to_owned();
    claim.storage_started();
    let size = db_row.as_ref().map(|row| row.size as u64);
    let entry = match media_backend.rename_sized(&body.from, &body.to, size).await {
        Ok(entry) => entry,
        Err(error) => {
            super::operations::rename_failed(media_backend.as_ref(), claim, &body.to, &error)
                .await?;
            return Err(error.into());
        }
    };
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-move-metadata", &auth_user.username)
        .await;

    // Recheck the caller where the move commits. A revocation that finished
    // while the bytes moved refuses it, and the file goes back.
    let recorded = record_move(
        &claim,
        &auth_user,
        presenting_hash.as_deref(),
        &body,
        db_row,
    )
    .await;
    let tx = match recorded {
        Ok(Ok(tx)) => tx,
        Ok(Err(refused)) => {
            super::operations::rename_back(
                &storage,
                media_backend.as_ref(),
                claim,
                &body.from,
                &body.to,
            )
            .await?;
            return Err(refused);
        }
        Err(error) => {
            super::operations::move_not_recorded(media_backend.as_ref(), claim, &body.to).await;
            return Err(error.into());
        }
    };
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);
    rebuild.changed();
    tx.commit().await?;
    claim.narrow_to(&body.from);
    old_name::clear(media_backend.as_ref(), claim, &body.from).await;
    drop(destination);
    drop(lease);
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "media-move-commit-returned",
        &auth_user.username,
    )
    .await;
    reencode::queue(&state, &auth_user, presenting_hash.as_deref(), &body.to).await;

    // Update references in content files (covers, inline helpers, etc.)
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "media-reference-admission",
        &state.project_dir.to_string_lossy(),
    )
    .await;
    if let Err(error) = references::update(
        state.clone(),
        auth_user.clone(),
        headers,
        vec![BulkMoveEntry {
            from: body.from.clone(),
            to: body.to.clone(),
        }],
    )
    .await
    {
        if super::operations::is_refusal(&error) {
            return Err(error);
        }
        tracing::warn!(status = %error.status(), "Media moved but source references could not be updated");
    }
    Ok(Json(MoveMediaResponse { entry }))
}

/// Write the new name of a moved file, its audit row and the release of that
/// name, after rechecking the caller. Returns the transaction to commit, or
/// the answer to a caller who may no longer move the file.
async fn record_move(
    claim: &sakka_db::media::uploads::Claim,
    auth_user: &AuthUser,
    presenting_hash: Option<&str>,
    body: &MoveMediaRequest,
    db_row: Option<MediaRow>,
) -> anyhow::Result<Result<sakka_db::WriteTransaction, ApiError>> {
    let mut tx = claim.transaction().await?;
    let authority = sakka_db::media::uploads::authorize_mutation(
        &mut tx,
        super::operations::actor(auth_user, presenting_hash),
        sakka_db::media::uploads::MutationPurpose::Move {
            destination: &body.to,
        },
        &[body.from.clone(), body.to.clone()],
    )
    .await?;
    if let Some(error) = super::operations::refusal(authority) {
        return Ok(Err(error));
    }
    if let Some(old_row) = db_row {
        let probe = old_row.probe_json.clone();
        sakka_db::media::rename::rename_row(
            &mut tx,
            &body.from,
            &MediaRow {
                filename: body.to.clone(),
                is_private: old_row.is_private || claim.name_retained(&body.to),
                probe_json: None,
                ..old_row
            },
        )
        .await?;
        if let Some(probe) = probe {
            sakka_db::media::set_probe_json(&mut **tx, &body.to, &probe).await?;
        }
    }
    sakka_db::audit::log_in(
        &mut tx,
        Some(auth_user.id).filter(|&id| id != 0),
        sakka_db::audit::actions::MEDIA_MOVE,
        Some("media"),
        Some(&body.to),
        Some(&format!("moved from {}", body.from)),
        None,
    )
    .await?;
    claim.release_except(&mut tx, &body.from).await?;
    Ok(Ok(tx))
}

/// `POST /api/admin/media/bulk-move`
///
/// Moves multiple files to a target space prefix. Requires admin role.
pub async fn bulk_move(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<BulkMoveRequest>,
) -> Result<super::batch::BatchReply<BulkMoveResponse>, ApiError> {
    crate::api::mutation::run_owned(bulk_move_owned(state, auth_user, headers, body)).await
}

/// [`bulk_move`]. Each file is claimed and renamed under a lease of its own,
/// and the batch commits or is put back under a fresh one, so revocations
/// and file writes can run between files. The commit rechecks every file's
/// authority. The reference update takes the project gate itself.
async fn bulk_move_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    body: BulkMoveRequest,
) -> Result<super::batch::BatchReply<BulkMoveResponse>, ApiError> {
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

    let presenting_hash = super::operations::presenting_hash(&state, &auth_user, &headers)?;
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    // DB row migrations (old filename → new row) deferred until after the rename
    // loop so they commit in a single transaction rather than holding a write
    // lock across the slow filesystem/object-store rename I/O.
    let mut db_moves: Vec<(String, sakka_db::media::MediaRow)> = Vec::new();
    // Each renamed file with its claim, so the batch can be put back.
    let mut renamed: Vec<Renamed> = Vec::new();
    let mut destinations = HashMap::new();
    // The failure of a file whose storage request was cut off. Each file after
    // it would wait as long, so none is tried and all fail with it.
    let mut stopped: Option<String> = None;

    // Read each row after claiming its name so backend selection cannot use a
    // stale snapshot from before another storage operation completed.
    for filename in &body.filenames {
        // Between files, where the batch holds no project gate.
        #[cfg(test)]
        {
            if !renamed.is_empty() {
                crate::api::auth::credential_race_tests::pause(
                    "media-bulk-move-next-file",
                    &auth_user.username,
                )
                .await;
            }
        }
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

        if let Some(message) = &stopped {
            failed.push(BulkDeleteFailure::new(
                filename.clone(),
                StatusCode::INTERNAL_SERVER_ERROR,
                message.clone(),
            ));
            continue;
        }

        let gate = lease_or_put_back(&state, &mut renamed).await?;
        let mut claim = match super::operations::claim_current(
            &state,
            &auth_user,
            &headers,
            &[filename.clone(), new_name.clone()],
            false,
            sakka_db::media::uploads::MutationPurpose::Move {
                destination: &new_name,
            },
        )
        .await
        {
            Ok(claim) => claim,
            Err(error) if super::operations::is_refusal(&error) => {
                put_back(renamed).await?;
                return Err(error);
            }
            Err(error) => {
                failed.push(BulkDeleteFailure::new(filename.clone(), error.0, error.1));
                continue;
            }
        };
        claim.storage_confirmed();
        // Look up which backend holds this file
        let db_row = or_put_back(
            sakka_db::media::find(&state.pool, filename).await,
            &mut renamed,
        )
        .await?;
        let allowed = match crate::api::access::require_media_filename_read(
            &state,
            &auth_user,
            filename,
            db_row.as_ref(),
        )
        .await
        {
            Ok(()) => require_destination_write(&state, &auth_user, &new_name).await,
            Err(error) => Err(error),
        };
        if let Err(error) = allowed {
            or_put_back(claim.finish_unchanged().await, &mut renamed).await?;
            if super::operations::is_refusal(&error) {
                put_back(renamed).await?;
                return Err(error);
            }
            failed.push(BulkDeleteFailure::new(filename.clone(), error.0, error.1));
            continue;
        }
        let existing = or_put_back(
            sakka_db::media::find(&state.pool, &new_name).await,
            &mut renamed,
        )
        .await?;
        if existing.is_some() {
            or_put_back(claim.finish_unchanged().await, &mut renamed).await?;
            failed.push(BulkDeleteFailure::new(
                filename.clone(),
                StatusCode::CONFLICT,
                "destination media already exists",
            ));
            continue;
        }
        let backend_name = db_row
            .as_ref()
            .map(|r| r.backend.clone())
            .unwrap_or_else(|| state.default_backend.clone());
        let Some(media_backend) = state.backend(&backend_name).cloned() else {
            failed.push(BulkDeleteFailure::new(
                filename.clone(),
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Backend '{}' not found", backend_name),
            ));
            continue;
        };

        if let std::collections::hash_map::Entry::Vacant(slot) =
            destinations.entry(backend_name.clone())
        {
            match lease_named(&state, &gate, slot.key()).await {
                Ok(destination) => {
                    slot.insert(destination);
                }
                Err(error) => {
                    or_put_back(claim.finish_unchanged().await, &mut renamed).await?;
                    failed.push(BulkDeleteFailure::new(filename.clone(), error.0, error.1));
                    continue;
                }
            }
        }

        claim.storage_started();
        let size = db_row.as_ref().map(|row| row.size as u64);
        match media_backend.rename_sized(filename, &new_name, size).await {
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
                            is_private: old_row.is_private || claim.name_retained(&new_name),
                            probe_json: old_row.probe_json,
                        },
                    ));
                }
                moved.push(BulkMoveEntry {
                    from: filename.clone(),
                    to: new_name.clone(),
                });
                renamed.push(Renamed {
                    storage: backend_name,
                    backend: media_backend,
                    from: filename.clone(),
                    to: new_name,
                    claim,
                });
            }
            Err(e) => {
                let ended =
                    super::operations::rename_failed(media_backend.as_ref(), claim, &new_name, &e)
                        .await;
                or_put_back(ended, &mut renamed).await?;
                if sakka_media::is_unanswered(&e) {
                    stopped = Some(e.to_string());
                }
                failed.push(BulkDeleteFailure::new(
                    filename.clone(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                    e.to_string(),
                ));
            }
        }
    }
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-bulk-move-metadata", &auth_user.username)
        .await;

    // Apply every DB row migration in one transaction (one commit instead of
    // 2N auto-committed writes), after rechecking the caller for every pair
    // in it. A refused recheck puts every renamed file back. A database
    // failure before the commit fails the files that were only copied, whose
    // originals stay in use. It leaves the others renamed on disk and the
    // media table out of sync; that is logged loudly and reported back
    // (`db_sync_error`) so an operator can run a resync, rather than passing
    // silently.
    let mut db_sync_error = None;
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);
    let lease = lease_or_put_back(&state, &mut renamed).await?;
    let mut committing = false;
    if !renamed.is_empty() {
        let actor = super::operations::actor(&auth_user, presenting_hash.as_deref());
        let result: anyhow::Result<Option<ApiError>> = async {
            let mut tx = sakka_db::begin_write(&state.pool).await?;
            for moved in &renamed {
                moved.claim.verify(&mut tx).await?;
                let authority = sakka_db::media::uploads::authorize_mutation(
                    &mut tx,
                    actor,
                    sakka_db::media::uploads::MutationPurpose::Move {
                        destination: &moved.to,
                    },
                    &[moved.from.clone(), moved.to.clone()],
                )
                .await?;
                if let Some(error) = super::operations::refusal(authority) {
                    return Ok(Some(error));
                }
            }
            for (old, row) in &db_moves {
                sakka_db::media::rename::rename_row(&mut tx, old, row).await?;
                if let Some(probe) = &row.probe_json {
                    sakka_db::media::set_probe_json(&mut **tx, &row.filename, probe).await?;
                }
            }
            for moved in &renamed {
                sakka_db::audit::log_in(
                    &mut tx,
                    auth_user.account_id(),
                    sakka_db::audit::actions::MEDIA_MOVE,
                    Some("media"),
                    Some(&moved.to),
                    Some(&format!("moved from {}", moved.from)),
                    None,
                )
                .await?;
            }
            for moved in &renamed {
                moved.claim.release_except(&mut tx, &moved.from).await?;
            }
            rebuild.changed();
            committing = true;
            tx.commit().await?;
            Ok(None)
        }
        .await;
        match result {
            Ok(Some(refused)) => {
                put_back(renamed).await?;
                return Err(refused);
            }
            Ok(None) => {
                for moved in &mut renamed {
                    moved.claim.narrow_to(&moved.from);
                }
                #[cfg(test)]
                crate::api::auth::credential_race_tests::pause(
                    "media-bulk-move-commit-returned",
                    &auth_user.username,
                )
                .await;
            }
            Err(e) => {
                // `{:#}` walks the full anyhow context chain (stage + filename).
                let detail = format!("{e:#}");
                if !committing {
                    let (copied, on_disk): (Vec<_>, Vec<_>) = renamed
                        .into_iter()
                        .partition(|file| file.backend.rename_copies());
                    renamed = on_disk;
                    for file in copied {
                        db_moves.retain(|(old, _)| *old != file.from);
                        moved.retain(|entry| entry.from != file.from);
                        super::operations::move_not_recorded(
                            file.backend.as_ref(),
                            file.claim,
                            &file.to,
                        )
                        .await;
                        failed.push(BulkDeleteFailure::new(
                            file.from,
                            StatusCode::INTERNAL_SERVER_ERROR,
                            detail.clone(),
                        ));
                    }
                }
                if renamed.is_empty() {
                    tracing::error!("bulk move: database row migration failed: {detail}");
                } else {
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
                }
            }
        }
    }
    drop(lease);
    if db_sync_error.is_none() {
        let mut answered = true;
        for moved in renamed {
            if !answered {
                // The dropped claim keeps the old name blocked.
                tracing::warn!(
                    filename = %moved.from,
                    "Media moved but its old files were not deleted, because the storage does not answer; the old name stays blocked"
                );
                continue;
            }
            // A lease for each file, as for its rename. Without one the claim
            // keeps the old name blocked when it is dropped.
            match recovery::read(&state.project_dir, &state.pool).await {
                Ok(_lease) => {
                    answered =
                        old_name::clear(moved.backend.as_ref(), moved.claim, &moved.from).await;
                }
                Err(error) => tracing::warn!(
                    filename = %moved.from,
                    status = %error.status(),
                    "Media moved but its old files were not deleted; the old name stays blocked"
                ),
            }
        }
    }
    drop(destinations);
    if db_sync_error.is_none() {
        for entry in moved.iter().filter(|entry| entry.from != entry.to) {
            reencode::queue(&state, &auth_user, presenting_hash.as_deref(), &entry.to).await;
        }
    }

    if moved.iter().any(|m| m.from != m.to) {
        rebuild.changed();
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "media-reference-admission",
            &state.project_dir.to_string_lossy(),
        )
        .await;
        if let Err(error) =
            references::update(state.clone(), auth_user, headers, moved.clone()).await
        {
            if super::operations::is_refusal(&error) {
                return Err(error);
            }
            tracing::warn!(status = %error.status(), "Media moved but source references could not be updated");
        }
    }

    let changed = moved.iter().filter(|entry| entry.from != entry.to).count();
    let (status, error) = super::batch::status(changed, 0, "moved", db_sync_error.clone(), &failed);
    Ok(super::batch::BatchReply {
        status,
        error,
        body: BulkMoveResponse {
            moved,
            failed,
            db_sync_error,
        },
    })
}

/// A lease for the next step of a bulk move. When the gate cannot be taken,
/// the files already renamed are put back first, so no claim is left
/// unresolved.
async fn lease_or_put_back(
    state: &AppState,
    renamed: &mut Vec<Renamed>,
) -> Result<crate::mutation_store::ReadGate, ApiError> {
    match recovery::read(&state.project_dir, &state.pool).await {
        Ok(lease) => Ok(lease),
        Err(error) => {
            put_back(std::mem::take(renamed)).await?;
            Err(error)
        }
    }
}

/// The value of `result`. A database error ends the bulk move, so the files
/// already renamed are put back before it is returned.
async fn or_put_back<T>(
    result: anyhow::Result<T>,
    renamed: &mut Vec<Renamed>,
) -> Result<T, ApiError> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            if let Err(failed) = put_back(std::mem::take(renamed)).await {
                tracing::error!(
                    status = %failed.status(),
                    "Bulk move failed and not every file could be put back"
                );
            }
            Err(error.into())
        }
    }
}

/// A file a bulk move renamed, held by its claim until the batch commits.
struct Renamed {
    storage: String,
    backend: Arc<dyn sakka_media::MediaBackend>,
    from: String,
    to: String,
    claim: sakka_db::media::uploads::Claim,
}

/// Put every renamed file of an aborted batch back and release its claim.
/// Every file is tried; the first one that cannot be moved back fails the
/// request after the rest are done.
async fn put_back(renamed: Vec<Renamed>) -> Result<(), ApiError> {
    let mut first_error = None;
    for moved in renamed {
        if let Err(error) = super::operations::rename_back(
            &moved.storage,
            moved.backend.as_ref(),
            moved.claim,
            &moved.from,
            &moved.to,
        )
        .await
        {
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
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
    headers: HeaderMap,
    Json(body): Json<MigrateRequest>,
) -> Result<super::batch::BatchReply<MigrateResponse>, ApiError> {
    // The checks write nothing, so they run in the request: a request
    // dropped during them leaves no work behind to finish after a
    // revocation. Only the copies, which must reach the metadata commit
    // that resolves their claims, run in a task of their own.
    let (src, dst, files) = migrate_files(&state, &auth_user, &body).await?;
    if body.dry_run {
        let total_bytes: i64 = files.iter().map(|r| r.size).sum();
        return Ok(super::batch::BatchReply {
            status: StatusCode::OK,
            error: None,
            body: MigrateResponse {
                migrated: files.len(),
                skipped: 0,
                failed: vec![],
                total_bytes: Some(total_bytes),
            },
        });
    }
    crate::api::mutation::run_owned(migrate_owned(
        state, auth_user, headers, body, src, dst, files,
    ))
    .await
}

type MediaBackendRef = Arc<dyn sakka_media::MediaBackend>;

/// The source and destination backends of a migration and the files it
/// copies, each checked as the caller.
async fn migrate_files(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    body: &MigrateRequest,
) -> Result<(MediaBackendRef, MediaBackendRef, Vec<MediaRow>), ApiError> {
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
    let dst = match state.backend(&body.destination) {
        Some(backend) => backend.clone(),
        None => return Err(missing_destination(state, &body.destination).await),
    };

    // Named files are each checked before anything is written, in a dry
    // run as in a real one: a missing file, a file on another backend and
    // a file the caller cannot read all answer the same 404, so the reply
    // does not reveal which private names exist. An all-files migration
    // and its dry run skip the files the caller cannot read, so they do
    // not reveal private names or sizes either.
    let files: Vec<MediaRow> = if body.filenames.is_empty() {
        let rows = sakka_db::media::list_by_backend(&state.pool, &body.source)
            .await
            .map_err(|e| ApiError::internal(format!("Failed to list files: {e}")))?;
        let mut files = Vec::with_capacity(rows.len());
        for row in rows {
            match crate::api::access::require_media_filename_read(
                state,
                auth_user,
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
        files
    } else {
        // One query for all requested filenames instead of a `find` per name.
        let found = sakka_db::media::find_many(&state.pool, &body.filenames)
            .await
            .map_err(|e| ApiError::internal_fault(format!("DB lookup failed: {e}")))?;
        let mut files = Vec::with_capacity(body.filenames.len());
        for name in &body.filenames {
            let missing = || {
                ApiError::not_found(format!(
                    "media file '{name}' not found on backend '{}'",
                    body.source
                ))
            };
            let Some(row) = found.get(name).filter(|row| row.backend == body.source) else {
                return Err(missing());
            };
            match crate::api::access::require_media_filename_read(state, auth_user, name, Some(row))
                .await
            {
                Ok(()) => {}
                Err(error) if error.0 == axum::http::StatusCode::NOT_FOUND => {
                    return Err(missing());
                }
                Err(error) => return Err(error),
            }
            match super::operations::require_claim_policy(state, auth_user, name, Some(row)).await {
                Ok(()) => files.push(row.clone()),
                Err(error) if error.0 == axum::http::StatusCode::NOT_FOUND => {
                    return Err(missing());
                }
                Err(error) => return Err(error),
            }
        }
        files
    };

    Ok((src, dst, files))
}

/// [`migrate`] after its checks. Each file is claimed, copied and committed
/// under a lease of its own, so revocations and file writes can run between
/// files.
async fn migrate_owned(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    body: MigrateRequest,
    src: MediaBackendRef,
    dst: MediaBackendRef,
    files: Vec<MediaRow>,
) -> Result<super::batch::BatchReply<MigrateResponse>, ApiError> {
    let mut migrated = 0usize;
    let skipped = 0usize;
    let mut failed = Vec::new();
    let mut rebuild = crate::builder::RebuildOnChange::new(&state.build_queue);
    let presenting_hash = super::operations::presenting_hash(&state, &auth_user, &headers)?;
    let actor = super::operations::actor(&auth_user, presenting_hash.as_deref());
    let floor = super::upload::limits::load_floor(&state.pool)
        .await
        .map_err(super::upload_limits_error)?;
    let mut destinations = None;
    // The failure of a file whose storage request was cut off. Each file after
    // it would wait as long, so none is tried and all fail with it.
    let mut stopped: Option<String> = None;

    for row in &files {
        if let Some(message) = &stopped {
            failed.push(BulkDeleteFailure::new(
                row.filename.clone(),
                StatusCode::INTERNAL_SERVER_ERROR,
                message.clone(),
            ));
            continue;
        }
        let gate = recovery::read(&state.project_dir, &state.pool).await?;
        if sakka_media::local_identity::validate(dst.as_ref(), &row.filename)
            .await
            .is_err()
        {
            failed.push(BulkDeleteFailure::new(
                row.filename.clone(),
                StatusCode::BAD_REQUEST,
                "invalid local media filename",
            ));
            continue;
        }
        let mut claim = match super::operations::claim_current(
            &state,
            &auth_user,
            &headers,
            std::slice::from_ref(&row.filename),
            false,
            sakka_db::media::uploads::MutationPurpose::Migrate,
        )
        .await
        {
            Ok(claim) => claim,
            Err(error) if super::operations::is_refusal(&error) => return Err(error),
            Err(error) => {
                failed.push(BulkDeleteFailure::new(
                    row.filename.clone(),
                    error.0,
                    error.1,
                ));
                continue;
            }
        };
        claim.storage_confirmed();
        let Some(current) = sakka_db::media::find(&state.pool, &row.filename).await? else {
            claim.finish().await?;
            continue;
        };
        if current.backend != body.source {
            claim.finish_unchanged().await?;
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
            claim.finish_unchanged().await?;
            failed.push(BulkDeleteFailure::new(
                row.filename.clone(),
                error.0,
                error.1,
            ));
            continue;
        }
        let file_bytes = u64::try_from(row.size)
            .map_err(|error| ApiError::internal(format!("invalid media size: {error}")))?;
        if destinations.is_none() {
            match migration_leases(&state, &gate, &body).await {
                Ok(leases) => destinations = Some(leases),
                Err(error) => {
                    claim.finish_unchanged().await?;
                    return Err(error);
                }
            }
        }
        if super::upload::limits::check_floor(
            dst.as_ref(),
            &row.filename,
            file_bytes,
            floor,
            "migration",
        )
        .await
        .is_err()
        {
            claim.finish_unchanged().await?;
            failed.push(BulkDeleteFailure::new(
                row.filename.clone(),
                StatusCode::INSUFFICIENT_STORAGE,
                "the server's disk is too full",
            ));
            continue;
        }
        // Read from source
        let data = match src.get_sized(&row.filename, Some(file_bytes)).await {
            Ok(d) => d,
            Err(e) => {
                claim.finish_unchanged().await?;
                let message = format!("read failed: {e}");
                if sakka_media::is_unanswered(&e) {
                    stopped = Some(message.clone());
                }
                failed.push(BulkDeleteFailure::new(
                    row.filename.clone(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                    message,
                ));
                continue;
            }
        };

        // Verify checksum
        let hash: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if hash != row.sha256 {
            claim.finish_unchanged().await?;
            failed.push(BulkDeleteFailure::new(
                row.filename.clone(),
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("checksum mismatch: expected {} got {}", row.sha256, hash),
            ));
            continue;
        }

        claim.storage_started();
        let mut copy = StorageCopy::default();
        let copied = match copy
            .put(dst.as_ref(), &row.filename, &data, &row.content_type)
            .await
        {
            Ok(()) => copy
                .put_variants(src.as_ref(), dst.as_ref(), &row.filename, file_bytes)
                .await
                .map_err(|error| ("variant copy failed", error)),
            Err(error) => Err(("upload failed", error.into())),
        };
        if let Err((step, error)) = copied {
            let message = format!("{step}: {error}");
            let mut unanswered = sakka_media::is_unanswered(&error);
            let mut copy_may_remain = copy.has_unowned();
            if let Err(error) = copy.delete_written(dst.as_ref()).await {
                copy_may_remain = true;
                unanswered |= sakka_media::is_unanswered(&error);
                tracing::warn!(
                    filename = %row.filename,
                    backend = %body.destination,
                    error = %format!("{error:#}"),
                    "Media was not moved and its copy could not be deleted"
                );
            }
            if copy_may_remain {
                claim.record_replica().await?;
            }
            claim.finish_unchanged().await?;
            if unanswered {
                stopped = Some(message.clone());
            }
            failed.push(BulkDeleteFailure::new(
                row.filename.clone(),
                StatusCode::INTERNAL_SERVER_ERROR,
                message,
            ));
            continue;
        }
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "media-migrate-metadata",
            &auth_user.username,
        )
        .await;

        // Update DB to point to new backend, after rechecking the caller where
        // the migration commits. The claim stays held until the source copy
        // is gone, so it is released after the commit, not in it.
        let metadata_result: anyhow::Result<Result<sakka_db::WriteTransaction, ApiError>> = async {
            let mut tx = claim.transaction().await?;
            let authority = sakka_db::media::uploads::authorize_mutation(
                &mut tx,
                actor,
                sakka_db::media::uploads::MutationPurpose::Migrate,
                std::slice::from_ref(&row.filename),
            )
            .await?;
            if let Some(error) = super::operations::refusal(authority) {
                return Ok(Err(error));
            }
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
            if let Some(probe) = &row.probe_json {
                sakka_db::media::set_probe_json(&mut **tx, &row.filename, probe).await?;
            }
            if !body.delete_source || copy.has_unowned() {
                claim.retain_replica(&mut tx).await?;
            } else if !copy.unread().is_empty() {
                claim.retain_versions(&mut tx).await?;
            }
            Ok(Ok(tx))
        }
        .await;
        let mut tx = match metadata_result {
            Ok(Ok(tx)) => tx,
            Ok(Err(refused)) => {
                // The source still holds the file; remove what was copied.
                if let Err(error) = copy.delete_written(dst.as_ref()).await {
                    claim.uncertain().await?;
                    return Err(ApiError::internal_logged(
                        "Media migration was refused and the destination copy could not be removed",
                        error,
                    ));
                }
                if copy.has_unowned() {
                    claim.record_replica().await?;
                }
                claim.finish_unchanged().await?;
                return Err(refused);
            }
            Err(e) => {
                super::operations::storage_move_not_recorded(claim, &row.filename).await;
                failed.push(BulkDeleteFailure::new(
                    row.filename.clone(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("DB update failed: {e}"),
                ));
                continue;
            }
        };
        let detail = format!(
            "migrated from {} to {}{}",
            body.source,
            body.destination,
            if body.delete_source {
                " (source removal requested)"
            } else {
                ""
            }
        );
        let audited = sakka_db::audit::log_in(
            &mut tx,
            auth_user.account_id(),
            sakka_db::audit::actions::MEDIA_MIGRATE,
            Some("media"),
            Some(&row.filename),
            Some(&detail),
            None,
        )
        .await;
        if let Err(error) = audited {
            drop(tx);
            super::operations::storage_move_not_recorded(claim, &row.filename).await;
            return Err(error.into());
        }
        rebuild.changed();
        if let Err(error) = tx.commit().await {
            // The move may be stored. The dropped claim blocks the name.
            failed.push(BulkDeleteFailure::new(
                row.filename.clone(),
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("DB update failed: {error}"),
            ));
            continue;
        }
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "media-migrate-commit-returned",
            &auth_user.username,
        )
        .await;
        migrated += 1;

        // The row now points at the destination; remove the source copy
        // while the filename is still claimed. A file the destination already
        // had can be the source itself, so nothing is deleted then.
        if body.delete_source {
            if copy.has_unowned() {
                failed.push(BulkDeleteFailure::new(
                    row.filename.clone(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "source cleanup failed: the destination already had this file",
                ));
            } else if let Err(error) =
                super::operations::delete_with_variants(src.as_ref(), &row.filename, copy.unread())
                    .await
            {
                let message = format!("source cleanup failed: {error}");
                if sakka_media::is_unanswered(&error) {
                    stopped = Some(message.clone());
                }
                failed.push(BulkDeleteFailure::new(
                    row.filename.clone(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                    message,
                ));
                claim.record_replica().await?;
            }
        }
        claim.finish().await?;
        drop(gate);
        reencode::queue(
            &state,
            &auth_user,
            presenting_hash.as_deref(),
            &row.filename,
        )
        .await;
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "media-migrate-file-committed",
            &auth_user.username,
        )
        .await;
    }

    // An empty or wholly failed real migration still requires current admin
    // authority, but has no file change to audit or write.
    if migrated == 0 {
        super::operations::require_current_admin(&state, &auth_user, presenting_hash.as_deref())
            .await?;
    }

    let (status, error) = super::batch::status(migrated, 0, "migrated", None, &failed);
    Ok(super::batch::BatchReply {
        status,
        error,
        body: MigrateResponse {
            migrated,
            skipped,
            failed,
            total_bytes: None,
        },
    })
}

async fn migration_leases(
    state: &AppState,
    gate: &crate::mutation_store::ReadGate,
    body: &MigrateRequest,
) -> Result<[DestinationLease; 2], ApiError> {
    let config = crate::site_config::load(gate.project()).await?;
    let saved = MediaBackendDefinitions::read(&config.media);
    let mut names = [body.source.as_str(), body.destination.as_str()];
    names.sort_unstable();
    let [first, second] = names;
    require_available(state, &saved, first)?;
    require_available(state, &saved, second)?;
    Ok([
        DestinationLease::shared(gate.project(), first).await?,
        DestinationLease::shared(gate.project(), second).await?,
    ])
}

/// The refusal for a migration destination the running server has no
/// backend for: 409 when `sakka.toml` already defines it, because that
/// backend exists only after a restart, and the not-found answer otherwise.
async fn missing_destination(state: &AppState, name: &str) -> ApiError {
    match crate::site_config::load(&state.project_dir).await {
        Ok(config) if config.media.resolved_backends().contains_key(name) => ApiError::conflict(
            format!("Backend '{name}' is saved but not in use until the server restarts."),
        ),
        Ok(_) => ApiError::bad_request(format!("Destination backend '{name}' not found")),
        Err(error) => ApiError::from(error),
    }
}

#[cfg(test)]
mod destination_restart_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;
