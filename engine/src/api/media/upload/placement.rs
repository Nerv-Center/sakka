//! Chooses the storage and name of each file in one upload request.
//! A file goes to the storage the request names, else to the one chosen for its
//! space, else to the instance's upload storage. The storage chosen for the
//! first file of a space stays the choice for the whole request, but nothing is
//! held between two files. A storage that is not available is refused, never
//! replaced by another. A private file is also refused when its space's choice
//! changed since the request first read it.

use std::collections::HashMap;

use sakka_content::config::SiteConfig;

use super::refuse_explicit_backend;
use crate::api::media::destination::UploadSelection;
use crate::api::media::home_space;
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
    /// What a file that names no storage takes, by its space and privacy: one
    /// request can name several spaces.
    chosen: HashMap<(Option<String>, bool), String>,
    /// The choice on each space's page, as the request first read it.
    space_choice: HashMap<Option<String>, Option<String>>,
    /// The instance's upload storage by privacy, shared by the spaces that
    /// have none of their own.
    instance: HashMap<bool, String>,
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

        // The home space gives the file its privacy and can name its storage.
        let home = home_space(&state.pool, &scoped_name)
            .await
            .map_err(|error| {
                ApiError::internal_fault(format!("space lookup for an upload failed: {error}"))
            })?;
        let is_private = home.is_private;

        let gate = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
        let config = crate::site_config::load(gate.project()).await?;
        let selection = UploadSelection::resolve(state, &config.media);
        if let Some(expected) = self.expected_default.take() {
            let shown = match &home.storage {
                Some(own) => Some(own.as_str()),
                None => selection.implicit(is_private).ok(),
            };
            let needs_local = self.backend.is_none()
                && home.storage.is_none()
                && is_private
                && selection.lacks_private_storage();
            if !needs_local && shown != Some(expected.as_str()) {
                return Err(ApiError::conflict(
                    "The upload default changed. Refresh the upload destinations and select the files again.",
                ));
            }
        }
        let own = self
            .space_choice
            .entry(self.space.clone())
            .or_insert_with(|| home.storage.clone());
        if self.backend.is_none() && is_private && *own != home.storage {
            return Err(ApiError::conflict(
                "The storage of this space was changed. Upload the file again.",
            ));
        }
        let from_space = own.is_some();
        let key = (self.space.clone(), is_private);
        let backend = match self.backend.as_ref().or_else(|| self.chosen.get(&key)) {
            Some(name) => name.clone(),
            None => {
                let name = match home.storage {
                    Some(own) => own,
                    None => match self.instance.get(&is_private) {
                        Some(name) => name.clone(),
                        None => {
                            let name = selection.implicit(is_private)?.to_owned();
                            self.instance.insert(is_private, name.clone());
                            name
                        }
                    },
                };
                self.chosen.insert(key, name.clone());
                name
            }
        };
        if !selection.available.contains(&backend) {
            return Err(match &self.backend {
                Some(name) => refuse_explicit_backend(state, &config.media, name),
                // Only an instance administrator may see the storages.
                None if from_space && user.role == "admin" => ApiError::conflict(format!(
                    "The storage '{backend}' of this space is not available. Choose another one on the space's page."
                )),
                None if from_space => ApiError::conflict(
                    "The storage of this space is not available. Contact an administrator.",
                ),
                None if user.role == "admin" => ApiError::conflict(format!(
                    "Upload backend '{backend}' is unavailable. Select another backend."
                )),
                None => {
                    ApiError::conflict("The upload default is unavailable. Select another backend.")
                }
            });
        }
        Ok(Placement {
            scoped_name,
            is_private,
            backend,
            config,
            gate,
        })
    }
}
