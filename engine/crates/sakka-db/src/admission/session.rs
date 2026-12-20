//! Session admission: the proof checks and the session insert.

use anyhow::Result;
use sakka_auth::{
    mac::{MacDecision, MfaRequirement},
    sha256_hex,
};

use super::{
    AdmittedSession, FirstFactor, Origin, Proof, Refusal, SETUP_TOKEN_SESSION_SECS, SecondFactor,
    policy_and_firewall, zone_refusal,
};
use crate::{WriteTransaction, firewall, sq};

/// A session every check allowed, waiting for its insert.
pub(super) struct ClearedSession {
    user_id: i64,
    ttl_secs: i64,
    second_factor: Option<SecondFactor>,
    /// The client address, for the `USER_LOGIN` row.
    client: Option<String>,
}

impl ClearedSession {
    pub(super) async fn insert(self, tx: &mut WriteTransaction) -> Result<AdmittedSession> {
        let token = sakka_auth::generate_token();
        let now = sakka_content::dates::now_seconds();
        sqlx::query(sq("INSERT INTO sessions
             (token, created_at, expires_at, user_id, second_factor)
             VALUES ($1, $2, $3, $4, $5)"))
        .bind(sha256_hex(&token))
        .bind(now)
        .bind(now + self.ttl_secs)
        .bind(self.user_id)
        .bind(self.second_factor.map(SecondFactor::as_str))
        .execute(&mut ***tx)
        .await?;
        crate::audit::log_in(
            tx,
            Some(self.user_id),
            crate::audit::actions::USER_LOGIN,
            None,
            None,
            None,
            self.client.as_deref(),
        )
        .await?;
        Ok(AdmittedSession {
            token,
            user_id: self.user_id,
            ttl_secs: self.ttl_secs,
        })
    }
}

pub(super) async fn clear(
    tx: &mut WriteTransaction,
    fw: firewall::Gate<'_>,
    origin: Origin,
    proof: Proof<'_>,
    ttl_secs: i64,
    access_revision: i64,
) -> Result<Result<ClearedSession, Refusal>> {
    let zone = origin.zone();
    let (user_id, role) = match proof {
        Proof::Password {
            user_id,
            password_hash,
            role,
        }
        | Proof::Passkey {
            user_id,
            password_hash,
            role,
            ..
        }
        | Proof::Totp {
            user_id,
            password_hash,
            role,
            ..
        }
        | Proof::SetupToken {
            user_id,
            password_hash,
            role,
        } => {
            if !lock_unchanged_account(tx, user_id, password_hash, role, access_revision).await? {
                return Ok(Err(Refusal::CredentialsChanged));
            }
            (user_id, role.to_owned())
        }
        Proof::Oidc { user_id, .. } => match lock_account_role(tx, user_id, access_revision).await?
        {
            Some(role) => (user_id, role),
            None => return Ok(Err(Refusal::CredentialsChanged)),
        },
    };
    let config = match policy_and_firewall(tx, fw, origin).await? {
        Ok(policy) => policy.mac,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let configured = config.evaluate(user_id, &role, zone);

    let (second_factor, ttl_secs) = match proof {
        Proof::Password { .. } => {
            if let Some(refusal) = zone_refusal(configured.clone(), &role, zone, None) {
                return Ok(Err(refusal));
            }
            // An enrolled authenticator is asked for unless the zone is exempt.
            let exempt = sakka_auth::mac::enforce_admin_nonlocal_mfa(configured, &role, zone)
                == MacDecision::Allow(MfaRequirement::Exempt);
            if !exempt && totp_secret(tx, user_id).await?.is_some() {
                return Ok(Err(Refusal::MfaRequired));
            }
            (None, ttl_secs)
        }
        Proof::Passkey {
            credential_id_hex, ..
        } => {
            if !passkey_present(tx, user_id, credential_id_hex).await? {
                return Ok(Err(Refusal::FactorRemoved));
            }
            if let Some(refusal) = zone_refusal(configured, &role, zone, None) {
                return Ok(Err(refusal));
            }
            (None, ttl_secs)
        }
        Proof::Oidc {
            provider, subject, ..
        } => {
            if let Some(refusal) = zone_refusal(configured, &role, zone, None) {
                return Ok(Err(refusal));
            }
            if !oidc_link_present(tx, user_id, provider, subject).await? {
                return Ok(Err(Refusal::FactorRemoved));
            }
            (None, ttl_secs)
        }
        Proof::Totp {
            first,
            secret,
            code,
            ..
        } => {
            if let Some(refusal) = zone_refusal(configured, &role, zone, Some(SecondFactor::Totp)) {
                return Ok(Err(refusal));
            }
            let first_current = match first {
                FirstFactor::Password => true,
                FirstFactor::Passkey { credential_id_hex } => {
                    passkey_present(tx, user_id, credential_id_hex).await?
                }
                FirstFactor::Oidc { provider, subject } => {
                    oidc_link_present(tx, user_id, provider, subject).await?
                }
            };
            if !first_current {
                return Ok(Err(Refusal::FactorRemoved));
            }
            if totp_secret(tx, user_id).await?.as_deref() != Some(secret) {
                return Ok(Err(Refusal::CredentialsChanged));
            }
            if !claim_totp_code(tx, user_id, secret, code).await? {
                return Ok(Err(Refusal::CodeReplayed));
            }
            (Some(SecondFactor::Totp), ttl_secs)
        }
        Proof::SetupToken { .. } => {
            if let Some(refusal) =
                zone_refusal(configured, &role, zone, Some(SecondFactor::SetupToken))
            {
                return Ok(Err(refusal));
            }
            (
                Some(SecondFactor::SetupToken),
                ttl_secs.min(SETUP_TOKEN_SESSION_SECS),
            )
        }
    };
    Ok(Ok(ClearedSession {
        user_id,
        ttl_secs,
        second_factor,
        client: origin.client().map(|ip| ip.to_string()),
    }))
}

/// Lock the user row while its password hash and role are still the ones the
/// caller verified and the account has allowed sign-in since the flow started.
async fn lock_unchanged_account(
    tx: &mut WriteTransaction,
    user_id: i64,
    password_hash: &str,
    role: &str,
    access_revision: i64,
) -> Result<bool> {
    let matched = sqlx::query(sq(
        "UPDATE users SET id=id WHERE id=$1 AND password_hash=$2 AND role=$3
         AND disabled=FALSE AND access_revision<=$4",
    ))
    .bind(user_id)
    .bind(password_hash)
    .bind(role)
    .bind(access_revision)
    .execute(&mut ***tx)
    .await?;
    Ok(matched.rows_affected() != 0)
}

/// Lock the user row and read its current role if sign-in is still allowed.
async fn lock_account_role(
    tx: &mut WriteTransaction,
    user_id: i64,
    access_revision: i64,
) -> Result<Option<String>> {
    if !crate::grant_authority::lock_user(tx, user_id).await? {
        return Ok(None);
    }
    Ok(sqlx::query_scalar(sq(
        "SELECT role FROM users WHERE id=$1 AND disabled=FALSE AND access_revision<=$2",
    ))
    .bind(user_id)
    .bind(access_revision)
    .fetch_optional(&mut ***tx)
    .await?)
}

async fn totp_secret(tx: &mut WriteTransaction, user_id: i64) -> Result<Option<String>> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT secret FROM user_totp WHERE user_id=$1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT secret FROM user_totp WHERE user_id=$1";
    Ok(sqlx::query_scalar(sq(sql))
        .bind(user_id)
        .fetch_optional(&mut ***tx)
        .await?)
}

async fn passkey_present(
    tx: &mut WriteTransaction,
    user_id: i64,
    credential_id_hex: &str,
) -> Result<bool> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT id FROM passkeys WHERE cred_id=$1 AND user_id=$2 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT id FROM passkeys WHERE cred_id=$1 AND user_id=$2";
    let row: Option<i64> = sqlx::query_scalar(sq(sql))
        .bind(credential_id_hex)
        .bind(user_id)
        .fetch_optional(&mut ***tx)
        .await?;
    Ok(row.is_some())
}

async fn oidc_link_present(
    tx: &mut WriteTransaction,
    user_id: i64,
    provider: &str,
    subject: &str,
) -> Result<bool> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT id FROM oidc_identities
               WHERE provider=$1 AND subject=$2 AND user_id=$3 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT id FROM oidc_identities WHERE provider=$1 AND subject=$2 AND user_id=$3";
    let row: Option<i64> = sqlx::query_scalar(sq(sql))
        .bind(provider)
        .bind(subject)
        .bind(user_id)
        .fetch_optional(&mut ***tx)
        .await?;
    Ok(row.is_some())
}

/// Record `code` as used. False when this account already redeemed it while
/// it was valid.
async fn claim_totp_code(
    tx: &mut WriteTransaction,
    user_id: i64,
    secret: &str,
    code: &str,
) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    sqlx::query(sq("DELETE FROM totp_code_claims WHERE used_at < $1"))
        .bind(now - 180)
        .execute(&mut ***tx)
        .await?;
    // The enrolled secret supplies entropy to this digest; a six-digit code
    // alone is enumerable and must not be stored or hashed without the secret.
    let code_hash = sha256_hex(&format!("totp-code-v1:{}:{secret}:{code}", secret.len()));
    let claim = sqlx::query(sq(
        "INSERT INTO totp_code_claims (user_id, code_hash, used_at)
         VALUES ($1, $2, $3) ON CONFLICT(user_id, code_hash) DO NOTHING",
    ))
    .bind(user_id)
    .bind(code_hash)
    .bind(now)
    .execute(&mut ***tx)
    .await?;
    Ok(claim.rows_affected() != 0)
}
