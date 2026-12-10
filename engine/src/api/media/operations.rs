//! Shared filename claims for authorized media storage and metadata mutations.

use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use axum::http::{HeaderMap, StatusCode};
use std::sync::Arc;

/// Request one build after any committed file change, including when a later
/// file or a reference update fails. Retain the guard through all follow-up
/// writes so the rebuild sees their committed state. Call `changed` before a
/// commit is sent, so a request dropped while the commit is in flight still
/// rebuilds; a build after a failed commit is harmless.
pub(super) struct RebuildOnChange<'a> {
    queue: &'a Arc<crate::builder::BuildQueue>,
    changed: bool,
}

impl<'a> RebuildOnChange<'a> {
    pub(super) fn new(queue: &'a Arc<crate::builder::BuildQueue>) -> Self {
        Self {
            queue,
            changed: false,
        }
    }

    pub(super) fn changed(&mut self) {
        self.changed = true;
    }
}

impl Drop for RebuildOnChange<'_> {
    fn drop(&mut self) {
        if self.changed {
            self.queue.build_background_from_drop();
        }
    }
}

pub(super) async fn delete_variants(
    backend: &dyn sakka_media::MediaBackend,
    filename: &str,
) -> anyhow::Result<()> {
    for path in sakka_media::variants::image_variant_paths(filename).all() {
        backend.delete(path).await?;
    }
    backend
        .delete(&sakka_media::variants::thumbnail_path(filename))
        .await?;
    Ok(())
}

pub(super) async fn copy_variants(
    source: &dyn sakka_media::MediaBackend,
    destination: &dyn sakka_media::MediaBackend,
    filename: &str,
) -> anyhow::Result<()> {
    let mut paths = Vec::new();
    if baitai_media::is_image_convertible(filename) {
        let variants = sakka_media::variants::image_variant_paths(filename);
        paths.extend(variants.all().into_iter().map(str::to_owned));
    }
    if baitai_media::is_video_convertible(filename) {
        paths.push(sakka_media::variants::thumbnail_path(filename));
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

/// The credential hash a media mutation rechecks: `None` for the global
/// token, 401 when a personal request presents none.
pub(super) fn presenting_hash(
    state: &AppState,
    user: &AuthUser,
    headers: &HeaderMap,
) -> Result<Option<String>, ApiError> {
    if user.id == 0 {
        return Ok(None);
    }
    super::super::presented_credential_hash(headers, state.is_https)
        .map(Some)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))
}

/// Recheck a site admin without a write transaction, for a batch that ended
/// with nothing to write: 401 when the presented credential is revoked or
/// the account is gone, 403 when the account is no longer a site admin.
/// `presenting_hash` is `None` for the global token, which always passes.
pub(super) async fn require_current_admin(
    state: &AppState,
    user: &AuthUser,
    presenting_hash: Option<&str>,
) -> Result<(), ApiError> {
    let Some(hash) = presenting_hash else {
        return Ok(());
    };
    let revoked = || ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into());
    if !sakka_db::users::credential_active(&state.pool, user.id, hash).await? {
        return Err(revoked());
    }
    let account = sakka_db::users::find_by_id(&state.pool, user.id)
        .await?
        .ok_or_else(revoked)?;
    if account.role != "admin" {
        return Err(ApiError::forbidden("Administrator permission required"));
    }
    Ok(())
}

/// The actor for `presenting_hash` as `presenting_hash` returned it.
pub(super) fn actor<'a>(
    user: &AuthUser,
    presenting_hash: Option<&'a str>,
) -> sakka_db::grant_authority::GrantActor<'a> {
    match presenting_hash {
        Some(hash) => sakka_db::grant_authority::GrantActor::Personal {
            user_id: user.id,
            presenting_hash: hash,
        },
        None => sakka_db::grant_authority::GrantActor::GlobalToken,
    }
}

/// The answer to a refused final media recheck, or `None` when allowed.
pub(super) fn refusal(authority: sakka_db::media::uploads::MutationAuthority) -> Option<ApiError> {
    use sakka_db::media::uploads::MutationAuthority;
    match authority {
        MutationAuthority::Allowed => None,
        MutationAuthority::CredentialRevoked => Some(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        MutationAuthority::ScopeDenied => Some(ApiError::forbidden("Media permission revoked")),
        MutationAuthority::ScopeHidden => Some(ApiError::not_found("Media file not found")),
    }
}

/// Whether `error` refuses the caller's authority (401, 403 or 404), as
/// opposed to a failure of the operation itself.
pub(super) fn is_refusal(error: &ApiError) -> bool {
    matches!(
        error.0,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    )
}

/// Put a renamed file back after its metadata write was refused. When the
/// rename back fails, the claim keeps authority over both names as an
/// uncertain storage outcome and the request fails.
pub(super) async fn rename_back(
    backend: &dyn sakka_media::MediaBackend,
    claim: sakka_db::media::uploads::Claim,
    from: &str,
    to: &str,
) -> Result<(), ApiError> {
    match backend.rename(to, from).await {
        Ok(_) => {
            claim.finish().await?;
            Ok(())
        }
        Err(error) => {
            claim.uncertain().await?;
            Err(ApiError::internal_logged(
                "Media move was refused and the file could not be moved back",
                error,
            ))
        }
    }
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
    let presenting_hash = presenting_hash(state, user, headers)?;
    let actor = actor(user, presenting_hash.as_deref());
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("media-claim", &user.username).await;
    let mut source_backend = state.default_backend.clone();
    for (index, name) in names.iter().enumerate() {
        let row = sakka_db::media::find(&state.pool, name).await?;
        require_claim_policy(state, user, name, row.as_ref()).await?;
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
    use sakka_db::media::uploads::AuthorizedMutation;
    let claim = match sakka_db::media::uploads::acquire_mutation_authorized(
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
    };
    claim.ok_or_else(|| ApiError::conflict("file has an active operation or another owner"))
}

/// The space and private-row policy a claim applies to one name: a space
/// write role unless the caller is a site admin acting on a public file of
/// a space that needs no role, and for a private file without a space, its
/// uploader.
pub(super) async fn require_claim_policy(
    state: &AppState,
    user: &AuthUser,
    name: &str,
    row: Option<&sakka_db::media::MediaRow>,
) -> Result<(), ApiError> {
    if let Some(space) = sakka_media::scoped_prefix(name) {
        let private_space = sakka_db::spaces::get(&state.pool, space)
            .await?
            .is_some_and(|space| !space.visibility.is_readable_without_role());
        if user.role != "admin" || private_space || row.is_some_and(|row| row.is_private) {
            crate::api::require_space_write(&state.pool, user, space).await?;
        }
    } else if let Some(row) = row
        && row.is_private
        && row.uploaded_by != Some(user.id)
    {
        return Err(ApiError::not_found("Media file not found"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
