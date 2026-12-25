//! Explicit publication selects a saved revision and only wakes the durable builder.
use crate::{
    api::{
        auth::AuthUser,
        post_documents::{
            PrivateJson,
            errors::{AuthoringError, refuse_action},
            reader, writer,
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
use sakka_db::post_documents as store;
use std::sync::Arc;
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PublishPostRequest {
    pub expected_revision: String,
    pub request_id: String,
    pub expected_live_version: Option<i64>,
    pub note: Option<String>,
}
pub(crate) async fn publish_post(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(request): Json<PublishPostRequest>,
) -> Result<(StatusCode, PrivateJson<PublicationOperation>), AuthoringError> {
    let credential = writer(&state, &user, &headers)?;
    let user = user.clone();
    // The worker wakeup survives an HTTP requester disconnect after admission.
    tokio::spawn(async move {
        let publishing = state.media_renames.publishing().await;
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause("publish-admission", &user.username).await;
        let operation = sakka_db::publications::posts::enqueue_post_with(
            &state.pool,
            credential.actor(),
            &post,
            &request.expected_revision,
            &request.request_id,
            sakka_db::publications::posts::PublishOptions {
                expected_live_version: request.expected_live_version,
                note: request.note.as_deref(),
                audit: Some(sakka_db::audit::PostEntry {
                    action: sakka_db::audit::actions::POST_PUBLISH,
                    detail: None,
                }),
                renaming: publishing.names(),
            },
        )
        .await
        .map_err(|error| refuse_action(&state.build_queue, error))?;
        drop(publishing);
        if matches!(operation.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
        match store::get_document(&state.pool, &reader(&user), &post).await {
            Ok(document) => {
                let location = &document.location;
                crate::api::posts::record_contributor(
                    &state,
                    &user,
                    &location.space,
                    &location.category,
                    &location.slug,
                )
                .await;
            }
            Err(error) => tracing::warn!(%error, post, "post contributor write failed"),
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
