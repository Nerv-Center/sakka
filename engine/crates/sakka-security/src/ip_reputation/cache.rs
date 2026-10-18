//! Expiring provider scores shared by local checks and provider results.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

struct CacheEntry {
    score: u8,
    provider: &'static str,
    expires: Instant,
}

pub(super) struct ReputationCache {
    entries: Mutex<HashMap<IpAddr, CacheEntry>>,
    ttl: Duration,
}

impl ReputationCache {
    pub(super) fn new(ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
        }
    }

    pub(super) fn get(&self, ip: &IpAddr) -> Option<(u8, &'static str)> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        match map.get(ip) {
            Some(entry) if entry.expires > Instant::now() => Some((entry.score, entry.provider)),
            _ => None,
        }
    }

    pub(super) fn set(&self, ip: IpAddr, score: u8, provider: &'static str) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());

        // Lazy cleanup when cache gets large
        if map.len() > 5000 {
            let now = Instant::now();
            map.retain(|_, e| e.expires > now);
        }

        map.insert(
            ip,
            CacheEntry {
                score,
                provider,
                expires: Instant::now() + self.ttl,
            },
        );
    }
}

#[cfg(test)]
mod tests;
