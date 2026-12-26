use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::media::destination::{UploadSelection, lease::DestinationLease};
use crate::serve::AppState;
use sakka_content::config::{BackendConfig, MediaConfig, SiteConfig};
use sakka_db::audit::actions;
use sakka_db::settings::admin_write::AdminWrite;

use super::ApiError;

/// Response for a single named backend's configuration.
#[derive(Serialize, schemars::JsonSchema)]
pub struct BackendConfigResponse {
    pub name: String,
    #[serde(rename = "type")]
    pub backend_type: String,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    pub public_url: Option<String>,
    pub path_style: bool,
    pub has_access_key: bool,
    pub has_secret_key: bool,
    /// Whether the running server loaded a backend with this name at
    /// startup. False for a backend added since; a restart loads it.
    pub loaded: bool,
    /// Whether this saved definition matches a registered client.
    pub upload_available: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct MediaConfigResponse {
    /// The name of the default backend for media URLs.
    pub default_backend: String,
    /// The chosen upload backend, including when it is unavailable.
    pub selected_upload_backend: String,
    /// The usable default for uploads, or null if the selection is unavailable.
    #[schemars(schema_with = "upload_default_schema")]
    pub upload_default: Option<String>,
    /// The usable default for uploads to private spaces, or null if there is none.
    #[schemars(schema_with = "upload_default_schema")]
    pub private_upload_default: Option<String>,
    /// The default for uploads to private spaces while the upload default is an
    /// S3 storage, or null if there is none. It does not depend on the current default.
    #[schemars(schema_with = "upload_default_schema")]
    pub private_upload_default_with_s3: Option<String>,
    /// All configured backends.
    pub backends: Vec<BackendConfigResponse>,
    /// Whether S3 support is compiled in.
    pub s3_available: bool,
    /// Backends whose saved definition the running server has not loaded:
    /// added or changed ones, then removed ones. A restart clears the list.
    pub restart_required: Vec<String>,
}

// These fields are always serialized, including when their value is null.
pub(crate) fn upload_default_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    <Option<String> as schemars::JsonSchema>::json_schema(generator)
}

#[derive(Deserialize)]
pub struct SetDefaultUploadBackendRequest {
    pub name: String,
}

/// Payload to add or update a named backend.
#[derive(Deserialize)]
pub struct UpsertBackendConfig {
    pub name: String,
    #[serde(rename = "type")]
    pub backend_type: String,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    pub access_key: Option<String>,
    pub secret_key: Option<String>,
    pub public_url: Option<String>,
    pub path_style: Option<bool>,
}

#[derive(Deserialize)]
pub struct DeleteBackendRequest {
    pub name: String,
}

/// Every media backend definition, keyed by backend name. `AppState` keeps
/// the definitions the process loaded at startup; a saved definition that
/// differs is not in use until the next restart.
#[derive(Debug)]
pub struct MediaBackendDefinitions(HashMap<String, BackendConfig>);

impl MediaBackendDefinitions {
    /// Reads the definitions from a loaded `[media]` table, the legacy
    /// single-backend fields included.
    pub fn read(media: &MediaConfig) -> Self {
        Self(media.resolved_backends())
    }

