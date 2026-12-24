//! Legacy post-route edits applied to posts made in the document editor.
use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::posts::{
    SaveAnswer, UpdatePost, managed,
    mutations::{apply_update, requested_slug, validate_parent_assignment},
    parse_frontmatter, post_info,
    publish_time::still_to_come,
    read_post_mtime, read_public_source,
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
    let judged = post_documents::PublicationState {
        is_pending: post_documents::publishing_in(
            &mut *state.pool.acquire().await?,
            &document.post_id,
        )
        .await
        .map_err(managed::record_write_error)?,
        live_version: document.live_version,
    };
    // Between a publication and its build the sender was told that the post is no
    // draft and not blocked, and the answer to this save tells the same.
    let knows_publication = !payload.expects_draft();
    if knows_publication && !judged.is_pending {
        return Ok(SaveAnswer::Changed);
    }
    // The build publishes what was queued, whatever this save would store.
    if judged.is_pending && payload.changes_state(&fm) {
        return Err(managed::record_write_error(
            DocumentError::PublishingInProgress,
        ));
    }
    let blocked = document.status.state == PostState::ScheduleBlocked && !knows_publication;
    let mut payload = payload.without_expected_of_draft(fm.visibility);
    // A sender that names no state may have seen the visibility of the live copy.
    if payload.expected_state.is_none()
        && payload.draft == Some(false)
        && payload.visibility.is_none()
        && let Some((live, _)) =
            read_public_source(state, &location.space, &location.category, &location.slug).await?
    {
        let (live, _) = parse_frontmatter(&live)?;
        payload.visibility = Some(live.visibility.narrower(fm.visibility).to_string());
    }
    let payload = &payload;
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
        Some(judged),
    )
    .await;
    let saved = match saved {
        Err(DocumentError::PublicationChanged) if payload.expected_state.is_some() => {
            return Ok(SaveAnswer::Changed);
        }
        saved => saved.map_err(managed::record_write_error)?,
    };
    let is_publishing = payload.draft == Some(false);
    if is_publishing {
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause("record-publish", &user.username).await;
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
        info.draft = !knows_publication;
    }
    let is_blocked = blocked && !is_publishing;
    if is_blocked {
        // The working draft may have another time, or none.
        info.publish_at.clone_from(&document.status.scheduled_for);
    }
    Ok(SaveAnswer::stored(info, is_blocked))
}
