//! Legacy post-route edits applied to posts made in the document editor.
use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::posts::{
    PostInfo, UpdatePost, managed,
    mutations::{apply_update, requested_slug, validate_parent_assignment},
    post_info, read_post_mtime,
};
use crate::serve::AppState;
use axum::{Json, http::HeaderMap};
use sakka_content::content::{
    frontmatter::Frontmatter,
    source_envelope::{PostEditableMetadata, SourceEnvelope},
};
use sakka_db::post_documents::{self, DocumentError, PostDocumentState, SaveKind, SaveMode};
use std::sync::Arc;

pub(super) fn record_source(
    envelope: &SourceEnvelope,
    fm: &Frontmatter,
    body: &str,
) -> Result<SourceEnvelope, ApiError> {
    let mut draft = envelope.draft();
    draft.metadata = PostEditableMetadata::from_frontmatter(fm);
    draft.body = body.to_owned();
    envelope
        .apply(&draft)
        .map_err(DocumentError::from)
        .map_err(managed::record_write_error)
}

pub(super) async fn save_draft(
    state: &Arc<AppState>,
    user: &AuthUser,
    headers: &HeaderMap,
    document: PostDocumentState,
    payload: &UpdatePost,
) -> Result<Json<PostInfo>, ApiError> {
    let location = &document.location;
    let slug = requested_slug(payload, &location.slug)?;
    if slug != location.slug {
        return Err(ApiError::conflict(
            "Managed post requires the document editor",
        ));
    }
    let envelope = SourceEnvelope::from_draft(&document.document)
        .map_err(DocumentError::from)
        .map_err(managed::record_write_error)?;
    let mut fm = envelope
        .frontmatter()
        .map_err(DocumentError::from)
        .map_err(managed::record_write_error)?;
    crate::api::access::require_cover_allowed(
        state,
        user,
        &location.space,
        None,
        payload
            .cover
            .as_deref()
            .filter(|cover| Some(*cover) != fm.cover.as_deref()),
    )
    .await?;
    let mut body = envelope.body().to_owned();
    let changes = apply_update(&mut fm, &mut body, payload)?;
    if changes.contains(&"parent") {
        validate_parent_assignment(
            state,
            &location.space,
            &location.category,
            &slug,
            fm.parent_category.as_deref(),
            fm.parent_slug.as_deref(),
        )
        .await?;
    }
    let mut next = document.document.clone();
    next.metadata = PostEditableMetadata::from_frontmatter(&fm);
    next.body = body;
    let credential = crate::api::post_documents::writer(state, user, headers)
        .map_err(|_| ApiError::from_auth(sakka_auth::AuthError::InvalidCredentials))?;
    let resource_id = format!("{}/{}/{slug}", location.space, location.category);
    let audit = |action| sakka_db::audit::Entry {
        action,
        resource_type: Some("post"),
        resource_id: Some(&resource_id),
        detail: None,
    };
    // The draft save and the publication commit separately, so each writes
    // its own row with its change.
    let saved = post_documents::save_document_once_audited(
        &state.pool,
        credential.actor(),
        &document.post_id,
        &document.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        next,
        SaveMode {
            kind: SaveKind::Explicit,
            edit_session: None,
        },
        None,
        Some(audit(sakka_db::audit::actions::POST_UPDATE)),
    )
    .await
    .map_err(managed::record_write_error)?;
    let is_publishing = payload.draft == Some(false);
    if is_publishing {
        let operation = sakka_db::publications::posts::enqueue_post_with(
            &state.pool,
            credential.actor(),
            &document.post_id,
            &saved.draft_revision,
            &uuid::Uuid::new_v4().to_string(),
            sakka_db::publications::posts::PublishOptions {
                expected_live_version: document.live_version,
                note: payload.note.as_deref(),
                audit: Some(audit(sakka_db::audit::actions::POST_PUBLISH)),
            },
        )
        .await
        .map_err(managed::record_write_error)?;
        if matches!(operation.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
    }
    crate::api::posts::mutations::record_contributor(
        state,
        user,
        &location.space,
        &location.category,
        &slug,
    )
    .await;
    let path = state
        .project_dir
        .join("content")
        .join(&location.space)
        .join(&location.category)
        .join(format!("{slug}.typ"));
    let mut info = post_info(slug, &fm);
    info.modified = read_post_mtime(&path);
    Ok(Json(info))
}
