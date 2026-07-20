use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::builder::ThemeExclusion;
use sakka_content::compiler::typst_compiler::{
    compile_typst, load_lib_files, default_spoiler_labels_json,
};
use sakka_content::config::SiteConfig;
use crate::serve::AppState;

use super::{require_any_space_writer, ApiError};

/// Maximum time allowed for a single Typst compilation (preview).
const COMPILE_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum size of compiled HTML output (10 MB).
const MAX_OUTPUT_SIZE: usize = 10 * 1024 * 1024;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TriggerBuildResponse {
    pub status: String,
    pub theme_exclusions: Vec<ThemeExclusion>,
}

pub async fn trigger_build(
    State(state): State<Arc<AppState>>,
) -> Result<Json<TriggerBuildResponse>, ApiError> {
    let report = state.build_queue.build().await?;
    // Surface theme exclusions in the response itself: a build that silently
    // reassigned a space or the homepage to the default theme (a broken
    // theme, or a dangling theme_assignments row) must not read as a plain
    // "ok" to a caller that isn't tailing server logs.
    Ok(Json(TriggerBuildResponse {
        status: "ok".to_string(),
        theme_exclusions: report.theme_exclusions,
    }))
}

#[derive(Deserialize)]
pub struct PreviewRequest {
    body: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PreviewResult {
    pub html: String,
}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<PreviewRequest>,
) -> Result<Json<PreviewResult>, ApiError> {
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
            Ok(Json(PreviewResult { html }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    fn write_minimal_project(tmp: &std::path::Path) {
        std::fs::write(
            tmp.join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        crate::commands::restore_default_theme(tmp).unwrap();
    }

    /// A build whose only theme trouble is a dangling `theme_assignments` row
    /// still returns `"status": "ok"` (the build genuinely did succeed) —
    /// but the response's `theme_exclusions` must name what silently fell
    /// back to the default theme. Without this, an admin who isn't tailing
    /// server logs has no way to learn a space (or the homepage) just lost
    /// its assigned theme on this exact request.
    #[tokio::test]
    async fn trigger_build_surfaces_theme_exclusions_in_the_response() {
        let tmp = TempDir::new().unwrap();
        write_minimal_project(tmp.path());

        let space_dir = tmp.path().join("content").join("kernel").join("notes");
        std::fs::create_dir_all(&space_dir).unwrap();
        std::fs::write(
            space_dir.join("hello.typ"),
            "---\ntitle = \"Hello\"\ndate = \"2026-01-01\"\n---\n= Hello",
        )
        .unwrap();

        let state = make_state(tmp.path()).await;
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "kernel".into(), name: "Kernel".into(), description: None,
            theme: None, space_type: "blog".into(),
            layout: None, sections_json: None, cover: None,
            cover_remix_id: None,
            visibility: "public".into(), default_visibility: None,
            default_license: None, sort_order: 0, backend_name: None, git_remote: None,
            cover_video: None, card_label: None, accent_color: None,
            card_source: None, card_animation: None,
        }).await.unwrap();
        // Dangling: "ghost" has no directory under themes/ at all.
        sakka_db::theme_assignments::set(&state.pool, "space.kernel", "ghost").await.unwrap();

        let Json(body) = trigger_build(State(state))
            .await
            .expect("a dangling assignment must not fail the build");

        assert_eq!(body.status, "ok");
        assert_eq!(body.theme_exclusions.len(), 1, "the dangling assignment must surface: {body:?}");
        assert_eq!(body.theme_exclusions[0].theme, "ghost");
        assert!(
            body.theme_exclusions[0].reason.contains("space.kernel"),
            "the reason must name the affected scope: {body:?}"
        );
    }

    /// The common case: nothing excluded, `theme_exclusions` is present but
    /// empty — callers can always index it without an extra presence check.
    #[tokio::test]
    async fn trigger_build_reports_empty_exclusions_for_a_healthy_build() {
        let tmp = TempDir::new().unwrap();
        write_minimal_project(tmp.path());
        let state = make_state(tmp.path()).await;

        let Json(body) = trigger_build(State(state)).await.expect("a healthy project must build");

        assert_eq!(body.status, "ok");
        assert_eq!(body.theme_exclusions.len(), 0);
    }
}
