//! Transient whole-document previews use validated captured bytes and the confined compiler.
use crate::{
    api::{
        auth::AuthUser,
        post_documents::{
            DocumentPreview, PrivateJson,
            contracts::{DraftPreviewRequest, PreviewDiagnostic, PreviewRequest},
            errors::AuthoringError,
            preview_context, preview_page, reader, writer,
        },
    },
    compiler_process::{
        CompileError,
        supervisor::{CancelOnDrop, CancelSignal},
    },
    serve::AppState,
};
use anyhow::Context;
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use sakka_content::content::{
    published_inputs::PostLocation,
    source_envelope::{SourceEnvelope, compile_inputs},
};
use sakka_db::{
    grant_authority::GrantActor,
    post_documents as store,
    table_sources::candidates::{self, SourceTarget},
};
use std::sync::Arc;

pub(crate) async fn preview_new(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    headers: HeaderMap,
    Json(body): Json<DraftPreviewRequest>,
) -> Result<PrivateJson<DocumentPreview>, AuthoringError> {
    let credential = writer(&state, &user, &headers)?;
    let location = if body.page {
        let category = body
            .category
            .as_deref()
            .ok_or_else(|| AuthoringError::invalid("Choose a category for the preview"))?;
        let categories = sakka_db::categories::list(&state.pool, &space)
            .await
            .map_err(crate::api::ApiError::from)?;
        if !categories.iter().any(|row| row.slug == category) {
            return Err(AuthoringError::invalid("Choose a category of this space"));
        }
        Some(PostLocation {
            space: space.clone(),
            category: category.to_owned(),
            slug: format!(
                "preview-{}",
                body.draft_session_id.chars().take(8).collect::<String>()
            ),
        })
    } else {
        None
    };
    render(
        state,
        user,
        credential.actor(),
        space,
        location,
        uuid::Uuid::new_v4().to_string(),
        body.page,
        SourceTarget::Draft {
            draft_session_id: body.draft_session_id,
        },
        body.document,
        body.local_revision,
        body.dependency_key,
    )
    .await
}
pub(crate) async fn preview(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<PrivateJson<DocumentPreview>, AuthoringError> {
    let credential = writer(&state, &user, &headers)?;
    let saved = store::get_document(&state.pool, &reader(&user), &post).await?;
    if body.page {
        preview_page::check_location(&saved.location)?;
    }
    let space = saved.location.space.clone();
    render(
        state,
        user,
        credential.actor(),
        space,
        body.page.then_some(saved.location),
        saved.post_id,
        body.page,
        SourceTarget::Post { post_id: post },
        body.document,
        body.local_revision,
        body.dependency_key,
    )
    .await
}
async fn render(
    state: Arc<AppState>,
    user: AuthUser,
    actor: GrantActor<'_>,
    space: String,
    location: Option<PostLocation>,
    post_id: String,
    page: bool,
    target: SourceTarget,
    document: sakka_content::content::source_envelope::DocumentDraft,
    local_revision: u64,
    dependency_key: String,
) -> Result<PrivateJson<DocumentPreview>, AuthoringError> {
    if local_revision > 9_007_199_254_740_991 || dependency_key.len() > 1024 {
        return Err(AuthoringError::invalid(
            "Invalid preview revision or dependency key",
        ));
    }
    let sources = Arc::new(
        crate::mutation_store::recovery::read(&state.project_dir, &state.pool)
            .await
            .map_err(preview_context::source_error)?,
    );
    candidates::validate_preview(
        &state.pool,
        actor,
        &space,
        &target,
        &document.table_sources,
        sakka_content::dates::now_seconds(),
    )
    .await
    .map_err(store::DocumentError::from)?;
    if !state.preview_rate_limiter.check(user.id) {
        return Err(AuthoringError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "unavailable",
            "Preview rate limit exceeded. Try again.",
        ));
    }
    let page_request = if page {
        location.map(|location| {
            state
                .preview_slots
                .try_acquire(user.id)
                .map(|permit| (location, permit))
                .context("Preview server busy")
        })
    } else {
        None
    };
    let page_busy = matches!(page_request, Some(Err(_)));
    let page_sources = matches!(page_request, Some(Ok(_))).then(|| sources.clone());
    let (input, page_request) = tokio::task::spawn_blocking(move || {
        let source = SourceEnvelope::from_draft(&document)?;
        let input = compile_inputs(&source)?;
        let page_request = page_request.map(|request| -> anyhow::Result<_> {
            let (location, permit) = request?;
            let mut draft = document.clone();
            if draft.metadata.visibility == "private" {
                draft.metadata.visibility = "unlisted".into();
            }
            let envelope = SourceEnvelope::from_draft(&draft)
                .and_then(|envelope| envelope.without_root_keys(&["draft", "publish_at"]))?;
            Ok((location, permit, envelope))
        });
        Ok::<_, sakka_content::source_error::SourceError>((input, page_request))
    })
    .await
    .map_err(|_| {
        AuthoringError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Preview preparation failed. Try again.",
        )
    })?
    .map_err(store::DocumentError::from)?;
    let context = preview_context::inputs(&state, input.body.len(), sources).await?;
    let dependency_fingerprint = context.fingerprint.clone();
    let permit = state.compiler.try_reserve().map_err(compiler_error)?;
    let cancel = CancelSignal::default();
    let _on_disconnect = CancelOnDrop(cancel.clone());
    let service = state.compiler.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut input = input;
        input.modules = context.modules;
        input.spoiler_labels_json = context.labels;
        input.media_base = context.media;
        service.compile_reserved(permit, input, cancel)
    })
    .await
    .map_err(|_| {
        AuthoringError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Preview compilation failed. Try again.",
        )
    })?;
    let (html, diagnostics) = match result {
        Ok(html) => (Some(html), vec![]),
        Err(CompileError::Source(message)) => (None, vec![PreviewDiagnostic { message }]),
        Err(error) => return Err(compiler_error(error)),
    };
    let page_url = match (page_request, html.as_ref()) {
        (Some(request), Some(compiled)) => {
            let result = async {
                let (location, permit, envelope) = request?;
                let sources = page_sources.context("Preview source snapshot is unavailable")?;
                preview_page::render_page(
                    &state,
                    &user,
                    sources,
                    location,
                    post_id,
                    envelope,
                    compiled.clone(),
                    permit,
                )
                .await
            }
            .await;
            match result {
                Ok(url) => Some(url),
                Err(error) => {
                    tracing::warn!(
                        user_id = user.id,
                        error = %format!("{error:#}"),
                        "Post page preview failed"
                    );
                    None
                }
            }
        }
        _ => None,
    };
    let html = match html {
        Some(html) => Some(
            crate::media_read::finish_rendered_html(&state.pool, &state.project_dir, html, None)
                .await,
        ),
        None => None,
    };
    Ok(PrivateJson(DocumentPreview {
        local_revision,
        dependency_key,
        dependency_fingerprint,
        page_busy: page_busy && html.is_some(),
        html,
        page_url,
        diagnostics,
    }))
}
pub(super) fn compiler_error(error: CompileError) -> AuthoringError {
    match error {
        CompileError::InputLimit | CompileError::OutputLimit => AuthoringError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "limit",
            "Preview limit exceeded",
        ),
        CompileError::InvalidInput(_) => AuthoringError::invalid("Invalid preview input"),
        CompileError::Deadline => AuthoringError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "unavailable",
            "Preview compilation timed out. Try again.",
        ),
        CompileError::Busy => AuthoringError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Compiler is busy. Try again.",
        ),
        CompileError::IsolationUnavailable(_) => AuthoringError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Compiler isolation is unavailable.",
        ),
        _ => AuthoringError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Preview compilation failed. Try again.",
        ),
    }
}
