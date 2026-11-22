//! The one place that inserts sessions.
//!
//! An admission rechecks, inside the transaction that inserts the row, every
//! fact the caller established before it: the firewall verdict for the client
//! address, the network zone policy with the administrator MFA floor, and the
//! proof rows (password hash, passkey, OIDC link, TOTP secret and code claim,
//! and for the TOTP step the first factor as well). A change that commits
//! before the admission takes its locks applies to it; a refused admission
//! leaves no row behind.
//!
//! Lock order on PostgreSQL: user rows, the admission policy row (shared),
//! then factor rows. Policy and firewall writers take the policy row
//! exclusively (see [`AdminWrite`](crate::settings::admin_write::AdminWrite)),
//! so they wait for admissions in flight and admissions after them see the
//! change. On SQLite the immediate write transaction orders every writer.
//!
//! The module generates session values itself. [`AdmittedSession`] has
//! private fields, so code outside this crate holds one only from [`admit`].
//!
//! It does not check IP reputation, which stays at the network boundary.

use std::net::IpAddr;

use anyhow::Result;
use sakka_auth::{
    NetworkZone,
    mac::{MacConfig, MacDecision, MfaRequirement},
};

use crate::{Pool, WriteTransaction, firewall};

mod session;

/// Setup-token sessions last at most an hour.
pub const SETUP_TOKEN_SESSION_SECS: i64 = 3600;

/// Where a request comes from, as the network boundary established it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    client: Option<IpAddr>,
    firewall_exempt: bool,
}

impl Origin {
    /// A request whose TCP peer is `peer` and whose resolved client is
    /// `resolved`. Only a direct loopback connection, where both are
    /// loopback, is exempt from the firewall, as at the network boundary.
    pub fn network(peer: IpAddr, resolved: IpAddr) -> Self {
        Self {
            client: (!resolved.is_unspecified()).then_some(resolved),
            firewall_exempt: peer.is_loopback() && resolved.is_loopback(),
        }
    }

    /// A command run on the server itself, such as the account CLI.
    pub fn local_process() -> Self {
        Self {
            client: None,
            firewall_exempt: true,
        }
    }

    /// The resolved client address, when there is one.
    pub fn client(&self) -> Option<IpAddr> {
        self.client
    }

    /// The network zone the policy is evaluated for. A network request
    /// without a client address counts as WAN.
    pub fn zone(&self) -> NetworkZone {
        match self.client {
            Some(ip) => sakka_auth::classify_ip(&ip.to_string()),
            None if self.firewall_exempt => NetworkZone::Local,
            None => NetworkZone::Wan,
        }
    }

    /// The address the firewall decides, or `None` when it does not apply.
    fn firewall_subject(&self) -> Option<IpAddr> {
        if self.firewall_exempt {
            return None;
        }
        Some(
            self.client
                .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)),
        )
    }
}

/// The factor a TOTP step completes. The TOTP step rechecks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstFactor {
    Password,
    Passkey { credential_id_hex: String },
    Oidc { provider: String, subject: String },
}

/// A second factor recorded on a session or token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondFactor {
    Totp,
    SetupToken,
}

impl SecondFactor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Totp => "totp",
            Self::SetupToken => "setup-token",
        }
    }
}

/// What the caller verified before asking for a session. Each variant names
/// the account row values the caller read, which the admission requires to
/// be unchanged.
#[derive(Debug, Clone, Copy)]
pub enum Proof<'a> {
    /// The password matched `password_hash`.
    Password {
        user_id: i64,
        password_hash: &'a str,
        role: &'a str,
    },
    /// A WebAuthn assertion for the passkey `credential_id_hex` verified.
    Passkey {
        user_id: i64,
        password_hash: &'a str,
        role: &'a str,
        credential_id_hex: &'a str,
    },
    /// The provider vouched for `subject`, which is linked to `user_id`.
    Oidc {
        user_id: i64,
        provider: &'a str,
        subject: &'a str,
    },
    /// `code` is valid for `secret`, after `first` succeeded.
    Totp {
        first: &'a FirstFactor,
        user_id: i64,
        password_hash: &'a str,
        role: &'a str,
        secret: &'a str,
        code: &'a str,
    },
    /// The first-admin setup verified the one-time server setup token.
    SetupToken {
        user_id: i64,
        password_hash: &'a str,
        role: &'a str,
    },
}

/// What an admission creates.
#[derive(Debug, Clone, Copy)]
pub enum Grant<'a> {
    Session { proof: Proof<'a>, ttl_secs: i64 },
}

/// The outcome of [`admit`].
#[derive(Debug)]
pub enum Admission {
    Session(AdmittedSession),
    Refused(Refusal),
}

impl Admission {
    /// The admitted session, or why there is none. Call it only on the
    /// outcome of a session grant.
    pub fn session(self) -> std::result::Result<AdmittedSession, Refusal> {
        match self {
            Self::Session(session) => Ok(session),
            Self::Refused(refusal) => Err(refusal),
        }
    }
}

