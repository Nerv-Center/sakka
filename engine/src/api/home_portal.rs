//! The instance home Portal editor. Drafts are private, a save never
//! publishes, and publication captures a saved revision. Instance
//! administrators only; attaching or enabling a script also needs custom
//! JavaScript allowed.

use crate::{
    api::{ApiError, auth::AuthUser},
    serve::AppState,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use sakka_content::{
    home_portal::{HomePortalDraft, HomePortalEditorState},
    publication_operation::PublicationOperation,
};
use serde::Deserialize;
use std::sync::Arc;
mod catalog;
mod preview;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/admin/home/portal/editor", get(get_editor).put(save))
        .route("/admin/home/portal/catalog", get(catalog::catalog))
        .route("/admin/home/portal/preview", post(preview::preview))
        .route("/admin/home/portal/publish", post(publish))
        .route("/admin/home/portal/publications/{id}", get(publication))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRequest {
    draft: HomePortalDraft,
    expected_revision: i64,
}

/// The editor state. Without a row (startup could not move the legacy
/// setting) the draft is the `home.sections` setting converted in memory, at
/// revision 0. Reading never writes.
async fn load(state: &AppState) -> Result<HomePortalEditorState, ApiError> {
    let (draft, revision, published_revision) =
        match sakka_db::home_portal::get(&state.pool).await? {
            Some(stored) => (stored.draft, stored.revision, stored.published_revision),
            None => (
                HomePortalDraft {
                    document: sakka_db::home_portal::legacy_document(&state.pool).await?,
                },
                0,
                None,
            ),
        };
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    Ok(HomePortalEditorState {
        public_url: format!("{}/", config.base_url.trim_end_matches('/')),
        draft,
        revision,
        published_revision,
        publication: sakka_db::publications::latest_home_portal(&state.pool)
            .await?
            .map(|op| op.response())
            .transpose()?,
    })
}

async fn get_editor(
    State(state): State<Arc<AppState>>,
) -> Result<Json<HomePortalEditorState>, ApiError> {
    Ok(Json(load(&state).await?))
}

async fn validate(
    state: &AppState,
    user: &AuthUser,
    draft: &HomePortalDraft,
    previous: &HomePortalDraft,
) -> Result<(), ApiError> {
    draft.validate().map_err(ApiError::bad_request)?;
    crate::api::space_portals::check_scripts(state, user, &draft.document, &previous.document).await
}

async fn save(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<SaveRequest>,
) -> Result<Json<HomePortalEditorState>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let previous = load(&state).await?;
    validate(&state, &user, &body.draft, &previous.draft).await?;
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &user, &headers, false)
            .await?;
    let saved = writer
        .save_home_portal(&body.draft, body.expected_revision)
        .await?
        .ok_or_else(|| ApiError::conflict("Home Portal changed. Reload before saving."))?;
    writer.commit().await?;
    Ok(Json(HomePortalEditorState {
        draft: saved.draft,
        revision: saved.revision,
        published_revision: saved.published_revision,
        ..previous
    }))
}

async fn publish(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<crate::api::pages_handler::editor::PublishRequest>,
) -> Result<(StatusCode, Json<PublicationOperation>), ApiError> {
    let sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    tokio::spawn(async move {
        let _sources = sources;
        let current = load(&state).await?;
        validate(&state, &user, &current.draft, &current.draft).await?;
        let id = body
            .request_id
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if id.is_empty()
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(ApiError::bad_request("Invalid publication request ID"));
        }
        let mut writer =
            crate::api::settings_scoped::begin_current_admin_write(&state, &user, &headers, false)
                .await?;
        let operation = writer
            .enqueue_home_portal_publication(body.expected_revision, &id)
            .await
            .map_err(crate::api::space_pages::errors::mutation)?
            .ok_or_else(|| {
                ApiError::conflict(
                    "Home Portal changed or publication is pending. Reload before publishing.",
                )
            })?;
        writer.commit().await?;
        if matches!(operation.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
        Ok((StatusCode::ACCEPTED, Json(operation.response()?)))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Publication acceptance failed: {e}")))?
}

async fn publication(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<PublicationOperation>, ApiError> {
    let operation = sakka_db::publications::get(&state.pool, &id)
        .await?
        .filter(|op| op.resource_kind == "home_portal" && op.resource_id == 1)
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    Ok(Json(operation.response()?))
}

#[cfg(test)]
mod tests;
