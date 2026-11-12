//! Final authority check for durable permission and invitation grants, and the
//! one read of a user's space grant for the managed post and table source stores.
//!
//! A grant checks the presenting credential and current role inside its write
//! transaction. Space grants serialize with space-permission mutations so a
//! completed revocation cannot be followed by an already admitted grant.
//!
//! Managed writes take a [`GrantActor`], so a request handler cannot reach one
//! without saying what it presented. A read's actor does not fit:
//!
//! ```compile_fail
//! # async fn check(pool: &sakka_db::Pool) {
//! let reader = sakka_db::post_documents::DocumentReader::new(1);
//! let _ = sakka_db::post_documents::tombstone_document(pool, &reader, "post", "1").await;
//! # }
//! ```
//!
//! The same call with a presented credential compiles:
//!
//! ```no_run
//! # async fn check(pool: &sakka_db::Pool) {
//! let actor = sakka_db::grant_authority::GrantActor::Personal {
//!     user_id: 1,
//!     presenting_hash: "hash",
//! };
//! let _ = sakka_db::post_documents::tombstone_document(pool, actor, "post", "1").await;
//! # }
//! ```
//!
//! Only this crate can write on behalf of a stored requester. The engine can name
//! neither the type nor the entry point:
//!
//! ```compile_fail
//! let _ = sakka_db::grant_authority::WriteActor::stored_requester(1);
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::publications::posts::enqueue_scheduled_in;
//! ```
//!
//! A post leaves public reach through a captured removal, which takes a
//! [`GrantActor`]. Retirement has no public entry point of its own:
//!
//! ```compile_fail
//! let _ = sakka_db::publications::posts::retire_public_post;
//! ```
//!
//! A space's Portal, supporting Pages and navigation are captured for publication
//! by [`SpaceWrite`](crate::spaces::authorized_write::SpaceWrite), which keeps the
//! presented credential and the space locked until it commits. None of them has a
//! public entry point without that check:
//!
//! ```compile_fail
//! let _ = sakka_db::publications::enqueue_portal;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::publications::enqueue_space_page;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::publications::enqueue_space_navigation;
//! ```
//!
//! Their drafts are saved through the same writer, so a Page cannot be created,
//! saved or deleted without it:
//!
//! ```compile_fail
//! let _ = sakka_db::space_portals::save_state;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::space_pages::create;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::space_pages::save_state;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::space_pages::delete;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::space_navigation::save_state;
//! ```
//!
//! Instance Pages and sidebars are captured by
//! [`PageWrite`](crate::pages::PageWrite) and
//! [`SidebarWrite`](crate::sidebars::SidebarWrite), which keep the operator's
//! credential and assignment locked until they commit:
//!
//! ```compile_fail
//! let _ = sakka_db::publications::enqueue_page;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::publications::enqueue_sidebar;
//! ```
//!
//! The file watcher records external renames for no user, so
//! `observe_external_rename` takes [`BackgroundWork`] where other managed writes
//! take a credential. A call that names no actor does not compile:
//!
//! ```compile_fail
//! # use sakka_db::post_documents::{PostLocation, observe_external_rename};
//! # async fn check(pool: &sakka_db::Pool, from: &PostLocation, to: &PostLocation) {
//! let _ = observe_external_rename(pool, from, to, "raw").await;
//! # }
//! ```
//!
//! Neither does a call that presents a credential:
//!
//! ```compile_fail
//! # use sakka_db::post_documents::{PostLocation, observe_external_rename};
//! # async fn check(pool: &sakka_db::Pool, from: &PostLocation, to: &PostLocation) {
//! let actor = sakka_db::grant_authority::GrantActor::GlobalToken;
//! let _ = observe_external_rename(pool, actor, from, to, "raw").await;
//! # }
//! ```
//!
//! The compiler does not guarantee that only the watcher calls it. The watcher and
//! the request handlers are one crate, so a handler that names the watcher compiles:
//!
//! ```no_run
//! # use sakka_db::post_documents::{PostLocation, observe_external_rename};
//! # async fn check(pool: &sakka_db::Pool, from: &PostLocation, to: &PostLocation) {
//! let work = sakka_db::grant_authority::BackgroundWork::file_watcher();
//! let _ = observe_external_rename(pool, work, from, to, "raw").await;
//! # }
//! ```

use crate::{Db, sq};
use anyhow::Result;

