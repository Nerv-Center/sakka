use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderName, StatusCode, header};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::write_authority::WriteAuthority;
pub use crate::builder::BuildOperation as TriggerBuildResponse;
use crate::compiler_process::{
    CompileError, CompileRequest,
    sources::load_modules,
    supervisor::{CancelOnDrop, CancelSignal, CompilePermit, CompilerService},
};
use crate::serve::AppState;
use sakka_content::compiler::typst_compiler::default_spoiler_labels_json;

use super::{ApiError, require_any_space_writer};

/// Start a build while the operator's authority is held, so a build is
/// never accepted after the operator's credential or assignment is revoked.
pub async fn trigger_build(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
) -> Result<(StatusCode, Json<TriggerBuildResponse>), ApiError> {
    let write = authority.begin(&state).await?;
    let operation = state
        .build_queue
        .start_tracked()
        .ok_or_else(|| ApiError::service_unavailable("Build queue is full. Try again later."))?;
    write.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(operation)))
}

pub async fn build_status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<([(HeaderName, &'static str); 1], Json<TriggerBuildResponse>), ApiError> {
    let operation = state.build_queue.operation(&id).ok_or_else(|| {
        ApiError::not_found(
            "Build status is unavailable. The server may have restarted or the result expired.",
        )
    })?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(operation)))
}

#[derive(Deserialize)]
pub struct PreviewRequest {
    body: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PreviewResult {
    pub html: String,
    /// The address prefixes media files can have in `html`.
    pub media_bases: Vec<String>,
}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<PreviewRequest>,
) -> Result<Json<PreviewResult>, ApiError> {
    // Author authorization and rate limits precede shared compiler admission.
    // The worker receives virtual sources inside an enforced OS boundary.
    let (auth_user, sources) =
        super::mutation::read_for_request(&state, auth_user, &headers).await?;
    require_any_space_writer(&state.pool, &auth_user).await?;

    // Per-user token bucket: one author may flurry-edit but cannot monopolise
    // the shared compile budget by hammering the endpoint.
    if !state.preview_rate_limiter.check(auth_user.id) {
        return Err(ApiError::too_many_requests());
    }

    let permit = state.compiler.try_reserve().map_err(compiler_error)?;
    let spoiler_labels_json = preview_spoiler_labels(&state.pool).await;
    let project = state.project_dir.clone();
    let html = run_preview_compile(state.compiler.clone(), permit, move || {
        let modules = load_modules(&project, payload.body.len())?;
        let media_base = sakka_content::config::SiteConfig::load(&project)
            .map(|c| c.media.base_url())
            .unwrap_or_else(|_| "/media".to_string());
        drop(sources);
        Ok(CompileRequest {
            data: vec![],
            body: payload.body,
            modules,
            spoiler_labels_json,
            media_base,
        })
    })
    .await?;
    let html =
        crate::media_read::finish_rendered_html(&state.pool, &state.project_dir, html, None).await;
    let media_bases = crate::media_read::media_addresses(&state.project_dir)
        .await
        .storage_prefixes()
        .into_iter()
        .map(str::to_owned)
        .collect();
    Ok(Json(PreviewResult { html, media_bases }))
}

/// Existing reveal labels shared by both article preview routes.
pub(crate) async fn preview_spoiler_labels(pool: &sakka_db::Pool) -> String {
    use sakka_db::settings as s;
    let translations = s::get(pool, s::SP_REVEAL_TRANSLATIONS)
        .await
        .ok()
        .flatten()
        .filter(|s| !s.is_empty() && s != "{}");
    let single_label = s::get(pool, s::SP_REVEAL_LABEL)
        .await
        .ok()
        .flatten()
        .filter(|s| !s.is_empty());
    match (translations, single_label) {
        (Some(json), _) => json,
        (None, Some(label)) => serde_json::json!({"en": label}).to_string(),
        _ => default_spoiler_labels_json(),
    }
}

async fn run_preview_compile(
    service: CompilerService,
    permit: CompilePermit,
    request: impl FnOnce() -> Result<CompileRequest, CompileError> + Send + 'static,
) -> Result<String, ApiError> {
    let cancel = CancelSignal::default();
    let _cancel_on_disconnect = CancelOnDrop(cancel.clone());
    tokio::task::spawn_blocking(move || service.compile_reserved(permit, request()?, cancel))
        .await
        .map_err(|error| {
            tracing::error!(%error, "Compiler supervisor task failed");
            ApiError::internal("Compilation failed")
        })?
        .map_err(compiler_error)
}