    /// Whether a definition named `name` exists.
    pub fn contains(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// Whether both configurations contain exactly the same named definition.
    pub(crate) fn matches(&self, loaded: &Self, name: &str) -> bool {
        self.0
            .get(name)
            .is_some_and(|definition| loaded.0.get(name) == Some(definition))
    }

    /// The backend names whose definition differs from `loaded`: names
    /// `loaded` lacks or defines differently, sorted, then names only
    /// `loaded` has, sorted.
    pub fn differing_from(&self, loaded: &Self) -> Vec<String> {
        let mut changed: Vec<String> = self
            .0
            .iter()
            .filter(|(name, definition)| loaded.0.get(*name) != Some(*definition))
            .map(|(name, _)| name.clone())
            .collect();
        changed.sort();
        let mut removed: Vec<String> = loaded
            .0
            .keys()
            .filter(|name| !self.0.contains_key(*name))
            .cloned()
            .collect();
        removed.sort();
        changed.extend(removed);
        changed
    }
}

fn build_response(config: &SiteConfig, state: &AppState) -> MediaConfigResponse {
    let loaded = &state.startup_media_backends;
    let selection = UploadSelection::resolve(state, &config.media);
    let resolved = config.media.resolved_backends();
    let default_backend = config.media.default_backend_name().to_string();
    let mut backends: Vec<BackendConfigResponse> = resolved
        .iter()
        .map(|(name, bc)| BackendConfigResponse {
            name: name.clone(),
            backend_type: bc.backend_type.clone(),
            endpoint: bc.endpoint.clone(),
            bucket: bc.bucket.clone(),
            region: bc.region.clone(),
            public_url: bc.public_url.clone(),
            path_style: bc.path_style,
            has_access_key: bc.access_key.is_some(),
            has_secret_key: bc.secret_key.is_some(),
            loaded: loaded.contains(name),
            upload_available: selection.available.binary_search(name).is_ok(),
        })
        .collect();
    backends.sort_by(|a, b| a.name.cmp(&b.name));

    MediaConfigResponse {
        default_backend,
        selected_upload_backend: selection.selected,
        upload_default: selection.effective,
        private_upload_default: selection.private_effective,
        private_upload_default_with_s3: selection.private_with_s3,
        backends,
        s3_available: cfg!(feature = "s3"),
        restart_required: MediaBackendDefinitions::read(&config.media).differing_from(loaded),
    }
}

pub async fn get_config(
    State(state): State<Arc<AppState>>,
) -> Result<Json<MediaConfigResponse>, ApiError> {
    let config = crate::site_config::load(&state.project_dir).await?;
    Ok(Json(build_response(&config, &state)))
}

fn validate_removal(media: &MediaConfig, name: &str) -> Result<(), ApiError> {
    if media.backends.len() <= 1 {
        return Err(ApiError::bad_request(
            "Cannot delete the last backend. At least one backend must remain.".to_string(),
        ));
    }

    if !media.backends.contains_key(name) {
        return Err(ApiError::bad_request(format!(
            "Backend '{}' does not exist.",
            name
        )));
    }

    Ok(())
}

/// Record a storage change by name only: a definition can hold keys.
async fn audit_storage(writer: &mut AdminWrite, action: &str, name: &str) -> Result<(), ApiError> {
    writer
        .audit(action, Some("settings"), Some(name), None)
        .await?;
    Ok(())
}

/// `PATCH /api/media/config` — choose the default for new uploads.
pub async fn set_default_upload_backend(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<SetDefaultUploadBackendRequest>,
) -> Result<Json<MediaConfigResponse>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut writer =
            crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
                .await?;
        let mut config = crate::site_config::load(&state.project_dir).await?;
        let already_saved = config.media.default_upload_backend.as_ref() == Some(&payload.name);
        config.media.default_upload_backend = Some(payload.name);
        let response = build_response(&config, &state);
        if response.upload_default.is_none() {
            return Err(ApiError::conflict(format!(
                "Media backend '{}' is unavailable for uploads. Choose an available backend.",
                response.selected_upload_backend,
            )));
        }
        if already_saved {
            writer.commit().await?;
            return Ok(Json(response));
        }

        audit_storage(
            &mut writer,
            actions::STORAGE_DEFAULT,
            &response.selected_upload_backend,
        )
        .await?;
        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        crate::site_config::save_journaled(&config, &state.project_dir, &operation).await?;
        operation.finish(writer.commit().await).await?;
        Ok(Json(response))
    })
    .await
}

/// `PUT /api/media/config` — add or update a named backend.
pub async fn update_config(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<UpsertBackendConfig>,
) -> Result<Json<MediaConfigResponse>, ApiError> {
    if payload.backend_type != "local" && payload.backend_type != "s3" {
        return Err(ApiError::bad_request(format!(
            "Invalid backend type: '{}'. Use 'local' or 's3'.",
            payload.backend_type
        )));
    }

    // Validate the name — alphanumeric + hyphens + underscores
    if payload.name.is_empty()
        || !payload
            .name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::bad_request(format!(
            "Invalid backend name: '{}'. Use alphanumeric, hyphens, and underscores.",
            payload.name
        )));
    }

    // A transfer can hold the project read gate for an entire copy. Report
    // contention before queueing, then recheck under the mutation gate.
    drop(DestinationLease::exclusive_if_present(&state.project_dir, &payload.name).await?);
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let _lease =
            DestinationLease::exclusive_if_present(&state.project_dir, &payload.name).await?;
        let mut writer =
            crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
                .await?;
        let mut config = crate::site_config::load(&state.project_dir).await?;

        // Migrate from flat config to backends map if needed
        ensure_backends_map(&mut config);

        // Merge into existing backend or create new one
        let name = payload.name.clone();
        let bc = config
            .media
            .backends
            .entry(payload.name)
            .or_insert_with(|| BackendConfig {
                backend_type: payload.backend_type.clone(),
                endpoint: None,
                bucket: None,
                region: None,
                access_key: None,
                secret_key: None,
                public_url: None,
                path_style: false,
            });

        bc.backend_type = payload.backend_type;
        if let Some(v) = payload.endpoint {
            bc.endpoint = if v.is_empty() { None } else { Some(v) };
        }
        if let Some(v) = payload.bucket {
            bc.bucket = if v.is_empty() { None } else { Some(v) };
        }
        if let Some(v) = payload.region {
            bc.region = if v.is_empty() { None } else { Some(v) };
        }
        if let Some(v) = payload.access_key {
            bc.access_key = if v.is_empty() { None } else { Some(v) };
        }
        if let Some(v) = payload.secret_key {
            bc.secret_key = if v.is_empty() { None } else { Some(v) };
        }
        if let Some(v) = payload.public_url {
            bc.public_url = if v.is_empty() { None } else { Some(v) };
        }
        if let Some(v) = payload.path_style {
            bc.path_style = v;
        }

        if bc.backend_type == "s3" {
            let missing = [
                (bc.endpoint.is_none(), "an endpoint"),
                (bc.bucket.is_none(), "a bucket"),
                (bc.access_key.is_none(), "an access key"),
                (bc.secret_key.is_none(), "a secret key"),
                (bc.public_url.is_none(), "a public URL"),
            ]
            .into_iter()
            .find_map(|(absent, field)| absent.then_some(field));
            if let Some(field) = missing {
                return Err(ApiError::bad_request(format!(
                    "S3 backend '{name}' needs {field}."
                )));
            }
        }

        audit_storage(&mut writer, actions::STORAGE_SAVE, &name).await?;
        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        crate::site_config::save_journaled(&config, &state.project_dir, &operation).await?;
        operation.finish(writer.commit().await).await?;
        Ok(Json(build_response(&config, &state)))
    })
    .await
}

