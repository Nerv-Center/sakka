//! Per-account upload allowance overrides, usage sums, and upload admission.
//!
//! This module stores per-account overrides, sums original-upload usage, and
//! enforces the site cap and account allowance inside the reservation
//! transaction (`admit`). The free-space floor is checked by the engine's
//! `api::media::upload::limits::check_floor`, not here.
//!
//! Allowances limit original uploads only. Variants have no rows in the media
//! table, so usage sums count original uploads only.

use crate::{Db, Pool, q, sq};
use anyhow::{Result, anyhow};
use std::collections::HashMap;

use super::MediaRow;

/// The smallest per-account byte allowance that can be stored.
pub const MIN_ALLOWANCE_BYTES: u64 = 1_048_576;

/// An account's upload allowance override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowance {
    /// No account-specific override exists.
    Default,
    /// The account has no upload limit.
    Unlimited,
    /// The account has a byte limit.
    Bytes(u64),
}

/// Byte limits applied while reserving an original upload.
///
/// A field set to zero disables that limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UploadLimits {
    /// Maximum original-upload bytes across the site, or zero to disable it.
    pub site_cap_bytes: u64,
    /// Default maximum original-upload bytes per account, or zero to disable it.
    pub default_allowance_bytes: u64,
}

/// The limit that refused an upload reservation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    Site,
    Account,
}

/// Details of an upload reservation refused by a byte limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitRefusal {
    /// Whether the site cap or account allowance refused the reservation.
    pub kind: LimitKind,
    /// Bytes already counted against the refusing limit.
    pub used_bytes: u64,
    /// The configured limit in bytes.
    pub limit_bytes: u64,
    /// Bytes in the upload that would have been reserved.
    pub file_bytes: u64,
}

// Only `reserve_claimed` takes this key, after the accounts of the claim and
// the claim's own row. A holder locks only its own claim row and its own new
// media row after that, so no cycle can form.
#[cfg(feature = "postgres")]
const UPLOAD_LIMIT_LOCK_KEY: i64 = 7_318_404_211;

/// The result of an authorized allowance change.
#[derive(Debug, PartialEq, Eq)]
pub enum AllowanceUpdate {
    Applied { previous: Allowance },
    NotFound,
    TooSmall,
    CredentialRevoked,
    AuthorityRevoked,
}

/// Read one account's allowance override.
pub async fn allowance(
    executor: impl sqlx::Executor<'_, Database = crate::Db>,
    user_id: i64,
) -> Result<Allowance> {
    let row = sqlx::query_as::<_, (Option<i64>,)>(sq(
        "SELECT allowance_bytes FROM upload_allowances WHERE user_id=$1",
    ))
    .bind(user_id)
    .fetch_optional(executor)
    .await?;
    match row {
        None => Ok(Allowance::Default),
        Some((bytes,)) => decode_stored_allowance(bytes),
    }
}

/// Read allowance overrides for the requested accounts.
pub async fn allowances_for(pool: &Pool, user_ids: &[i64]) -> Result<HashMap<i64, Allowance>> {
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders: Vec<String> = (1..=user_ids.len()).map(|i| format!("${i}")).collect();
    let raw = format!(
        "SELECT user_id, allowance_bytes FROM upload_allowances WHERE user_id IN ({})",
        placeholders.join(", "),
    );
    let sql = q(&raw);
    let mut query = sqlx::query_as::<_, (i64, Option<i64>)>(sqlx::AssertSqlSafe(sql));
    for &user_id in user_ids {
        query = query.bind(user_id);
    }
    let rows = query.fetch_all(pool).await?;
    let mut result = HashMap::with_capacity(rows.len());
    for (user_id, bytes) in rows {
        result.insert(user_id, decode_stored_allowance(bytes)?);
    }
    Ok(result)
}

/// Sum original upload bytes for the requested accounts.
pub async fn used_by(pool: &Pool, user_ids: &[i64]) -> Result<HashMap<i64, u64>> {
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders: Vec<String> = (1..=user_ids.len()).map(|i| format!("${i}")).collect();
    let raw = format!(
        "SELECT uploaded_by, CAST(COALESCE(SUM(size), 0) AS BIGINT)
         FROM media
         WHERE uploaded_by IN ({})
         GROUP BY uploaded_by",
        placeholders.join(", "),
    );
    let sql = q(&raw);
    let mut query = sqlx::query_as::<_, (i64, i64)>(sqlx::AssertSqlSafe(sql));
    for &user_id in user_ids {
        query = query.bind(user_id);
    }
    let rows = query.fetch_all(pool).await?;
    let mut result = HashMap::with_capacity(rows.len());
    for (user_id, bytes) in rows {
        result.insert(user_id, decode_bytes(bytes)?);
    }
    Ok(result)
}

