//! Draft editing and explicit publication for section pages. Saves never build;
//! publication uses the existing atomic build queue and restores failed snapshots.

pub mod catalog;
mod preview;
use crate::{api::ApiError, serve::AppState};
use axum::{
    Json,
    extract::{Path, State},
};
use sakka_content::page_document::{PageDocument, PageDraft, PageEditorState, PageSection};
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
    Path(slug): Path<String>,
    Json(body): Json<SaveRequest>,
) -> Result<Json<PageEditorState>, ApiError> {
    let previous = load(&state, &slug).await?;
    if previous.revision != body.expected_revision {
        return Err(ApiError::conflict("Page changed; reload before saving"));
    }
    validate_draft(&state, &slug, &body.draft, Some(&previous.draft)).await?;
    let saved =
        sakka_db::page_drafts::save_state(&state.pool, &slug, &body.draft, body.expected_revision)
            .await?
            .ok_or_else(|| ApiError::conflict("Page changed; reload before saving"))?;
    Ok(Json(saved))
}

pub async fn publish(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    Json(body): Json<PublishRequest>,
) -> Result<Json<PageEditorState>, ApiError> {
    // A disconnect must not release the promotion lock or skip rollback while
    // the build queue's detached worker is still running.
    tokio::spawn(async move { publish_owned(state, slug, body.expected_revision).await })
        .await
        .map_err(|e| ApiError::internal(format!("Publish task failed: {e}")))?
}

async fn publish_owned(
    state: Arc<AppState>,
    slug: String,
    expected_revision: i64,
) -> Result<Json<PageEditorState>, ApiError> {
    let _guard = PUBLISH_LOCK.lock().await;
    let current = load(&state, &slug).await?;
    if current.revision != expected_revision {
        return Err(ApiError::conflict("Page changed; reload before publishing"));
    }
    validate_draft(&state, &slug, &current.draft, Some(&current.draft)).await?;
    state
        .build_queue
        .publish_page(&slug, expected_revision)
        .await
        .map_err(|error| ApiError::internal(format!("Page build failed: {error}")))?
        .ok_or_else(|| ApiError::conflict("Page changed; reload before publishing"))?;
    Ok(Json(PageEditorState {
        slug,
        draft: current.draft,
        revision: expected_revision,
        published_revision: Some(expected_revision),
    }))
}

pub(super) async fn validate_draft(
    state: &AppState,
    slug: &str,
    draft: &PageDraft,
    previous: Option<&PageDraft>,
) -> Result<(), ApiError> {
    draft.validate(slug).map_err(ApiError::bad_request)?;
    if let Some(theme) = &draft.document.theme {
        if !state.project_dir.join("themes").join(theme).is_dir() {
            return Err(ApiError::bad_request("Theme not found"));
        }
    }
    if let Some(space) = &draft.document.space {
        if !sakka_db::spaces::exists(&state.pool, space).await? {
            return Err(ApiError::bad_request("Space not found"));
        }
    }
    let config = sakka_content::config::SiteConfig::load(&state.project_dir)?;
    if !config.security.allow_custom_js {
        let attachments = |draft: &PageDraft| -> Vec<(String, String)> {
            let mut items = Vec::new();
            if let Some(id) = &draft.document.script {
                items.push(("page".into(), id.clone()));
            }
            for section in &draft.document.sections {
                if let Some(id) = &section.script {
                    items.push((section.id.clone(), id.clone()));
                }
            }
            items
        };
        let existing = previous.map(attachments).unwrap_or_default();
        if attachments(draft).iter().any(|a| !existing.contains(a)) {
            return Err(ApiError::forbidden("Custom JavaScript is disabled"));
        }
    }
    Ok(())
}

pub(super) fn initial_draft(title: &str, template: &str) -> PageDraft {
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
mod tests;
