//! Explicit withdrawal queues live-text publication; discard only resets private text.
//! Both actions recheck the presented credential within their database transaction.
use crate::{
    api::{
        auth::AuthUser,
        post_documents::{
            PrivateJson,
            errors::{AuthoringError, refuse_action},
            writer,
        },
    },
    serve::AppState,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use sakka_content::publication_operation::PublicationOperation;
use sakka_db::post_documents::PostDocumentState;
use std::sync::Arc;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct UnpublishPostRequest {
    pub request_id: String,
    pub expected_live_version: i64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DiscardDraftRequest {
    pub expected_revision: String,
}

pub(crate) async fn unpublish_post(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(request): Json<UnpublishPostRequest>,
) -> Result<(StatusCode, PrivateJson<PublicationOperation>), AuthoringError> {
    let credential = writer(&state, &user, &headers)?;
    // The worker wakeup survives an HTTP requester disconnect after admission.
    tokio::spawn(async move {
        let operation = sakka_db::publications::posts::enqueue_unpublish_audited(
            &state.pool,
            credential.actor(),
            &post,
            request.expected_live_version,
            &request.request_id,
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_UPDATE,
                detail: Some("Unpublished"),
            }),
        )
        .await
        .map_err(|error| refuse_action(&state.build_queue, error))?;
        if matches!(operation.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
        let response = operation.response().map_err(|_| {
            AuthoringError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Publication status is unavailable. Try again.",
            )
        })?;
        Ok((StatusCode::ACCEPTED, PrivateJson(response)))
    })
    .await
    .map_err(|_| {
        AuthoringError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Publication request failed. Try again.",
        )
    })?
}

pub(crate) async fn discard_draft(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(request): Json<DiscardDraftRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    Ok(PrivateJson(
        sakka_db::post_documents::discard_draft_audited(
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            &post,
            &request.expected_revision,
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_UPDATE,
                detail: Some("Draft discarded"),
            }),
        )
        .await
        .map_err(|error| refuse_action(&state.build_queue, error))?,
    ))
}
