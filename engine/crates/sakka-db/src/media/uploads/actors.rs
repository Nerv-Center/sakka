//! Who may claim media filenames: the credential, role and space grants of an
//! upload or a change, read under the locks of the claim's transaction.

use super::ClaimAdmission;
use crate::Db;
use anyhow::Result;
use sqlx::Transaction;

/// Credential presented by a new upload request.
#[derive(Clone, Copy)]
pub enum UploadActor<'a> {
    GlobalToken,
    Personal {
        user_id: i64,
        presenting_hash: &'a str,
    },
}

/// Route policy applied when a user reserves filenames for a media mutation.
#[derive(Clone, Copy)]
pub enum MutationPurpose<'a> {
    /// Delete one file as its uploader or as a current administrator.
    Delete,
    /// An administrator-only batch delete.
    BulkDelete,
    /// Change one file's public/private flag.
    Visibility,
    /// Change one file's alt text, caption, focal point or tags; allowed to
    /// the same callers as `Visibility`.
    Metadata,
    /// Move one file; the destination always needs an explicit space writer.
    Move { destination: &'a str },
    /// An administrator-only move of one file to another storage backend.
    Migrate,
}

pub(super) struct CurrentUploader {
    pub(super) actor: Option<i64>,
    pub(super) admin: bool,
    pub(super) scoped_private: bool,
}

/// Verify the upload credential and current writer grant while the claim's
/// transaction holds the user and space locks. A scoped upload cannot use the
/// global machine token in place of a space member.
pub(super) async fn current_uploader(
    tx: &mut Transaction<'_, Db>,
    actor: UploadActor<'_>,
    filename: &str,
) -> Result<std::result::Result<CurrentUploader, ClaimAdmission>> {
    let scope = filename.split_once('/').map(|(space, _)| space);
    let UploadActor::Personal {
        user_id,
        presenting_hash,
    } = actor
    else {
        return Ok(match scope {
            None => Ok(CurrentUploader {
                actor: None,
                admin: true,
                scoped_private: false,
            }),
            Some(_) => Err(ClaimAdmission::ScopeDenied),
        });
    };
    if !crate::users::lock_active_credential(tx, user_id, presenting_hash).await? {
        return Ok(Err(ClaimAdmission::CredentialRevoked));
    }
    let role: String = sqlx::query_scalar(crate::sq("SELECT role FROM users WHERE id=$1"))
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await?;
    let admin = role == "admin";
    if let Some(space) = scope {
        let Some(visibility) = crate::grant_authority::lock_space(tx, space).await? else {
            return Ok(Err(ClaimAdmission::ScopeHidden));
        };
        let permission: Option<String> = sqlx::query_scalar(crate::sq(
            "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug=$2",
        ))
        .bind(user_id)
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
        let private = !matches!(visibility.as_str(), "public" | "unlisted");
        if private
            && !permission.as_deref().is_some_and(|role| {
                matches!(
                    role,
                    "reader" | "author" | "editor" | "space-admin" | "admin"
                )
            })
        {
            return Ok(Err(ClaimAdmission::ScopeHidden));
        }
        if !permission
            .as_deref()
            .is_some_and(crate::permissions::is_write_role)
        {
            return Ok(Err(ClaimAdmission::ScopeDenied));
        }
        return Ok(Ok(CurrentUploader {
            actor: Some(user_id),
            admin,
            scoped_private: private,
        }));
    }
    if !admin {
        let writer: Option<i64> = sqlx::query_scalar(crate::sq(
            "SELECT CAST(1 AS BIGINT) FROM space_permissions
             WHERE user_id=$1 AND role IN ('author','editor','space-admin') LIMIT 1",
        ))
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
        if writer.is_none() {
            return Ok(Err(ClaimAdmission::ScopeDenied));
        }
    }
    Ok(Ok(CurrentUploader {
        actor: Some(user_id),
        admin,
        scoped_private: false,
    }))
}

