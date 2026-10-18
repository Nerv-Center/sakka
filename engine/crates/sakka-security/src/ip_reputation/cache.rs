//! Bounded provider-score cache with FIFO admission and amortized expiry sweeps.
//! Refreshing an entry extends its TTL without increasing the admission queue.

use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

struct CacheEntry {
    score: u8,
    provider: &'static str,
    expires: Instant,
}

const MAX_ENTRIES: usize = 20_000;
const CLEANUP_THRESHOLD: usize = 5_000;
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60);

struct CacheState {
    entries: HashMap<IpAddr, CacheEntry>,
    order: VecDeque<IpAddr>,
    last_cleanup: Instant,
}

pub(super) struct ReputationCache {
    state: Mutex<CacheState>,
    ttl: Duration,
}

impl ReputationCache {
    pub(super) fn new(ttl: Duration) -> Self {
        Self {
            state: Mutex::new(CacheState {
                entries: HashMap::new(),
                order: VecDeque::new(),
                last_cleanup: Instant::now(),
            }),
            ttl,
        }
    }

    pub(super) fn get(&self, ip: &IpAddr) -> Option<(u8, &'static str)> {
        self.get_at(ip, Instant::now())
    }

    fn get_at(&self, ip: &IpAddr, now: Instant) -> Option<(u8, &'static str)> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match state.entries.get(ip) {
            Some(entry) if entry.expires > now => Some((entry.score, entry.provider)),
            _ => None,
        }
    }

    pub(super) fn set(&self, ip: IpAddr, score: u8, provider: &'static str) {
        self.set_at(ip, score, provider, Instant::now());
    }

    fn set_at(&self, ip: IpAddr, score: u8, provider: &'static str, now: Instant) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.entries.len() > CLEANUP_THRESHOLD
            && now.saturating_duration_since(state.last_cleanup) >= self.ttl.min(CLEANUP_INTERVAL)
        {
            let CacheState { entries, order, .. } = &mut *state;
            entries.retain(|_, entry| entry.expires > now);
            order.retain(|key| entries.contains_key(key));
            state.last_cleanup = now;
        }

        let entry = CacheEntry {
            score,
            provider,
            expires: now + self.ttl,
        };
        if let Some(existing) = state.entries.get_mut(&ip) {
            *existing = entry;
            return;
        }

        if state.entries.len() == MAX_ENTRIES
            && let Some(oldest) = state.order.pop_front()
        {
            state.entries.remove(&oldest);
        }
        state.entries.insert(ip, entry);
        state.order.push_back(ip);
    }
}

#[cfg(test)]
#[path = "cache/tests.rs"]
mod tests;