/// Why an admission created nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The firewall blocks the client address.
    Blocked,
    /// The network policy denies this account in the client's zone.
    ZoneDenied,
    /// The network policy requires a second factor that was not proven.
    MfaRequired,
    /// The account's password, role or TOTP secret changed, or it is gone.
    CredentialsChanged,
    /// The passkey or OIDC link the proof used no longer exists.
    FactorRemoved,
    /// This TOTP code was already redeemed.
    CodeReplayed,
}

/// A session row this module inserted, with the token that opens it.
#[derive(Debug)]
pub struct AdmittedSession {
    token: String,
    user_id: i64,
    ttl_secs: i64,
}

impl AdmittedSession {
    /// The raw session token. Only its hash is stored.
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn user_id(&self) -> i64 {
        self.user_id
    }

    /// Seconds until the session expires.
    pub fn ttl_secs(&self) -> i64 {
        self.ttl_secs
    }
}

/// Every check passed; the transaction holds the locks the checks took.
/// The fields are private, so only this module's insert functions use it.
struct Cleared {
    tx: WriteTransaction,
    grant: ClearedGrant,
}

enum ClearedGrant {
    Session(session::ClearedSession),
}

/// Run every check for `grant` and create it in the same transaction.
pub async fn admit(
    pool: &Pool,
    fw: firewall::Gate<'_>,
    origin: Origin,
    grant: Grant<'_>,
) -> Result<Admission> {
    let cleared = match clear(pool, fw, origin, grant).await? {
        Ok(cleared) => cleared,
        Err(refusal) => return Ok(Admission::Refused(refusal)),
    };
    let Cleared { mut tx, grant } = cleared;
    let admission = match grant {
        ClearedGrant::Session(session) => Admission::Session(session.insert(&mut tx).await?),
    };
    tx.commit().await?;
    Ok(admission)
}

/// Run every check for `grant`, then roll back. A later [`admit`] checks
/// again; this only lets a caller refuse early.
pub async fn check(
    pool: &Pool,
    fw: firewall::Gate<'_>,
    origin: Origin,
    grant: Grant<'_>,
) -> Result<Option<Refusal>> {
    match clear(pool, fw, origin, grant).await? {
        // Dropping the transaction rolls it back.
        Ok(cleared) => {
            drop(cleared);
            Ok(None)
        }
        Err(refusal) => Ok(Some(refusal)),
    }
}

async fn clear(
    pool: &Pool,
    fw: firewall::Gate<'_>,
    origin: Origin,
    grant: Grant<'_>,
) -> Result<std::result::Result<Cleared, Refusal>> {
    let mut tx = crate::begin_write(pool).await?;
    let cleared = match grant {
        Grant::Session { proof, ttl_secs } => session::clear(&mut tx, fw, origin, proof, ttl_secs)
            .await?
            .map(ClearedGrant::Session),
    };
    Ok(match cleared {
        Ok(grant) => Ok(Cleared { tx, grant }),
        Err(refusal) => {
            drop(tx);
            Err(refusal)
        }
    })
}

/// Take the admission policy lock shared, then ask the firewall. Callers lock
/// the user rows they need before this.
async fn policy_and_firewall(
    tx: &mut WriteTransaction,
    fw: firewall::Gate<'_>,
    origin: Origin,
) -> Result<std::result::Result<MacConfig, Refusal>> {
    anyhow::ensure!(
        crate::users::admission_policy_shared_in(tx)
            .await?
            .is_some(),
        "missing registration policy lock row"
    );
    if let Some(ip) = origin.firewall_subject()
        && fw.verdict(ip).await? == firewall::Verdict::Blocked
    {
        return Ok(Err(Refusal::Blocked));
    }
    Ok(Ok(crate::mac::load_config_in(tx).await?))
}

/// The network policy for `role` in `zone`, with the administrator MFA floor,
/// given the second factor proven. A setup token satisfies the floor but not
/// a policy that requires MFA itself.
fn zone_refusal(
    configured: MacDecision,
    role: &str,
    zone: NetworkZone,
    factor: Option<SecondFactor>,
) -> Option<Refusal> {
    let floor_only = matches!(
        configured,
        MacDecision::Allow(MfaRequirement::Optional | MfaRequirement::Exempt)
    );
    match sakka_auth::mac::enforce_admin_nonlocal_mfa(configured, role, zone) {
        MacDecision::Deny => Some(Refusal::ZoneDenied),
        MacDecision::Allow(MfaRequirement::Required) => match factor {
            Some(SecondFactor::Totp) => None,
            Some(SecondFactor::SetupToken) if floor_only => None,
            _ => Some(Refusal::MfaRequired),
        },
        MacDecision::Allow(_) => None,
    }
}

#[cfg(test)]
mod tests;
