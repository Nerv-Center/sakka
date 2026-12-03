//! Keep filename authority and buffered-upload admission through cancellation.

use crate::api::media::upload::names;
use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use axum::body::Bytes;
use sakka_db::media::{MediaRow, upload_limits::UploadLimits, uploads};
use sakka_media::{MediaEntry, UploadNewError};
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

/// Finish storage in an owned task even when its HTTP request disappears.
pub(super) async fn store_upload(
    state: Arc<AppState>,
    original: MediaRow,
    data: Bytes,
    permit: OwnedSemaphorePermit,
    user: &AuthUser,
    presenting_hash: Option<String>,
    limits: UploadLimits,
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
    let user_id = user.id;
    let requester = user.account_id();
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
                    return Err(ApiError::from_auth(
                        crate::api::auth_core::AuthError::InvalidCredentials,
                    ));
                }
                uploads::AuthorizedReserve::ScopeDenied => {
                    return Err(ApiError::forbidden("no write access to media scope"));
                }
                uploads::AuthorizedReserve::ScopeHidden => {
                    return Err(ApiError::not_found("Space not found"));
                }
            };
            match backend.upload_new(&row.filename, &data, &row.content_type).await {
                Ok(entry) => {
                    let (row, claim) = uploads::publish_held(claim, &row, requester).await?;
                    return Ok((entry, row, data, permit, claim));
                }
                Err(UploadNewError::Conflict) => {
                    uploads::reject(claim, previous.as_ref(), &row.filename).await?;
                }
                Err(UploadNewError::Rejected(error)) => {
                    uploads::reject(claim, previous.as_ref(), &row.filename).await?;
                    tracing::error!(filename = %row.filename, %error, "media upload rejected");
                    return Err(ApiError::internal("media upload failed"));
                }
                Err(UploadNewError::Unknown(error)) => {
                    // Dropping the claim retains ownership/privacy even if bytes
                    // committed remotely before this error reached us.
                    claim.uncertain().await?;
                    tracing::error!(filename = %row.filename, %error, "media upload outcome is unknown");
                    return Err(ApiError::internal("media upload failed; retry or delete the file"));
                }
            }
        }
        Err(ApiError::conflict("file already exists"))
    }).await.map_err(|error| {
        tracing::error!(%error, "upload task failed");
        ApiError::internal("media upload failed")
    })?
}

#[cfg(test)]
mod tests;
