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
        let mut map = self.windows.lock().unwrap();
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
