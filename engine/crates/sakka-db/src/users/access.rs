//! Serialize account access changes with administrator mutations and, in the
//! same commit, revoke every credential the disabled account owns and end the
//! share links it made.

use super::{
    authorized_role::revoke_credentials, can_manage_target, delete_row::revoke_submit_keys,
    is_last_admin, lock_admin_changes,
};
use crate::{
    Pool,
    audit::{self, actions},
    grant_authority::{self, GrantActor, GrantStatus},
    sq,
};
use anyhow::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessUpdate {
    Applied,
    Unchanged,
    NotFound,
    SelfDisable,
    LastAdmin,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Change account access under current administrator authority. Disable
/// revokes the account's sessions, its API tokens of every scope and the submit
/// keys it owns, ends the share links it made and blocks its scheduled posts.
/// Enable leaves them so. Only
/// actual changes advance the site revision and record an audit event.
pub async fn set_disabled_authorized(
    pool: &Pool,
    id: i64,
    disabled: bool,
    actor: GrantActor<'_>,
) -> Result<AccessUpdate> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    lock_admin_changes(&mut tx, now).await?;
    match grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::CredentialRevoked => return Ok(AccessUpdate::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(AccessUpdate::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    if disabled && actor.account_id() == Some(id) {
        return Ok(AccessUpdate::SelfDisable);
    }
    if !grant_authority::lock_user(&mut tx, id).await? {
        return Ok(AccessUpdate::NotFound);
    }
    if !can_manage_target(&mut tx, id, actor).await? {
        return Ok(AccessUpdate::AuthorityRevoked);
    }
    let current_disabled: bool = sqlx::query_scalar(sq("SELECT disabled FROM users WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
    if current_disabled == disabled {
        return Ok(AccessUpdate::Unchanged);
    }
    if disabled && is_last_admin(&mut tx, id).await? {
        return Ok(AccessUpdate::LastAdmin);
    }
    if disabled {
        crate::post_schedules::block_scheduled_in(&mut tx, id, None).await?;
    }

    let revision: i64 = sqlx::query_scalar(sq(
        "UPDATE bootstrap_claim SET access_revision = access_revision + 1
         WHERE id = 1 RETURNING access_revision",
    ))
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(sq(
        "UPDATE users SET disabled = $1, access_revision = $2, updated_at = $3 WHERE id = $4",
    ))
    .bind(disabled)
    .bind(revision)
    .bind(now)
    .bind(id)
    .execute(&mut **tx)
    .await?;

    let action = if disabled {
        revoke_credentials(&mut tx, id).await?;
        revoke_submit_keys(&mut tx, id).await?;
        crate::post_share_links::end_links_of(&mut tx, id).await?;
        actions::USER_DISABLE
    } else {
        actions::USER_ENABLE
    };
    audit::log_in(
        &mut tx,
        actor.account_id(),
        action,
        Some("user"),
        Some(&id.to_string()),
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(AccessUpdate::Applied)
}
