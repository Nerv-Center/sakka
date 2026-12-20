//! Resolve upload destinations from the committed and running configurations.

use crate::api::media_config::MediaBackendDefinitions;
use crate::serve::AppState;
use sakka_content::config::MediaConfig;

#[cfg(test)]
mod tests;

pub(crate) struct UploadSelection {
    pub(crate) selected: String,
    pub(crate) effective: Option<String>,
    pub(crate) available: Vec<String>,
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
