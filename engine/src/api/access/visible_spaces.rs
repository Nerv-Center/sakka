//! The spaces a signed-in user may see by name: listed spaces, and spaces
//! where the user holds a role. Instance admins get no extra spaces. Tag list
//! responses name only these.

use std::collections::HashSet;

use crate::api::ApiError;
use crate::api::auth::AuthUser;

pub(crate) async fn visible_space_slugs(
    pool: &sakka_db::Pool,
    user: &AuthUser,
) -> Result<HashSet<String>, ApiError> {
    let with_role = role_space_slugs(pool, user).await?;
    Ok(sakka_db::spaces::list(pool)
        .await?
        .into_iter()
        .filter(|space| is_visible(space, &with_role))
        .map(|space| space.slug)
        .collect())
}

/// The slugs of the spaces where `user` holds a role.
pub(crate) async fn role_space_slugs(
    pool: &sakka_db::Pool,
    user: &AuthUser,
) -> Result<HashSet<String>, ApiError> {
    Ok(sakka_db::permissions::list_for_user(pool, user.id)
        .await?
        .into_iter()
        .map(|permission| permission.space_slug)
        .collect())
}

/// Whether a user holding roles in `with_role` may see `space` by name.
pub(crate) fn is_visible(space: &sakka_db::spaces::SpaceRow, with_role: &HashSet<String>) -> bool {
    space.visibility.is_listed() || with_role.contains(&space.slug)
}
