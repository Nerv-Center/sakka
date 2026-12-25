//! Resolve media writers against the committed and running configurations.

use crate::api::ApiError;
use crate::api::media_config::MediaBackendDefinitions;
use crate::mutation_store::ReadGate;
use crate::serve::AppState;
use sakka_content::config::MediaConfig;

pub(crate) mod lease;

#[cfg(test)]
mod tests;

pub(crate) struct UploadSelection {
    pub(crate) selected: String,
    pub(crate) effective: Option<String>,
    /// Where an upload that names no storage keeps a private file. An S3
    /// default gives way to local storage.
    pub(crate) private_effective: Option<String>,
    /// Where such a file goes, or would go, while the default is S3.
    pub(crate) private_with_s3: Option<String>,
    pub(crate) available: Vec<String>,
    selected_is_s3: bool,
}

/// The names of the saved storages that keep their files on this server.
pub(crate) async fn local_storages(project_dir: &std::path::Path) -> Result<Vec<String>, ApiError> {
    let config = crate::site_config::load(project_dir).await?;
    Ok(storages_of_type(&config.media, "local"))
}

/// The names of the storages of `media` that have the type `backend_type`.
pub(crate) fn storages_of_type(media: &MediaConfig, backend_type: &str) -> Vec<String> {
    media
        .resolved_backends()
        .into_iter()
        .filter(|(_, definition)| definition.backend_type == backend_type)
        .map(|(name, _)| name)
        .collect()
}

/// Admit a writer whose existing file or job already names the backend.
pub(crate) async fn lease_named(
    state: &AppState,
    gate: &ReadGate,
    name: &str,
) -> Result<lease::DestinationLease, ApiError> {
    let config = crate::site_config::load(gate.project()).await?;
    let saved = MediaBackendDefinitions::read(&config.media);
    require_available(state, &saved, name)?;
    lease::DestinationLease::shared(gate.project(), name).await
}

pub(super) fn require_available(
    state: &AppState,
    saved: &MediaBackendDefinitions,
    name: &str,
) -> Result<(), ApiError> {
    if state.backend(name).is_some() && saved.matches(&state.startup_media_backends, name) {
        Ok(())
    } else {
        Err(ApiError::conflict(format!(
            "Media backend '{name}' is unavailable. Restore its saved definition, select another backend, or restart after saving changes."
        )))
    }
}

#[cfg(test)]
pub(crate) fn record_test_local_backend(state: &mut AppState, name: &str) {
    let path = state.project_dir.join("sakka.toml");
    let mut site = match std::fs::read_to_string(&path) {
        Ok(site) => site,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            "title = 'Storage test'\nbase_url = 'http://localhost'\n".into()
        }
        Err(error) => panic!("read test site settings: {error}"),
    };
    site.push_str(&format!(
        "\n[media.backends.local]\ntype = 'local'\n[media.backends.{name}]\ntype = 'local'\n"
    ));
    std::fs::write(&path, &site).unwrap();
    state.startup_media_backends = test_local_backend_definitions(name);
}

#[cfg(test)]
pub(crate) fn test_local_backend_definitions(name: &str) -> MediaBackendDefinitions {
    let mut media = MediaConfig::default();
    media.backends = media.resolved_backends();
    media
        .backends
        .insert(name.into(), media.backends["local"].clone());
    MediaBackendDefinitions::read(&media)
}

impl UploadSelection {
    pub(crate) fn resolve(state: &AppState, config: &MediaConfig) -> Self {
        let saved = MediaBackendDefinitions::read(config);
        let mut available: Vec<_> = state
            .media_backends
            .keys()
            .filter(|name| saved.matches(&state.startup_media_backends, name))
            .cloned()
            .collect();
        available.sort();

        let selected = config
            .default_upload_backend
            .as_ref()
            .unwrap_or(&state.default_backend)
            .clone();
        let effective = available.contains(&selected).then(|| selected.clone());
        let definitions = config.resolved_backends();
        let has_type = |name: &str, backend_type: &str| {
            definitions
                .get(name)
                .is_some_and(|definition| definition.backend_type == backend_type)
        };
        let selected_is_s3 = has_type(&selected, "s3");
        let is_local = |name: &&String| has_type(name, "local");
        let private_with_s3 = available
            .iter()
            .filter(is_local)
            .find(|name| *name == "local")
            .or_else(|| available.iter().find(is_local))
            .cloned();
        let private_effective = if selected_is_s3 {
            private_with_s3.clone()
        } else {
            effective.clone()
        };
        Self {
            selected,
            effective,
            private_effective,
            private_with_s3,
            available,
            selected_is_s3,
        }
    }

    /// The default is S3 and no local storage can take private files.
    pub(crate) fn lacks_private_storage(&self) -> bool {
        self.selected_is_s3 && self.private_effective.is_none()
    }

    /// The storage of a file whose upload names none.
    pub(crate) fn implicit(&self, is_private: bool) -> Result<&str, ApiError> {
        let name = if is_private {
            &self.private_effective
        } else {
            &self.effective
        };
        name.as_deref().ok_or_else(|| {
            tracing::debug!(backend = %self.selected, is_private, "Upload default is unavailable");
            if is_private && self.lacks_private_storage() {
                ApiError::conflict(
                    "Private spaces need local storage. Add a local storage in the media settings and restart the server, or select a storage for this upload.",
                )
            } else {
                ApiError::conflict("The upload default is unavailable. Select another backend.")
            }
        })
    }
}
