//! Frozen public sources and migration-aware legacy mutation admission.
use super::*;
use crate::api::post_documents::errors::request_awaited_build;
use sakka_content::content::published_inputs::{PostLocation, PublishedInputOverlay};
use sakka_db::post_documents::PostState;
pub(super) async fn overlay(
    state: &AppState,
    space: &str,
    category: &str,
    slug: Option<&str>,
) -> Result<PublishedInputOverlay, ApiError> {
    validate_route(space, category, slug)?;
    sakka_db::publications::posts::read_public_inputs(&state.pool, space, category, slug)
        .await
        .map_err(ApiError::internal)
}
pub(crate) async fn managed_post_in(
    conn: &mut sakka_db::content_references::Connection,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<String>, ApiError> {
    validate_route(space, category, Some(slug))?;
    Ok(sakka_db::posts::managed_at_in(conn, space, category, slug).await?)
}

pub(super) enum LegacyTarget {
    File,
    Record {
        document: Box<sakka_db::post_documents::PostDocumentState>,
        live: bool,
    },
}

pub(super) async fn require_legacy_write(
    state: &AppState,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<LegacyTarget, ApiError> {
    let Some(document) = authorized_record(state, user, space, category, slug).await? else {
        return Ok(LegacyTarget::File);
    };
    if (
        document.location.space.as_str(),
        document.location.category.as_str(),
        document.location.slug.as_str(),
    ) != (space, category, slug)
    {
        return Err(ApiError::conflict(
            "Managed post requires the document editor",
        ));
    }
    let mut conn = state.pool.acquire().await?;
    let Some((live_draft, file_removed)) =
        sakka_db::posts::read_move_file_state_in(&mut conn, &document.location).await?
    else {
        return Err(ApiError::conflict(
            "Managed post requires the document editor",
        ));
    };
    let live = !file_removed
        && live_draft.is_some_and(|draft| match document.status.state {
            // The live copy of a post that was taken off the site is no draft
            // until a build has replaced it, and only the document editor can
            // go on with the post. The tick makes the live copy of a blocked
            // post a draft once the time has passed.
            PostState::Draft | PostState::ScheduleBlocked => !draft,
            PostState::Published | PostState::Scheduled | PostState::InvalidPublishAt => true,
        });
    Ok(LegacyTarget::Record {
        document: Box::new(document),
        live,
    })
}

pub(super) async fn require_free_address(
    state: &AppState,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<(), ApiError> {
    validate_route(space, category, Some(slug))?;
    let mut conn = state.pool.acquire().await?;
    if sakka_db::posts::managed_at_in(&mut conn, space, category, slug)
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(format!(
            "Post '{}' already exists",
            slug
        )));
    }
    Ok(())
}

/// Record the live copy in the caller's transaction or refuse before any file is written.
pub(crate) async fn record_request_edit_in(
    state: &AppState,
    tx: &mut sakka_db::Transaction<'_>,
    location: &sakka_db::post_documents::PostLocation,
    raw: &str,
    user: &crate::api::auth::AuthUser,
) -> Result<(), ApiError> {
    match sakka_db::post_documents::record_file_edit_in(
        tx,
        location,
        raw,
        Some(user.id).filter(|id| *id != 0),
        sakka_content::dates::now_seconds(),
        sakka_db::post_documents::FileEditSource::Request,
    )
    .await
    .map_err(|error| refuse_write(&state.build_queue, error))?
    {
        sakka_db::post_documents::FileEditOutcome::Recorded { .. }
        | sakka_db::post_documents::FileEditOutcome::Unchanged => Ok(()),
        sakka_db::post_documents::FileEditOutcome::Ignored(reason) => {
            Err(ApiError::conflict(reason))
        }
        sakka_db::post_documents::FileEditOutcome::NoRecord
        | sakka_db::post_documents::FileEditOutcome::Removed { .. } => Err(ApiError::conflict(
            "Managed post requires the document editor",
        )),
    }
}

/// Refuse an edit of a record whose file is gone because the post was taken off
/// the site, as an edit of one whose file is still there is refused.
pub(super) async fn refuse_off_site(state: &AppState, post: &str) -> Result<(), ApiError> {
    use sakka_db::post_documents::{DocumentError, is_withdrawn_in, publishing_in};
    let mut conn = state.pool.acquire().await?;
    let refused = |error| refuse_write(&state.build_queue, error);
    if !is_withdrawn_in(&mut conn, post).await.map_err(refused)? {
        return Ok(());
    }
    let is_pending = publishing_in(&mut conn, post).await.map_err(refused)?;
    Err(refused(if is_pending {
        DocumentError::PublishingInProgress
    } else {
        DocumentError::Withdrawn
    }))
}

/// [`record_write_error`] for a write that is refused, see
/// [`request_awaited_build`].
pub(super) fn refuse_write(
    queue: &std::sync::Arc<crate::builder::BuildQueue>,
    error: sakka_db::post_documents::DocumentError,
) -> ApiError {
    request_awaited_build(queue, &error);
    record_write_error(error)
}

pub(crate) fn record_write_error(error: sakka_db::post_documents::DocumentError) -> ApiError {
    use sakka_db::post_documents::DocumentError;
    match error {
        DocumentError::CredentialRevoked => {
            ApiError::from_auth(sakka_auth::AuthError::InvalidCredentials)
        }
        DocumentError::Denied => ApiError::forbidden("Post author access required"),
        DocumentError::Missing => ApiError::not_found("Post not found"),
        DocumentError::Conflict | DocumentError::PublicationChanged => {
            ApiError::conflict("Post changed. Reload and try again.")
        }
        DocumentError::PublishingInProgress => {
            ApiError::conflict("This post is being published. Try again in a moment.")
        }
        DocumentError::Storage(error) => {
            tracing::error!(%error, "post record write failed");
            ApiError::service_unavailable("Document storage failed. Try again.")
        }
        other => {
            let mapped = crate::api::post_documents::errors::AuthoringError::from(other);
            ApiError(mapped.status, mapped.message)
        }
    }
}

pub(super) async fn require_record_address(
    state: &AppState,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<(), ApiError> {
    if let Some(document) = authorized_record(state, user, space, category, slug).await?
        && (
            document.location.space.as_str(),
            document.location.category.as_str(),
            document.location.slug.as_str(),
        ) != (space, category, slug)
    {
        return Err(ApiError::conflict(
            "Managed post requires the document editor",
        ));
    }
    Ok(())
}

pub(super) async fn authorized_record(
    state: &AppState,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<sakka_db::post_documents::PostDocumentState>, ApiError> {
    validate_route(space, category, Some(slug))?;
    let id = {
        let mut conn = state.pool.acquire().await?;
        sakka_db::posts::managed_at_in(&mut conn, space, category, slug).await?
    };
    if let Some(id) = id {
        let document = sakka_db::post_documents::get_document(
            &state.pool,
            &sakka_db::post_documents::DocumentReader::new(user.id),
            &id,
        )
        .await
        .map_err(|e| match e {
            sakka_db::post_documents::DocumentError::Denied => {
                ApiError::forbidden("Document access denied")
            }
            // Every caller serves a route naming this post, which the shared
            // gate lets through only for a post the caller can see. A record
            // the store hides from a non-owner is then one the reader shows,
            // so refusing the write reveals nothing.
            sakka_db::post_documents::DocumentError::Missing => {
                ApiError::forbidden("Document access denied")
            }
            other => ApiError::internal(other),
        })?;
        return Ok(Some(document));
    }
    Ok(None)
}
pub(super) fn public_source(
    overlay: &PublishedInputOverlay,
    space: &str,
    category: &str,
    slug: &str,
) -> Option<Option<String>> {
    let location = PostLocation {
        space: space.into(),
        category: category.into(),
        slug: slug.into(),
    };
    if let Some(input) = overlay.posts.iter().find(|p| p.location == location) {
        return Some(Some(input.envelope.raw().to_string()));
    }
    overlay
        .suppressed
        .iter()
        .any(|retained| {
            retained.space == space
                && sakka_content::navigation::routes::portable_key(&retained.category)
                    == sakka_content::navigation::routes::portable_key(category)
                && sakka_content::navigation::routes::portable_key(&retained.slug)
                    == sakka_content::navigation::routes::portable_key(slug)
        })
        .then_some(None)
}

/// Precompute one category's retained slugs once for constant-time export suppression.
pub(super) fn suppressed_slugs(
    overlay: &PublishedInputOverlay,
) -> std::collections::HashSet<String> {
    overlay
        .suppressed
        .iter()
        .map(|location| sakka_content::navigation::routes::portable_key(&location.slug))
        .collect()
}

/// Filesystem admission shares the public renderer's portable path policy.
fn validate_route(space: &str, category: &str, slug: Option<&str>) -> Result<(), ApiError> {
    let path = match slug {
        Some(slug) => format!("/{space}/{category}/{slug}/"),
        None => format!("/{space}/{category}/"),
    };
    sakka_content::navigation::routes::output_file(&path)
        .map(|_| ())
        .map_err(|_| ApiError::bad_request("Invalid post path"))
}
