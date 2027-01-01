//! Shared filename claims for authorized media storage and metadata mutations.

use crate::api::{ApiError, auth::AuthUser};
use crate::serve::AppState;
use axum::http::{HeaderMap, StatusCode};
use std::collections::HashSet;

/// A shared project gate lease for one step of media work: a claim's
/// credential check and the storage work under it, or the metadata commit
/// that resolves claims (bulk move commits all its claims under one later
/// lease). Revocations take the gate exclusively, so a revocation waits for
/// leased work, and a revocation that runs between two leases is refused by
/// the next claim or metadata commit, which both recheck the caller. Never
/// take a lease, or the exclusive gate (`mutation::run`,
/// `references::update`), while holding one: the gate is fair, so a queued
/// exclusive waiter would leave both waiting.
pub(super) async fn lease(state: &AppState) -> Result<crate::mutation_store::ReadGate, ApiError> {
    crate::mutation_store::shared_lease(&state.project_dir)
        .await
        .map_err(|error| ApiError::internal_fault(format!("{error:#}")))
}

/// Where the files made from `filename` can be stored. None are made from a
/// version of another file.
fn variant_paths(filename: &str) -> Vec<String> {
    if sakka_media::is_variant_path(filename) {
        return Vec::new();
    }
    let images = sakka_media::variants::image_variant_paths(filename);
    let mut paths: Vec<_> = images.all().into_iter().map(str::to_owned).collect();
    paths.push(sakka_media::variants::thumbnail_path(filename));
    if baitai_media::is_video_convertible(filename) {
        for format in ["mp4", "av1"] {
            paths.push(sakka_content::video_paths::video_variant_path(
                filename, format,
            ));
        }
    }
    paths
}

pub(super) async fn delete_variants(
    backend: &dyn sakka_media::MediaBackend,
    filename: &str,
) -> anyhow::Result<()> {
    for path in variant_paths(filename) {
        backend.delete(&path).await?;
    }
    Ok(())
}

