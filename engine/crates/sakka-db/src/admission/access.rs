//! Per-request admission: the zone policy for a credential that already
//! exists.
//!
//! A credential admitted in one zone can be presented from another. Every
//! authenticated request asks [`access`], which reads the credential, its
//! account role, its recorded second factor and the network policy in one
//! query and applies the policy with the administrator MFA floor for the
//! request's zone. A credential with no recorded factor counts as proving
//! none.
//!
//! The firewall is not checked here: the network boundary decides it for
//! every request before authentication.

use anyhow::Result;
use sakka_auth::{mac::MacConfig, sha256_hex};

use super::{Origin, Refusal, SecondFactor, zone_refusal};
use crate::{Pool, settings::MAC_CONFIG, sq};

/// A credential presented with a request.
#[derive(Debug, Clone, Copy)]
pub enum Presented<'a> {
    /// A session token, raw as the client sent it.
    Session(&'a str),
    /// A personal API token (`scope = 'user'`), raw as the client sent it.
    PersonalToken(&'a str),
    /// The instance API token, already verified by the caller. It acts as an
    /// administrator with no second factor.
    Instance,
    /// A credential derived from the session or personal token whose hash is
    /// `credential_hash`, such as an LSP ticket, presented by `user_id`.
    BoundTo {
        user_id: i64,
        credential_hash: &'a str,
    },
}

/// The account a granted credential acts for. For the instance token,
/// `user_id` is 0, `username` is empty and `role` is `admin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub user_id: i64,
    pub username: String,
    pub role: String,
    /// When the credential expires, if it does.
    pub expires_at: Option<i64>,
    /// The personal token's row id, for a personal token.
    pub token_id: Option<i64>,
}

/// What the policy decided for a presented credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    Granted(Principal),
    /// The credential is current but the policy refuses it in this zone:
    /// [`Refusal::ZoneDenied`] or [`Refusal::MfaRequired`].
    Refused(Refusal),
    /// No current credential matches.
    Unknown,
}

#[derive(sqlx::FromRow)]
struct CredentialRow {
    user_id: i64,
    username: String,
    role: String,
    second_factor: Option<String>,
    expires_at: Option<i64>,
    token_id: Option<i64>,
    mac_config: Option<String>,
}

/// Decide whether `presented` may act for its account on a request from
/// `origin`. A malformed stored network policy is an error, so access fails
/// closed.
pub async fn access(pool: &Pool, origin: Origin, presented: Presented<'_>) -> Result<Access> {
    match load(pool, presented).await? {
        Some(row) => decide(origin, row),
        None => Ok(Access::Unknown),
    }
}

/// The account `presented` acts for while it is current, without the zone
/// policy. For a request that [`access`] already granted, to confirm later in
/// the same request that its credential was not revoked meanwhile.
pub async fn current(pool: &Pool, presented: Presented<'_>) -> Result<Option<Principal>> {
    Ok(load(pool, presented).await?.map(|row| Principal {
        user_id: row.user_id,
        username: row.username,
        role: row.role,
        expires_at: row.expires_at,
        token_id: row.token_id,
    }))
}

async fn load(pool: &Pool, presented: Presented<'_>) -> Result<Option<CredentialRow>> {
    let now = sakka_content::dates::now_seconds();
    let row: Option<CredentialRow> = match presented {
        Presented::Session(token) => {
            sqlx::query_as(sq(
                "SELECT u.id AS user_id, u.username, u.role, s.second_factor,
                        s.expires_at, CAST(NULL AS BIGINT) AS token_id, m.value AS mac_config
                 FROM sessions s
                 JOIN users u ON u.id = s.user_id
                 LEFT JOIN settings m ON m.key = $3
                 WHERE s.token = $1 AND s.expires_at > $2 AND u.disabled = FALSE",
            ))
            .bind(sha256_hex(token))
            .bind(now)
            .bind(MAC_CONFIG)
            .fetch_optional(pool)
            .await?
        }
        Presented::PersonalToken(token) => {
            sqlx::query_as(sq(
                "SELECT u.id AS user_id, u.username, u.role, t.second_factor,
                        t.expires_at, t.id AS token_id, m.value AS mac_config
                 FROM api_tokens t
                 JOIN users u ON u.id = t.user_id
                 LEFT JOIN settings m ON m.key = $3
                 WHERE t.token_hash = $1 AND t.scope = 'user' AND u.disabled = FALSE
                   AND (t.expires_at IS NULL OR t.expires_at > $2)",
            ))
            .bind(sha256_hex(token))
            .bind(now)
            .bind(MAC_CONFIG)
            .fetch_optional(pool)
            .await?
        }
        Presented::BoundTo {
            user_id,
            credential_hash,
        } => {
            sqlx::query_as(sq(
                "SELECT u.id AS user_id, u.username, u.role, c.second_factor,
                        c.expires_at, c.token_id, m.value AS mac_config
                 FROM (
                   SELECT user_id, second_factor, expires_at,
                          CAST(NULL AS BIGINT) AS token_id
                     FROM sessions
                    WHERE token = $1 AND user_id = $2 AND expires_at > $3
                   UNION ALL
                   SELECT user_id, second_factor, expires_at, id AS token_id
                     FROM api_tokens
                    WHERE token_hash = $1 AND user_id = $2 AND scope = 'user'
                      AND (expires_at IS NULL OR expires_at > $3)
                 ) c
                 JOIN users u ON u.id = c.user_id
                 LEFT JOIN settings m ON m.key = $4
                 WHERE u.disabled = FALSE
                 LIMIT 1",
            ))
            .bind(credential_hash)
            .bind(user_id)
            .bind(now)
            .bind(MAC_CONFIG)
            .fetch_optional(pool)
            .await?
        }
        Presented::Instance => {
            let mac_config: Option<String> =
                sqlx::query_scalar(sq("SELECT value FROM settings WHERE key = $1"))
                    .bind(MAC_CONFIG)
                    .fetch_optional(pool)
                    .await?;
            Some(CredentialRow {
                user_id: 0,
                username: String::new(),
                role: "admin".to_owned(),
                second_factor: None,
                expires_at: None,
                token_id: None,
                mac_config,
            })
        }
    };
    Ok(row)
}

fn decide(origin: Origin, row: CredentialRow) -> Result<Access> {
    let config: MacConfig = row
        .mac_config
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default();
    let zone = origin.zone();
    let factor = row.second_factor.as_deref().and_then(SecondFactor::parse);
    if let Some(refusal) = zone_refusal(
        config.evaluate(row.user_id, &row.role, zone),
        &row.role,
        zone,
        factor,
    ) {
        return Ok(Access::Refused(refusal));
    }
    Ok(Access::Granted(Principal {
        user_id: row.user_id,
        username: row.username,
        role: row.role,
        expires_at: row.expires_at,
        token_id: row.token_id,
    }))
}
