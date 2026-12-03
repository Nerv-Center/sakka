//! Account deletion keeps current actor authority and target protection locked.

use super::{RevokedSubmitKey, delete_user_row, is_last_admin, lock_admin_changes};
use crate::{
    Pool,
    grant_authority::{GrantActor, GrantStatus},
    sq,
};
use anyhow::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizedDelete {
    /// The account is gone, with these submit keys revoked.
    Deleted(Vec<RevokedSubmitKey>),
    LastAdmin,
    TargetMissing,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Delete an account only while the presenting administrator remains current,
/// with the USER_DELETE audit row naming the actor in the same transaction.
/// Operator targets require current operator assignment as well.
pub async fn delete_preserving_admin_authorized(
    pool: &Pool,
    id: i64,
    actor: GrantActor<'_>,
) -> Result<AuthorizedDelete> {
    let mut tx = crate::begin_write(pool).await?;
    lock_admin_changes(&mut tx, sakka_content::dates::now_seconds()).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::CredentialRevoked => return Ok(AuthorizedDelete::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(AuthorizedDelete::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    if !crate::grant_authority::lock_user(&mut tx, id).await? {
        return Ok(AuthorizedDelete::TargetMissing);
    }
    let assigned: bool = sqlx::query_scalar(sq(
        "SELECT EXISTS (SELECT 1 FROM operator_permissions WHERE user_id=$1)",
    ))
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    if assigned
        && crate::grant_authority::current_operator(&mut tx, actor).await? != GrantStatus::Current
    {
        return Ok(AuthorizedDelete::AuthorityRevoked);
    }
    if is_last_admin(&mut tx, id).await? {
        return Ok(AuthorizedDelete::LastAdmin);
    }
    let revoked = delete_user_row(&mut tx, id).await?;
    crate::audit::log_in(
        &mut tx,
        actor.account_id(),
        crate::audit::actions::USER_DELETE,
        Some("user"),
        Some(&id.to_string()),
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(AuthorizedDelete::Deleted(revoked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn operator_target_still_requires_current_operator_assignment() {
        let pool = crate::test_support::pool().await;
        let actor_id =
            super::super::create(&pool, "delete-actor", "hash", super::super::Role::Admin)
                .await
                .unwrap();
        let target_id =
            super::super::create(&pool, "delete-target", "hash", super::super::Role::Admin)
                .await
                .unwrap();
        crate::operators::grant(&pool, target_id).await.unwrap();
        let token = sakka_auth::generate_token();
        crate::sessions::create(&pool, &token, actor_id, 3600)
            .await
            .unwrap();
        let token_hash = sakka_auth::sha256_hex(&token);
        let actor = GrantActor::Personal {
            user_id: actor_id,
            presenting_hash: &token_hash,
        };

        assert_eq!(
            delete_preserving_admin_authorized(&pool, target_id, actor)
                .await
                .unwrap(),
            AuthorizedDelete::AuthorityRevoked
        );
        assert!(
            super::super::find_by_id(&pool, target_id)
                .await
                .unwrap()
                .is_some()
        );

        crate::operators::grant(&pool, actor_id).await.unwrap();
        assert_eq!(
            delete_preserving_admin_authorized(&pool, target_id, actor)
                .await
                .unwrap(),
            AuthorizedDelete::Deleted(Vec::new())
        );
        assert!(
            super::super::find_by_id(&pool, target_id)
                .await
                .unwrap()
                .is_none()
        );
    }
}
