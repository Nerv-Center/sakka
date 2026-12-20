//! Role changes serialize administrator authority, target protection, and
//! credential revocation in one transaction.

use super::{Role, can_manage_target, is_last_admin, lock_admin_changes};
use crate::{
    Db, Pool,
    grant_authority::{GrantActor, GrantStatus},
    sq,
};
use anyhow::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorizedRoleUpdate {
    Applied,
    LastAdmin,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Change a role while preserving at least one administrator. Returns false
/// when this would demote the last administrator. Trusted internal callers use
/// this API; HTTP requests use `update_role_authorized`.
pub async fn update_role(pool: &Pool, id: i64, role: Role) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = pool.begin().await?;
    lock_admin_changes(&mut tx, now).await?;
    if !apply_role_update(&mut tx, id, role, now).await? {
        tx.rollback().await?;
        return Ok(false);
    }
    tx.commit().await?;
    Ok(true)
}

/// Check the presenting administrator in the same transaction as the target
/// role and session changes, and write the ROLE_CHANGE audit row naming the
/// actor in it. Operator identities remain operator-only.
pub async fn update_role_authorized(
    pool: &Pool,
    id: i64,
    role: Role,
    actor: GrantActor<'_>,
) -> Result<AuthorizedRoleUpdate> {
    let now = sakka_content::dates::now_seconds();
    let mut tx = crate::begin_write(pool).await?;
    lock_admin_changes(&mut tx, now).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        GrantStatus::CredentialRevoked => return Ok(AuthorizedRoleUpdate::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(AuthorizedRoleUpdate::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    // Operator assignment changes lock this row too. A target newly assigned
    // as an operator after preflight therefore cannot slip through the write.
    crate::grant_authority::lock_user(&mut tx, id).await?;
    if !can_manage_target(&mut tx, id, actor).await? {
        return Ok(AuthorizedRoleUpdate::AuthorityRevoked);
    }
    if !apply_role_update(&mut tx, id, role, now).await? {
        return Ok(AuthorizedRoleUpdate::LastAdmin);
    }
    crate::audit::log_in(
        &mut tx,
        actor.account_id(),
        crate::audit::actions::ROLE_CHANGE,
        Some("user"),
        Some(&id.to_string()),
        Some(&format!("role changed to {}", role.as_str())),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(AuthorizedRoleUpdate::Applied)
}

async fn apply_role_update(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: i64,
    role: Role,
    now: i64,
) -> Result<bool> {
    if role == Role::User && is_last_admin(tx, id).await? {
        return Ok(false);
    }
    sqlx::query(sq(
        "UPDATE users SET role = $1, updated_at = $2 WHERE id = $3",
    ))
    .bind(role.as_str())
    .bind(now)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    revoke_credentials(tx, id, ApiTokensToRevoke::All).await?;
    Ok(true)
}

pub(super) enum ApiTokensToRevoke {
    All,
    Personal,
}

/// Revoke sessions and the requested API token scopes for the locked user.
pub(super) async fn revoke_credentials(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: i64,
    api_tokens: ApiTokensToRevoke,
) -> Result<()> {
    sqlx::query(sq("DELETE FROM sessions WHERE user_id = $1"))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    let token_sql = match api_tokens {
        ApiTokensToRevoke::All => "DELETE FROM api_tokens WHERE user_id = $1",
        ApiTokensToRevoke::Personal => {
            "DELETE FROM api_tokens WHERE user_id = $1 AND scope = 'user'"
        }
    };
    sqlx::query(sq(token_sql))
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn operator_target_still_requires_a_current_operator() {
        let pool = crate::test_support::pool().await;
        let actor_id = super::super::create(&pool, "role-actor", "hash", Role::Admin)
            .await
            .unwrap();
        let target_id = super::super::create(&pool, "role-target", "hash", Role::Admin)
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
            update_role_authorized(&pool, target_id, Role::User, actor)
                .await
                .unwrap(),
            AuthorizedRoleUpdate::AuthorityRevoked
        );
        assert_eq!(
            super::super::find_by_id(&pool, target_id)
                .await
                .unwrap()
                .unwrap()
                .role,
            "admin"
        );

        crate::operators::grant(&pool, actor_id).await.unwrap();
        assert_eq!(
            update_role_authorized(&pool, target_id, Role::User, actor)
                .await
                .unwrap(),
            AuthorizedRoleUpdate::Applied
        );
    }
}
