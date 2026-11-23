//! Enforce the host's declared account, operator and space authorization.
//! Content transactions keep their existing live credential and grant checks.

use crate::api::{ApiError, access, auth, auth_core, presented_credential_hash};
/// Require the caller to have the `admin` role.
///
/// Call this at the top of any handler that should be restricted to admins
/// (site settings, theme management, user management, etc.).  Returns
/// `403 Forbidden` for non-admins; the caller propagates it with `?`.
pub(crate) fn require_admin(user: &auth::AuthUser) -> Result<(), ApiError> {
    auth_core::require_admin(user).map_err(ApiError::from_auth)
}

/// Require at least `author` role — rejects `viewer`.
pub(crate) fn require_content_creator(user: &auth::AuthUser) -> Result<(), ApiError> {
    auth_core::require_content_creator(user).map_err(ApiError::from_auth)
}

/// Require ownership or system-admin role (a per-space `editor` role does
/// not pass — see `sakka_auth::require_owner_or_admin`).
pub(crate) fn require_owner_or_admin(
    user: &auth::AuthUser,
    author_id: Option<i64>,
) -> Result<(), ApiError> {
    auth_core::require_owner_or_admin(user, author_id).map_err(ApiError::from_auth)
}

/// Enforce space-level write permission for the calling user.
///
/// Loads the user's `space_permissions` rows from the DB and delegates to
/// `db::permissions::can_write_to_space`.  Write access requires an explicit
/// per-space role (`author` / `editor` / `space-admin`) in the requested space.
/// A system admin does NOT auto-pass — per the model they need an explicit
/// per-space role too (space creators are auto-granted `space-admin`).
pub(crate) async fn require_space_write(
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
    space_slug: &str,
) -> Result<(), ApiError> {
    require_visible_space(pool, user, space_slug).await?;
    let perms = sakka_db::permissions::list_for_user(pool, user.id).await?;
    if sakka_db::permissions::can_write_to_space(&user.role, &perms, space_slug) {
        #[cfg(test)]
        crate::api::write_after_revocation::check_point(
            "request_policy::require_space_write",
            &user.username,
        )
        .await;
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "no write access to space '{space_slug}'"
        )))
    }
}

/// Hold current personal credential and explicit space writer authority until
/// a post or category mutation commits. The caller keeps this transaction
/// across its final local source change and matching database write.
pub(crate) async fn begin_content_write<'a>(
    pool: &'a sakka_db::Pool,
    headers: &axum::http::HeaderMap,
    is_https: bool,
    user: &auth::AuthUser,
    space: &str,
    post: Option<(&str, &str)>,
) -> Result<sakka_db::Transaction<'a>, ApiError> {
    begin_content_write_for_spaces(pool, headers, is_https, user, space, None, post).await
}

/// Hold current credential and writer grants for both ends of a relocation.
pub(crate) async fn begin_content_write_for_spaces<'a>(
    pool: &'a sakka_db::Pool,
    headers: &axum::http::HeaderMap,
    is_https: bool,
    user: &auth::AuthUser,
    source: &str,
    destination: Option<&str>,
    post: Option<(&str, &str)>,
) -> Result<sakka_db::Transaction<'a>, ApiError> {
    let presenting_hash = presented_credential_hash(headers, is_https);
    let actor = if user.id == 0 {
        sakka_db::grant_authority::GrantActor::GlobalToken
    } else {
        let hash = presenting_hash
            .as_deref()
            .ok_or_else(|| ApiError::from_auth(auth_core::AuthError::InvalidCredentials))?;
        sakka_db::grant_authority::GrantActor::Personal {
            user_id: user.id,
            presenting_hash: hash,
        }
    };
    match sakka_db::content_authority::begin_for_spaces(pool, actor, source, destination, post)
        .await?
    {
        sakka_db::content_authority::BeginContentWrite::Granted(tx) => Ok(tx),
        sakka_db::content_authority::BeginContentWrite::CredentialRevoked => Err(
            ApiError::from_auth(auth_core::AuthError::InvalidCredentials),
        ),
        sakka_db::content_authority::BeginContentWrite::ScopeDenied(denied) => Err(
            ApiError::forbidden(format!("no write access to space '{denied}'")),
        ),
        sakka_db::content_authority::BeginContentWrite::ScopeHidden => {
            Err(ApiError::not_found("Space not found"))
        }
        sakka_db::content_authority::BeginContentWrite::NotOwner => {
            Err(ApiError::forbidden("Post author access required"))
        }
    }
}

/// Enforce that the caller may use a space-agnostic authoring tool — currently
/// the Typst preview compiler, which takes a raw body with no single space to
/// scope against. System admins always qualify; any other user must hold a
/// write role (`author` / `editor` / `space-admin`) in at least one space. A
/// pure reader, or a user invited to nothing, is rejected.
pub(crate) async fn require_any_space_writer(
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
) -> Result<(), ApiError> {
    if user.role == "admin" || sakka_db::permissions::has_any_write_role(pool, user.id).await? {
        #[cfg(test)]
        crate::api::write_after_revocation::check_point(
            "request_policy::require_any_space_writer",
            &user.username,
        )
        .await;
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "requires an author role in at least one space".to_string(),
        ))
    }
}

/// Administer a private space only with an explicit space-admin role.
/// Instance admins retain administration of public and unlisted spaces.
pub(crate) async fn require_space_admin(
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
    space_slug: &str,
) -> Result<(), ApiError> {
    require_visible_space(pool, user, space_slug).await?;
    let public = sakka_db::spaces::get(pool, space_slug)
        .await?
        .is_some_and(|space| space.visibility.is_readable_without_role());
    if (public && user.role == "admin")
        || sakka_db::permissions::has_space_admin_role(pool, user.id, space_slug).await?
    {
        #[cfg(test)]
        crate::api::write_after_revocation::check_point(
            "request_policy::require_space_admin",
            &user.username,
        )
        .await;
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "requires space-admin of '{space_slug}'"
        )))
    }
}

/// Hide private spaces from callers without a recognized membership.
async fn require_visible_space(
    pool: &sakka_db::Pool,
    user: &auth::AuthUser,
    space: &str,
) -> Result<(), ApiError> {
    if let Some(row) = sakka_db::spaces::get(pool, space).await?
        && !row.visibility.is_readable_without_role()
        && sakka_db::permissions::get(pool, user.id, space)
            .await?
            .is_none_or(|permission| access::SpaceRole::from_str(&permission.role).is_none())
    {
        return Err(ApiError::not_found("Space not found"));
    }
    #[cfg(test)]
    crate::api::write_after_revocation::check_point(
        "request_policy::require_visible_space",
        &user.username,
    )
    .await;
    Ok(())
}
