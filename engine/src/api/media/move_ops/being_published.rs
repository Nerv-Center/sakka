//! Keeps a file under its name while a post that names it is being published.
//! The version being published cannot be rewritten, so its page would show a
//! broken image. The refusal does not say which post it is. The caller holds the
//! names in `state.media_renames` before it looks here, so no publication of
//! such a post can be queued between this check and the end of the rename.

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::media::operations::{is_refusal, require_claim_policy};
use crate::api::posts::managed::record_write_error;
use crate::builder::RebuildOnChange;
use crate::serve::AppState;
use sakka_db::post_documents::names_being_published;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The policy that the claim on `name` applies, checked before the name is held:
/// a held name keeps every post that names the file from being published.
pub(super) async fn require_policy(
    state: &AppState,
    user: &AuthUser,
    name: &str,
) -> Result<(), ApiError> {
    let row = sakka_db::media::find(&state.pool, name).await?;
    require_claim_policy(state, user, name, row.as_ref()).await
}

/// [`require_policy`] for each file whose name `request` changes: the names that
/// pass, and the error of each whose check failed. The caller must not move the
/// latter, whose names are not held. A refusal of one name is the error for all.
pub(super) async fn split_by_policy(
    state: &AppState,
    user: &AuthUser,
    request: &super::BulkMoveRequest,
) -> Result<(Vec<String>, HashMap<String, ApiError>), ApiError> {
    let mut allowed = Vec::new();
    let mut unchecked = HashMap::new();
    for name in &request.filenames {
        if super::name_in_space(name, &request.target_space) == *name {
            continue;
        }
        match require_policy(state, user, name).await {
            Ok(()) => allowed.push(name.clone()),
            Err(error) if is_refusal(&error) => return Err(error),
            Err(error) => {
                unchecked.insert(name.clone(), error);
            }
        }
    }
    // A name listed twice can pass once and fail once.
    allowed.retain(|name| !unchecked.contains_key(name));
    Ok((allowed, unchecked))
}

/// Whether the caller may write to the space of `to` and no post that is being
/// published names `from`. A refusal for such a post requests a build, because
/// the build that was to publish it may never have run.
pub(super) async fn require_movable(
    state: &Arc<AppState>,
    user: &AuthUser,
    from: &str,
    to: &str,
) -> Result<(), ApiError> {
    super::require_destination_write(state, user, to).await?;
    let mut rebuild = RebuildOnChange::new(&state.build_queue);
    let kept = find(state, user, &[from.to_owned()]).await?;
    check(&kept, from, &mut rebuild)
}

/// Those of `names` that a post that is being published names.
pub(super) async fn find(
    state: &AppState,
    user: &AuthUser,
    names: &[String],
) -> Result<HashSet<String>, ApiError> {
    let mut conn = state.pool.acquire().await?;
    names_being_published(&mut conn, user.id, names)
        .await
        .map_err(record_write_error)
}

/// Refuse the move of `from` when it is one of `kept`, and have `rebuild`
/// request the build that ends the publication.
pub(super) fn check(
    kept: &HashSet<String>,
    from: &str,
    rebuild: &mut RebuildOnChange,
) -> Result<(), ApiError> {
    if !kept.contains(from) {
        return Ok(());
    }
    rebuild.changed();
    Err(ApiError::conflict(
        "A post that uses this file is being published. Try again in a moment.",
    ))
}
