//! The one place that inserts sessions, accounts and API tokens.
//!
//! An admission rechecks, inside the transaction that inserts the row, every
//! fact the caller established before it: the firewall verdict for the client
//! address, the network zone policy with the administrator MFA floor, the
//! registration policy, the inviter's current authority, and the proof rows
//! (password hash, passkey, OIDC link, TOTP secret and code claim, and for the
//! TOTP step the first factor as well). A change that commits before the
//! admission takes its locks applies to it; a refused admission leaves no row
//! behind.
//!
//! Lock order on PostgreSQL: user rows, the admission policy row (shared),
//! the space, then factor and invitation rows. Policy and firewall writers take the policy row
//! exclusively (see [`AdminWrite`](crate::settings::admin_write::AdminWrite)),
//! so they wait for admissions in flight and admissions after them see the
//! change. On SQLite the immediate write transaction orders every writer.
//!
//! The module generates session values itself. [`AdmittedSession`] has
//! private fields, so code outside this crate holds one only from [`admit`].
//!
//! It does not check IP reputation, which stays at the network boundary.
//!
//! Code outside this crate cannot make an admitted session itself:
//!
//! ```compile_fail
//! let _ = sakka_db::admission::AdmittedSession {
//!     token: String::new(),
//!     user_id: 1,
//!     ttl_secs: 3600,
//! };
//! ```
//!
//! The checked inserts this module replaced are gone:
//!
//! ```compile_fail
//! let _ = sakka_db::sessions::create_if_credentials_current;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::sessions::create_with_totp_if_current;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::sessions::create_if_passkey_current;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::users::create_first_admin;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::users::create_if_registration_open;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::oidc::create_if_registration_open;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::invitations::claim_and_create_user;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::api_tokens::create_if_credential_active;
//! ```
//!
//! A request authenticates a session or personal token only through [`access`]:
//!
//! ```compile_fail
//! let _ = sakka_db::sessions::find_active_for_user;
//! ```
//!
//! ```compile_fail
//! let _ = sakka_db::api_tokens::find_by_hash;
//! ```
//!
//! ```no_run
//! # async fn check(pool: &sakka_db::Pool, origin: sakka_db::admission::Origin) {
//! let presented = sakka_db::admission::Presented::PersonalToken("token");
//! let _ = sakka_db::admission::access(pool, origin, presented).await;
//! # }
//! ```

use std::net::IpAddr;

use anyhow::Result;
use sakka_auth::{
    NetworkZone,
    mac::{MacConfig, MacDecision, MfaRequirement},
};

use crate::{Pool, WriteTransaction, firewall, invitations::InvitationRow, users::Role};

mod access;
mod account;
mod session;
mod token;

pub use access::{Access, Presented, Principal, access, current};

/// Capture the site's access revision at the start of sign-in.
/// A site that has never been bootstrapped starts at zero.
pub async fn access_revision(pool: &Pool) -> Result<i64> {
    let revision = sqlx::query_scalar("SELECT access_revision FROM bootstrap_claim WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    Ok(revision.unwrap_or(0))
}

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

    /// The factor a stored `second_factor` value names.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "totp" => Some(Self::Totp),
            "setup-token" => Some(Self::SetupToken),
            _ => None,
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

/// The kinds of [`Proof`], so tests can name an attack for each one.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProofKind {
    Password,
    Passkey,
    Oidc,
    Totp,
    SetupToken,
}

#[cfg(any(test, feature = "test-support"))]
impl ProofKind {
    /// Every kind, in declaration order.
    pub const ALL: [ProofKind; 5] = [
        Self::Password,
        Self::Passkey,
        Self::Oidc,
        Self::Totp,
        Self::SetupToken,
    ];
}

#[cfg(any(test, feature = "test-support"))]
impl Proof<'_> {
    /// This proof's kind. A new proof variant needs a new kind here.
    pub fn kind(&self) -> ProofKind {
        match self {
            Self::Password { .. } => ProofKind::Password,
            Self::Passkey { .. } => ProofKind::Passkey,
            Self::Oidc { .. } => ProofKind::Oidc,
            Self::Totp { .. } => ProofKind::Totp,
            Self::SetupToken { .. } => ProofKind::SetupToken,
        }
    }
}

/// An account to create, with the authority that allows it. Each password
/// hash is computed by the caller before the admission starts.
#[derive(Debug, Clone, Copy)]
pub enum NewAccount<'a> {
    /// The first administrator, allowed once by the server setup.
    Bootstrap {
        username: &'a str,
        password_hash: &'a str,
    },
    /// A regular account while open registration is enabled.
    OpenRegistration {
        username: &'a str,
        password_hash: &'a str,
    },
    /// A regular account linked to a provider identity, while open
    /// registration is enabled.
    OidcProvision {
        username: &'a str,
        provider: &'a str,
        subject: &'a str,
    },
    /// An account redeeming the invitation `token_hash`, whose role must
    /// still be `expected_role`.
    Invitation {
        token_hash: &'a str,
        expected_role: &'a str,
        username: &'a str,
        password_hash: &'a str,
    },
    /// An account created by an operator on the server itself.
    LocalOperator {
        username: &'a str,
        password_hash: &'a str,
        role: Role,
    },
}

