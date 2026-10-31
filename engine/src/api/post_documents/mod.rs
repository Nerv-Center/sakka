//! Private immutable blog authoring; saves never export source or publish implicitly.
use crate::{api::auth::AuthUser, serve::AppState};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use sakka_db::post_documents::{self as store, DocumentActor, PostDocumentState};
use std::sync::Arc;
mod contracts;
pub(crate) mod errors;
pub(crate) use contracts::DocumentPreview;
use contracts::*;
use errors::AuthoringError;
fn actor(user: &AuthUser) -> DocumentActor {
    DocumentActor::without_credential(user.id)
}
/// Authoring responses must not be retained in shared or browser HTTP caches.
pub(crate) struct PrivateJson<T>(pub T);
impl<T: serde::Serialize> IntoResponse for PrivateJson<T> {
    fn into_response(self) -> Response {
        let mut response = Json(self.0).into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}
pub(crate) async fn create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(body): Json<CreateRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    Ok(PrivateJson(
        store::create_document(
            &state.pool,
            &actor(&user),
            store::CreateDocumentRequest {
                space,
                request_id: body.request_id,
                draft_session_id: body.draft_session_id,
                category: body.category,
                slug: body.slug,
                document: body.document,
            },
        )
        .await?,
    ))
}
pub(crate) async fn get(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    Ok(PrivateJson(
        store::get_document(&state.pool, &actor(&user), &post).await?,
    ))
}
pub(crate) async fn save(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    Json(body): Json<SaveRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    Ok(PrivateJson(
        store::save_document_once(
            &state.pool,
            &actor(&user),
            &post,
            &body.expected_revision,
            &body.request_id,
            body.document,
        )
        .await?,
    ))
}
pub(crate) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<PrivateJson<Vec<store::PostDocumentSummary>>, AuthoringError> {
    Ok(PrivateJson(
        store::list_documents(
            &state.pool,
            &actor(&user),
            &space,
            query.after.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?,
    ))
}
pub(crate) async fn history(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    Query(query): Query<HistoryQuery>,
) -> Result<PrivateJson<Vec<store::RevisionSummary>>, AuthoringError> {
    if query.after.is_some() && query.before.is_some() {
        return Err(AuthoringError::invalid("Choose one history cursor"));
    }
    let rows = if query.after.is_some() {
        store::revision_metadata(
            &state.pool,
            &actor(&user),
            &post,
            query.after.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?
    } else {
        store::revision_metadata_newest(
            &state.pool,
            &actor(&user),
            &post,
            query.before.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?
    };
    Ok(PrivateJson(rows))
}
pub(crate) async fn revision(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, revision)): Path<(String, String)>,
) -> Result<PrivateJson<store::RevisionRecord>, AuthoringError> {
    Ok(PrivateJson(
        store::get_revision(&state.pool, &actor(&user), &post, &revision).await?,
    ))
}
pub(crate) async fn restore(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    Json(body): Json<RestoreRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    Ok(PrivateJson(
        store::restore_revision(
            &state.pool,
            &actor(&user),
            &post,
            &body.expected_revision,
            &body.revision,
        )
        .await?,
    ))
}
mod preview;
pub(crate) use preview::{preview, preview_new};
#[cfg(test)]
mod tests;

mod schedule;
pub(crate) use schedule::{cancel_schedule, schedule_post};

#[cfg(test)]
mod preview_context_tests;

mod resolve;
pub(crate) use resolve::{adopt, move_document, resolve, tombstone};
mod proposals;
pub(crate) use proposals::{accept_proposal, proposal, proposals};
mod publish;
pub(crate) use publish::publish_post;

#[cfg(test)]
mod export_tests;

pub(crate) mod preview_context;
pub(crate) use preview_context::{preview_context, revision_document};

mod export;
mod portable;
pub(crate) use export::{export_revision, restore_bundle};

mod publication_status;
pub(crate) use publication_status::publication_status;

mod legacy_download;
pub(crate) use legacy_download::download_source;
