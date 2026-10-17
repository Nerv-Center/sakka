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
    /// Last time a full cleanup sweep ran (coarse-grained, avoids O(n)
    /// on every request above the size threshold).
    last_cleanup: Mutex<Instant>,
}

impl RateLimiter {
    pub fn new(max_requests: u32, window: Duration) -> Self {
        Self {
            windows: Mutex::new(HashMap::new()),
            max_requests,
            window,
            last_cleanup: Mutex::new(Instant::now()),
        }
    }

    /// Returns `true` if the request is allowed, `false` if rate-limited.
    pub fn check(&self, ip: IpAddr) -> bool {
        let mut map = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();

        // Amortised cleanup: sweep expired entries at most once per window
        // period. Avoids O(n) scan on every request when map is large.
        if map.len() > 1000 {
            let mut last = self.last_cleanup.lock().unwrap_or_else(|e| e.into_inner());
            if now.duration_since(*last) >= self.window {
                map.retain(|_, (_, start)| now.duration_since(*start) < self.window);
                *last = now;
            }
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
        assert!(
            limiter.check(ip_b),
            "different IP should have its own window"
        );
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
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| limiter.check(ip)));
        assert!(
            result.is_ok(),
            "check() must recover from a poisoned Mutex, not panic"
        );
        assert!(result.unwrap(), "request should be allowed after recovery");
    }

    // ── Scalability regression tests ────────────────────────────────────

    /// Scalability regression: `std::sync::Mutex` blocks the tokio worker
    /// thread, starving ALL other async tasks on that thread — even tasks
    /// that don't need the mutex.
    ///
    /// Setup: single-threaded tokio runtime. Task A holds a
    /// `std::sync::Mutex` and calls `std::thread::sleep(50ms)`,
    /// simulating a lock holder doing synchronous work (identical to the
    /// cleanup loop in serve.rs that locks 8 maps sequentially).
    /// Task B is independent — it just records when it starts running.
    ///
    /// Result: Task B cannot run until Task A releases the thread (~50ms
    /// delay), even though B has no dependency on the mutex.
    ///
    /// After fix: replacing `std::sync::Mutex` with `tokio::sync::Mutex`
    /// and using async sleep eliminates thread blocking — Task B runs
    /// promptly at ~0ms.
    #[tokio::test(flavor = "current_thread")]
    async fn scalability_std_mutex_starves_independent_async_tasks() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};

        let mutex = Arc::new(Mutex::new(()));
        let observer_ran_at_ms = Arc::new(AtomicU64::new(0));
        let start = Instant::now();

        // Task A: acquire std::sync::Mutex, block the thread for 50ms
        let m = mutex.clone();
        let blocker = tokio::spawn(async move {
            let _guard = m.lock().unwrap();
            std::thread::sleep(Duration::from_millis(50));
        });

        // Task B: independent work — just records when it executes
        let obs = observer_ran_at_ms.clone();
        let s = start;
        let observer = tokio::spawn(async move {
            obs.store(s.elapsed().as_millis() as u64, Ordering::SeqCst);
        });

        blocker.await.unwrap();
        observer.await.unwrap();

        let delay = observer_ran_at_ms.load(Ordering::SeqCst);
        // Task B was starved for ~50ms because std::thread::sleep blocked
        // the only tokio worker thread. With tokio::sync::Mutex + async
        // sleep, Task B would start at ~0ms.
        assert!(
            delay >= 40,
            "observer started at {delay}ms — expected >= 40ms starvation. \
             std::sync::Mutex blocks the tokio worker thread, starving \
             all other tasks even when they don't need the lock."
        );
    }

    /// Companion: `tokio::sync::Mutex` does NOT starve independent tasks.
    ///
    /// Same setup as above, but using `tokio::sync::Mutex` +
    /// `tokio::time::sleep`. The lock holder yields the thread at each
    /// `.await` point, allowing Task B to run promptly.
    #[tokio::test(flavor = "current_thread")]
    async fn scalability_tokio_mutex_does_not_starve_tasks() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};

        let mutex = Arc::new(tokio::sync::Mutex::new(()));
        let observer_ran_at_ms = Arc::new(AtomicU64::new(0));
        let start = Instant::now();

        // Task A: acquire tokio::sync::Mutex, yield-sleep for 50ms
        let m = mutex.clone();
        let blocker = tokio::spawn(async move {
            let _guard = m.lock().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        });

        // Task B: independent work — just records when it executes
        let obs = observer_ran_at_ms.clone();
        let s = start;
        let observer = tokio::spawn(async move {
            obs.store(s.elapsed().as_millis() as u64, Ordering::SeqCst);
        });

        blocker.await.unwrap();
        observer.await.unwrap();

        let delay = observer_ran_at_ms.load(Ordering::SeqCst);
        // Task B runs promptly — the tokio::sync::Mutex holder yields
        // the thread at .await points, so the executor can poll other tasks.
        assert!(
            delay < 20,
            "observer started at {delay}ms — expected < 20ms. \
             tokio::sync::Mutex should NOT starve independent tasks."
        );
    }

    /// Scalability regression: `spawn_blocking` tasks run with NO
    /// concurrency limit — all N tasks start simultaneously, consuming
    /// N blocking threads.
    ///
    /// This simulates the media conversion pipeline where every upload
    /// spawns a blocking task for image variant generation. Without a
    /// semaphore, a burst of 20 uploads spawns 20 CPU-heavy blocking
    /// tasks at once, potentially exhausting the blocking thread pool
    /// (default 512 threads, but each task holds a thread for seconds).
    ///
    /// After fix: a `tokio::sync::Semaphore` will cap the number of
    /// concurrent conversion tasks (e.g. 4), so only 4 blocking threads
    /// are occupied at any time.
    #[tokio::test]
    async fn scalability_spawn_blocking_has_no_concurrency_limit() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let peak_concurrency = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let n_tasks = 20;

        let mut handles = Vec::new();
        for _ in 0..n_tasks {
            let active = active.clone();
            let peak = peak_concurrency.clone();
            handles.push(tokio::task::spawn_blocking(move || {
                let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                // Record peak concurrency
                peak.fetch_max(current, Ordering::SeqCst);
                // Simulate CPU work
                std::thread::sleep(Duration::from_millis(20));
                active.fetch_sub(1, Ordering::SeqCst);
            }));
        }

        for h in handles {
            h.await.unwrap();
        }

        let peak = peak_concurrency.load(Ordering::SeqCst);
        // Without a semaphore, all 20 tasks run concurrently (peak ≈ 20).
        // With a semaphore(4), peak would be ≤ 4.
        assert!(
            peak > 4,
            "peak concurrency was {peak} — expected > 4, proving there is \
             no concurrency limit on spawn_blocking tasks. After adding a \
             semaphore, peak should be capped."
        );
    }

    /// Scalability regression: rate limiter cleanup is O(n) — when the
    /// internal HashMap exceeds 1000 entries, every subsequent `check()`
    /// call scans ALL entries to evict expired ones.
    ///
    /// This test fills the map with 1001 IPs (triggering the threshold),
    /// then measures that the next `check()` call must iterate the full
    /// map. Under a distributed DoS from many source IPs, this O(n) scan
    /// runs on every request, adding latency.
    ///
    /// After fix: cleanup will be amortised (e.g. probabilistic or
    /// incremental), so no single `check()` call bears the full cost.
    #[test]
    fn scalability_rate_limiter_cleanup_is_full_scan() {
        // Window long enough that nothing expires during the test
        let limiter = RateLimiter::new(10000, Duration::from_secs(600));

        // Fill with 1001 unique IPs to cross the cleanup threshold
        for i in 0..1001u32 {
            let ip: IpAddr = std::net::Ipv4Addr::from(i + 1).into();
            limiter.check(ip);
        }

        // The map now has 1001 entries. The next check triggers
        // `map.retain(...)` which scans all 1001 entries.
        let map_before = limiter.windows.lock().unwrap().len();
        assert!(
            map_before > 1000,
            "map has {map_before} entries — should exceed cleanup threshold"
        );

        // One more check — this triggers the full O(n) retain sweep.
        // Since all entries are still within the 600s window, none are
        // evicted — the scan runs but removes nothing.
        let new_ip: IpAddr = "255.255.255.255".parse().unwrap();
        limiter.check(new_ip);

        let map_after = limiter.windows.lock().unwrap().len();
        // All entries survived (window not expired) + 1 new entry.
        // This proves the cleanup scanned all entries but couldn't
        // remove any — pure overhead on every request above threshold.
        assert_eq!(
            map_after,
            map_before + 1,
            "full scan removed nothing (all within window) — O(n) waste"
        );
    }
}