/// Recheck the actor and every affected scope before a durable media claim is
/// reserved. The caller has already performed friendly handler-level checks;
/// this check decides whether the mutation may cross the persistence boundary.
pub(super) async fn current_mutator(
    tx: &mut Transaction<'_, Db>,
    actor: crate::grant_authority::GrantActor<'_>,
    purpose: MutationPurpose<'_>,
    names: &[String],
) -> Result<std::result::Result<(Option<i64>, bool), ClaimAdmission>> {
    let actor_id = match actor {
        crate::grant_authority::GrantActor::GlobalToken => None,
        crate::grant_authority::GrantActor::Personal {
            user_id,
            presenting_hash,
        } => {
            if !crate::users::lock_active_credential(tx, user_id, presenting_hash).await? {
                return Ok(Err(ClaimAdmission::CredentialRevoked));
            }
            Some(user_id)
        }
    };
    let is_admin = if let Some(user_id) = actor_id {
        let role: String = sqlx::query_scalar(crate::sq("SELECT role FROM users WHERE id=$1"))
            .bind(user_id)
            .fetch_one(&mut **tx)
            .await?;
        role == "admin"
    } else {
        true
    };
    if matches!(
        purpose,
        MutationPurpose::BulkDelete | MutationPurpose::Move { .. } | MutationPurpose::Migrate
    ) && !is_admin
    {
        return Ok(Err(ClaimAdmission::ScopeDenied));
    }
    if matches!(
        purpose,
        MutationPurpose::Visibility | MutationPurpose::Metadata
    ) && actor_id.is_none()
    {
        return Ok(Err(ClaimAdmission::CredentialRevoked));
    }

    let mut bypass_owner = is_admin;
    for name in names {
        if let Some((space, _)) = name.split_once('/') {
            let Some(visibility) = crate::grant_authority::lock_space(tx, space).await? else {
                return Ok(Err(ClaimAdmission::ScopeHidden));
            };
            let private_space = !matches!(visibility.as_str(), "public" | "unlisted");
            let private_media: Option<bool> =
                sqlx::query_scalar(crate::sq("SELECT is_private FROM media WHERE filename=$1"))
                    .bind(name)
                    .fetch_optional(&mut **tx)
                    .await?;
            let destination =
                matches!(purpose, MutationPurpose::Move { destination } if name == destination);
            let needs_writer = matches!(
                purpose,
                MutationPurpose::Visibility | MutationPurpose::Metadata
            ) || destination
                || !is_admin
                || private_space
                || private_media.unwrap_or(false);
            if needs_writer {
                let Some(user_id) = actor_id else {
                    return Ok(Err(if private_space {
                        ClaimAdmission::ScopeHidden
                    } else {
                        ClaimAdmission::ScopeDenied
                    }));
                };
                let permission: Option<String> = sqlx::query_scalar(crate::sq(
                    "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug=$2",
                ))
                .bind(user_id)
                .bind(space)
                .fetch_optional(&mut **tx)
                .await?;
                if private_space
                    && !permission.as_deref().is_some_and(|role| {
                        matches!(
                            role,
                            "reader" | "author" | "editor" | "space-admin" | "admin"
                        )
                    })
                {
                    return Ok(Err(ClaimAdmission::ScopeHidden));
                }
                if !permission
                    .as_deref()
                    .is_some_and(crate::permissions::is_write_role)
                {
                    return Ok(Err(ClaimAdmission::ScopeDenied));
                }
            }
            if matches!(
                purpose,
                MutationPurpose::Visibility | MutationPurpose::Metadata
            ) {
                bypass_owner = true;
            }
        } else if matches!(
            purpose,
            MutationPurpose::Visibility | MutationPurpose::Metadata
        ) {
            let owner: Option<i64> =
                sqlx::query_scalar(crate::sq("SELECT uploaded_by FROM media WHERE filename=$1"))
                    .bind(name)
                    .fetch_optional(&mut **tx)
                    .await?
                    .flatten();
            if owner != actor_id {
                return Ok(Err(ClaimAdmission::ScopeDenied));
            }
            bypass_owner = false;
        }
    }
    Ok(Ok((actor_id, bypass_owner)))
}
