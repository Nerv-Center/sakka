//! Keep filename authority and buffered-upload admission through cancellation.
//! The task that stores a file also starts its follow-up work, so a client
//! that leaves early cannot skip it.

use crate::api::media::upload::{NewFile, followup, names, queue_encodes};
use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use sakka_db::media::{MediaRow, uploads};
use sakka_media::{MediaBackend, MediaEntry, UploadNewError};
use std::sync::Arc;

/// Finish storage in an owned task even when its HTTP request disappears.
/// The storage itself limits how long a write may take.
pub(super) async fn store_upload(
    state: Arc<AppState>,
    file: NewFile,
    user: &AuthUser,
    presenting_hash: Option<String>,
) -> Result<MediaEntry, ApiError> {
    let NewFile {
        row: original,
        data,
        admission,
        limits,
    } = file;
    let user_id = user.id;
    let site_totals = super::limits::sees_site_totals(user);
    tokio::spawn(async move {
        let backend = state.backend(&original.backend).cloned()
            .ok_or_else(|| ApiError::internal("media backend is unavailable"))?;
        for (index, candidate) in names::candidates(&original.filename).enumerate() {
            let row = MediaRow { filename: candidate, ..original.clone() };
            sakka_media::local_identity::validate(backend.as_ref(), &row.filename).await
                .map_err(|_| ApiError::bad_request("invalid local media filename"))?;
            if index != 0 && uploads::name_taken(&state.pool, &row.filename).await? {
                continue;
            }
            let actor = if user_id == 0 {
                uploads::UploadActor::GlobalToken
            } else {
                let presenting_hash = presenting_hash.as_deref().ok_or_else(|| {
                    ApiError::from_auth(crate::api::auth_core::AuthError::InvalidCredentials)
                })?;
                uploads::UploadActor::Personal {
                    user_id,
                    presenting_hash,
                }
            };
            let (claim, previous, row) = match uploads::reserve_authorized(
                &state.pool,
                &row,
                actor,
                limits,
            )
            .await?
            {
                uploads::AuthorizedReserve::Reserved(claim, previous, row) => (claim, previous, row),
                uploads::AuthorizedReserve::Conflict => continue,
                uploads::AuthorizedReserve::OverLimit(refusal) => {
                    return Err(super::limits::limit_error(
                        super::limits::display_name(&original.filename),
                        &refusal,
                        site_totals,
                    ));
                }
                uploads::AuthorizedReserve::CredentialRevoked => {
                    return Err(refused(uploads::UploadRefusal::CredentialRevoked));
                }
                uploads::AuthorizedReserve::ScopeDenied => {
                    return Err(refused(uploads::UploadRefusal::ScopeDenied));
                }
                uploads::AuthorizedReserve::ScopeHidden => {
                    return Err(refused(uploads::UploadRefusal::ScopeHidden));
                }
            };
            // The space can turn private after the handler chose the storage.
            if row.is_private && !original.is_private && backend.local_directory().is_none() {
                uploads::reject(claim, previous.as_ref(), &row.filename).await?;
                return Err(refused(uploads::UploadRefusal::SpaceBecamePrivate));
            }
            match backend.upload_new(&row.filename, &data, &row.content_type).await {
                Ok(entry) => {
                    let local = backend.local_directory().is_some();
                    let published = uploads::publish_authorized(claim, &row, actor, local).await?;
                    let (row, claim) = match published {
                        uploads::AuthorizedPublish::Published(row, claim) => (row, claim),
                        uploads::AuthorizedPublish::Refused(claim, refusal) => {
                            discard(backend.as_ref(), claim, previous.as_ref(), &row.filename)
                                .await?;
                            return Err(refused(refusal));
                        }
                    };
                    let options =
                        queue_encodes(&state, user_id, presenting_hash.as_deref(), &row).await;
                    followup::schedule(
                        admission,
                        data,
                        backend,
                        row.filename,
                        options,
                        claim,
                        state.raster_uploads.clone(),
                    )
                    .await?;
                    return Ok(entry);
                }
                Err(UploadNewError::Conflict) => {
                    uploads::reject(claim, previous.as_ref(), &row.filename).await?;
                }
                Err(UploadNewError::Rejected(error)) => {
                    uploads::reject(claim, previous.as_ref(), &row.filename).await?;
                    tracing::error!(filename = %row.filename, %error, "media upload rejected");
                    return Err(ApiError::internal("The upload failed. Try again."));
                }
                Err(UploadNewError::Unknown(error)) => {
                    // Dropping the claim retains ownership/privacy even if bytes
                    // committed remotely before this error reached us.
                    claim.uncertain().await?;
                    tracing::error!(filename = %row.filename, %error, "media upload outcome is unknown");
                    return Err(ApiError::internal(
                        "The upload failed. Try again, or delete the file.",
                    ));
                }
            }
        }
        // The block editor recognizes a taken name by this text.
        Err(ApiError::conflict("file already exists"))
    }).await.map_err(|error| {
        tracing::error!(%error, "upload task failed");
        ApiError::internal("The upload failed. Try again.")
    })?
}

/// The answer to an upload that may not be stored or published.
fn refused(refusal: uploads::UploadRefusal) -> ApiError {
    match refusal {
        uploads::UploadRefusal::CredentialRevoked => {
            ApiError::from_auth(crate::api::auth_core::AuthError::InvalidCredentials)
        }
        uploads::UploadRefusal::ScopeDenied => {
            ApiError::forbidden("no write access to media scope")
        }
        uploads::UploadRefusal::ScopeHidden => ApiError::not_found("Space not found"),
        uploads::UploadRefusal::SpaceBecamePrivate => {
            ApiError::conflict("The space became private during the upload. Upload the file again.")
        }
    }
}

/// Delete a stored file that was refused before it was published. When it
/// cannot be deleted, its name stays blocked for reads and later uploads.
async fn discard(
    backend: &dyn MediaBackend,
    claim: uploads::Claim,
    previous: Option<&MediaRow>,
    filename: &str,
) -> anyhow::Result<()> {
    match backend.delete(filename).await {
        Ok(()) => uploads::reject(claim, previous, filename).await,
        Err(error) => {
            tracing::warn!(
                %filename,
                error = %format!("{error:#}"),
                "An upload was refused but its file could not be deleted; its name stays blocked"
            );
            claim.uncertain().await
        }
    }
}

#[cfg(test)]
mod tests;
