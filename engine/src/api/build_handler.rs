use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::Deserialize;

use crate::api::auth::AuthUser;
use sakka_content::compiler::typst_compiler::{
    compile_typst, load_lib_files, default_spoiler_labels_json,
};
use sakka_content::config::SiteConfig;
use crate::serve::AppState;

use super::{require_admin, require_any_space_writer, ApiError};

/// Maximum time allowed for a single Typst compilation (preview).
const COMPILE_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum size of compiled HTML output (10 MB).
const MAX_OUTPUT_SIZE: usize = 10 * 1024 * 1024;

pub async fn trigger_build(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // A build recompiles the entire site — every space, every author's content
    // — so it requires project-wide authority. Admin-only.
    require_admin(&auth_user)?;
    state.build_queue.build().await?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
}

#[derive(Deserialize)]
pub struct PreviewRequest {
    body: String,
}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<PreviewRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // `compile_typst` runs in a sandbox (static source resolver — no filesystem
    // or package access), so a preview discloses no cross-space content. Anyone
    // who can author somewhere may preview their own Typst; the controls below
    // exist only to bound the 30s CPU budget (the `/auth/*` rate limits don't
    // reach this route), not to gate confidentiality.
    require_any_space_writer(&state.pool, &auth_user).await?;

    // Per-user token bucket: one author may flurry-edit but cannot monopolise
    // the shared compile budget by hammering the endpoint.
    if !state.preview_rate_limiter.check(auth_user.id) {
        return Err(ApiError::too_many_requests());
    }

    // Cap global compile concurrency. The permit is held for the whole compile;
    // when none is free we shed load (503) rather than queue more 30s tasks and
    // starve the blocking pool.
    let _permit = state
        .preview_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::service_unavailable("preview server busy, try again"))?;

    let lib_sources = load_lib_files(&state.project_dir);
    let spoiler_labels_json = {
        use sakka_db::settings as s;
        let translations = s::get(&state.pool, s::SP_REVEAL_TRANSLATIONS)
            .await.ok().flatten()
            .filter(|s| !s.is_empty() && s != "{}");
        let single_label = s::get(&state.pool, s::SP_REVEAL_LABEL)
            .await.ok().flatten()
            .filter(|s| !s.is_empty());
        match (translations, single_label) {
            (Some(json), _) => json,
            (None, Some(label)) => serde_json::json!({"en": label}).to_string(),
            _ => default_spoiler_labels_json(),
        }
    };
    let media_base = SiteConfig::load(&state.project_dir)
        .map(|c| c.media.base_url())
        .unwrap_or_else(|_| "/media".to_string());

    let result = tokio::time::timeout(COMPILE_TIMEOUT, tokio::task::spawn_blocking(move || {
        compile_typst(&payload.body, &lib_sources, &spoiler_labels_json, &media_base)
    }))
    .await;

    match result {
        Err(_) => Err(ApiError::gateway_timeout("Compilation timed out (30s limit)")),
        Ok(Err(e)) => Err(ApiError::internal(format!("Compilation task failed: {}", e))),
        Ok(Ok(Err(e))) => Err(ApiError::bad_request(format!("{}", e))),
        Ok(Ok(Ok(html))) => {
            if html.len() > MAX_OUTPUT_SIZE {
                return Err(ApiError::payload_too_large(
                    "Compiled output exceeds 10 MB limit",
                ));
            }
            Ok(Json(serde_json::json!({ "html": html })))
        }
    }
}
