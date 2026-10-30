//! Shared filename claims for authorized media storage and metadata mutations.

use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use axum::http::{HeaderMap, StatusCode};

pub(super) async fn delete_variants(
    backend: &dyn sakka_media::MediaBackend,
    filename: &str,
) -> anyhow::Result<()> {
    for path in sakka_media::convert::image_variant_paths(filename).all() {
        backend.delete(path).await?;
    }
    backend
        .delete(&sakka_media::convert::video::thumbnail_path(filename))
        .await?;
    Ok(())
}

pub(super) async fn copy_variants(
    source: &dyn sakka_media::MediaBackend,
    destination: &dyn sakka_media::MediaBackend,
    filename: &str,
) -> anyhow::Result<()> {
    let mut paths = Vec::new();
    if sakka_media::convert::is_image_convertible(filename) {
        let variants = sakka_media::convert::image_variant_paths(filename);
        paths.extend(variants.all().into_iter().map(str::to_owned));
    }
    if sakka_media::convert::is_video_convertible(filename) {
        paths.push(sakka_media::convert::video::thumbnail_path(filename));
    }
    for path in paths {
        // Derivatives are optional and regenerable; missing source outputs do
        // not block migration. A destination write must have a known outcome.
        let Ok(data) = source.get(&path).await else {
            continue;
        };
        let content_type = mime_guess::from_path(&path)
            .first_or_octet_stream()
            .to_string();
        destination.upload_new(&path, &data, &content_type).await?;
    }
    Ok(())
}

pub(super) async fn claim(
    state: &AppState,
    user: &AuthUser,
    names: &[String],
    recovery: bool,
) -> Result<sakka_db::media::uploads::Claim, ApiError> {
    claim_inner(state, user, names, recovery, user.role == "admin", None).await
}

/// Reserve a filename only while the request's credential and current media
/// policy remain valid in the same database transaction.
pub(super) async fn claim_current(
    state: &AppState,
    user: &AuthUser,
    headers: &HeaderMap,
    names: &[String],
    recovery: bool,
    purpose: sakka_db::media::uploads::MutationPurpose<'_>,
) -> Result<sakka_db::media::uploads::Claim, ApiError> {
    let presenting_hash = if user.id == 0 {
        None
    } else {
        Some(
            super::super::presented_credential_hash(headers, state.is_https)
                .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?,
        )
    };
    let actor = match presenting_hash.as_deref() {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    };
    claim_inner(state, user, names, recovery, false, Some((actor, purpose))).await
}

async fn claim_inner(
    state: &AppState,
    user: &AuthUser,
    names: &[String],
    recovery: bool,
    authorized: bool,
    mutation: Option<(
        sakka_db::grant_authority::GrantActor<'_>,
        sakka_db::media::uploads::MutationPurpose<'_>,
    )>,
) -> Result<sakka_db::media::uploads::Claim, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-claim", &user.username).await;
    let mut source_backend = state.default_backend.clone();
    for (index, name) in names.iter().enumerate() {
        let row = sakka_db::media::find(&state.pool, name).await?;
        if let Some(space) = sakka_media::scoped_prefix(name) {
            let private_space = sakka_db::spaces::get(&state.pool, space)
                .await?
                .is_some_and(|space| !space.visibility.is_readable_without_role());
            if user.role != "admin"
                || private_space
                || row.as_ref().is_some_and(|row| row.is_private)
            {
                crate::api::require_space_write(&state.pool, user, space).await?;
            }
        } else if let Some(row) = &row
            && row.is_private
            && row.uploaded_by != Some(user.id)
        {
            return Err(ApiError::not_found("Media file not found"));
        }
        if index == 0
            && let Some(row) = &row
        {
            source_backend = row.backend.clone();
        }
        // A move destination without a row is written by its source backend.
        let backend_name = row
            .as_ref()
            .map(|row| row.backend.as_str())
            .unwrap_or(&source_backend);
        let backend = state
            .backend(backend_name)
            .ok_or_else(|| ApiError::internal("media backend is unavailable"))?;
        sakka_media::local_identity::validate(backend.as_ref(), name)
            .await
            .map_err(|_| ApiError::bad_request("invalid local media filename"))?;
    }
    let claim = if let Some((actor, purpose)) = mutation {
        use sakka_db::media::uploads::AuthorizedMutation;
        match sakka_db::media::uploads::acquire_mutation_authorized(
            &state.pool,
            names,
            actor,
            purpose,
            recovery,
        )
        .await?
        {
            AuthorizedMutation::Claimed(claim) => Some(claim),
            AuthorizedMutation::Conflict => None,
            AuthorizedMutation::CredentialRevoked => {
                return Err(ApiError(
                    StatusCode::UNAUTHORIZED,
                    "Credential revoked".into(),
                ));
            }
            AuthorizedMutation::ScopeDenied => {
                return Err(ApiError::forbidden("Media permission revoked"));
            }
            AuthorizedMutation::ScopeHidden => {
                return Err(ApiError::not_found("Media file not found"));
            }
        }
    } else {
        sakka_db::media::uploads::acquire(
            &state.pool,
            names,
            Some(user.id).filter(|id| *id != 0),
            authorized || user.role == "admin",
            recovery,
            false,
        )
        .await?
    };
    claim.ok_or_else(|| ApiError::conflict("file has an active operation or another owner"))
}
