//! Current credential and space grants for local content mutations.
//!
//! The guard holds the content-reference transaction through the caller's
//! source and database writes. Git and build follow-up run after commit.

use anyhow::Result;

use crate::grant_authority::GrantActor;
use crate::{Db, Pool, sq};

/// The authority outcome at the final content-write boundary.
pub enum BeginContentWrite<'a> {
    Granted(sqlx::Transaction<'a, Db>),
    CredentialRevoked,
    ScopeDenied(String),
    ScopeHidden,
    NotOwner,
}

/// Current instance administrator authority for a content-reference write.
pub enum BeginAdminContentWrite<'a> {
    Granted(sqlx::Transaction<'a, Db>),
    CredentialRevoked,
    AuthorityRevoked,
}

/// Hold the presenting administrator's credential and role through a local
/// source mutation. The global token retains its middleware-checked authority.
pub async fn begin_admin<'a>(
    pool: &'a Pool,
    actor: GrantActor<'_>,
) -> Result<BeginAdminContentWrite<'a>> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        crate::grant_authority::GrantStatus::Current => Ok(BeginAdminContentWrite::Granted(tx)),
        crate::grant_authority::GrantStatus::CredentialRevoked => {
            Ok(BeginAdminContentWrite::CredentialRevoked)
        }
        crate::grant_authority::GrantStatus::AuthorityRevoked => {
            Ok(BeginAdminContentWrite::AuthorityRevoked)
        }
    }
}

/// Enter the content-reference write transaction, then check the presenting
/// credential, current space writer grant, and optional post ownership.
/// Lock order is publication queue, user, space, post.
pub async fn begin<'a>(
    pool: &'a Pool,
    actor: GrantActor<'_>,
    space: &str,
    post: Option<(&str, &str)>,
) -> Result<BeginContentWrite<'a>> {
    begin_for_spaces(pool, actor, space, None, post).await
}

/// Check the current credential and both writer grants before relocating
/// content. Distinct space rows are locked by slug to avoid opposite-direction
/// PostgreSQL deadlocks.
pub async fn begin_for_spaces<'a>(
    pool: &'a Pool,
    actor: GrantActor<'_>,
    source: &str,
    destination: Option<&str>,
    post: Option<(&str, &str)>,
) -> Result<BeginContentWrite<'a>> {
    let mut tx = crate::content_references::begin_write(pool).await?;
    let (user_id, is_admin) = match actor {
        GrantActor::GlobalToken => (None, true),
        GrantActor::Personal {
            user_id,
            presenting_hash,
        } => {
            if !crate::users::lock_active_credential(&mut tx, user_id, presenting_hash).await? {
                return Ok(BeginContentWrite::CredentialRevoked);
            }
            let role: String = sqlx::query_scalar(sq("SELECT role FROM users WHERE id=$1"))
                .bind(user_id)
                .fetch_one(&mut *tx)
                .await?;
            (Some(user_id), role == "admin")
        }
    };
    let mut spaces = vec![source];
    if let Some(destination) = destination {
        spaces.push(destination);
    }
    spaces.sort_unstable();
    spaces.dedup();
    for space in spaces {
        let Some(visibility) = crate::grant_authority::lock_space(&mut tx, space).await? else {
            return Ok(BeginContentWrite::ScopeHidden);
        };
        let permission = if let Some(user_id) = user_id {
            sqlx::query_scalar::<_, String>(sq(
                "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug=$2",
            ))
            .bind(user_id)
            .bind(space)
            .fetch_optional(&mut *tx)
            .await?
        } else {
            None
        };
        let private = !matches!(visibility.as_str(), "public" | "unlisted");
        if private
            && !permission.as_deref().is_some_and(|role| {
                matches!(
                    role,
                    "reader" | "author" | "editor" | "space-admin" | "admin"
                )
            })
        {
            return Ok(BeginContentWrite::ScopeHidden);
        }
        if !permission
            .as_deref()
            .is_some_and(crate::permissions::is_write_role)
        {
            return Ok(BeginContentWrite::ScopeDenied(space.into()));
        }
    }
    if let Some((category, slug)) = post {
        #[cfg(feature = "postgres")]
        let sql =
            "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3 FOR UPDATE";
        #[cfg(feature = "sqlite")]
        let sql = "SELECT author_id FROM posts WHERE space=$1 AND category=$2 AND slug=$3";
        let current_author: Option<Option<i64>> = sqlx::query_scalar(sq(sql))
            .bind(source)
            .bind(category)
            .bind(slug)
            .fetch_optional(&mut *tx)
            .await?;
        if !is_admin && current_author != Some(user_id) {
            return Ok(BeginContentWrite::NotOwner);
        }
    }
    Ok(BeginContentWrite::Granted(tx))
}

#[cfg(test)]
mod tests;
