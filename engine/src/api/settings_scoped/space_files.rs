//! What a save that makes a space public or unlisted does with the private
//! files of the space. They stay private unless the save asks for more.

use crate::api::{ApiError, AppState, auth::AuthUser};
use sakka_db::spaces::{SpaceRow, authorized_write::SpaceWrite};

/// The query of a save of a space.
#[derive(Debug, Default, serde::Deserialize)]
pub struct SpaceSaveQuery {
    /// Make the private files of the space public too.
    #[serde(default)]
    make_files_public: bool,
}

/// The number of private files of `space` for an account that may switch them.
/// The media list hides them from a site administrator without a role there,
/// so that account gets no number.
pub(super) async fn count_private(
    state: &AppState,
    account: &AuthUser,
    space: &str,
) -> Result<Option<i64>, ApiError> {
    if !sakka_db::permissions::has_write_role_in_space(&state.pool, account.id, space).await? {
        return Ok(None);
    }
    let files = sakka_db::media::count_private_in_space(&state.pool, space).await?;
    Ok(Some(files))
}

/// Have `writer` do what `query` asks for with the files of the space, which
/// it is about to save as `row`.
pub(in crate::api) fn apply(
    query: &SpaceSaveQuery,
    writer: &mut SpaceWrite,
    row: &SpaceRow,
) -> Result<(), ApiError> {
    if !query.make_files_public {
        return Ok(());
    }
    if !row.visibility.is_readable_without_role() {
        return Err(ApiError::bad_request(
            "The files of a private space cannot be made public.",
        ));
    }
    if !writer.make_files_public() {
        return Err(ApiError::forbidden(
            "Only an author, editor or administrator of this space can make its files public.",
        ));
    }
    Ok(())
}
