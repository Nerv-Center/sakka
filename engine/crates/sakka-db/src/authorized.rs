//! One opener for a write that must not outlive the authority it was
//! admitted with.
//!
//! [`begin`] opens a write transaction, locks the presenting user's row and
//! rechecks the presented credential and the authority a route requires
//! ([`Scope`]) inside it. A credential or role revocation updates that row, so
//! it waits for the write to commit, and a write opened after the revocation
//! sees it and is refused. The caller does every database write of the request
//! through the returned [`Authorized`] and commits it last.
//!
//! [`Authorized`] keeps its transaction private, so only [`begin`] makes one:
//!
//! ```compile_fail
//! # async fn forge(pool: &sakka_db::Pool) {
//! let tx = sakka_db::begin_write(pool).await.unwrap();
//! let _ = sakka_db::authorized::Authorized { tx, user_id: None };
//! # }
//! ```
//!
//! Store functions that a route reaches only through this opener take
//! `&mut Authorized` instead of the pool:
//!
//! ```compile_fail
//! # async fn unblock(pool: &sakka_db::Pool) {
//! let _ = sakka_db::honeypot::unblock(pool, "192.0.2.1").await;
//! # }
//! ```
//!
//! What it does not do: hold anything outside the database. File, git and
//! network work that must not happen after a revocation runs while the
//! transaction is open, or after it commits, as each caller decides.

use crate::grant_authority::{self, GrantActor, GrantError, GrantStatus};
use crate::{Pool, sq};
use anyhow::Result;

/// The authority a write requires, chosen by the route's declared level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope<'a> {
    /// The presenting credential only. The global token owns no user data
    /// and is refused.
    Credential,
    /// A current site administrator.
    Admin,
    /// A current site administrator with an operator assignment.
    Operator,
    /// A current site administrator who may administer this space: any
    /// public or unlisted space, and a private space only with an explicit
    /// space-admin role.
    AdminOfSpace(&'a str),
    /// The space-admin role in this space, or a site administrator in a
    /// public or unlisted space.
    SpaceAdmin(&'a str),
    /// An explicit write role in this space.
    SpaceWriter(&'a str),
}

/// The result of [`begin`].
pub enum Begin {
    Granted(Authorized),
    /// The presented session or token no longer exists.
    CredentialRevoked,
    /// The credential is current but the authority the scope needs is gone.
    AuthorityRevoked,
    /// The scope's space is missing, or private without a grant the caller
    /// may see it through. Answer as not found.
    Hidden,
}

/// A write transaction holding current authority for one scope.
pub struct Authorized {
    tx: crate::WriteTransaction,
    user_id: Option<i64>,
}

/// Open a write transaction and check `actor`'s authority for `scope` in it.
pub async fn begin(pool: &Pool, actor: GrantActor<'_>, scope: Scope<'_>) -> Result<Begin> {
    let tx = crate::begin_write(pool).await?;
    check(tx, actor, scope).await
}

/// [`begin`] for a write to posts and their access, which publication
/// captures read. The publication queue is locked before the user and the
/// space, the order every content write takes.
pub async fn begin_content(pool: &Pool, actor: GrantActor<'_>, scope: Scope<'_>) -> Result<Begin> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    check(tx, actor, scope).await
}

async fn check(
    mut tx: crate::WriteTransaction,
    actor: GrantActor<'_>,
    scope: Scope<'_>,
) -> Result<Begin> {
    let user_id = match actor {
        GrantActor::GlobalToken => None,
        GrantActor::Personal { user_id, .. } => Some(user_id),
    };
    let decision = match scope {
        Scope::Credential => credential(&mut tx, actor).await?,
        Scope::Admin => from_status(grant_authority::current(&mut tx, actor, None).await?),
        Scope::Operator => from_status(grant_authority::current_operator(&mut tx, actor).await?),
        Scope::AdminOfSpace(space) => {
            match from_status(grant_authority::current(&mut tx, actor, None).await?) {
                Decision::Granted => administer_space(&mut tx, user_id, space).await?,
                refused => refused,
            }
        }
        Scope::SpaceAdmin(space) => space_admin(&mut tx, actor, space).await?,
        Scope::SpaceWriter(space) => space_writer(&mut tx, actor, space).await?,
    };
    Ok(match decision {
        Decision::Granted => Begin::Granted(Authorized { tx, user_id }),
        Decision::CredentialRevoked => Begin::CredentialRevoked,
        Decision::AuthorityRevoked => Begin::AuthorityRevoked,
        Decision::Hidden => Begin::Hidden,
    })
}

enum Decision {
    Granted,
    CredentialRevoked,
    AuthorityRevoked,
    Hidden,
}

fn from_status(status: GrantStatus) -> Decision {
    match status {
        GrantStatus::Current => Decision::Granted,
        GrantStatus::CredentialRevoked => Decision::CredentialRevoked,
        GrantStatus::AuthorityRevoked => Decision::AuthorityRevoked,
    }
}

async fn credential(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    actor: GrantActor<'_>,
) -> Result<Decision> {
    Ok(match actor {
        GrantActor::GlobalToken => Decision::AuthorityRevoked,
        GrantActor::Personal {
            user_id,
            presenting_hash,
        } => {
            if crate::users::lock_active_credential(tx, user_id, presenting_hash).await? {
                Decision::Granted
            } else {
                Decision::CredentialRevoked
            }
        }
    })
}

/// The space rule of a site administrator's write, after `current` passed.
/// The space lock serializes privacy and membership changes with it.
async fn administer_space(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: Option<i64>,
    space: &str,
) -> Result<Decision> {
    let Some(visibility) = grant_authority::lock_space(tx, space).await? else {
        return Ok(Decision::Hidden);
    };
    if readable_without_role(&visibility) {
        return Ok(Decision::Granted);
    }
    let Some(user_id) = user_id else {
        return Ok(Decision::Hidden);
    };
    Ok(if has_space_admin_role(tx, user_id, space).await? {
        Decision::Granted
    } else {
        Decision::Hidden
    })
}

async fn space_admin(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    actor: GrantActor<'_>,
    space: &str,
) -> Result<Decision> {
    let user_id = match hold(tx, actor).await? {
        Ok(user_id) => user_id,
        Err(refused) => return Ok(refused),
    };
    let Some(visibility) = grant_authority::lock_space(tx, space).await? else {
        return Ok(Decision::Hidden);
    };
    let public = readable_without_role(&visibility);
    let Some(user_id) = user_id else {
        // The global token acts as a site administrator and holds no role.
        return Ok(if public {
            Decision::Granted
        } else {
            Decision::Hidden
        });
    };
    if public && site_role(tx, user_id).await?.as_deref() == Some("admin") {
        return Ok(Decision::Granted);
    }
    match grant_authority::space_grant(tx, user_id, space).await {
        Ok(grant) if grant.is_space_admin() => Ok(Decision::Granted),
        Ok(_) | Err(GrantError::Denied) => Ok(Decision::AuthorityRevoked),
        Err(GrantError::Hidden) => Ok(Decision::Hidden),
        Err(GrantError::CredentialRevoked) => Ok(Decision::CredentialRevoked),
        Err(GrantError::Storage(error)) => Err(error),
    }
}

async fn space_writer(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    actor: GrantActor<'_>,
    space: &str,
) -> Result<Decision> {
    let user_id = match hold(tx, actor).await? {
        // The global token holds no space role.
        Ok(user_id) => user_id.unwrap_or(0),
        Err(refused) => return Ok(refused),
    };
    match grant_authority::space_grant(tx, user_id, space).await {
        Ok(grant) if grant.can_write() => Ok(Decision::Granted),
        Ok(_) | Err(GrantError::Denied) => Ok(Decision::AuthorityRevoked),
        Err(GrantError::Hidden) => Ok(Decision::Hidden),
        Err(GrantError::CredentialRevoked) => Ok(Decision::CredentialRevoked),
        Err(GrantError::Storage(error)) => Err(error),
    }
}

/// Lock the user row and recheck a personal credential. `Ok(None)` is the
/// global token.
async fn hold(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    actor: GrantActor<'_>,
) -> Result<std::result::Result<Option<i64>, Decision>> {
    match actor {
        GrantActor::GlobalToken => Ok(Ok(None)),
        GrantActor::Personal {
            user_id,
            presenting_hash,
        } => Ok(
            if crate::users::lock_active_credential(tx, user_id, presenting_hash).await? {
                Ok(Some(user_id))
            } else {
                Err(Decision::CredentialRevoked)
            },
        ),
    }
}

fn readable_without_role(visibility: &str) -> bool {
    matches!(visibility, "public" | "unlisted")
}

async fn site_role(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: i64,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(sq("SELECT role FROM users WHERE id=$1"))
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?)
}

