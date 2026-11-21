//! Admits passkey sessions only while the verified key and network policy remain current.

use super::{Pool, Result, sha256_hex};
use sakka_auth::{
    NetworkZone,
    mac::{MacDecision, MfaRequirement},
};

/// Result of checking the verified passkey, account, and network policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasskeySessionOutcome {
    Created,
    CredentialsChanged,
    PasskeyRemoved,
    ZoneDenied,
    MfaRequired,
}

/// Insert a passkey session only when its verified account and key still exist.
///
/// The user write lock serializes password changes, then the shared policy
/// lock orders this transaction with MAC writes. The passkey row lock prevents
/// a concurrent deletion from committing between the check and insertion.
pub async fn create_if_passkey_current(
    pool: &Pool,
    token: &str,
    user_id: i64,
    password_hash: &str,
    role: &str,
    credential_id_hex: &str,
    zone: NetworkZone,
    ttl_secs: i64,
) -> Result<PasskeySessionOutcome> {
    let mut tx = pool.begin().await?;
    let matched = sqlx::query(crate::sq(
        "UPDATE users SET id=id WHERE id=$1 AND password_hash=$2 AND role=$3",
    ))
    .bind(user_id)
    .bind(password_hash)
    .bind(role)
    .execute(&mut *tx)
    .await?;
    if matched.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(PasskeySessionOutcome::CredentialsChanged);
    }
    anyhow::ensure!(
        crate::users::registration_policy_row_in(&mut tx)
            .await?
            .is_some(),
        "missing registration policy lock row"
    );
    let config = crate::mac::load_config_in(&mut tx).await?;
    let decision = sakka_auth::mac::enforce_admin_nonlocal_mfa(
        config.evaluate(user_id, role, zone),
        role,
        zone,
    );

    #[cfg(feature = "postgres")]
    let passkey_sql =
        crate::sq("SELECT id FROM passkeys WHERE cred_id=$1 AND user_id=$2 FOR UPDATE");
    #[cfg(feature = "sqlite")]
    let passkey_sql = crate::sq("SELECT id FROM passkeys WHERE cred_id=$1 AND user_id=$2");
    let credential_row: Option<i64> = sqlx::query_scalar(passkey_sql)
        .bind(credential_id_hex)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
    if credential_row.is_none() {
        return Ok(PasskeySessionOutcome::PasskeyRemoved);
    }
    match decision {
        MacDecision::Deny => return Ok(PasskeySessionOutcome::ZoneDenied),
        MacDecision::Allow(MfaRequirement::Required) => {
            return Ok(PasskeySessionOutcome::MfaRequired);
        }
        MacDecision::Allow(_) => {}
    }
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id) VALUES ($1,$2,$3,$4)",
    ))
    .bind(sha256_hex(token))
    .bind(now)
    .bind(now + ttl_secs)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(PasskeySessionOutcome::Created)
}
