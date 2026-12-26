//! What a space's administrator is told before making the space private: where
//! its files are stored now and where new ones would go then. No storage is
//! named.

use crate::api::ApiError;
use crate::api::media::destination::{UploadSelection, storages_of_type};
use crate::serve::AppState;

#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct PrivateChange {
    /// A new upload to the space that names no storage goes to S3 now.
    pub leaves_s3: bool,
    /// Once the space is private such an upload would be refused, because no
    /// local storage is available.
    pub private_uploads_refused: bool,
    /// The number of files of the space that are stored on S3.
    pub s3_files: i64,
}

pub(super) async fn read(state: &AppState, slug: &str) -> Result<PrivateChange, ApiError> {
    let space = sakka_db::spaces::get(&state.pool, slug)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("space '{slug}' not found")))?;
    let config = crate::site_config::load(&state.project_dir).await?;
    let selection = UploadSelection::resolve(state, &config.media);
    let s3 = storages_of_type(&config.media, "s3");
    let chosen = space.backend_name.as_ref().filter(|name| !name.is_empty());
    let now = chosen.or(if space.visibility.is_readable_without_role() {
        Some(&selection.selected)
    } else {
        selection.private_effective.as_ref()
    });
    let leaves_s3 = now.is_some_and(|name| s3.contains(name));
    // The space keeps a local storage it has chosen; any other choice goes.
    let local = storages_of_type(&config.media, "local");
    let private_uploads_refused = match chosen.filter(|name| local.contains(name)) {
        Some(name) => !selection.available.contains(name),
        None => selection.private_effective.is_none(),
    };
    Ok(PrivateChange {
        leaves_s3,
        private_uploads_refused,
        s3_files: sakka_db::media::count_in_space_on(&state.pool, slug, &s3).await?,
    })
}
