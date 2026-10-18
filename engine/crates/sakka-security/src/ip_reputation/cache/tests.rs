//! Provider-score cache behavior.

use super::*;

// ── Cache tests ──

#[test]
fn cache_stores_and_retrieves() {
    let cache = ReputationCache::new(Duration::from_secs(60));
    let ip: IpAddr = "8.8.8.8".parse().unwrap();
    cache.set(ip, 42, "test");
    let result = cache.get(&ip);
    assert_eq!(result, Some((42, "test")));
}

#[test]
fn cache_expires() {
    let cache = ReputationCache::new(Duration::from_millis(1));
    let ip: IpAddr = "8.8.8.8".parse().unwrap();
    cache.set(ip, 50, "test");
    std::thread::sleep(Duration::from_millis(10));
    assert!(cache.get(&ip).is_none());
}

#[test]
fn cache_miss_returns_none() {
    let cache = ReputationCache::new(Duration::from_secs(60));
    let ip: IpAddr = "1.2.3.4".parse().unwrap();
    assert!(cache.get(&ip).is_none());
}

#[test]
fn cache_different_ips_independent() {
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
    let cache = ReputationCache::new(Duration::from_secs(60));
    let ip: IpAddr = "8.8.8.8".parse().unwrap();
    cache.set(ip, 10, "first");
    cache.set(ip, 99, "second");
    assert_eq!(cache.get(&ip), Some((99, "second")));
}

#[test]
fn cache_cleanup_on_large_size() {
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
    let map = cache.entries.lock().unwrap();
    assert_eq!(
        map.len(),
        1,
        "only the fresh entry should remain, got {}",
        map.len()
    );
}

