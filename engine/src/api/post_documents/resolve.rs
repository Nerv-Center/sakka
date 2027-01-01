//! Opening reads the current file; the first save creates its durable identity.
//! Address reads retain authorization through the pinned filesystem read.
use super::errors::refuse_action;
use super::*;
use sakka_content::content::source_envelope::{DocumentDraft, SourceEnvelope};
use sakka_db::post_documents::{DocumentError, PostLocation};
use serde::Deserialize;

#[derive(serde::Serialize, schemars::JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ResolvedPost {
    Record {
        document: PostDocumentState,
    },
    File {
        location: PostLocation,
        document: DocumentDraft,
        source_hash: String,
        status: store::PostStatus,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FirstSaveRequest {
    pub request_id: String,
    pub draft_session_id: String,
    pub expected_source_hash: String,
    #[serde(default)]
    pub kind: store::SaveKind,
    pub edit_session: Option<String>,
    pub document: DocumentDraft,
}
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

pub(crate) async fn resolve(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<PrivateJson<ResolvedPost>, AuthoringError> {
    let location = PostLocation {
        space,
        category,
        slug,
    };
    if let Some(document) = store::find_by_location(&state.pool, &reader(&user), &location).await? {
        return Ok(PrivateJson(ResolvedPost::Record { document }));
    }
    let guard = match store::select_source(&state.pool, &reader(&user), &location).await? {
        store::SourceSelection::Saved(_) => return Err(DocumentError::Missing.into()),
        store::SourceSelection::Legacy(guard) => guard,
    };
    let root = state.project_dir.clone();
    let at = location.clone();
    let bytes = tokio::spawn(async move {
        let bytes = tokio::task::spawn_blocking(move || {
            crate::api::post_documents::legacy_download::read_legacy_bytes(&root, &at)
        })
        .await
        .map_err(|error| DocumentError::Storage(error.into()))??;
        guard.finish().await?;
        Ok::<_, DocumentError>(bytes)
    })
    .await
    .map_err(|error| DocumentError::Storage(error.into()))?
    .map_err(file_read_error)?;
    let raw = String::from_utf8(bytes).map_err(|_| DocumentError::InvalidLegacy)?;
    let len = raw.len();
    let source_hash = store::source_hash(&raw);
    let envelope = SourceEnvelope::parse(raw).map_err(|error| source_error(error, len))?;
    let metadata = envelope.metadata();
    let blocked = sakka_db::post_schedules::refused_schedule_at(&state.pool, &location)
        .await
        .map_err(DocumentError::Storage)?;
    let status = store::file_status(
        metadata.draft,
        metadata.publish_at.as_deref(),
        blocked.refuses(&location, metadata.publish_at.as_deref()),
        sakka_content::dates::now_seconds(),
    );
    Ok(PrivateJson(ResolvedPost::File {
        location,
        document: envelope.draft(),
        source_hash,
        status,
    }))
}

pub(crate) async fn first_save(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
    Json(body): Json<FirstSaveRequest>,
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
    store::check_legacy_access(&state.pool, &reader(&user), &location).await?;
    let project = state.project_dir.clone();
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "legacy-adoption-capture",
        &state.project_dir.to_string_lossy(),
    )
    .await;
    let bytes = tokio::task::spawn_blocking({
        let location = location.clone();
        let sources = sources.clone();
        move || {
            let _sources = sources;
            crate::api::post_documents::legacy_download::read_legacy_bytes(&project, &location)
        }
    })
    .await
    .map_err(|error| DocumentError::Storage(error.into()))?
    .map_err(file_read_error)?;
    let raw = String::from_utf8(bytes).map_err(|_| DocumentError::InvalidLegacy)?;
    if body.document.metadata.cover.is_some() {
        // A file that does not parse is refused by the save below.
        let raw = raw.clone();
        let in_file = tokio::task::spawn_blocking(move || {
            SourceEnvelope::parse(raw)
                .ok()
                .and_then(|envelope| envelope.metadata().cover.clone())
        })
        .await
        .map_err(|error| DocumentError::Storage(error.into()))?;
        super::require_new_cover(
            &state,
            &user,
            &location.space,
            in_file.as_deref(),
            &body.document,
        )
        .await?;
    }
    let explicit = body.kind == store::SaveKind::Explicit;
    let credential = writer(&state, &user, &headers)?;
    // The save and its contributor row run in a task the request does not
    // own, so a dropped request cannot leave the editor out of the post's
    // contributors. The task holds the shared project gate until the save
    // ends, so no file write lands between the read above and the save.
    crate::api::mutation::run_owned(async move {
        let _sources = sources;
        let document = store::create_from_file_audited(
            &state.pool,
            credential.actor(),
            store::CreateFromFileRequest {
                draft_session_id: body.draft_session_id,
                location,
                file_raw: raw,
                expected_source_hash: body.expected_source_hash,
                request_id: body.request_id,
                document: body.document,
                mode: store::SaveMode {
                    kind: body.kind,
                    edit_session: body.edit_session,
                    schedule_version: None,
                },
            },
            explicit.then_some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_UPDATE,
                detail: None,
            }),
        )
        .await?;
        if explicit {
            super::record_saved_contributor(&state, &user, &document).await;
        }
        Ok::<_, AuthoringError>(PrivateJson(document))
    })
    .await
}

fn file_read_error(error: DocumentError) -> DocumentError {
    match error {
        DocumentError::Limit => DocumentError::UnsupportedSource(
            "This post is larger than the editor accepts (file over 8 MiB)".into(),
        ),
        other => other,
    }
}
fn source_error(error: sakka_content::source_error::SourceError, raw_len: usize) -> DocumentError {
    use sakka_content::source_error::SourceError;
    DocumentError::UnsupportedSource(match error {
        SourceError::Limit if raw_len > 8 * 1024 * 1024 => {
            "This post is larger than the editor accepts (file over 8 MiB)".into()
        }
        SourceError::Limit => {
            "This post is larger than the editor accepts (body over 4 MiB)".into()
        }
        SourceError::Invalid(message) if message == "Missing closing frontmatter delimiter" => {
            "This post's settings block does not end with a line of exactly ---".into()
        }
        SourceError::Invalid(message) | SourceError::Missing(message) => message,
    })
}

pub(crate) async fn move_document(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Path(post): Path<String>,
    headers: HeaderMap,
    Json(body): Json<MoveDocumentRequest>,
) -> Result<PrivateJson<PostDocumentState>, AuthoringError> {
    let current = store::get_document(&state.pool, &reader(&user), &post).await?;
    if current.draft_revision != body.expected_revision {
        return Err(DocumentError::Conflict.into());
    }
    let location = PostLocation {
        space: current.location.space.clone(),
        category: body.category,
        slug: body.slug,
    };
    if location == current.location {
        return Ok(PrivateJson(current));
    }
    let (move_state, move_user) = (state.clone(), user.clone());
    crate::api::mutation::run(state.clone(), move |operation| async move {
        crate::api::posts::move_post_core(
            &move_state,
            &operation,
            &move_user,
            &headers,
            &current.location,
            &location,
        )
        .await
    })
    .await??;
    Ok(PrivateJson(
        store::get_document(&state.pool, &reader(&user), &post).await?,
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
        let operation = sakka_db::publications::posts::enqueue_post_removal_audited(
            &state.pool,
            credential.actor(),
            &post,
            &body.expected_revision,
            &body.request_id,
            Some(sakka_db::audit::PostEntry {
                action: sakka_db::audit::actions::POST_DELETE,
                detail: Some("Moved to trash"),
            }),
        )
        .await
        .map_err(|error| refuse_action(&state.build_queue, error))?;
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
