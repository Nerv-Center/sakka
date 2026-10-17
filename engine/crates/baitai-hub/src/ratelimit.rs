//! A minimal per-key token-bucket rate limiter for the hub's worker plane.
//!
//! The hub limits the worker plane by API key id (an `i64`), like an AI API:
//! it is blind to who holds the key; the key is the unit of budget. Each key
//! owns a bucket of up to `capacity` tokens refilled at `refill_per_sec`; an
//! allowed call consumes one, an empty bucket throttles. This admits a short
//! burst then settles to the steady refill rate.
//!
//! Self-contained on purpose (no `sakka-security` dependency): the hub is a
//! standalone service. The worker fleet is small and steadily-polling, so this
//! deliberately omits the amortised cleanup sweep of the in-tree bucket — the
//! key set is bounded by the number of issued worker keys.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// A token-bucket rate limiter keyed by the worker key id (`i64`).
pub struct TokenBucket {
    buckets: Mutex<HashMap<i64, Bucket>>,
    capacity: f64,
    refill_per_sec: f64,
}

#[derive(Clone, Copy)]
struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

impl TokenBucket {
    /// `capacity` = maximum burst; `refill_per_sec` = sustained tokens/second.
    pub fn new(capacity: u32, refill_per_sec: f64) -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
            capacity: f64::from(capacity),
            refill_per_sec,
        }
    }

    /// `true` if a token was available (request allowed), `false` if throttled.
    pub fn check(&self, key: i64) -> bool {
        self.check_at(key, Instant::now())
    }

    /// Test seam: evaluate the bucket at an explicit instant. Production uses the
    /// monotonic `Instant::now()`; tests pass controlled instants to assert the
    /// refill math deterministically.
    pub fn check_at(&self, key: i64, now: Instant) -> bool {
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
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
    use std::time::Duration;

    #[test]
    fn burst_then_throttle() {
        let tb = TokenBucket::new(3, 1.0);
        let t0 = Instant::now();
        assert!(tb.check_at(7, t0));
        assert!(tb.check_at(7, t0));
        assert!(tb.check_at(7, t0));
        assert!(
            !tb.check_at(7, t0),
            "4th request in the same instant is throttled"
        );
    }

    #[test]
    fn refills_over_time() {
        let tb = TokenBucket::new(2, 1.0);
        let t0 = Instant::now();
        assert!(tb.check_at(1, t0));
        assert!(tb.check_at(1, t0));
        assert!(!tb.check_at(1, t0));
        assert!(
            tb.check_at(1, t0 + Duration::from_secs(1)),
            "one token refilled after 1s"
        );
        assert!(!tb.check_at(1, t0 + Duration::from_secs(1)));
    }

    #[test]
    fn keys_are_independent() {
        let tb = TokenBucket::new(1, 1.0);
        let t0 = Instant::now();
        assert!(tb.check_at(1, t0));
        assert!(!tb.check_at(1, t0));
        assert!(tb.check_at(2, t0), "a different key has its own bucket");
    }

    #[test]
    fn caps_at_capacity() {
        let tb = TokenBucket::new(2, 1.0);
        let t0 = Instant::now();
        assert!(tb.check_at(1, t0));
        assert!(tb.check_at(1, t0));
        assert!(!tb.check_at(1, t0));
        // 100s later would be +100 tokens, but the bucket caps at 2.
        let t1 = t0 + Duration::from_secs(100);
        assert!(tb.check_at(1, t1));
        assert!(tb.check_at(1, t1));
        assert!(
            !tb.check_at(1, t1),
            "tokens cap at capacity; they do not accumulate"
        );
    }
}
