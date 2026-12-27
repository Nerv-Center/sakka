//! Draft editing and explicit publication for section pages. Saves never build;
//! publication acknowledges durable work before the atomic build starts.

pub mod catalog;
pub(crate) mod preview;
use crate::{api::ApiError, api::auth::AuthUser, serve::AppState};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use sakka_content::page_document::{PageDocument, PageDraft, PageEditorState, PageSection};
use sakka_content::publication_operation::PublicationOperation;
use serde::Deserialize;
use std::sync::{Arc, LazyLock};

static PUBLISH_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));

pub(super) async fn publication_guard() -> tokio::sync::MutexGuard<'static, ()> {
    PUBLISH_LOCK.lock().await
}

#[derive(Deserialize)]
pub struct SaveRequest {
    pub draft: PageDraft,
    pub expected_revision: i64,
}

#[derive(Deserialize)]
pub struct PublishRequest {
    pub expected_revision: i64,
    #[serde(default)]
    pub request_id: Option<String>,
}

pub async fn get(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Json<PageEditorState>, ApiError> {
    Ok(Json(load(&state, &slug).await?))
}

async fn load(state: &AppState, slug: &str) -> Result<PageEditorState, ApiError> {
    sakka_db::page_drafts::get(&state.pool, slug)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Section page '{slug}' not found")))
}

pub async fn save(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    Json(body): Json<SaveRequest>,
) -> Result<Json<PageEditorState>, ApiError> {
    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let previous = load(&state, &slug).await?;
    if previous.revision != body.expected_revision {
        return Err(ApiError::conflict("Page changed; reload before saving"));
    }
    validate_draft(&state, &slug, &body.draft, Some(&previous.draft)).await?;
    let mut writer =
        super::begin_page_write(&state, &auth_user, &headers, super::PageChange::Draft).await?;
    let saved = writer
        .save_draft(&slug, &body.draft, body.expected_revision)
        .await?
        .ok_or_else(|| ApiError::conflict("Page changed; reload before saving"))?;
    writer.commit().await?;
    Ok(Json(saved))
}

pub async fn publish(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PublishRequest>,
) -> Result<(StatusCode, Json<PublicationOperation>), ApiError> {
    let sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    // A disconnected requester cannot leave a committed job without waking
    // its worker. This task awaits acceptance only, never site rendering.
    tokio::spawn(
        async move { accept_publication(state, auth_user, headers, slug, body, sources).await },
    )
    .await
    .map_err(|e| ApiError::internal(format!("Publication request failed: {e}")))?
}

async fn accept_publication(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    slug: String,
    body: PublishRequest,
    sources: crate::mutation_store::ReadGate,
) -> Result<(StatusCode, Json<PublicationOperation>), ApiError> {
    let _sources = sources;
    let _guard = PUBLISH_LOCK.lock().await;
    let current = load(&state, &slug).await?;
    validate_draft(&state, &slug, &current.draft, Some(&current.draft)).await?;
    let request_id = body
        .request_id
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if request_id.len() > 64
        || request_id.is_empty()
        || !request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(ApiError::bad_request("Invalid publication request ID"));
    }
    let mut writer =
        super::begin_page_write(&state, &auth_user, &headers, super::PageChange::Public).await?;
    let operation = writer
        .enqueue_publication(&slug, body.expected_revision, &request_id)
        .await
        .map_err(crate::api::space_pages::errors::mutation)?
        .ok_or_else(|| {
            ApiError::conflict(
                "Page changed or publication is already pending. Reload before publishing.",
            )
        })?;
    writer.commit().await?;
    if matches!(operation.status.as_str(), "queued" | "building") {
        state.build_queue.build_background();
    }
    Ok((StatusCode::ACCEPTED, Json(operation.response()?)))
}

pub async fn publication(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<PublicationOperation>, ApiError> {
    let operation = sakka_db::publications::get(&state.pool, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("Publication not found"))?;
    Ok(Json(operation.response()?))
}

pub(super) async fn validate_draft(
    state: &AppState,
    slug: &str,
    draft: &PageDraft,
    previous: Option<&PageDraft>,
) -> Result<(), ApiError> {
    draft.validate(slug).map_err(ApiError::bad_request)?;
    if let Some(theme) = &draft.document.theme
        && !state.project_dir.join("themes").join(theme).is_dir()
    {
        return Err(ApiError::bad_request("Theme not found"));
    }
    if let Some(space) = &draft.document.space
        && !sakka_db::spaces::exists(&state.pool, space).await?
    {
        return Err(ApiError::bad_request("Space not found"));
    }
    let config = crate::site_config::load(&state.project_dir).await?;
    if !config.security.allow_custom_js {
        let attachments = |draft: &PageDraft| -> Result<Vec<(String, String)>, ApiError> {
            let mut items = Vec::new();
            if let Some(id) = &draft.document.script {
                items.push(("page".into(), id.clone()));
            }
            for section in draft
                .document
                .all_sections()
                .map_err(|e| ApiError::bad_request(e.to_string()))?
            {
                if let Some(id) = &section.script {
                    items.push((section.id.clone(), id.clone()));
                }
            }
            Ok(items)
        };
        let existing = previous.map(attachments).transpose()?.unwrap_or_default();
        if attachments(draft)?.iter().any(|a| !existing.contains(a)) {
            return Err(ApiError::forbidden("Custom JavaScript is disabled"));
        }
    }
    Ok(())
}

pub(crate) fn initial_draft(title: &str, template: &str) -> PageDraft {
    let mut document = PageDocument::default();
    if template == "game-release" {
        let sections = serde_json::json!([
            {"id":"hero","name":"Hero","type":"hero","title":title},
            {"id":"gallery","name":"Screenshots","type":"gallery","title":"Screenshots"},
            {"id":"about","name":"About","type":"text","title":"About the game"},
            {"id":"download","name":"Download","type":"buttons","title":"Download","items":[]},
            {"id":"news","name":"News","type":"posts","title":"Latest news","count":3},
            {"id":"requirements","name":"Requirements","type":"text","title":"System requirements"}
        ]);
        document.sections = serde_json::from_value::<Vec<PageSection>>(sections)
            .expect("valid built-in page template");
    }
    PageDraft {
        title: title.to_string(),
        document,
        in_nav: false,
        nav_order: 0,
    }
}

pub use preview::preview;

#[cfg(test)]
mod inflight_tests;
#[cfg(test)]
mod tests;
