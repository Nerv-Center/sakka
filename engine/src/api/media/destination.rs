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
    pub(crate) available: Vec<String>,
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
        Self {
            selected,
            effective,
            available,
        }
    }
}
