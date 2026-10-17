//! Token-bucket rate limiting, keyed by an arbitrary key (e.g. per-user `i64`).
//!
//! Complements the fixed-window [`super::ip::RateLimiter`]: a token bucket
//! admits a short burst (up to its capacity) and then settles to a steady
//! refill rate, with no window-edge double-burst. That makes it the better fit
//! for bursty, per-key workloads such as live preview compilation, where one
//! author should be able to flurry-edit but never monopolise a shared budget.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A token-bucket rate limiter keyed by `K` (e.g. per-user `i64`).
///
/// Each key owns a bucket holding up to `capacity` tokens, refilled at
/// `refill_per_sec` tokens/second. An allowed request consumes one token; an
/// empty bucket rejects. Unlike the fixed-window [`super::ip::RateLimiter`],
/// this admits a short burst (up to `capacity`) and then settles to the steady
/// refill rate, with no window-edge double-burst — a better fit for the bursty
/// "type, pause, type" pattern of live preview compilation.
pub struct TokenBucket<K: Eq + Hash> {
    buckets: Mutex<HashMap<K, Bucket>>,
    capacity: f64,
    refill_per_sec: f64,
    /// Amortised cleanup cadence — sweep fully-refilled (idle) buckets at most
    /// once per this period once the map grows past a threshold.
    cleanup_every: Duration,
    last_cleanup: Mutex<Instant>,
}

#[derive(Clone, Copy)]
struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

impl<K: Eq + Hash> TokenBucket<K> {
    /// `capacity` = maximum burst; `refill_per_sec` = sustained tokens/second.
    pub fn new(capacity: u32, refill_per_sec: f64) -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
            capacity: f64::from(capacity),
            refill_per_sec,
            cleanup_every: Duration::from_secs(60),
            last_cleanup: Mutex::new(Instant::now()),
        }
    }

    /// `true` if a token was available (request allowed), `false` if throttled.
    pub fn check(&self, key: K) -> bool {
        self.check_at(key, Instant::now())
    }

    /// Test seam: evaluate the bucket at an explicit instant. In production
    /// `now` comes from the monotonic `Instant::now()`; tests pass controlled
    /// instants to assert the refill math deterministically.
    pub fn check_at(&self, key: K, now: Instant) -> bool {
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());

        // Amortised cleanup: evict buckets that have fully refilled — an idle
        // key is indistinguishable from a fresh one (both start at `capacity`),
        // so dropping it bounds map growth without affecting any active limit.
        if map.len() > 1000 {
            let mut last = self.last_cleanup.lock().unwrap_or_else(|e| e.into_inner());
            if now.duration_since(*last) >= self.cleanup_every {
                let (cap, rate) = (self.capacity, self.refill_per_sec);
                map.retain(|_, b| {
                    let refilled = (b.tokens
                        + now.saturating_duration_since(b.last_refill).as_secs_f64() * rate)
                        .min(cap);
                    refilled < cap
                });
                *last = now;
            }
        }

        let (cap, rate) = (self.capacity, self.refill_per_sec);
        let bucket = map.entry(key).or_insert(Bucket {
            tokens: cap,
            last_refill: now,
        });
        let elapsed = now
            .saturating_duration_since(bucket.last_refill)
            .as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * rate).min(cap);
        bucket.last_refill = now;

        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh bucket allows a burst up to `capacity`, then throttles within
    /// the same instant (no time has passed, so no refill).
    #[test]
    fn burst_then_throttle() {
        let tb = TokenBucket::new(3, 1.0); // burst 3, 1 token/sec
        let t0 = Instant::now();
        assert!(tb.check_at(7i64, t0));
        assert!(tb.check_at(7i64, t0));
        assert!(tb.check_at(7i64, t0));
        assert!(
            !tb.check_at(7i64, t0),
            "4th request in the same instant is throttled"
        );
    }

    /// Tokens replenish at exactly `refill_per_sec`.
    #[test]
    fn refills_over_time() {
        let tb = TokenBucket::new(2, 1.0);
        let t0 = Instant::now();
        assert!(tb.check_at(1i64, t0));
        assert!(tb.check_at(1i64, t0));
        assert!(!tb.check_at(1i64, t0));
        // One second later exactly one token is back.
        assert!(tb.check_at(1i64, t0 + Duration::from_secs(1)));
        assert!(!tb.check_at(1i64, t0 + Duration::from_secs(1)));
    }

    /// Each key owns an independent bucket.
    #[test]
    fn keys_are_independent() {
        let tb = TokenBucket::new(1, 1.0);
        let t0 = Instant::now();
        assert!(tb.check_at(1i64, t0));
        assert!(!tb.check_at(1i64, t0));
        assert!(tb.check_at(2i64, t0), "a different key has its own bucket");
    }

    /// Idle time refills up to `capacity` but never beyond — no token hoarding.
    #[test]
    fn caps_at_capacity() {
        let tb = TokenBucket::new(2, 1.0);
        let t0 = Instant::now();
        assert!(tb.check_at(1i64, t0));
        assert!(tb.check_at(1i64, t0));
        assert!(!tb.check_at(1i64, t0));
        // 100s later would be +100 tokens, but the bucket caps at 2.
        let t1 = t0 + Duration::from_secs(100);
        assert!(tb.check_at(1i64, t1));
        assert!(tb.check_at(1i64, t1));
        assert!(
            !tb.check_at(1i64, t1),
            "tokens cap at capacity, they do not accumulate"
        );
    }
}