/// Sum original upload bytes attributed to one account.
pub async fn used_by_user(
    executor: impl sqlx::Executor<'_, Database = crate::Db>,
    user_id: i64,
) -> Result<u64> {
    let bytes = sqlx::query_scalar::<_, i64>(sq("SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT)
         FROM media WHERE uploaded_by=$1"))
    .bind(user_id)
    .fetch_one(executor)
    .await?;
    decode_bytes(bytes)
}

/// Sum original upload bytes whose uploader is the global token.
pub async fn used_by_global_token(pool: &Pool) -> Result<u64> {
    let bytes = sqlx::query_scalar::<_, i64>(sq("SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT)
         FROM media WHERE uploaded_by IS NULL"))
    .fetch_one(pool)
    .await?;
    decode_bytes(bytes)
}

/// Sum all original upload bytes on the site.
pub async fn site_used(executor: impl sqlx::Executor<'_, Database = crate::Db>) -> Result<u64> {
    let bytes = sqlx::query_scalar::<_, i64>(sq(
        "SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT) FROM media",
    ))
    .fetch_one(executor)
    .await?;
    decode_bytes(bytes)
}

/// Resolve the allowance that applies to an account during admission or use
/// reporting. Administrators are exempt; a zero default is disabled.
pub fn effective_allowance(role: &str, stored: Allowance, limits: UploadLimits) -> Option<u64> {
    if role == crate::users::Role::Admin.as_str() {
        return None;
    }
    match stored {
        Allowance::Default if limits.default_allowance_bytes > 0 => {
            Some(limits.default_allowance_bytes)
        }
        Allowance::Default | Allowance::Unlimited => None,
        Allowance::Bytes(bytes) => Some(bytes),
    }
}

/// Check whether an original upload can be admitted to the reservation
/// transaction, returning the first configured refusal if it cannot.
pub(crate) async fn admit(
    tx: &mut sqlx::Transaction<'_, Db>,
    limits: UploadLimits,
    row: &MediaRow,
    previous: Option<&MediaRow>,
) -> Result<Option<LimitRefusal>> {
    let account_limit = if let Some(user_id) = row.uploaded_by {
        let role: Option<String> = sqlx::query_scalar(sq("SELECT role FROM users WHERE id=$1"))
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await?;
        match role.as_deref() {
            None => None,
            Some(role) => {
                let stored = if role == crate::users::Role::Admin.as_str() {
                    Allowance::Unlimited
                } else {
                    allowance(&mut **tx, user_id).await?
                };
                effective_allowance(role, stored, limits)
            }
        }
    } else {
        None
    };

    if limits.site_cap_bytes == 0 && account_limit.is_none() {
        return Ok(None);
    }

    #[cfg(feature = "postgres")]
    sqlx::query(sq("SELECT pg_advisory_xact_lock($1)"))
        .bind(UPLOAD_LIMIT_LOCK_KEY)
        .execute(&mut **tx)
        .await?;

    let file_bytes = decode_bytes(row.size)?;
    let site_total = if limits.site_cap_bytes > 0 {
        let previous_bytes = previous
            .map(|previous| decode_bytes(previous.size))
            .transpose()?
            .unwrap_or(0);
        Some(site_used(&mut **tx).await?.saturating_sub(previous_bytes))
    } else {
        None
    };
    let account_total = if let Some(user_id) = row.uploaded_by {
        if account_limit.is_some() {
            let previous_bytes = previous
                .filter(|previous| previous.uploaded_by == row.uploaded_by)
                .map(|previous| decode_bytes(previous.size))
                .transpose()?
                .unwrap_or(0);
            Some(
                used_by_user(&mut **tx, user_id)
                    .await?
                    .saturating_sub(previous_bytes),
            )
        } else {
            None
        }
    } else {
        None
    };

    if let Some(site_total) = site_total
        && site_total.saturating_add(file_bytes) > limits.site_cap_bytes
    {
        return Ok(Some(LimitRefusal {
            kind: LimitKind::Site,
            used_bytes: site_total,
            limit_bytes: limits.site_cap_bytes,
            file_bytes,
        }));
    }
    if let (Some(account_total), Some(account_limit)) = (account_total, account_limit)
        && account_total.saturating_add(file_bytes) > account_limit
    {
        return Ok(Some(LimitRefusal {
            kind: LimitKind::Account,
            used_bytes: account_total,
            limit_bytes: account_limit,
            file_bytes,
        }));
    }
    Ok(None)
}

/// Set an account allowance after rechecking the acting administrator in the
/// same write transaction as the override and its audit row.
pub async fn set_allowance_authorized(
    pool: &Pool,
    user_id: i64,
    new_allowance: Allowance,
    actor: crate::grant_authority::GrantActor<'_>,
) -> Result<AllowanceUpdate> {
    let actor_user_id = match actor {
        crate::grant_authority::GrantActor::GlobalToken => None,
        crate::grant_authority::GrantActor::Personal { user_id, .. } => Some(user_id),
    };
    let mut tx = crate::begin_write(pool).await?;
    match crate::grant_authority::current(&mut tx, actor, None).await? {
        crate::grant_authority::GrantStatus::CredentialRevoked => {
            return Ok(AllowanceUpdate::CredentialRevoked);
        }
        crate::grant_authority::GrantStatus::AuthorityRevoked => {
            return Ok(AllowanceUpdate::AuthorityRevoked);
        }
        crate::grant_authority::GrantStatus::Current => {}
    }
    if !crate::grant_authority::lock_user(&mut tx, user_id).await? {
        return Ok(AllowanceUpdate::NotFound);
    }
    if matches!(new_allowance, Allowance::Bytes(bytes) if bytes < MIN_ALLOWANCE_BYTES) {
        return Ok(AllowanceUpdate::TooSmall);
    }

    let previous = allowance(&mut **tx, user_id).await?;
    match new_allowance {
        Allowance::Default => {
            sqlx::query(sq("DELETE FROM upload_allowances WHERE user_id=$1"))
                .bind(user_id)
                .execute(&mut **tx)
                .await?;
        }
        Allowance::Unlimited | Allowance::Bytes(_) => {
            let bytes =
                match new_allowance {
                    Allowance::Unlimited => None,
                    Allowance::Bytes(bytes) => Some(i64::try_from(bytes).map_err(|_| {
                        anyhow!("upload allowance exceeds the database integer range")
                    })?),
                    Allowance::Default => unreachable!(),
                };
            sqlx::query(sq(
                "INSERT INTO upload_allowances (user_id, allowance_bytes)
                 VALUES ($1, $2)
                 ON CONFLICT (user_id) DO UPDATE
                 SET allowance_bytes = excluded.allowance_bytes",
            ))
            .bind(user_id)
            .bind(bytes)
            .execute(&mut **tx)
            .await?;
        }
    }
    let resource_id = user_id.to_string();
    let detail = format!(
        "upload allowance changed from {} to {}",
        allowance_value(previous),
        allowance_value(new_allowance),
    );
    crate::audit::log_in(
        &mut tx,
        actor_user_id,
        crate::audit::actions::UPLOAD_ALLOWANCE_CHANGE,
        Some("user"),
        Some(&resource_id),
        Some(&detail),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(AllowanceUpdate::Applied { previous })
}

fn decode_stored_allowance(bytes: Option<i64>) -> Result<Allowance> {
    match bytes {
        None => Ok(Allowance::Unlimited),
        Some(bytes) => Ok(Allowance::from_storage(bytes)?),
    }
}

fn decode_bytes(bytes: i64) -> Result<u64> {
    u64::try_from(bytes)
        .map_err(|error| anyhow!("database returned a negative upload byte sum: {error}"))
}

fn allowance_value(allowance: Allowance) -> String {
    match allowance {
        Allowance::Default => "default".to_owned(),
        Allowance::Unlimited => "none".to_owned(),
        Allowance::Bytes(bytes) => bytes.to_string(),
    }
}

impl Allowance {
    fn from_storage(bytes: i64) -> Result<Self> {
        Ok(Self::Bytes(decode_bytes(bytes)?))
    }
}

#[cfg(test)]
mod tests;