/// What a request presented for a managed write or a durable grant.
#[derive(Clone, Copy)]
pub enum GrantActor<'a> {
    /// The configured global API token, validated by request middleware, or the
    /// development fallback when none is configured.
    GlobalToken,
    /// A browser session or user-scoped personal API token.
    Personal {
        user_id: i64,
        presenting_hash: &'a str,
    },
}

/// Background work that acts for no user and presents no credential. A write that
/// takes this checks no grant, so a request handler must not name it.
pub struct BackgroundWork(());

impl BackgroundWork {
    /// The file watcher, reporting what it saw on disk.
    pub fn file_watcher() -> Self {
        Self(())
    }
}

/// Why a grant did or did not retain authority at commit time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantStatus {
    Current,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Hold the user row until a security-sensitive write transaction commits.
/// Credential and role changes update this row, so they serialize with the
/// caller's work on both SQLite and PostgreSQL.
pub(crate) async fn lock_user(tx: &mut sqlx::Transaction<'_, Db>, user_id: i64) -> Result<bool> {
    let locked = sqlx::query(sq("UPDATE users SET id=id WHERE id=$1"))
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    Ok(locked.rows_affected() != 0)
}

/// Lock a space until the caller's write transaction commits.
/// SQLite callers use `begin_write`, whose immediate transaction already owns
/// the database write lock. PostgreSQL needs an explicit row lock.
pub(crate) async fn lock_space(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
) -> Result<Option<String>, sqlx::Error> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT visibility FROM spaces WHERE slug=$1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT visibility FROM spaces WHERE slug=$1";
    let visibility: Option<String> = sqlx::query_scalar(sq(sql))
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(visibility)
}

/// Whether a caller holding no grant in `space` must not learn that it exists:
/// the space is missing or private. A readable space answers with a denial.
async fn hidden_without_grant(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
) -> Result<bool, sqlx::Error> {
    let visibility: Option<String> =
        sqlx::query_scalar(sq("SELECT visibility FROM spaces WHERE slug=$1"))
            .bind(space)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(!visibility.is_some_and(|v| matches!(v.as_str(), "public" | "unlisted")))
}

/// The user a managed write acts for, established inside its transaction.
/// Store helpers take this instead of a bare id, so a write helper runs only after
/// its caller has held a presented credential or named a stored requester.
pub(crate) struct WriteActor {
    user_id: i64,
}

impl WriteActor {
    /// Lock the user row and recheck the presented credential. Run this first in
    /// a write: lock order is publication queue, user, space, post. The global
    /// token has no credential to recheck and acts as user 0, which holds no grant.
    pub(crate) async fn hold(
        tx: &mut sqlx::Transaction<'_, Db>,
        actor: GrantActor<'_>,
    ) -> Result<Self, GrantError> {
        match actor {
            GrantActor::GlobalToken => Ok(Self { user_id: 0 }),
            GrantActor::Personal {
                user_id,
                presenting_hash,
            } => match crate::users::lock_active_credential(tx, user_id, presenting_hash).await {
                Ok(true) => Ok(Self { user_id }),
                Ok(false) => Err(GrantError::CredentialRevoked),
                Err(error) => Err(GrantError::Storage(error)),
            },
        }
    }

    /// Background work for a requester recorded earlier. No credential was
    /// presented, so only the current grant and ownership are checked.
    pub(crate) fn stored_requester(user_id: i64) -> Self {
        Self { user_id }
    }

    pub(crate) fn user_id(&self) -> i64 {
        self.user_id
    }
}

/// Why a managed store call stops at its authority check.
pub(crate) enum GrantError {
    /// The credential this request presented is no longer active.
    CredentialRevoked,
    /// No grant, and the space is missing or private. Answer as not found.
    Hidden,
    /// No grant in a readable space, or the caller's own check refused the grant.
    Denied,
    Storage(anyhow::Error),
}

impl From<sqlx::Error> for GrantError {
    fn from(error: sqlx::Error) -> Self {
        Self::Storage(error.into())
    }
}

/// A user's explicit grant in one space, read inside the caller's transaction.
pub(crate) struct SpaceGrant {
    site_role: String,
    space_role: String,
    space_type: String,
}

impl SpaceGrant {
    pub(crate) fn can_write(&self) -> bool {
        crate::permissions::is_write_role(&self.space_role)
    }

    pub(crate) fn is_space_admin(&self) -> bool {
        self.space_role == "space-admin"
    }

    pub(crate) fn is_blog(&self) -> bool {
        self.space_type == "blog"
    }

