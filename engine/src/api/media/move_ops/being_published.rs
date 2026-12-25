//! Keeps a file under its name while a post that names it is being published.
//! The version being published cannot be rewritten, so its page would show a
//! broken image. The refusal does not say which post it is. The caller holds the
//! names in `state.media_renames` before it looks here, so no publication of
//! such a post can be queued between this check and the end of the rename.

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::posts::managed::record_write_error;
use crate::builder::RebuildOnChange;
use crate::serve::AppState;
use sakka_db::post_documents::names_being_published;
use std::collections::HashSet;
use std::sync::Arc;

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
