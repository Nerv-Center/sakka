use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Simple fixed-window per-IP rate limiter.
///
/// Tracks request counts per IP within a time window and rejects
/// requests that exceed the limit.
pub struct RateLimiter {
    windows: Mutex<HashMap<IpAddr, (u32, Instant)>>,
    max_requests: u32,
    window: Duration,
}

impl RateLimiter {
    pub fn new(max_requests: u32, window: Duration) -> Self {
        Self {
            windows: Mutex::new(HashMap::new()),
            max_requests,
            window,
        }
    }

    /// Returns `true` if the request is allowed, `false` if rate-limited.
    pub fn check(&self, ip: IpAddr) -> bool {
        let mut map = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();

        // Lazy cleanup: when map gets large, sweep expired entries
        if map.len() > 1000 {
            map.retain(|_, (_, start)| now.duration_since(*start) < self.window);
        }

        let entry = map.entry(ip).or_insert((0, now));

        if now.duration_since(entry.1) >= self.window {
            // Window expired — start a new one
            *entry = (1, now);
            true
        } else if entry.0 >= self.max_requests {
            false
        } else {
            entry.0 += 1;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_rate_limiting() {
        let limiter = RateLimiter::new(3, Duration::from_secs(60));
        let ip: IpAddr = "1.2.3.4".parse().unwrap();

        assert!(limiter.check(ip));
        assert!(limiter.check(ip));
        assert!(limiter.check(ip));
        assert!(!limiter.check(ip), "4th request should be rejected");
    }

    #[test]
    fn different_ips_independent() {
        let limiter = RateLimiter::new(1, Duration::from_secs(60));
        let ip_a: IpAddr = "1.1.1.1".parse().unwrap();
        let ip_b: IpAddr = "2.2.2.2".parse().unwrap();

        assert!(limiter.check(ip_a));
        assert!(!limiter.check(ip_a));
        assert!(limiter.check(ip_b), "different IP should have its own window");
    }

    /// After a thread panics while holding the Mutex, the lock is poisoned.
    /// The fix uses unwrap_or_else(|e| e.into_inner()) to recover the inner
    /// data and continue serving — rate limiting degrades gracefully instead
    /// of crashing the server for all IPs.
    #[test]
    fn lock_poison_recovers_gracefully() {
        let limiter = std::sync::Arc::new(RateLimiter::new(100, Duration::from_secs(60)));
        let ip: IpAddr = "10.0.0.1".parse().unwrap();

        // Poison the lock by panicking inside a thread that holds it.
        let limiter_clone = limiter.clone();
        let handle = std::thread::spawn(move || {
            let _guard = limiter_clone.windows.lock().unwrap();
            panic!("intentional panic to poison the lock");
        });
        let _ = handle.join(); // thread panicked, lock is now poisoned

        // After the fix: check() recovers from the poisoned lock and
        // continues to function normally.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            limiter.check(ip)
        }));
        assert!(
            result.is_ok(),
            "check() must recover from a poisoned Mutex, not panic"
        );
        assert!(result.unwrap(), "request should be allowed after recovery");
    }
}