async fn has_space_admin_role(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    user_id: i64,
    space: &str,
) -> Result<bool> {
    Ok(
        sqlx::query_scalar(sq("SELECT EXISTS (SELECT 1 FROM space_permissions
         WHERE user_id=$1 AND space_slug=$2 AND role='space-admin')"))
        .bind(user_id)
        .bind(space)
        .fetch_one(&mut **tx)
        .await?,
    )
}

impl Authorized {
    /// The acting user, or `None` for the global token.
    pub fn user_id(&self) -> Option<i64> {
        self.user_id
    }

    /// Whether the account this write was opened for is a site administrator,
    /// read under the user-row lock [`begin`] took. The global token is one.
    pub async fn is_admin(&mut self) -> Result<bool> {
        match self.user_id {
            None => Ok(true),
            Some(id) => Ok(site_role(&mut self.tx, id).await?.as_deref() == Some("admin")),
        }
    }

    /// The PostgreSQL backend process running this transaction.
    #[cfg(all(feature = "postgres", feature = "test-support"))]
    pub async fn backend_pid(&mut self) -> Result<i32> {
        Ok(sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut **self.tx)
            .await?)
    }

    /// Record an audit row in this transaction, so it commits with the write
    /// it describes or not at all.
    pub async fn audit(
        &mut self,
        action: &str,
        resource_type: Option<&str>,
        resource_id: Option<&str>,
        detail: Option<&str>,
    ) -> Result<()> {
        let user_id = self.user_id;
        crate::audit::log_in(
            &mut self.tx,
            user_id,
            action,
            resource_type,
            resource_id,
            detail,
            None,
        )
        .await
    }

    /// Enlist journaled files in this transaction.
    pub async fn record_filesystem_mutation(
        &mut self,
        id: &str,
    ) -> Result<crate::filesystem_mutations::Receipt> {
        crate::filesystem_mutations::record(&mut self.tx, id).await
    }

    pub async fn commit(self) -> Result<()> {
        self.tx.commit().await?;
        Ok(())
    }

    pub(crate) fn tx(&mut self) -> &mut crate::WriteTransaction {
        &mut self.tx
    }
}

#[cfg(test)]
mod tests;
