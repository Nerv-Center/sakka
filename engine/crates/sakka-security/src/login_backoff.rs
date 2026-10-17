//! Per-username exponential backoff for failed login attempts.
//!
//! Slows brute-force attacks by adding artificial delay after repeated
//! failures on the same username. Delays apply regardless of whether the
//! username exists, so there is no user-enumeration side-channel.
//!
//! **Backoff schedule** (delay before responding):
//!
//! | Failures | Delay |
//! |----------|-------|
//! | 0–1      | 0 s   |
//! | 2        | 1 s   |
//! | 3        | 2 s   |
//! | 4        | 4 s   |
//! | 5        | 8 s   |
//! | N ≥ 2    | min(2^(N−2), max_delay) |
//!
//! Entries expire after `expiry` without new failures. Successful login
//! clears the entry immediately.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct LoginBackoff {
    entries: Mutex<HashMap<String, Entry>>,
    max_delay: Duration,
    expiry: Duration,
    max_entries: usize,
}

struct Entry {
    failures: u32,
    last_failure: Instant,
}

impl LoginBackoff {
    /// Create a new backoff tracker.
    ///
    /// - `max_delay`: cap on the backoff delay (e.g. 60 s)
    /// - `expiry`: window after which entries are forgotten (e.g. 30 min)
    /// - `max_entries`: hard cap on tracked usernames (prevents memory abuse
    ///   from login attempts against millions of random usernames)
    pub fn new(max_delay: Duration, expiry: Duration, max_entries: usize) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            max_delay,
            expiry,
            max_entries,
        }
    }

    /// Compute the delay that should be applied before processing a login
    /// attempt for this username. Returns `Duration::ZERO` if no delay.
    pub fn delay_for(&self, username: &str) -> Duration {
        let map = self.entries.lock().unwrap();
        let Some(entry) = map.get(username) else {
            return Duration::ZERO;
        };
        if entry.last_failure.elapsed() > self.expiry {
            return Duration::ZERO;
        }
        backoff_delay(entry.failures, self.max_delay)
    }

    /// Record a failed login attempt.
    pub fn record_failure(&self, username: &str) {
        let mut map = self.entries.lock().unwrap();
        let now = Instant::now();

        if let Some(entry) = map.get_mut(username) {
            if entry.last_failure.elapsed() > self.expiry {
                entry.failures = 1;
            } else {
                entry.failures = entry.failures.saturating_add(1);
            }
            entry.last_failure = now;
            return;
        }

        // New entry — evict oldest if at capacity.
        if map.len() >= self.max_entries {
            if let Some(oldest) = map
                .iter()
                .min_by_key(|(_, e)| e.last_failure)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(
            username.to_string(),
            Entry {
                failures: 1,
                last_failure: now,
            },
        );
    }

    /// Clear failure history (call on successful login).
    pub fn record_success(&self, username: &str) {
        self.entries.lock().unwrap().remove(username);
    }

    /// Evict expired entries (call from periodic cleanup loop).
    pub fn sweep_expired(&self) {
        let expiry = self.expiry;
        self.entries
            .lock()
            .unwrap()
            .retain(|_, e| e.last_failure.elapsed() <= expiry);
    }
}

/// Pure function: compute the delay for a given failure count.
fn backoff_delay(failures: u32, max_delay: Duration) -> Duration {
    if failures <= 1 {
        return Duration::ZERO;
    }
    // 2^(failures - 2) seconds, capped at max_delay.
    let exp = (failures - 2).min(30);
    let secs = 1u64.checked_shl(exp).unwrap_or(u64::MAX);
    Duration::from_secs(secs).min(max_delay)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_delay_without_failures() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100);
        assert_eq!(b.delay_for("alice"), Duration::ZERO);
    }

    #[test]
    fn no_delay_after_one_failure() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100);
        b.record_failure("alice");
        assert_eq!(b.delay_for("alice"), Duration::ZERO);
    }

    #[test]
    fn one_second_after_two_failures() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100);
        b.record_failure("alice");
        b.record_failure("alice");
        assert_eq!(b.delay_for("alice"), Duration::from_secs(1));
    }

    #[test]
    fn exponential_growth() {
        let b = LoginBackoff::new(Duration::from_secs(120), Duration::from_secs(1800), 100);
        for _ in 0..5 {
            b.record_failure("alice");
        }
        // 5 failures → 2^(5-2) = 8s
        assert_eq!(b.delay_for("alice"), Duration::from_secs(8));
    }

    #[test]
    fn capped_at_max_delay() {
        let b = LoginBackoff::new(Duration::from_secs(30), Duration::from_secs(1800), 100);
        for _ in 0..20 {
            b.record_failure("alice");
        }
        assert_eq!(b.delay_for("alice"), Duration::from_secs(30));
    }

    #[test]
    fn success_clears_history() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100);
        for _ in 0..5 {
            b.record_failure("alice");
        }
        assert!(b.delay_for("alice") > Duration::ZERO);
        b.record_success("alice");
        assert_eq!(b.delay_for("alice"), Duration::ZERO);
    }

    #[test]
    fn independent_usernames() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100);
        for _ in 0..5 {
            b.record_failure("alice");
        }
        assert!(b.delay_for("alice") > Duration::ZERO);
        assert_eq!(b.delay_for("bob"), Duration::ZERO);
    }

    #[test]
    fn sweep_removes_expired() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_millis(1), 100);
        b.record_failure("alice");
        std::thread::sleep(Duration::from_millis(5));
        b.sweep_expired();
        // After sweep, the expired entry is gone → no delay
        assert_eq!(b.delay_for("alice"), Duration::ZERO);
    }

    #[test]
    fn expired_entry_resets_on_new_failure() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_millis(1), 100);
        for _ in 0..5 {
            b.record_failure("alice");
        }
        std::thread::sleep(Duration::from_millis(5));
        // Entry expired → delay_for returns zero
        assert_eq!(b.delay_for("alice"), Duration::ZERO);
        // New failure after expiry resets to 1
        b.record_failure("alice");
        assert_eq!(b.delay_for("alice"), Duration::ZERO); // 1 failure = no delay
    }

    #[test]
    fn max_entries_evicts_oldest() {
        let b = LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 3);
        b.record_failure("first");
        std::thread::sleep(Duration::from_millis(1));
        b.record_failure("second");
        std::thread::sleep(Duration::from_millis(1));
        b.record_failure("third");
        // At capacity — next insert should evict "first" (oldest)
        b.record_failure("fourth");

        let map = b.entries.lock().unwrap();
        assert_eq!(map.len(), 3);
        assert!(!map.contains_key("first"), "oldest entry should be evicted");
        assert!(map.contains_key("fourth"), "new entry should be present");
    }

    #[test]
    fn backoff_delay_pure_function() {
        let max = Duration::from_secs(60);
        assert_eq!(backoff_delay(0, max), Duration::ZERO);
        assert_eq!(backoff_delay(1, max), Duration::ZERO);
        assert_eq!(backoff_delay(2, max), Duration::from_secs(1));
        assert_eq!(backoff_delay(3, max), Duration::from_secs(2));
        assert_eq!(backoff_delay(4, max), Duration::from_secs(4));
        assert_eq!(backoff_delay(5, max), Duration::from_secs(8));
        assert_eq!(backoff_delay(8, max), Duration::from_secs(60)); // capped
        assert_eq!(backoff_delay(100, max), Duration::from_secs(60)); // still capped
    }
}
