//! Frozen public sources and migration-aware legacy mutation admission.
use super::*;
use sakka_content::content::published_inputs::{PostLocation, PublishedInputOverlay};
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
/// Reject a managed location inside the caller's current-authority transaction.
pub(crate) async fn reject_managed_in(
    conn: &mut sakka_db::content_references::Connection,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<(), ApiError> {
    validate_route(space, category, Some(slug))?;
    if sakka_db::posts::managed_at_in(conn, space, category, slug)
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(
            "Managed post requires the document editor",
        ));
    }
    Ok(())
}
pub(super) async fn require_legacy_write(
    state: &AppState,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<(), ApiError> {
    if authorized_record(state, user, space, category, slug)
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(
            "Managed post requires the document editor",
        ));
    }
    Ok(())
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
            sakka_db::post_documents::DocumentError::Missing => {
                ApiError::not_found("Post not found")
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
