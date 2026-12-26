//! Token admission: the presenting credential check and the token insert.

use anyhow::Result;
use sakka_auth::sha256_hex;

use super::{AdmittedToken, Origin, Refusal, SecondFactor, policy_and_firewall, zone_refusal};
use crate::{WriteTransaction, firewall, sq};

/// A token every check allowed, waiting for its insert.
pub(super) struct ClearedToken {
    user_id: i64,
    name: String,
    scope: String,
    expires_at: Option<i64>,
    second_factor: Option<SecondFactor>,
}

impl ClearedToken {
    pub(super) async fn insert(self, tx: &mut WriteTransaction) -> Result<AdmittedToken> {
        let token = uuid::Uuid::new_v4().to_string();
        let now = sakka_content::dates::now_seconds();
        let id = sqlx::query_scalar::<_, i64>(sq("INSERT INTO api_tokens
             (user_id, name, token_hash, scope, created_at, expires_at, second_factor)
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id"))
        .bind(self.user_id)
        .bind(&self.name)
        .bind(sha256_hex(&token))
        .bind(&self.scope)
        .bind(now)
        .bind(self.expires_at)
        .bind(self.second_factor.map(SecondFactor::as_str))
        .fetch_one(&mut ***tx)
        .await?;
        Ok(AdmittedToken {
            id,
            token,
            created_at: now,
        })
    }
}

/// What a token grant asks for.
pub(super) struct Request<'a> {
    pub(super) user_id: i64,
    pub(super) presenting_hash: &'a str,
    pub(super) name: &'a str,
    pub(super) scope: &'a str,
    pub(super) expires_at: Option<i64>,
}

pub(super) async fn clear(
    tx: &mut WriteTransaction,
    fw: firewall::Gate<'_>,
    origin: Origin,
    request: Request<'_>,
) -> Result<Result<ClearedToken, Refusal>> {
    let Request {
        user_id,
        presenting_hash,
        name,
        scope,
        expires_at,
    } = request;
    if !crate::grant_authority::lock_user(tx, user_id).await? {
        return Ok(Err(Refusal::CredentialsChanged));
    }
    let Some((role, second_factor)) = presenting_credential(tx, user_id, presenting_hash).await?
    else {
        return Ok(Err(Refusal::CredentialsChanged));
    };
    let config = match policy_and_firewall(tx, fw, origin).await? {
        Ok(policy) => policy.mac,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let zone = origin.zone();
    let second_factor = second_factor.as_deref().and_then(SecondFactor::parse);
    if let Some(refusal) = zone_refusal(
        config.evaluate(user_id, &role, zone),
        &role,
        zone,
        second_factor,
    ) {
        return Ok(Err(refusal));
    }
    Ok(Ok(ClearedToken {
        user_id,
        name: name.to_owned(),
        scope: scope.to_owned(),
        expires_at,
        // The new token proves no more than the credential that minted it.
        second_factor,
    }))
}

/// The account role and recorded second factor of the active session or
/// personal token `presenting_hash` of `user_id`.
async fn presenting_credential(
    tx: &mut WriteTransaction,
    user_id: i64,
    presenting_hash: &str,
) -> Result<Option<(String, Option<String>)>> {
    let now = sakka_content::dates::now_seconds();
    Ok(
        sqlx::query_as(sq("SELECT u.role, c.second_factor FROM users u JOIN (
           SELECT user_id, second_factor FROM sessions
            WHERE token = $1 AND user_id = $2 AND expires_at > $3
           UNION ALL
           SELECT user_id, second_factor FROM api_tokens
            WHERE token_hash = $1 AND user_id = $2 AND scope = 'user'
              AND (expires_at IS NULL OR expires_at > $3)
         ) c ON c.user_id = u.id
         WHERE u.disabled = FALSE
         LIMIT 1"))
        .bind(presenting_hash)
        .bind(user_id)
        .bind(now)
        .fetch_optional(&mut ***tx)
        .await?,
    )
}
