//! Preview dependency identities describe the exact helpers and compiler options used.
use super::*;
use crate::compiler_process::{CompileError, sources::load_modules};
use sakka_content::config::SiteConfig;
use sakka_content::render::library_media::MediaAddresses;
use sha2::{Digest, Sha256};
#[derive(serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DocumentPreviewContext {
    pub dependency_fingerprint: String,
}
pub(super) struct PreviewInputs {
    pub fingerprint: String,
    pub modules: Vec<(String, String)>,
    pub labels: String,
    pub media: String,
    pub addresses: MediaAddresses,
}
pub(super) async fn inputs(
    state: &AppState,
    body_bytes: usize,
    sources: Arc<crate::mutation_store::ReadGate>,
) -> Result<PreviewInputs, AuthoringError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "document-source-capture",
        &state.project_dir.to_string_lossy(),
    )
    .await;
    let labels = crate::api::build_handler::preview_spoiler_labels(&state.pool).await;
    let project = state.project_dir.clone();
    let (modules, media, addresses) =
        tokio::task::spawn_blocking(move || -> Result<_, CompileError> {
            let _sources = sources;
            let config = SiteConfig::load(&project)
                .map_err(|_| CompileError::InvalidInput("Site configuration unavailable".into()))?;
            let addresses = MediaAddresses::new(&config.base_url, &config.media);
            let modules = load_modules(&project, body_bytes)?;
            Ok((modules, config.media.base_url(), addresses))
        })
        .await
        .map_err(|_| {
            AuthoringError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Preview context is unavailable",
            )
        })?
        .map_err(super::preview::compiler_error)?;
    let bytes = serde_json::to_vec(&(
        env!("CARGO_PKG_VERSION"),
        "compiler-process-v2",
        &modules,
        &labels,
        &media,
    ))
    .map_err(|_| AuthoringError::invalid("Invalid preview context"))?;
    let fingerprint = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(PreviewInputs {
        fingerprint,
        modules,
        labels,
        media,
        addresses,
    })
}
pub(crate) async fn preview_context(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Extension(sources): Extension<crate::api::mutation::SourceReadContext>,
    Path(space): Path<String>,
) -> Result<PrivateJson<DocumentPreviewContext>, AuthoringError> {
    store::list_documents(&state.pool, &reader(&user), &space, None, 1).await?;
    Ok(PrivateJson(DocumentPreviewContext {
        dependency_fingerprint: inputs(&state, 0, sources.lease().map_err(source_error)?)
            .await?
            .fingerprint,
    }))
}

pub(super) fn source_error(error: crate::api::ApiError) -> AuthoringError {
    if error.status() == axum::http::StatusCode::UNAUTHORIZED {
        return AuthoringError::credential_revoked();
    }
    AuthoringError::new(
        error.status(),
        "unavailable",
        "Source context is unavailable",
    )
}
pub(crate) async fn revision_document(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((post, revision)): Path<(String, String)>,
) -> Result<PrivateJson<sakka_content::content::source_envelope::DocumentDraft>, AuthoringError> {
    let record = store::get_revision(&state.pool, &reader(&user), &post, &revision).await?;
    let document = tokio::task::spawn_blocking(move || {
        sakka_content::content::source_envelope::SourceEnvelope::parse(record.raw_post)
            .map(|source| source.draft())
    })
    .await
    .map_err(|_| {
        AuthoringError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Historical source is unavailable",
        )
    })?
    .map_err(store::DocumentError::from)?;
    Ok(PrivateJson(document))
}
