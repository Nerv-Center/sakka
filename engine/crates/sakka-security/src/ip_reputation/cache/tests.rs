//! Provider-score cache behavior.

#[test]
fn cache_does_not_grow_beyond_twenty_thousand_live_entries() {
    use super::{Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(3600));
    for index in 0..20_001u32 {
        cache.set(IpAddr::V4(std::net::Ipv4Addr::from(index)), 0, "test");
    }
    assert!(
        cache.state.lock().unwrap().entries.len() <= 20_000,
        "distinct live provider results must not grow the cache beyond its bound"
    );
}

// ── Cache tests ──

#[test]
fn cache_stores_and_retrieves() {
    use super::{Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(60));
    let ip: IpAddr = "8.8.8.8".parse().unwrap();
    cache.set(ip, 42, "test");
    let result = cache.get(&ip);
    assert_eq!(result, Some((42, "test")));
}

#[test]
fn cache_expires() {
    use super::{Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_millis(1));
    let ip: IpAddr = "8.8.8.8".parse().unwrap();
    cache.set(ip, 50, "test");
    std::thread::sleep(Duration::from_millis(10));
    assert!(cache.get(&ip).is_none());
}

#[test]
fn cache_miss_returns_none() {
    use super::{Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(60));
    let ip: IpAddr = "1.2.3.4".parse().unwrap();
    assert!(cache.get(&ip).is_none());
}

#[test]
fn cache_different_ips_independent() {
    use super::{Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(60));
    let ip_a: IpAddr = "1.1.1.1".parse().unwrap();
    let ip_b: IpAddr = "2.2.2.2".parse().unwrap();
    cache.set(ip_a, 10, "a");
    cache.set(ip_b, 90, "b");
    assert_eq!(cache.get(&ip_a), Some((10, "a")));
    assert_eq!(cache.get(&ip_b), Some((90, "b")));
}

#[test]
fn cache_overwrite() {
    use super::{Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(60));
    let ip: IpAddr = "8.8.8.8".parse().unwrap();
    cache.set(ip, 10, "first");
    cache.set(ip, 99, "second");
    assert_eq!(cache.get(&ip), Some((99, "second")));
}

#[test]
fn cache_cleanup_on_large_size() {
    use super::{Duration, IpAddr, ReputationCache};

    // Use 100ms TTL — Windows Instant has ~15ms resolution
    let cache = ReputationCache::new(Duration::from_millis(100));
    // Fill with > 5000 entries
    for i in 0..5100u32 {
        let ip: IpAddr = IpAddr::V4(std::net::Ipv4Addr::from(i + 1));
        cache.set(ip, 0, "test");
    }
    // Wait for ALL entries to expire
    std::thread::sleep(Duration::from_millis(200));
    // Insert one more to trigger cleanup (map.len() > 5000)
    let fresh_ip: IpAddr = "99.99.99.99".parse().unwrap();
    cache.set(fresh_ip, 50, "test");
    // All expired entries should be cleaned up, only the fresh one remains
    let state = cache.state.lock().unwrap();
    assert_eq!(
        state.entries.len(),
        1,
        "only the fresh entry should remain, got {}",
        state.entries.len()
    );
    assert_eq!(state.order.len(), 1);
}

#[test]
fn cache_refresh_extends_expiry_without_growing_fifo() {
    use super::{Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(10));
    let now = std::time::Instant::now();
    let ip: IpAddr = "203.0.113.1".parse().unwrap();
    cache.set_at(ip, 10, "first", now);
    for second in 1..=5 {
        cache.set_at(ip, 42, "refreshed", now + Duration::from_secs(second));
    }
    assert_eq!(
        cache.get_at(&ip, now + Duration::from_secs(10)),
        Some((42, "refreshed"))
    );
    assert_eq!(cache.get_at(&ip, now + Duration::from_secs(15)), None);
    let state = cache.state.lock().unwrap();
    assert_eq!(state.entries.len(), 1);
    assert_eq!(state.order.len(), 1);
}

#[test]
fn cache_evicts_fifo_without_reordering_refreshed_entries() {
    use super::{Duration, IpAddr, MAX_ENTRIES, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(3600));
    let now = std::time::Instant::now();
    for index in 0..MAX_ENTRIES as u32 {
        cache.set_at(IpAddr::V4(std::net::Ipv4Addr::from(index)), 0, "test", now);
    }
    let oldest = IpAddr::V4(std::net::Ipv4Addr::from(0));
    cache.set_at(oldest, 99, "refresh", now + Duration::from_secs(1));
    let newest = IpAddr::V4(std::net::Ipv4Addr::from(MAX_ENTRIES as u32));
    cache.set_at(newest, 42, "new", now + Duration::from_secs(2));
    assert_eq!(cache.get_at(&oldest, now + Duration::from_secs(2)), None);
    assert_eq!(
        cache.get_at(&newest, now + Duration::from_secs(2)),
        Some((42, "new"))
    );
    let state = cache.state.lock().unwrap();
    assert_eq!(state.entries.len(), MAX_ENTRIES);
    assert_eq!(state.order.len(), MAX_ENTRIES);
    assert_eq!(
        state.order.front(),
        Some(&IpAddr::V4(std::net::Ipv4Addr::from(1)))
    );
}

#[test]
fn cache_sweeps_at_most_once_per_cleanup_interval() {
    use super::{CLEANUP_INTERVAL, CLEANUP_THRESHOLD, Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(3600));
    let now = std::time::Instant::now();
    let initial_cleanup = cache.state.lock().unwrap().last_cleanup;
    for index in 0..CLEANUP_THRESHOLD as u32 + 2 {
        cache.set_at(IpAddr::V4(std::net::Ipv4Addr::from(index)), 0, "test", now);
    }
    assert_eq!(cache.state.lock().unwrap().last_cleanup, initial_cleanup);
    let next_cleanup = now + CLEANUP_INTERVAL;
    let fresh_ip: IpAddr = "203.0.113.9".parse().unwrap();
    cache.set_at(fresh_ip, 1, "test", next_cleanup);
    assert_eq!(cache.state.lock().unwrap().last_cleanup, next_cleanup);
    cache.set_at(fresh_ip, 2, "test", next_cleanup + Duration::from_secs(1));
    assert_eq!(cache.state.lock().unwrap().last_cleanup, next_cleanup);
}

#[test]
fn cache_reinserts_expired_keys_without_duplicate_fifo_entries() {
    use super::{CLEANUP_THRESHOLD, Duration, IpAddr, ReputationCache};

    let cache = ReputationCache::new(Duration::from_secs(10));
    let now = std::time::Instant::now();
    for index in 0..CLEANUP_THRESHOLD as u32 + 1 {
        cache.set_at(IpAddr::V4(std::net::Ipv4Addr::from(index)), 0, "test", now);
    }
    let ip = IpAddr::V4(std::net::Ipv4Addr::from(0));
    cache.set_at(ip, 42, "new", now + Duration::from_secs(11));
    assert_eq!(
        cache.get_at(&ip, now + Duration::from_secs(11)),
        Some((42, "new"))
    );
    let state = cache.state.lock().unwrap();
    assert_eq!(state.entries.len(), 1);
    assert_eq!(state.order.iter().filter(|key| **key == ip).count(), 1);
}
