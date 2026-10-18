//! Keep filename authority and buffered-upload admission through cancellation.

use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use axum::body::Bytes;
use sakka_db::media::{MediaRow, uploads};
use sakka_media::{MediaEntry, UploadNewError};
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

/// Finish storage in an owned task even when its HTTP request disappears.
pub(super) async fn store_upload(
    state: Arc<AppState>,
    row: MediaRow,
    data: Bytes,
    permit: OwnedSemaphorePermit,
    user: &AuthUser,
) -> Result<
    (
        MediaEntry,
        MediaRow,
        Bytes,
        OwnedSemaphorePermit,
        uploads::Claim,
    ),
    ApiError,
> {
    let actor = Some(user.id).filter(|id| *id != 0);
    let admin = user.role == "admin";
    tokio::spawn(async move {
        let backend = state.backend(&row.backend).cloned()
            .ok_or_else(|| ApiError::internal("media backend is unavailable"))?;
        sakka_media::local_identity::validate(backend.as_ref(), &row.filename).await
            .map_err(|_| ApiError::bad_request("invalid local media filename"))?;
        let (claim, previous) = uploads::reserve(&state.pool, &row, actor, admin).await?
            .ok_or_else(|| ApiError::conflict("file already exists or has an active operation"))?;
        match backend.upload_new(&row.filename, &data, &row.content_type).await {
            Ok(entry) => {
                let (row, claim) = uploads::publish_held(claim, &row).await?;
                Ok((entry, row, data, permit, claim))
            }
            Err(UploadNewError::Conflict) => {
                uploads::reject(claim, previous.as_ref(), &row.filename).await?;
                Err(ApiError::conflict("file already exists"))
            }
            Err(UploadNewError::Rejected(error)) => {
                uploads::reject(claim, previous.as_ref(), &row.filename).await?;
                tracing::error!(filename = %row.filename, %error, "media upload rejected");
                Err(ApiError::internal("media upload failed"))
            }
            Err(UploadNewError::Unknown(error)) => {
                // Dropping the claim retains ownership/privacy even if bytes
                // committed remotely before this error reached us.
                claim.uncertain().await?;
                tracing::error!(filename = %row.filename, %error, "media upload outcome is unknown");
                Err(ApiError::internal("media upload failed; retry or delete the file"))
            }
        }
    }).await.map_err(|error| {
        tracing::error!(%error, "upload task failed");
        ApiError::internal("media upload failed")
    })?
}

#[cfg(test)]
mod tests;