/// What an admission creates.
#[derive(Debug, Clone, Copy)]
pub enum Grant<'a> {
    /// A session, with a `USER_LOGIN` audit row naming the client address
    /// in the session's transaction, so the session commits with its row or
    /// not at all.
    Session {
        proof: Proof<'a>,
        ttl_secs: i64,
        /// Site access revision captured before the first sign-in step.
        access_revision: i64,
    },
    Account(NewAccount<'a>),
    /// An API token for `user_id`, minted with the active session or
    /// personal token `presenting_hash`. The new token records that
    /// credential's second factor.
    Token {
        user_id: i64,
        presenting_hash: &'a str,
        name: &'a str,
        scope: &'a str,
        expires_at: Option<i64>,
    },
}

/// The outcome of [`admit`].
#[derive(Debug)]
pub enum Admission {
    Session(AdmittedSession),
    Account(AdmittedAccount),
    Token(AdmittedToken),
    Refused(Refusal),
}

impl Admission {
    /// The admitted session, or why there is none.
    ///
    /// # Panics
    /// On the outcome of a grant other than a session.
    pub fn session(self) -> std::result::Result<AdmittedSession, Refusal> {
        match self {
            Self::Session(session) => Ok(session),
            Self::Refused(refusal) => Err(refusal),
            Self::Account(_) | Self::Token(_) => {
                unreachable!("a session grant admits a session")
            }
        }
    }

    /// The admitted account, or why there is none.
    ///
    /// # Panics
    /// On the outcome of a grant other than an account.
    pub fn account(self) -> std::result::Result<AdmittedAccount, Refusal> {
        match self {
            Self::Account(account) => Ok(account),
            Self::Refused(refusal) => Err(refusal),
            Self::Session(_) | Self::Token(_) => {
                unreachable!("an account grant admits an account")
            }
        }
    }

    /// The admitted token, or why there is none.
    ///
    /// # Panics
    /// On the outcome of a grant other than a token.
    pub fn token(self) -> std::result::Result<AdmittedToken, Refusal> {
        match self {
            Self::Token(token) => Ok(token),
            Self::Refused(refusal) => Err(refusal),
            Self::Session(_) | Self::Account(_) => {
                unreachable!("a token grant admits a token")
            }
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
    /// The account is gone or its access, role or credentials changed.
    CredentialsChanged,
    /// The passkey or OIDC link the proof used no longer exists.
    FactorRemoved,
    /// This TOTP code was already redeemed.
    CodeReplayed,
    /// Open registration is disabled.
    RegistrationClosed,
    /// The invitation is missing, used up, expired, or its role changed.
    InvitationInvalid,
    /// The inviter is gone or no longer holds the authority the invitation
    /// grants.
    InviterRevoked,
    /// The first administrator already exists.
    SetupClaimed,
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

/// A user row this module inserted.
#[derive(Debug)]
pub struct AdmittedAccount {
    user_id: i64,
    role: Role,
    invitation: Option<InvitationRow>,
}

impl AdmittedAccount {
    pub fn user_id(&self) -> i64 {
        self.user_id
    }

    /// The system role of the new account.
    pub fn role(&self) -> Role {
        self.role
    }

    /// The invitation this account redeemed, after the claim.
    pub fn invitation(&self) -> Option<&InvitationRow> {
        self.invitation.as_ref()
    }
}

/// An API token row this module inserted, with the raw token.
#[derive(Debug)]
pub struct AdmittedToken {
    id: i64,
    token: String,
    created_at: i64,
}

impl AdmittedToken {
    pub fn id(&self) -> i64 {
        self.id
    }

    /// The raw token, shown once. Only its hash is stored.
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn created_at(&self) -> i64 {
        self.created_at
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
    Account(account::ClearedAccount),
    Token(token::ClearedToken),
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
        ClearedGrant::Account(account) => Admission::Account(account.insert(&mut tx).await?),
        ClearedGrant::Token(token) => Admission::Token(token.insert(&mut tx).await?),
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
        Grant::Session {
            proof,
            ttl_secs,
            access_revision,
        } => session::clear(&mut tx, fw, origin, proof, ttl_secs, access_revision)
            .await?
            .map(ClearedGrant::Session),
        Grant::Account(new_account) => account::clear(&mut tx, fw, origin, new_account)
            .await?
            .map(ClearedGrant::Account),
        Grant::Token {
            user_id,
            presenting_hash,
            name,
            scope,
            expires_at,
        } => {
            let request = token::Request {
                user_id,
                presenting_hash,
                name,
                scope,
                expires_at,
            };
            token::clear(&mut tx, fw, origin, request)
                .await?
                .map(ClearedGrant::Token)
        }
    };
    Ok(match cleared {
        Ok(grant) => Ok(Cleared { tx, grant }),
        Err(refusal) => {
            drop(tx);
            Err(refusal)
        }
    })
}

/// The policies read under the admission policy lock.
struct Policy {
    mac: MacConfig,
    registration_open: bool,
}

/// Take the admission policy lock shared, then ask the firewall. Callers lock
/// the user rows they need before this.
async fn policy_and_firewall(
    tx: &mut WriteTransaction,
    fw: firewall::Gate<'_>,
    origin: Origin,
) -> Result<std::result::Result<Policy, Refusal>> {
    let Some(registration) = crate::users::admission_policy_shared_in(tx).await? else {
        anyhow::bail!("missing registration policy lock row");
    };
    if let Some(ip) = origin.firewall_subject()
        && fw.verdict(ip).await? == firewall::Verdict::Blocked
    {
        return Ok(Err(Refusal::Blocked));
    }
    Ok(Ok(Policy {
        mac: crate::mac::load_config_in(tx).await?,
        registration_open: registration.trim() == "true",
    }))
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