    /// Ownership or the site administrator role. A post with no owner needs the role.
    pub(crate) fn owns_or_admin(&self, user_id: i64, owner: Option<i64>) -> bool {
        owner == Some(user_id) || self.site_role == "admin"
    }

    /// Write role in a blog space, as the post's owner or a site administrator.
    pub(crate) fn may_write_post(&self, user_id: i64, owner: Option<i64>) -> bool {
        self.can_write() && self.is_blog() && self.owns_or_admin(user_id, owner)
    }
}

/// Read `user_id`'s grant in `space`. The user, space and grant rows are read
/// inside this transaction: PostgreSQL locks them until commit, and SQLite
/// writes begin immediate. Each caller applies its own role checks to the result.
///
/// PostgreSQL takes these row locks in `OF` list order, whatever the join order.
/// The space comes before the grant because a role change locks the space and then
/// writes the grant, and the opposite order deadlocks with it.
pub(crate) async fn space_grant(
    tx: &mut sqlx::Transaction<'_, Db>,
    user_id: i64,
    space: &str,
) -> Result<SpaceGrant, GrantError> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2 FOR SHARE OF u,s,p";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT u.role,p.role,s.space_type FROM users u JOIN space_permissions p ON p.user_id=u.id JOIN spaces s ON s.slug=p.space_slug WHERE u.id=$1 AND p.space_slug=$2";
    let row: Option<(String, String, String)> = sqlx::query_as(sq(sql))
        .bind(user_id)
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
    match row {
        Some((site_role, space_role, space_type)) => Ok(SpaceGrant {
            site_role,
            space_role,
            space_type,
        }),
        None if hidden_without_grant(tx, space).await? => Err(GrantError::Hidden),
        None => Err(GrantError::Denied),
    }
}

/// Check the actor's current grant authority under the same transaction as
/// the grant. `None` means a site-wide grant requiring a system administrator.
pub(crate) async fn current(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: GrantActor<'_>,
    space: Option<&str>,
) -> Result<GrantStatus> {
    let user_id = match actor {
        GrantActor::GlobalToken => None,
        GrantActor::Personal {
            user_id,
            presenting_hash,
        } => {
            if !crate::users::lock_active_credential(tx, user_id, presenting_hash).await? {
                return Ok(GrantStatus::CredentialRevoked);
            }
            Some(user_id)
        }
    };

    let visibility = if let Some(space) = space {
        match lock_space(tx, space).await? {
            Some(visibility) => Some(visibility),
            None => return Ok(GrantStatus::AuthorityRevoked),
        }
    } else {
        None
    };

    let Some(user_id) = user_id else {
        return Ok(
            if visibility
                .as_deref()
                .is_none_or(|v| matches!(v, "public" | "unlisted"))
            {
                GrantStatus::Current
            } else {
                GrantStatus::AuthorityRevoked
            },
        );
    };
    let role: Option<String> = sqlx::query_scalar(sq("SELECT role FROM users WHERE id=$1"))
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
    let is_admin = role.as_deref() == Some("admin");
    let Some(space) = space else {
        return Ok(if is_admin {
            GrantStatus::Current
        } else {
            GrantStatus::AuthorityRevoked
        });
    };
    if is_admin
        && visibility
            .as_deref()
            .is_some_and(|v| matches!(v, "public" | "unlisted"))
    {
        return Ok(GrantStatus::Current);
    }
    let is_space_admin: Option<i64> =
        sqlx::query_scalar(sq("SELECT CAST(1 AS BIGINT) FROM space_permissions
         WHERE user_id=$1 AND space_slug=$2 AND role='space-admin'"))
        .bind(user_id)
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(if is_space_admin.is_some() {
        GrantStatus::Current
    } else {
        GrantStatus::AuthorityRevoked
    })
}

/// Check current site administrator and explicit operator authority while the
/// presenting user's row remains locked for the caller's write transaction.
/// The global API token has no operator assignment.
pub(crate) async fn current_operator(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: GrantActor<'_>,
) -> Result<GrantStatus> {
    match current(tx, actor, None).await? {
        GrantStatus::Current => {}
        revoked => return Ok(revoked),
    }
    let GrantActor::Personal { user_id, .. } = actor else {
        return Ok(GrantStatus::AuthorityRevoked);
    };
    let assigned: bool = sqlx::query_scalar(sq(
        "SELECT EXISTS (SELECT 1 FROM operator_permissions WHERE user_id=$1)",
    ))
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(if assigned {
        GrantStatus::Current
    } else {
        GrantStatus::AuthorityRevoked
    })
}

#[cfg(test)]
mod tests;
