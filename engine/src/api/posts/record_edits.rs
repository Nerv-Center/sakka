//! Legacy post-route edits applied to posts made in the document editor.
use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::posts::{
    SaveAnswer, UpdatePost,
    expected_state::read_record,
    managed,
    mutations::{apply_update, requested_slug, validate_parent_assignment},
    post_info,
    publish_time::still_to_come,
    read_post_mtime,
};
use crate::serve::AppState;
use axum::http::HeaderMap;
use sakka_content::content::{
    frontmatter::Frontmatter,
    source_envelope::{PostEditableMetadata, SourceEnvelope},
};
use sakka_db::post_documents::{
    self, DocumentError, PostDocumentState, PostState, SaveKind, SaveMode,
};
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

/// Refuse an edit that needs the schedule of the document editor, which these
/// edits cannot set. Turning the draft off publishes at once, so it is refused
/// while a time to come holds the post: the one the request names, or the one of
/// its waiting or blocked schedule. Any other edit may send back the time the
/// post has, but would report another one, or none, that it cannot set.
pub(super) fn refuse_schedule_change(
    document: &PostDocumentState,
    payload: &UpdatePost,
) -> Result<(), ApiError> {
    let status = &document.status;
    let requested = payload.publish_at.as_deref();
    let has_schedule = matches!(
        status.state,
        PostState::Scheduled | PostState::ScheduleBlocked
    );
    let holds =
        has_schedule && still_to_come(status.scheduled_for.as_deref()) && requested != Some("");
    let publishes_early = payload.draft == Some(false) && (holds || still_to_come(requested));
    let stored = [
        &document.document.metadata.publish_at,
        &status.scheduled_for,
    ];
    let reschedules = has_schedule
        && payload.draft != Some(false)
        && requested.is_some_and(|at| !stored.iter().any(|time| time.as_deref() == Some(at)));
    if publishes_early || reschedules {
        return Err(open_in_editor());
    }
    Ok(())
}

/// Only the document editor sets the schedule of its posts.
pub(super) fn open_in_editor() -> ApiError {
    ApiError::conflict("Open this post in the editor to publish or schedule it.")
}

pub(super) async fn save_draft(
    state: &Arc<AppState>,
    user: &AuthUser,
    headers: &HeaderMap,
    document: PostDocumentState,
    payload: UpdatePost,
) -> Result<SaveAnswer, ApiError> {
    let location = &document.location;
    let envelope = SourceEnvelope::from_draft(&document.document)
        .map_err(DocumentError::from)
        .map_err(managed::record_write_error)?;
    let mut fm = envelope
        .frontmatter()
        .map_err(DocumentError::from)
        .map_err(managed::record_write_error)?;
    let (live, blocked) = read_record(state, user, &document).await?;
    let is_expected = match &live {
        Some(live) => payload.expects_state(live, blocked),
        None => {
            let mut stored = fm.clone();
            stored.draft = true;
            payload.expects_state(&stored, blocked)
        }
    };
    if !is_expected {
        return Ok(SaveAnswer::Changed);
    }
    let payload = &payload.without_expected();
    refuse_schedule_change(&document, payload)?;
    let slug = requested_slug(payload, &location.slug)?;
    if slug != location.slug {
        return Err(ApiError::conflict(
            "Managed post requires the document editor",
        ));
    }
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
    let audit = |action| sakka_db::audit::PostEntry {
        action,
        detail: None,
    };
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("record-save", &user.username).await;
    // The draft save and the publication commit separately, so each writes
    // its own row with its change.
    let saved = match post_documents::save_document_once_audited(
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
    {
        // Somebody else saved a newer working draft since it was read above.
        Err(DocumentError::Conflict) if payload.expected_state.is_some() => {
            return Ok(SaveAnswer::Changed);
        }
        saved => saved.map_err(managed::record_write_error)?,
    };
    let is_publishing = payload.draft == Some(false);
    if is_publishing {
        // The text is stored by now, so a conflict here is not a changed post.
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
    if payload.expected_state.is_some() && !is_publishing {
        info.draft = true;
        if let Some(live) = live {
            info.publish_at = live.publish_at;
            info.visibility = live.visibility;
        }
    }
    Ok(SaveAnswer::stored(info, blocked && !is_publishing))
}
