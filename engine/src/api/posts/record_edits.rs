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
    state: &AppState,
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
    let saved = post_documents::save_document_once(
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
            },
        )
        .await
        .map_err(managed::record_write_error)?;
        if matches!(operation.status.as_str(), "queued" | "building") {
            state.build_queue.build_background();
        }
    }
    if user.id != 0 {
        let host = state.instance_host.as_deref().unwrap_or("");
        let identity = crate::api::local_identity(&user.username, host);
        if let Err(error) = sakka_db::post_contributors::record_edit(
            &state.pool,
            &location.space,
            &location.category,
            &slug,
            &identity,
            Some(user.id),
            Some(&user.username),
            chrono::Utc::now().timestamp(),
        )
        .await
        {
            eprintln!("post_contributors write failed (update): {}", error);
        }
    }
    let audit_action = if is_publishing {
        sakka_db::audit::actions::POST_PUBLISH
    } else {
        sakka_db::audit::actions::POST_UPDATE
    };
    let audit_id = format!("{}/{}/{}", location.space, location.category, slug);
    let _ = sakka_db::audit::log(
        &state.pool,
        Some(user.id).filter(|&id| id != 0),
        audit_action,
        Some("post"),
        Some(&audit_id),
        None,
        None,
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
