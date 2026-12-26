//! Schedule actions capture saved revisions; they do not build or mutate files.
use crate::{
    api::{
        auth::AuthUser,
        post_documents::{
            PrivateJson,
            errors::{AuthoringError, refuse_action},
            writer,
        },
    },
    builder::BuildQueue,
    serve::AppState,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use sakka_db::{
    post_documents::{DocumentError, PostSchedule},
    post_schedules::{self, CancelScheduleRequest, ScheduleRequest},
};
use std::sync::Arc;
fn error(queue: &Arc<BuildQueue>, e: DocumentError) -> AuthoringError {
    match e {
        DocumentError::Conflict => AuthoringError::new(
            StatusCode::CONFLICT,
            "conflict",
            "The schedule was changed in the meantime.",
        ),
        other => refuse_action(queue, other),
    }
}
pub(crate) async fn schedule_post(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<ScheduleRequest>,
) -> Result<PrivateJson<PostSchedule>, AuthoringError> {
    let detail = format!("Scheduled for {}", body.due_at);
    Ok(PrivateJson(
        post_schedules::schedule_post_audited(
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            &post,
            body,
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_UPDATE,
                detail: Some(&detail),
            }),
            sakka_content::dates::now,
        )
        .await
        .map_err(|refusal| error(&state.build_queue, refusal))?,
    ))
}
pub(crate) async fn cancel_schedule(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<CancelScheduleRequest>,
) -> Result<PrivateJson<PostSchedule>, AuthoringError> {
    Ok(PrivateJson(
        post_schedules::cancel_schedule_audited(
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            &post,
            &body.expected_schedule_version,
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_UPDATE,
                detail: Some("Schedule cancelled"),
            }),
        )
        .await
        .map_err(|refusal| error(&state.build_queue, refusal))?,
    ))
}