pub(crate) fn compiler_error(error: CompileError) -> ApiError {
    match error {
        CompileError::InputLimit | CompileError::OutputLimit => ApiError::payload_too_large(error),
        CompileError::InvalidInput(_) => ApiError::bad_request("Invalid compiler input"),
        CompileError::Source(message) => ApiError::bad_request(message),
        CompileError::Busy => ApiError::service_unavailable(error),
        CompileError::Deadline => ApiError::gateway_timeout(error),
        CompileError::IsolationUnavailable(ref message) => {
            tracing::error!(%message, "Compiler isolation unavailable");
            ApiError::service_unavailable("Compiler isolation is unavailable")
        }
        CompileError::Cancelled => ApiError::service_unavailable("Compilation was cancelled"),
        CompileError::ResourceLimit => ApiError::internal(error),
        error => {
            tracing::error!(%error, "Compiler worker failed");
            ApiError::internal("Compilation failed")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn preview_timeout_reaps_before_releasing_capacity() {
        use crate::compiler_process::tests::support::{probe_path, process_exists};
        let service = CompilerService::fixture(
            probe_path(),
            vec!["--fault-worker".into(), "wait".into()],
            Duration::from_millis(500),
        );
        let result = run_preview_compile(service.clone(), service.try_reserve().unwrap(), || {
            Ok(CompileRequest {
                data: vec![],
                body: "x".repeat(4 * 1024 * 1024),
                modules: vec![],
                spoiler_labels_json: "{}".into(),
                media_base: "/media".into(),
            })
        })
        .await;
        assert_eq!(result.unwrap_err().0, StatusCode::GATEWAY_TIMEOUT);
        assert!(service.last_pid() != 0);
        assert!(
            !process_exists(service.last_pid()),
            "timed-out compiler survived"
        );
        assert!(service.try_reserve().is_ok());
    }

    #[tokio::test]
    async fn rebuild_acceptance_does_not_wait_for_the_publication_writer() {
        use axum::response::IntoResponse;
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let generation =
            crate::publication::BuildGeneration::begin(&tmp.path().join("public")).unwrap();
        let accepted = tokio::time::timeout(
            sakka_db::test_support::HANG_LIMIT,
            trigger_build(State(state.clone()), operator(&state).await),
        )
        .await;
        // Release the worker even when the assertion fails.
        drop(generation);
        let response = accepted
            .expect("acceptance must not wait for the build")
            .unwrap()
            .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn failed_build_has_a_terminal_result_and_missing_status_is_explicit() {
        use crate::builder::BuildStatus;
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        // No config: the actual worker must fail, not just the status test double.
        let (_, Json(operation)) = trigger_build(State(state.clone()), operator(&state).await)
            .await
            .unwrap();
        let completed = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
            loop {
                let (_, Json(current)) =
                    build_status(State(state.clone()), Path(operation.id.clone()))
                        .await
                        .unwrap();
                if current.status == BuildStatus::Failed {
                    break current;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(completed.result.is_none());
        assert_eq!(
            completed.error.as_deref(),
            Some("Build failed. Check the server logs.")
        );
        let fresh = make_state(tmp.path()).await;
        let error = build_status(State(fresh), Path(operation.id))
            .await
            .unwrap_err();
        assert_eq!(error.0, StatusCode::NOT_FOUND);
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    /// A current operator presenting a personal token, as `POST /build`
    /// requires.
    async fn operator(state: &AppState) -> WriteAuthority {
        let name = "build-operator";
        let id = match sakka_db::users::find_by_username(&state.pool, name)
            .await
            .unwrap()
        {
            Some(user) => user.id,
            None => {
                let id = sakka_db::users::create(
                    &state.pool,
                    name,
                    "$2b$hash",
                    sakka_db::users::Role::Admin,
                )
                .await
                .unwrap();
                sakka_db::operators::grant(&state.pool, id).await.unwrap();
                sakka_db::api_tokens::create(
                    &state.pool,
                    id,
                    name,
                    &crate::api::auth::sha256_hex(name),
                    "user",
                    None,
                )
                .await
                .unwrap();
                id
            }
        };
        WriteAuthority::for_test(
            AuthUser {
                id,
                username: name.into(),
                role: "admin".into(),
            },
            Some(crate::api::auth::sha256_hex(name)),
            crate::api::policy::AuthLevel::Operator,
            None,
        )
    }

    fn write_minimal_project(tmp: &std::path::Path) {
        std::fs::write(
            tmp.join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        crate::commands::restore_default_theme(tmp).unwrap();
    }

    async fn finish_build(state: Arc<AppState>) -> crate::builder::BuildReport {
        let (status, Json(operation)) = trigger_build(State(state.clone()), operator(&state).await)
            .await
            .unwrap();
        assert_eq!(status, StatusCode::ACCEPTED);
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
            loop {
                let (headers, Json(operation)) =
                    build_status(State(state.clone()), Path(operation.id.clone()))
                        .await
                        .unwrap();
                assert_eq!(headers[0].1, "no-store");
                match operation.status {
                    crate::builder::BuildStatus::Succeeded => return operation.result.unwrap(),
                    crate::builder::BuildStatus::Failed => {
                        panic!("build failed: {:?}", operation.error)
                    }
                    _ => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        })
        .await
        .unwrap()
    }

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
        sakka_db::spaces::insert(
            &state.pool,
            &sakka_db::spaces::SpaceRow {
                slug: "kernel".into(),
                name: "Kernel".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: "public".parse().unwrap(),
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();
        // Dangling: "ghost" has no directory under themes/ at all.
        sakka_db::theme_assignments::set(&state.pool, "space.kernel", "ghost")
            .await
            .unwrap();

        let body = finish_build(state).await;

        assert_eq!(
            body.theme_exclusions.len(),
            1,
            "the dangling assignment must surface: {body:?}"
        );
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

        let body = finish_build(state).await;

        assert_eq!(body.theme_exclusions.len(), 0);
    }
}
