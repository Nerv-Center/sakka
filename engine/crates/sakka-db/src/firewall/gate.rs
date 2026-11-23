//! The firewall decision for one client address, shared by the network
//! boundary and credential admission.
//!
//! The gate reads the shared rule revision on every decision and reloads the
//! cached rules when another process or request has changed them, so a rule
//! that a writer committed before this call applies to it. Rule writers hold
//! the admission policy lock (see [`AdminWrite`](crate::settings::admin_write::AdminWrite)) until the
//! rule and the reloaded cache are both in place; an admission that takes the
//! same lock first therefore sees the rule.
//!
//! The gate does not check IP reputation; that stays at the network boundary.

use std::net::IpAddr;

use anyhow::{Context, Result};
use tokio::sync::RwLock;

use super::FirewallSnapshot;
use crate::Pool;

/// What the manual firewall rules say about one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The address is on the allowlist.
    Allowed,
    /// The address is on the blocklist and not on the allowlist.
    Blocked,
    /// Neither list names the address.
    Unlisted,
}

/// The firewall database and the parsed rules cached from it.
#[derive(Clone, Copy)]
pub struct Gate<'a> {
    pool: &'a Pool,
    cache: &'a RwLock<FirewallSnapshot>,
}

impl<'a> Gate<'a> {
    pub fn new(pool: &'a Pool, cache: &'a RwLock<FirewallSnapshot>) -> Self {
        Self { pool, cache }
    }

    /// Decide `ip` against the rules at the current shared revision.
    /// An error means the rules could not be read; callers refuse the request.
    pub async fn verdict(&self, ip: IpAddr) -> Result<Verdict> {
        let shared = super::revision(self.pool)
            .await
            .context("cannot read the firewall rule revision")?;
        if self.cache.read().await.revision() < shared {
            let mut cached = self.cache.write().await;
            if cached.revision() < shared {
                *cached = FirewallSnapshot::load(self.pool)
                    .await
                    .context("cannot reload the firewall rules")?;
            }
        }
        let cached = self.cache.read().await;
        let ip = ip.to_string();
        Ok(if cached.is_allowed(&ip) {
            Verdict::Allowed
        } else if cached.is_blocked(&ip) {
            Verdict::Blocked
        } else {
            Verdict::Unlisted
        })
    }

    /// Reload the cached rules after a rule write, before the writer releases
    /// the admission policy lock. Holding the cache lock while loading keeps a
    /// concurrent reload from publishing an older snapshot after this one.
    pub async fn reload(&self) -> Result<()> {
        let mut cached = self.cache.write().await;
        *cached = FirewallSnapshot::load(self.pool).await?;
        Ok(())
    }
}
