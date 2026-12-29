//! The caller's standing in one space, resolved once per request.
//!
//! [`SpaceScope::resolve`] answers a space that
//! does not exist and a private space the caller holds no role in with the
//! same [`space_hidden`] error, so no route can tell the two apart. Role
//! checks on a resolved scope ([`SpaceScope::require`]) answer 403 only for a
//! space the caller can already see.
//!
//! Every per-space role, including the legacy `admin` row value, is read
//! through [`SpaceRole::from_str`]. A system admin gets no role from the
//! system tier, except administration of a space readable without a role.

use crate::api::ApiError;
use crate::api::access::SpaceRole;
use crate::api::auth::AuthUser;

/// What a route needs from the space it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    Read,
    Write,
    Admin,
}

/// The one answer for a space the caller may not learn about.
pub(crate) fn space_hidden() -> ApiError {
    ApiError::not_found("Space not found")
}

/// A space the caller can see, with the caller's role in it.
#[derive(Debug)]
pub(crate) struct SpaceScope {
    slug: String,
    readable_without_role: bool,
    role: Option<SpaceRole>,
    system_admin: bool,
}

impl SpaceScope {
    /// Resolve `slug` for `user` (`None` for an anonymous caller).
    pub(crate) async fn resolve(
        pool: &sakka_db::Pool,
        user: Option<&AuthUser>,
        slug: &str,
    ) -> Result<SpaceScope, ApiError> {
        Self::lookup(pool, user, slug)
            .await?
            .ok_or_else(space_hidden)
    }

    /// [`SpaceScope::resolve`] for callers that skip a hidden space instead
    /// of failing: `None` for a missing space and a private one alike.
    pub(crate) async fn lookup(
        pool: &sakka_db::Pool,
        user: Option<&AuthUser>,
        slug: &str,
    ) -> Result<Option<SpaceScope>, ApiError> {
        let Some(space) = sakka_db::spaces::get(pool, slug)
            .await
            .map_err(|e| ApiError::internal_fault(format!("space lookup failed: {e}")))?
        else {
            return Ok(None);
        };
        let permission = match user {
            Some(user) => sakka_db::permissions::get(pool, user.id, slug)
                .await
                .map_err(|e| ApiError::internal_fault(format!("permissions lookup failed: {e}")))?,
            None => None,
        };
        let scope = Self::from_facts(user, slug, Some(space), permission);
        #[cfg(test)]
        if scope.is_some()
            && let Some(user) = user
        {
            crate::api::write_after_revocation::check_point(
                "access::SpaceScope::resolve",
                &user.username,
            )
            .await;
        }
        Ok(scope)
    }

    /// Resolve already-read facts, including those from a request's log transaction.
    pub(super) fn from_facts(
        user: Option<&AuthUser>,
        slug: &str,
        space: Option<sakka_db::spaces::SpaceRow>,
        permission: Option<sakka_db::permissions::SpacePermission>,
    ) -> Option<Self> {
        let readable_without_role = space?.visibility.is_readable_without_role();
        let role = permission.and_then(|permission| SpaceRole::from_str(&permission.role));
        if !readable_without_role && role.is_none() {
            return None;
        }
        Some(Self {
            slug: slug.to_owned(),
            readable_without_role,
            role,
            system_admin: user.is_some_and(crate::api::access::is_system_admin),
        })
    }

    /// Check `need` against the resolved role. Read always passes: a resolved
    /// scope is a space the caller can read.
    pub(crate) fn require(&self, need: Need) -> Result<(), ApiError> {
        match need {
            Need::Read => Ok(()),
            Need::Write
                if self
                    .role
                    .is_some_and(|role| role.at_least(SpaceRole::Author)) =>
            {
                Ok(())
            }
            Need::Write => Err(ApiError::forbidden(format!(
                "no write access to space '{}'",
                self.slug
            ))),
            Need::Admin
                if (self.readable_without_role && self.system_admin)
                    || self.role == Some(SpaceRole::SpaceAdmin) =>
            {
                Ok(())
            }
            Need::Admin => Err(ApiError::forbidden(format!(
                "requires space-admin of '{}'",
                self.slug
            ))),
        }
    }

    /// Whether anyone may read the space, signed in or not.
    pub(crate) fn readable_without_role(&self) -> bool {
        self.readable_without_role
    }

    /// Private media in the space: any role in a private space, a write role
    /// in a public or unlisted one.
    pub(crate) fn may_read_private_media(&self) -> bool {
        if self.readable_without_role {
            self.role
                .is_some_and(|role| role.at_least(SpaceRole::Author))
        } else {
            self.role.is_some()
        }
    }
}
