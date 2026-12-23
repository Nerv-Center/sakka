//! Encodes of a video moved to another name or storage. The ones made before
//! the move belong to the old place and are not taken along.

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_db::baitai_jobs::JobAuthority;
use std::sync::Arc;

/// Queue the encode an upload of the video `filename` would get. Only
/// administrators move files, also those of others, so the job runs under
/// their authority and not as the upload of the file's owner.
pub(super) async fn queue(
    state: &Arc<AppState>,
    user: &AuthUser,
    presenting_hash: Option<&str>,
    filename: &str,
) {
    if !baitai_media::is_video_convertible(filename) {
        return;
    }
    let authority = match user.id {
        0 => JobAuthority::System,
        id => JobAuthority::Admin(id),
    };
    match sakka_db::media::find(&state.pool, filename).await {
        Ok(Some(row)) => {
            super::super::upload::queue_video_encode(state, &row, authority, presenting_hash).await;
        }
        // The file was not in the library before the move either.
        Ok(None) => {}
        Err(error) => {
            tracing::warn!(%filename, %error, "could not queue the encode of a moved video");
        }
    }
}