/// `DELETE /api/media/config` — remove a named backend.
pub async fn delete_backend(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<DeleteBackendRequest>,
) -> Result<Json<MediaConfigResponse>, ApiError> {
    // Probe for transfers even on servers that have no matching client.
    // A concurrent settings write may still roll back, so only reject an
    // invalid name or a last backend after acquiring the mutation gate.
    if let Ok(mut saved) = crate::site_config::load(&state.project_dir).await {
        ensure_backends_map(&mut saved);
        if validate_removal(&saved.media, &payload.name).is_ok() {
            drop(DestinationLease::exclusive_if_present(&state.project_dir, &payload.name).await?);
        }
    }
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut config = crate::site_config::load(&state.project_dir).await?;

        ensure_backends_map(&mut config);

        validate_removal(&config.media, &payload.name)?;

        let _lease =
            DestinationLease::exclusive_if_present(&state.project_dir, &payload.name).await?;
        let mut writer =
            crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
                .await?;
        let selection = UploadSelection::resolve(&state, &config.media);
        if selection.selected == payload.name || selection.effective.is_none() {
            return Err(ApiError::conflict(
                "Choose another default for uploads before removing storage.",
            ));
        }
        if writer.backend_has_media(&payload.name).await? {
            return Err(ApiError::conflict(
                "Move or delete the files on this storage first.",
            ));
        }
        if writer.backend_has_spaces(&payload.name).await? {
            return Err(ApiError::conflict(
                "Change the storage assigned to each space that uses it first.",
            ));
        }
        config.media.backends.remove(&payload.name);
        audit_storage(&mut writer, actions::STORAGE_REMOVE, &payload.name).await?;
        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        crate::site_config::save_journaled(&config, &state.project_dir, &operation).await?;
        operation.finish(writer.commit().await).await?;
        Ok(Json(build_response(&config, &state)))
    })
    .await
}

/// If the config is using legacy flat fields (no `backends` map),
/// migrate to a named backends map so the API can work uniformly.
fn ensure_backends_map(config: &mut SiteConfig) {
    if config.media.backends.is_empty() {
        let resolved = config.media.resolved_backends();
        config.media.backends = resolved;
    }
}

#[cfg(test)]
mod default_tests;
#[cfg(test)]
mod inflight_tests;

#[cfg(test)]
mod field_tests;
#[cfg(test)]
mod loaded_tests;
#[cfg(test)]
pub(crate) mod removal_tests;
#[cfg(test)]
mod restart_tests;
#[cfg(test)]
mod test_server;

#[cfg(test)]
mod tests {
    use super::*;

    /// The handler loads sakka.toml without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn media_config_loads_off_the_runtime_thread() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
        let response = crate::test_fifo::assert_reads_off_runtime(
            &tmp.path().join("sakka.toml"),
            b"title = \"Held\"\nbase_url = \"https://example.com\"\n",
            get_config(State(state)),
        )
        .await;
        assert!(response.is_ok());
    }

    /// Security regression: the API response must expose has_access_key /
    /// has_secret_key booleans, NEVER the raw credentials.
    #[test]
    fn backend_response_hides_raw_credentials() {
        let resp = BackendConfigResponse {
            name: "s3-prod".into(),
            backend_type: "s3".into(),
            endpoint: Some("https://s3.example.com".into()),
            bucket: Some("my-bucket".into()),
            region: Some("us-east-1".into()),
            public_url: None,
            path_style: false,
            has_access_key: true,
            has_secret_key: true,
            loaded: true,
            upload_available: true,
        };
        let json = serde_json::to_value(&resp).unwrap();
        assert!(json.get("has_access_key").is_some());
        assert!(json.get("has_secret_key").is_some());
        assert!(
            json.get("access_key").is_none(),
            "must NOT expose raw access_key"
        );
        assert!(
            json.get("secret_key").is_none(),
            "must NOT expose raw secret_key"
        );
    }
}
