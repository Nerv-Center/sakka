use std::sync::Arc;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use sakka_content::config::SiteConfig;
use crate::serve::AppState;

use super::{require_admin, ApiError};

#[derive(Serialize)]
pub struct MediaConfigResponse {
    pub backend: String,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    pub public_url: Option<String>,
    pub path_style: bool,
    pub has_access_key: bool,
    pub has_secret_key: bool,
    pub s3_available: bool,
}

#[derive(Deserialize)]
pub struct UpdateMediaConfig {
    pub backend: Option<String>,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    pub access_key: Option<String>,
    pub secret_key: Option<String>,
    pub public_url: Option<String>,
    pub path_style: Option<bool>,
}

pub async fn get_config(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<MediaConfigResponse>, ApiError> {
    require_admin(&auth_user)?;
    let config = SiteConfig::load(&state.project_dir)?;

    Ok(Json(MediaConfigResponse {
        backend: config.media.backend,
        endpoint: config.media.endpoint,
        bucket: config.media.bucket,
        region: config.media.region,
        public_url: config.media.public_url,
        path_style: config.media.path_style,
        has_access_key: config.media.access_key.is_some(),
        has_secret_key: config.media.secret_key.is_some(),
        s3_available: cfg!(feature = "s3"),
    }))
}

pub async fn update_config(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<UpdateMediaConfig>,
) -> Result<Json<MediaConfigResponse>, ApiError> {
    require_admin(&auth_user)?;
    let mut config = SiteConfig::load(&state.project_dir)?;

    if let Some(backend) = payload.backend {
        if backend != "local" && backend != "s3" {
            return Err(ApiError::bad_request(format!(
                "Invalid backend: '{}'. Use 'local' or 's3'.",
                backend
            )));
        }
        config.media.backend = backend;
    }
    if let Some(endpoint) = payload.endpoint {
        config.media.endpoint = if endpoint.is_empty() {
            None
        } else {
            Some(endpoint)
        };
    }
    if let Some(bucket) = payload.bucket {
        config.media.bucket = if bucket.is_empty() {
            None
        } else {
            Some(bucket)
        };
    }
    if let Some(region) = payload.region {
        config.media.region = if region.is_empty() {
            None
        } else {
            Some(region)
        };
    }
    if let Some(access_key) = payload.access_key {
        config.media.access_key = if access_key.is_empty() {
            None
        } else {
            Some(access_key)
        };
    }
    if let Some(secret_key) = payload.secret_key {
        config.media.secret_key = if secret_key.is_empty() {
            None
        } else {
            Some(secret_key)
        };
    }
    if let Some(public_url) = payload.public_url {
        config.media.public_url = if public_url.is_empty() {
            None
        } else {
            Some(public_url)
        };
    }
    if let Some(path_style) = payload.path_style {
        config.media.path_style = path_style;
    }

    config.save(&state.project_dir)?;

    Ok(Json(MediaConfigResponse {
        backend: config.media.backend,
        endpoint: config.media.endpoint,
        bucket: config.media.bucket,
        region: config.media.region,
        public_url: config.media.public_url,
        path_style: config.media.path_style,
        has_access_key: config.media.access_key.is_some(),
        has_secret_key: config.media.secret_key.is_some(),
        s3_available: cfg!(feature = "s3"),
    }))
}
