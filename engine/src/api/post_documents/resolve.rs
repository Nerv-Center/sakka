//! Explicit adoption and identity-based lifecycle actions; resolving performs no writes.
use super::*;
use sakka_db::post_documents::{DocumentError, PostLocation};
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MoveDocumentRequest {
    pub expected_revision: String,
    pub category: String,
    pub slug: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TombstoneRequest {
    pub expected_revision: String,
    pub request_id: String,
}
/// Resolve a managed UUID without adopting legacy content as a side effect of opening it.
pub(crate) async fn resolve(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<PrivateJson<Option<PostDocumentState>>, AuthoringError> {
    let location = PostLocation {
        space,
        category,
        slug,
    };
    Ok(PrivateJson(
        store::find_by_location(&state.pool, &reader(&user), &location).await?,
    ))
}
/// Only an explicit authenticated action freezes a legacy source and its ownership.
pub(crate) async fn adopt(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers)
        .await
        .map_err(super::preview_context::source_error)?;
    let location = PostLocation {
        space,
        category,
        slug,
    };
    location.validate().map_err(DocumentError::from)?;
    if let Some(found) = store::find_by_location(&state.pool, &reader(&user), &location).await? {
        return Ok(PrivateJson(found));
    }
    store::check_legacy_access(&state.pool, &reader(&user), &location).await?;
    let content = state.project_dir.join("content");
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "legacy-adoption-capture",
        &state.project_dir.to_string_lossy(),
    )
    .await;
    let raw = tokio::task::spawn_blocking({
        let location = location.clone();
        let sources = sources.clone();
        move || {
            let _sources = sources;
            read_legacy_source(content, &location)
        }
    })
    .await
    .map_err(|e| DocumentError::Storage(e.into()))??;
    Ok(PrivateJson(
        store::adopt_legacy_post(
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            &location,
            &raw,
            chrono::Utc::now(),
        )
        .await?,
    ))
}
/// The legacy source at `location`, refusing linked paths and oversized files.
fn read_legacy_source(
    mut path: std::path::PathBuf,
    location: &PostLocation,
) -> Result<String, DocumentError> {
    for segment in [&location.space, &location.category] {
        path.push(segment);
        if std::fs::symlink_metadata(&path)
            .map_err(|_| DocumentError::Missing)?
            .file_type()
            .is_symlink()
        {
            return Err(DocumentError::Invalid(
                "Linked source paths cannot be adopted".into(),
            ));
        }
    }
    path.push(format!("{}.typ", location.slug));
    if std::fs::symlink_metadata(&path)
        .map_err(|_| DocumentError::Missing)?
        .file_type()
        .is_symlink()
    {
        return Err(DocumentError::Invalid(
            "Linked source paths cannot be adopted".into(),
        ));
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| DocumentError::Missing)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| DocumentError::Storage(e.into()))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(DocumentError::Limit);
    }
    String::from_utf8(bytes).map_err(|_| DocumentError::InvalidLegacy)
}

pub(crate) async fn move_document(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<MoveDocumentRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    let current = store::get_document(&state.pool, &reader(&user), &post).await?;
    let location = PostLocation {
        space: current.location.space,
        category: body.category,
        slug: body.slug,
    };
    Ok(PrivateJson(
        store::move_document(
            &state.pool,
            writer(&state, &user, &headers)?.actor(),
            &post,
            &body.expected_revision,
            location,
        )
        .await?,
    ))
}
pub(crate) async fn tombstone(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<TombstoneRequest>,
) -> Result<
    (
        axum::http::StatusCode,
        PrivateJson<sakka_content::publication_operation::PublicationOperation>,
    ),
    AuthoringError,
> {
    let credential = writer(&state, &user, &headers)?;
    tokio::spawn(async move {
        let operation = sakka_db::publications::posts::enqueue_post_removal(
            &state.pool,
            credential.actor(),
            &post,
            &body.expected_revision,
            &body.request_id,
        )
        .await?;
        if matches!(operation.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
        Ok::<_, AuthoringError>((
            axum::http::StatusCode::ACCEPTED,
            PrivateJson(operation.response().map_err(DocumentError::Storage)?),
        ))
    })
    .await
    .map_err(|_| {
        AuthoringError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Removal request failed. Try again.",
        )
    })?
}