/// Delete `filename` and what was made from it except `kept`, the file itself
/// last.
pub(super) async fn delete_with_variants(
    backend: &dyn sakka_media::MediaBackend,
    filename: &str,
    kept: &[String],
) -> anyhow::Result<()> {
    for path in variant_paths(filename) {
        if !kept.contains(&path) {
            backend.delete(&path).await?;
        }
    }
    backend.delete(filename).await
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

/// Recheck a site admin without a write transaction, for a caller that writes
/// nothing: 401 when the presented credential is revoked or
/// the account is gone, 403 when the account is no longer a site admin.
/// `presenting_hash` is `None` for the global token, which always passes.
pub(super) async fn require_current_admin(
    state: &AppState,
    user: &AuthUser,
    presenting_hash: Option<&str>,
) -> Result<(), ApiError> {
    use sakka_db::grant_authority::GrantStatus;
    match sakka_db::grant_authority::current_unlocked(&state.pool, actor(user, presenting_hash))
        .await?
    {
        GrantStatus::Current => Ok(()),
        GrantStatus::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        GrantStatus::AuthorityRevoked => {
            Err(ApiError::forbidden("Administrator permission required"))
        }
    }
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
/// uncertain storage outcome and the request fails. Where a rename copies, the
/// original never left, so only the copy is deleted, and a failure blocks no
/// more than the new name. That deletion is not tried on a storage that
/// `stopped`. The log names each file that stays blocked and its `storage`.
pub(super) async fn rename_back(
    stopped: &mut Stopped,
    storage: &str,
    backend: &dyn sakka_media::MediaBackend,
    claim: sakka_db::media::uploads::Claim,
    from: &str,
    to: &str,
) -> Result<(), ApiError> {
    if backend.rename_copies() {
        let deleted = if stopped.contains(storage) {
            Err(anyhow::anyhow!("the storage stopped answering"))
        } else {
            backend.delete(to).await
        };
        match deleted {
            Ok(()) => claim.finish_unchanged().await?,
            Err(error) => {
                stopped.note(storage, !sakka_media::is_unanswered(&error));
                tracing::warn!(
                    %from,
                    %to,
                    %storage,
                    error = %format!("{error:#}"),
                    "Media move was refused but its copy could not be deleted; the new name stays blocked"
                );
                claim.finish_unchanged_except(to).await?;
            }
        }
        return Ok(());
    }
    match backend.rename(to, from).await {
        Ok(_) => {
            claim.finish_unchanged().await?;
            Ok(())
        }
        Err(error) => {
            tracing::error!(
                %from,
                %to,
                %storage,
                error = %format!("{error:#}"),
                "Media move was refused and the file could not be moved back; both names stay blocked"
            );
            claim.uncertain().await?;
            Err(ApiError::internal(
                "Media move was refused and the file could not be moved back",
            ))
        }
    }
}

/// End the claim of a move whose rename to `to` failed with `error`. A storage
/// that refused moved nothing, and a file that was there before the move is not
/// this move's to delete, so both names are as before. When the result is
/// unknown, a storage where a rename copies still has the original, and only
/// the new name stays blocked, because it may hold a copy. Elsewhere the file
/// can be under either name, so dropping the claim blocks both.
pub(super) async fn rename_failed(
    backend: &dyn sakka_media::MediaBackend,
    claim: sakka_db::media::uploads::Claim,
    to: &str,
    error: &anyhow::Error,
) -> anyhow::Result<()> {
    use sakka_media::UploadNewError;
    match error.downcast_ref::<UploadNewError>() {
        Some(UploadNewError::Conflict | UploadNewError::Rejected(_)) => {
            claim.finish_unchanged().await
        }
        _ if backend.rename_copies() => claim.finish_unchanged_except(to).await,
        _ => Ok(()),
    }
}

/// The answer to a move that failed in its storage with `error`. A file that is
/// not there gets the text of one the user may not see.
pub(super) fn rename_error(error: anyhow::Error) -> ApiError {
    if sakka_media::is_missing(&error) {
        return ApiError::not_found("Media file not found");
    }
    error.into()
}

/// End the claim of a move to `to` that the database did not record, before
/// its commit was sent. Where a rename copies, the original is still in use
/// and only the new name stays blocked, because it holds the copy. Elsewhere
/// the file is under its new name, so dropping the claim blocks both.
pub(super) async fn move_not_recorded(
    backend: &dyn sakka_media::MediaBackend,
    claim: sakka_db::media::uploads::Claim,
    to: &str,
) {
    if backend.rename_copies()
        && let Err(error) = claim.finish_unchanged_except(to).await
    {
        tracing::warn!(
            filename = %to,
            error = %format!("{error:#}"),
            "Media was not moved and its original stays blocked"
        );
    }
}

/// End the claim of a move to another storage that the database did not
/// record, before its commit was sent. The source still holds the file in use,
/// and the name keeps a record of the copy at the destination.
pub(super) async fn storage_move_not_recorded(
    mut claim: sakka_db::media::uploads::Claim,
    filename: &str,
) {
    let ended = async {
        claim.record_replica().await?;
        claim.finish_unchanged().await
    }
    .await;
    if let Err(error) = ended {
        tracing::warn!(
            filename = %filename,
            error = %format!("{error:#}"),
            "Media was not moved to the other storage and its claim could not be ended"
        );
    }
}

/// The storage a delete of `filename` works on: the one in its `row`, else the
/// one noted for a name whose files may remain, else the default.
pub(super) async fn storage_name(
    state: &AppState,
    filename: &str,
    row: Option<&sakka_db::media::MediaRow>,
) -> anyhow::Result<String> {
    if let Some(row) = row {
        return Ok(row.backend.clone());
    }
    let noted = sakka_db::media::uploads::storage_of_closed_name(&state.pool, filename).await?;
    Ok(noted.unwrap_or_else(|| state.default_backend.clone()))
}

/// The storages that stopped answering during a batch. The next request to one
/// would wait as long as the one that was cut off, so its other files are not
/// tried. Files on other storages are.
#[derive(Default)]
pub(super) struct Stopped(HashSet<String>);

impl Stopped {
    /// Note how a request to `storage` ended.
    pub(super) fn note(&mut self, storage: &str, answered: bool) {
        if !answered {
            self.0.insert(storage.to_owned());
        }
    }

    pub(super) fn contains(&self, storage: &str) -> bool {
        self.0.contains(storage)
    }

    /// Whether `filename` is on one of them.
    pub(super) async fn has_file(&self, state: &AppState, filename: &str) -> anyhow::Result<bool> {
        if self.0.is_empty() {
            return Ok(false);
        }
        let row = sakka_db::media::find(&state.pool, filename).await?;
        Ok(self.contains(&storage_name(state, filename, row.as_ref()).await?))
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
        let backend_name = if recovery {
            storage_name(state, name, row.as_ref()).await?
        } else {
            row.map_or_else(|| source_backend.clone(), |row| row.backend)
        };
        let backend = state
            .backend(&backend_name)
            .ok_or_else(|| ApiError::internal(format!("Backend '{backend_name}' not found")))?;
        sakka_media::local_identity::validate(backend.as_ref(), name)
            .await
            .map_err(|error| {
                tracing::warn!(
                    filename = %name,
                    backend = %backend_name,
                    error = %format!("{error:#}"),
                    "The media name could not be checked"
                );
                ApiError::bad_request("invalid local media filename")
            })?;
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
