//! Explicit authenticated downloads and restores never write authoring source to disk.
use super::portable::{MAX_BUNDLE_BYTES, MAX_BUNDLE_REVISIONS, PortableBundle};
use super::*;
use axum::{
    body::{Body, Bytes},
    http::{StatusCode, header},
};
use serde::Deserialize;
#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ExportFormat {
    #[default]
    Source,
    Bundle,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExportQuery {
    revision: String,
    #[serde(default)]
    format: ExportFormat,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BundleRestoreQuery {
    category: String,
    slug: String,
    request_id: String,
    draft_session_id: String,
}
pub(crate) async fn export_revision(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, AuthoringError> {
    let author = reader(&user);
    let selected = store::get_revision(&state.pool, &author, &post, &query.revision).await?;
    let (bytes, extension, content_type) = match query.format {
        ExportFormat::Source => (
            selected.raw_post.into_bytes(),
            "typ",
            "text/plain; charset=utf-8",
        ),
        ExportFormat::Bundle => {
            let current = store::get_retained_document(&state.pool, &author, &post).await?;
            let mut revisions = Vec::new();
            let mut after = None;
            let mut bytes = 0usize;
            loop {
                let page =
                    store::history_page(&state.pool, &author, &post, after.as_deref(), 1).await?;
                let Some(record) = page.into_iter().next() else {
                    break;
                };
                if record.revision.parse::<i64>().unwrap_or(i64::MAX)
                    > current.draft_revision.parse::<i64>().unwrap_or(0)
                {
                    break;
                }
                bytes = bytes
                    .checked_add(record.raw_post.len())
                    .ok_or(store::DocumentError::Limit)?;
                if bytes > MAX_BUNDLE_BYTES || revisions.len() == MAX_BUNDLE_REVISIONS {
                    return Err(store::DocumentError::Limit.into());
                }
                after = Some(record.revision.clone());
                revisions.push(record);
            }
            let bundle = PortableBundle {
                version: 1,
                post_id: post.clone(),
                location: current.location,
                draft_revision: current.draft_revision,
                published_revision: current.published_revision,
                selected_revision: query.revision.clone(),
                revisions,
                schedule: current.schedule,
            };
            let bytes = tokio::task::spawn_blocking(move || bundle.encode())
                .await
                .map_err(|_| unavailable())?
                .map_err(store::DocumentError::from)?;
            (
                bytes,
                "sakka-post.json",
                "application/vnd.sakka.post-bundle+json",
            )
        }
    };
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let filename = format!(
        "attachment; filename=\"{}-{}.{}\"",
        post, query.revision, extension
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&filename).map_err(|_| unavailable())?,
    );
    Ok(response)
}
pub(crate) async fn restore_bundle(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(space): Path<String>,
    Query(query): Query<BundleRestoreQuery>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    store::list_documents(&state.pool, &reader(&user), &space, None, 1).await?;
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err(store::DocumentError::Limit.into());
    }
    let document = tokio::task::spawn_blocking(move || {
        PortableBundle::decode(&bytes).and_then(|bundle| bundle.restored_document())
    })
    .await
    .map_err(|_| unavailable())?
    .map_err(store::DocumentError::from)?;
    require_new_cover(&state, &user, &space, None, &document).await?;
    Ok(PrivateJson(
        store::create_document_audited(
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            store::CreateDocumentRequest {
                mode: sakka_db::post_documents::SaveMode {
                    kind: sakka_db::post_documents::SaveKind::Explicit,
                    edit_session: None,
                    schedule_version: None,
                },
                space,
                request_id: query.request_id,
                draft_session_id: query.draft_session_id,
                category: query.category,
                slug: Some(query.slug),
                title_slug: None,
                document,
            },
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_CREATE,
                detail: Some("Imported from a bundle"),
            }),
        )
        .await?,
    ))
}
fn unavailable() -> AuthoringError {
    AuthoringError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "Source export is unavailable. Try again.",
    )
}
