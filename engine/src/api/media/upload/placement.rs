//! Chooses the storage and name of each file in one upload request.
//! The storage chosen for the first file stays the choice for the whole
//! request, but nothing is held between two files. A storage that has gone by
//! then is refused.

use std::collections::HashMap;

use sakka_content::config::SiteConfig;

use super::refuse_explicit_backend;
use crate::api::media::destination::UploadSelection;
use crate::api::media::derive_is_private_from_space;
use crate::api::{ApiError, auth::AuthUser, require_space_write};
use crate::mutation_store::ReadGate;
use crate::serve::AppState;

/// Where one file goes, true for as long as `gate` is held.
pub(super) struct Placement {
    pub(super) scoped_name: String,
    pub(super) is_private: bool,
    pub(super) backend: String,
    pub(super) config: SiteConfig,
    pub(super) gate: ReadGate,
}

#[derive(Default)]
pub(super) struct Destinations {
    pub(super) space: Option<String>,
    pub(super) backend: Option<String>,
    pub(super) expected_default: Option<String>,
    /// Keyed by the file's privacy: one request can name several spaces.
    implicit: HashMap<bool, String>,
}

impl Destinations {
    pub(super) async fn place(
        &mut self,
        state: &AppState,
        user: &AuthUser,
        file_name: &str,
    ) -> Result<Placement, ApiError> {
        // Per-space write gate: a scoped upload requires an actual write role in
        // that space. The handler's editorial-grant check is only the
        // site-wide minimum; without this, a writer in another space could inject
        // media into a space they cannot write to by setting the `space` field
        // (every other content-write path — posts::create etc. — checks this).
        // Unscoped (root) uploads touch no particular space and cannot
        // overwrite files.
        let scoped_name = match &self.space {
            Some(space) => {
                require_space_write(&state.pool, user, space).await?;
                format!("{space}/{file_name}")
            }
            None => file_name.to_owned(),
        };

        // Default the file's privacy from the home space's visibility:
        // scoped uploads to a private space → private; otherwise → public.
        let is_private = derive_is_private_from_space(&state.pool, &scoped_name)
            .await
            .map_err(|error| {
                ApiError::internal_fault(format!("space lookup for an upload failed: {error}"))
            })?;

        let gate = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
        let config = crate::site_config::load(gate.project()).await?;
        let selection = UploadSelection::resolve(state, &config.media);
        if let Some(expected) = self.expected_default.take() {
            let needs_local =
                self.backend.is_none() && is_private && selection.lacks_private_storage();
            if !needs_local && selection.implicit(is_private).ok() != Some(expected.as_str()) {
                return Err(ApiError::conflict(
                    "The upload default changed. Refresh the upload destinations and select the files again.",
                ));
            }
        }
        let chosen = self
            .backend
            .as_ref()
            .or_else(|| self.implicit.get(&is_private));
        let backend = if let Some(name) = chosen {
            if !selection.available.contains(name) {
                return Err(refuse_explicit_backend(state, &config.media, name));
            }
            name.clone()
        } else {
            let name = selection.implicit(is_private)?.to_owned();
            self.implicit.insert(is_private, name.clone());
            name
        };
        Ok(Placement {
            scoped_name,
            is_private,
            backend,
            config,
            gate,
        })
    }
}
