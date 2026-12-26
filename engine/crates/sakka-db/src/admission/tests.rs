//! Admission checks against a real database and firewall database.

use super::*;
use crate::firewall::FirewallSnapshot;
use crate::test_support::pool as test_database;

mod access;
mod account;
mod inserts;
mod session;
mod token;

pub(super) const WAN: &str = "203.0.113.9";
pub(super) const LAN: &str = "192.168.1.9";
pub(super) const LOCAL: &str = "127.0.0.1";

/// A direct connection from `ip`.
pub(super) fn from(ip: &str) -> Origin {
    let ip: IpAddr = ip.parse().unwrap();
    Origin::network(ip, ip)
}

/// A firewall database and its cache.
pub(super) struct Rules {
    pool: Pool,
    cache: tokio::sync::RwLock<FirewallSnapshot>,
}

impl Rules {
    pub(super) async fn new() -> Self {
        Self {
            pool: crate::test_support::firewall_pool().await,
            cache: tokio::sync::RwLock::new(FirewallSnapshot::empty()),
        }
    }

    pub(super) fn gate(&self) -> firewall::Gate<'_> {
        firewall::Gate::new(&self.pool, &self.cache)
    }

    pub(super) async fn block(&self, ip: &str) {
        let mut writer = crate::test_support::rule_writer(&test_database().await).await;
        firewall::block_add(&mut writer, &self.pool, ip, "admission test")
            .await
            .unwrap();
        writer.commit().await.unwrap();
    }

    pub(super) async fn allow(&self, ip: &str) {
        let mut writer = crate::test_support::rule_writer(&test_database().await).await;
        firewall::allow_add(&mut writer, &self.pool, ip, "admission test")
            .await
            .unwrap();
        writer.commit().await.unwrap();
    }
}

/// Ask for a one-hour session from `origin` with an empty firewall.
pub(super) async fn session(pool: &Pool, origin: Origin, proof: Proof<'_>) -> Result<Admission> {
    let rules = Rules::new().await;
    session_through(pool, &rules, origin, proof).await
}

pub(super) async fn session_through(
    pool: &Pool,
    rules: &Rules,
    origin: Origin,
    proof: Proof<'_>,
) -> Result<Admission> {
    admit(
        pool,
        rules.gate(),
        origin,
        Grant::Session {
            proof,
            ttl_secs: 3600,
            access_revision: access_revision(pool).await?,
        },
    )
    .await
}

#[track_caller]
pub(super) fn refused(admission: Result<Admission>) -> Refusal {
    match admission.unwrap() {
        Admission::Refused(refusal) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[track_caller]
pub(super) fn admitted(admission: Result<Admission>) -> AdmittedSession {
    match admission.unwrap() {
        Admission::Session(session) => session,
        other => panic!("expected a session, got {other:?}"),
    }
}

pub(super) async fn sessions_of(pool: &Pool, user_id: i64) -> i64 {
    sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM sessions WHERE user_id=$1"))
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(super) async fn set_policy(pool: &Pool, policy: &str) {
    crate::settings::set(pool, crate::settings::MAC_CONFIG, policy)
        .await
        .unwrap();
}

pub(super) async fn user(pool: &Pool, username: &str, role: crate::users::Role) -> i64 {
    crate::users::create(pool, username, "$2b$hash", role)
        .await
        .unwrap()
}

pub(super) fn password(user_id: i64, role: &str) -> Proof<'_> {
    Proof::Password {
        user_id,
        password_hash: "$2b$hash",
        role,
    }
}
