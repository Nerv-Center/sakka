//! Firewall storage regressions.

use super::*;

// Rule writes in these tests each run under their own instance-token
// settings writer. The `*_on` helpers take the content database the writer
// holds settings authority on; the others open a new one for each write.
async fn allow_add(pool: &Pool, ip: &str, note: &str) -> Result<AllowEntry> {
    allow_add_on(&crate::test_support::pool().await, pool, ip, note).await
}

async fn allow_add_on(content: &Pool, pool: &Pool, ip: &str, note: &str) -> Result<AllowEntry> {
    let mut writer = crate::test_support::rule_writer(content).await;
    let result = super::allow_add(&mut writer, pool, ip, note).await;
    writer.commit().await?;
    result
}

async fn allow_remove(pool: &Pool, ip: &str) -> Result<bool> {
    let mut writer = crate::test_support::rule_writer(&crate::test_support::pool().await).await;
    let result = super::allow_remove(&mut writer, pool, ip).await;
    writer.commit().await?;
    result
}

async fn block_add(pool: &Pool, ip: &str, reason: &str) -> Result<BlocklistEntry> {
    block_add_on(&crate::test_support::pool().await, pool, ip, reason).await
}

async fn block_add_on(
    content: &Pool,
    pool: &Pool,
    ip: &str,
    reason: &str,
) -> Result<BlocklistEntry> {
    let mut writer = crate::test_support::rule_writer(content).await;
    let result = super::block_add(&mut writer, pool, ip, reason).await;
    writer.commit().await?;
    result
}

async fn block_remove(pool: &Pool, ip: &str) -> Result<bool> {
    let mut writer = crate::test_support::rule_writer(&crate::test_support::pool().await).await;
    let result = super::block_remove(&mut writer, pool, ip).await;
    writer.commit().await?;
    result
}

async fn move_block_to_allow(pool: &Pool, ip: &str) -> Result<AllowEntry> {
    let mut writer = crate::test_support::rule_writer(&crate::test_support::pool().await).await;
    let result = super::move_block_to_allow(&mut writer, pool, ip).await;
    writer.commit().await?;
    result
}

#[tokio::test]
async fn firewall_rule_revision_tracks_committed_writes_only() {
    let pool = crate::test_support::firewall_pool().await;
    let read_revision = || async {
        sqlx::query_scalar::<_, i64>("SELECT revision FROM firewall_revision WHERE id=1")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let initial = read_revision().await;
    block_add(&pool, "203.0.113.81", "synthetic").await.unwrap();
    assert_eq!(read_revision().await, initial + 1);

    let mut rolled_back = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO blocklist (ip, reason) VALUES ('203.0.113.82', 'synthetic')")
        .execute(&mut *rolled_back)
        .await
        .unwrap();
    rolled_back.rollback().await.unwrap();
    assert_eq!(read_revision().await, initial + 1);

    allow_add(&pool, "203.0.113.83", "synthetic").await.unwrap();
    assert_eq!(read_revision().await, initial + 2);
    assert!(block_remove(&pool, "203.0.113.81").await.unwrap());
    assert_eq!(read_revision().await, initial + 3);
}

#[tokio::test]
async fn firewall_snapshot_records_the_rules_revision_it_loaded() {
    let pool = crate::test_support::firewall_pool().await;
    let initial = FirewallSnapshot::load(&pool).await.unwrap();
    assert_eq!(initial.revision(), revision(&pool).await.unwrap());
    assert!(!initial.is_blocked("203.0.113.84"));

    block_add(&pool, "203.0.113.84", "synthetic").await.unwrap();
    let current = FirewallSnapshot::load(&pool).await.unwrap();
    assert!(current.revision() > initial.revision());
    assert_eq!(current.revision(), revision(&pool).await.unwrap());
    assert!(current.is_blocked("203.0.113.84"));
}

// ── Validation ──

#[test]
fn valid_ipv4() {
    assert!(validate_ip_or_cidr("1.2.3.4").is_ok());
}

#[test]
fn valid_ipv6() {
    assert!(validate_ip_or_cidr("::1").is_ok());
    assert!(validate_ip_or_cidr("2001:db8::1").is_ok());
}

#[test]
fn valid_cidr_v4() {
    assert!(validate_ip_or_cidr("10.0.0.0/8").is_ok());
    assert!(validate_ip_or_cidr("192.168.1.0/24").is_ok());
    assert!(validate_ip_or_cidr("0.0.0.0/0").is_ok());
}

#[test]
fn valid_cidr_v6() {
    assert!(validate_ip_or_cidr("2001:db8::/32").is_ok());
    assert!(validate_ip_or_cidr("::/0").is_ok());
}

#[test]
fn invalid_ip() {
    assert!(validate_ip_or_cidr("not-an-ip").is_err());
    assert!(validate_ip_or_cidr("999.999.999.999").is_err());
    assert!(validate_ip_or_cidr("").is_err());
}

#[test]
fn invalid_cidr() {
    assert!(validate_ip_or_cidr("1.2.3.4/33").is_err()); // prefix too large
    assert!(validate_ip_or_cidr("1.2.3.4/abc").is_err());
    assert!(validate_ip_or_cidr("not-ip/24").is_err());
}

// ── CIDR matching ──

#[test]
fn cidr_v4_contains() {
    let addr: IpAddr = "192.168.1.50".parse().unwrap();
    assert!(cidr_contains("192.168.1.0/24", addr));
    assert!(!cidr_contains("192.168.2.0/24", addr));
    assert!(cidr_contains("192.168.0.0/16", addr));
    assert!(cidr_contains("0.0.0.0/0", addr)); // matches everything
}

#[test]
fn cidr_v4_exact_host() {
    let addr: IpAddr = "1.2.3.4".parse().unwrap();
    assert!(cidr_contains("1.2.3.4/32", addr));
    assert!(!cidr_contains("1.2.3.5/32", addr));
}

#[test]
fn cidr_v6_contains() {
    let addr: IpAddr = "2001:db8::1".parse().unwrap();
    assert!(cidr_contains("2001:db8::/32", addr));
    assert!(!cidr_contains("2001:db9::/32", addr));
    assert!(cidr_contains("::/0", addr));
}

#[test]
fn cidr_v4_v6_mismatch() {
    let v4: IpAddr = "1.2.3.4".parse().unwrap();
    assert!(!cidr_contains("::1/128", v4)); // v6 cidr, v4 addr
}

// ── Database operations ──

#[tokio::test]
async fn allowlist_crud() {
    let pool = crate::test_support::firewall_pool().await;

    // Add
    let entry = allow_add(&pool, "1.2.3.4", "trusted server").await.unwrap();
    assert_eq!(entry.ip, "1.2.3.4");
    assert_eq!(entry.note, "trusted server");

    // List
    let list = allow_list_paginated(&pool, 100, 0).await.unwrap();
    assert_eq!(list.len(), 1);

    // Contains
    assert!(allow_contains(&pool, "1.2.3.4").await.unwrap());
    assert!(!allow_contains(&pool, "5.6.7.8").await.unwrap());

    // Remove
    assert!(allow_remove(&pool, "1.2.3.4").await.unwrap());
    assert!(!allow_contains(&pool, "1.2.3.4").await.unwrap());

    // Remove non-existent
    assert!(!allow_remove(&pool, "9.9.9.9").await.unwrap());
}

#[tokio::test]
async fn blocklist_crud() {
    let pool = crate::test_support::firewall_pool().await;

    let entry = block_add(&pool, "91.132.147.89", "abuse reports")
        .await
        .unwrap();
    assert_eq!(entry.ip, "91.132.147.89");
    assert_eq!(entry.reason, "abuse reports");

    assert!(block_contains(&pool, "91.132.147.89").await.unwrap());
    assert!(!block_contains(&pool, "8.8.8.8").await.unwrap());

    assert!(block_remove(&pool, "91.132.147.89").await.unwrap());
    assert!(!block_contains(&pool, "91.132.147.89").await.unwrap());
}

#[tokio::test]
async fn cidr_allowlist() {
    let pool = crate::test_support::firewall_pool().await;

    allow_add(&pool, "10.0.0.0/8", "internal network")
        .await
        .unwrap();
    assert!(allow_contains(&pool, "10.1.2.3").await.unwrap());
    assert!(allow_contains(&pool, "10.255.255.255").await.unwrap());
    assert!(!allow_contains(&pool, "11.0.0.1").await.unwrap());
}

#[tokio::test]
async fn cidr_blocklist() {
    let pool = crate::test_support::firewall_pool().await;

    block_add(&pool, "198.51.100.0/24", "known bad range")
        .await
        .unwrap();
    assert!(block_contains(&pool, "198.51.100.1").await.unwrap());
    assert!(block_contains(&pool, "198.51.100.254").await.unwrap());
    assert!(!block_contains(&pool, "198.51.101.1").await.unwrap());
}

#[tokio::test]
async fn duplicate_ip_rejected() {
    let pool = crate::test_support::firewall_pool().await;

    allow_add(&pool, "1.2.3.4", "first").await.unwrap();
    let dup = allow_add(&pool, "1.2.3.4", "second").await;
    assert!(dup.is_err()); // unique constraint
}

#[tokio::test]
async fn invalid_ip_rejected() {
    let pool = crate::test_support::firewall_pool().await;

    let result = allow_add(&pool, "not-an-ip", "bad").await;
    assert!(result.is_err());

    let result = block_add(&pool, "999.999.999.999", "bad").await;
    assert!(result.is_err());
}

// ── Admin-list cap regression ───────────────────────────────────────

/// The admin allow/blocklist views must stay bounded by their LIMIT: a
/// firewall with thousands of manual rules can never dump every row into
/// one response. The `/admin/firewall/allowlist` and `.../blocklist`
/// handlers default the limit to 100 and cap it at 500; this guards the
/// DB layer they call — same smell, same fix as the honeypot list.
#[tokio::test]
async fn allow_and_block_lists_enforce_limit_and_report_total() {
    let pool = crate::test_support::firewall_pool().await;
    let content = crate::test_support::pool().await;

    // More rows than a single page holds.
    for i in 0..150u32 {
        let ip = format!("10.0.{}.{}", i / 256, i % 256);
        allow_add_on(&content, &pool, &ip, "bulk").await.unwrap();
    }

    // A page returns at most `limit` rows, never the whole table...
    let page = allow_list_paginated(&pool, 100, 0).await.unwrap();
    assert_eq!(page.len(), 100, "LIMIT bounds the page, not the table size");

    // ...while count() still reports the true total for pagination metadata.
    assert_eq!(allow_count(&pool).await.unwrap(), 150);

    // A limit wider than the table simply returns everything present.
    let all = allow_list_paginated(&pool, 500, 0).await.unwrap();
    assert_eq!(all.len(), 150);

    // Same guarantees for the blocklist, a separate table/query pair.
    for i in 0..150u32 {
        let ip = format!("172.16.{}.{}", i / 256, i % 256);
        block_add_on(&content, &pool, &ip, "bulk").await.unwrap();
    }

    let page = block_list_paginated(&pool, 100, 0).await.unwrap();
    assert_eq!(page.len(), 100, "LIMIT bounds the page, not the table size");

    assert_eq!(block_count(&pool).await.unwrap(), 150);

    let all = block_list_paginated(&pool, 500, 0).await.unwrap();
    assert_eq!(all.len(), 150);
}

// ── Connection log ──

#[tokio::test]
async fn connection_log_insert_and_dedup() {
    let pool = crate::test_support::firewall_pool().await;

    // First block
    log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 1)
        .await
        .unwrap();
    let entries = log_list(&pool, 50, 0).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].ip, "1.2.3.4");
    assert_eq!(entries[0].reason, "tor");
    assert_eq!(entries[0].country.as_deref(), Some("DE"));
    assert_eq!(entries[0].hits, 1);

    // Same IP + reason = dedup (increment hits)
    log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 1)
        .await
        .unwrap();
    let entries = log_list(&pool, 50, 0).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].hits, 2);

    // Different reason = new entry
    log_block(
        &pool,
        "1.2.3.4",
        "reputation",
        Some(95),
        "abuseipdb",
        Some("DE"),
        1,
    )
    .await
    .unwrap();
    let entries = log_list(&pool, 50, 0).await.unwrap();
    assert_eq!(entries.len(), 2);
}

#[tokio::test]
async fn log_block_insert_sets_explicit_hits_delta() {
    let pool = crate::test_support::firewall_pool().await;

    log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 3)
        .await
        .unwrap();
    let entries = log_list(&pool, 50, 0).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].hits, 3,
        "INSERT arm must set hits to the delta, not the schema default of 1"
    );
}

#[tokio::test]
async fn log_block_conflict_adds_delta() {
    let pool = crate::test_support::firewall_pool().await;

    log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 3)
        .await
        .unwrap();
    log_block(&pool, "1.2.3.4", "tor", None, "tor-list", Some("DE"), 2)
        .await
        .unwrap();

    let entries = log_list(&pool, 50, 0).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].hits, 5,
        "ON CONFLICT arm must add the delta to the existing hits"
    );
}

#[tokio::test]
async fn connection_log_wide_counters_and_historical_retention() {
    let pool = crate::test_support::firewall_pool().await;
    log_block(
        &pool,
        "1.2.3.4",
        "tor",
        Some(3_000_000_000),
        "tor-list",
        None,
        3_000_000_000,
    )
    .await
    .unwrap();
    let entries = log_list(&pool, 10, 0).await.unwrap();
    assert_eq!(entries[0].score, Some(3_000_000_000));
    assert_eq!(entries[0].hits, 3_000_000_000);
    assert!(!entries[0].first_seen.is_empty());
    sqlx::query(crate::sq(
        "UPDATE connection_log SET last_seen = '2000-01-01 00:00:00' WHERE ip = $1",
    ))
    .bind("1.2.3.4")
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        log_list(&pool, 10, 0).await.unwrap()[0]
            .last_seen
            .starts_with("2000-01-01")
    );
    assert_eq!(delete_log_older_than(&pool, 1).await.unwrap(), 1);
}

#[tokio::test]
async fn connection_log_retention_past_the_calendar_is_an_error() {
    let pool = crate::test_support::firewall_pool().await;
    let error = delete_log_older_than(&pool, 100_000_000).await.unwrap_err();
    assert!(error.to_string().contains("retention"), "{error}");
    let error = delete_log_older_than(&pool, i64::MAX).await.unwrap_err();
    assert!(error.to_string().contains("retention"), "{error}");
}

#[tokio::test]
async fn connection_log_text_is_unchanged() {
    let pool = crate::test_support::firewall_pool().await;
    let before = sakka_content::dates::now_seconds();
    log_block(&pool, "198.51.100.7", "tor", None, "tor-list", None, 1)
        .await
        .unwrap();
    let after = sakka_content::dates::now_seconds();
    let entry = log_list(&pool, 10, 0).await.unwrap().remove(0);
    assert_eq!(entry.first_seen, entry.last_seen);
    #[cfg(feature = "sqlite")]
    assert!(
        (before..=after)
            .filter_map(sakka_content::dates::utc_seconds_z)
            .any(|text| text == entry.first_seen),
        "{} is not a second between {before} and {after}",
        entry.first_seen
    );
    #[cfg(feature = "postgres")]
    {
        let text = entry.first_seen.as_str();
        let (seconds, fraction) = text.split_at(19);
        assert!(
            seconds.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                10 => b == b' ',
                13 | 16 => b == b':',
                _ => b.is_ascii_digit(),
            }),
            "{text}"
        );
        assert!(
            fraction.is_empty()
                || (fraction.len() <= 7
                    && fraction.starts_with('.')
                    && fraction[1..].bytes().all(|b| b.is_ascii_digit())),
            "{text}"
        );
        let iso = format!("{}T{}Z", &seconds[..10], &seconds[11..]);
        assert!(
            (before..=after)
                .filter_map(sakka_content::dates::utc_seconds_z)
                .any(|text| text == iso),
            "{text} is not a second between {before} and {after}"
        );
    }
    assert_eq!(delete_log_older_than(&pool, 1).await.unwrap(), 0);
    assert_eq!(log_list(&pool, 10, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn connection_log_count() {
    let pool = crate::test_support::firewall_pool().await;

    assert_eq!(log_count(&pool).await.unwrap(), 0);
    log_block(&pool, "10.0.0.1", "vpn", None, "vpn-list", None, 1)
        .await
        .unwrap();
    log_block(&pool, "10.0.0.2", "geo", None, "geoip", Some("RU"), 1)
        .await
        .unwrap();
    assert_eq!(log_count(&pool).await.unwrap(), 2);
}

#[tokio::test]
async fn connection_log_pagination() {
    let pool = crate::test_support::firewall_pool().await;

    for i in 1..=5 {
        log_block(
            &pool,
            &format!("10.0.0.{i}"),
            "tor",
            None,
            "tor-list",
            None,
            1,
        )
        .await
        .unwrap();
    }

    let page1 = log_list(&pool, 2, 0).await.unwrap();
    assert_eq!(page1.len(), 2);
    let page2 = log_list(&pool, 2, 2).await.unwrap();
    assert_eq!(page2.len(), 2);
    let page3 = log_list(&pool, 2, 4).await.unwrap();
    assert_eq!(page3.len(), 1);
}

#[tokio::test]
async fn move_block_to_allow_works() {
    let pool = crate::test_support::firewall_pool().await;

    block_add(&pool, "5.6.7.8", "suspicious").await.unwrap();
    assert!(block_contains(&pool, "5.6.7.8").await.unwrap());

    let entry = move_block_to_allow(&pool, "5.6.7.8").await.unwrap();
    assert_eq!(entry.ip, "5.6.7.8");
    assert_eq!(entry.note, "Moved from blocklist");

    // Should be in allowlist now, not blocklist
    assert!(allow_contains(&pool, "5.6.7.8").await.unwrap());
    assert!(!block_contains(&pool, "5.6.7.8").await.unwrap());
}

#[tokio::test]
async fn move_to_allow_works_without_blocklist_entry() {
    let pool = crate::test_support::firewall_pool().await;

    // IP not in blocklist — should still add to allowlist
    let entry = move_block_to_allow(&pool, "9.9.9.9").await.unwrap();
    assert_eq!(entry.ip, "9.9.9.9");
    assert!(allow_contains(&pool, "9.9.9.9").await.unwrap());
}

// ── Scalability regression tests ────────────────────────────────────

/// Scalability regression: `block_contains` and `allow_contains` query
/// the database on every invocation — there is no in-memory cache.
///
/// Proof: closing the pool makes subsequent lookups fail immediately,
/// demonstrating that each call requires a live DB connection. With an
/// in-memory cache, lookups would still succeed on cached data even
/// after the pool is closed.
///
/// Impact: every API request triggers 2-4 DB queries just for firewall
/// checks (allow exact + CIDR, block exact + CIDR) before any business
/// logic runs.
#[tokio::test]
async fn scalability_firewall_lookups_hit_db_every_call() {
    let pool = crate::test_support::firewall_pool().await;
    block_add(&pool, "10.0.0.1", "test").await.unwrap();
    allow_add(&pool, "192.168.1.0/24", "trusted net")
        .await
        .unwrap();

    // Works while pool is alive — proves the DB path is exercised
    assert!(block_contains(&pool, "10.0.0.1").await.unwrap());
    assert!(allow_contains(&pool, "192.168.1.50").await.unwrap());

    // Close the pool — all connections dropped
    pool.close().await;

    // Both fail — no cache layer exists to serve stale results
    assert!(
        block_contains(&pool, "10.0.0.1").await.is_err(),
        "block_contains must fail without DB — no in-memory cache exists"
    );
    assert!(
        allow_contains(&pool, "192.168.1.50").await.is_err(),
        "allow_contains must fail without DB — no in-memory cache exists"
    );
}

/// Scalability regression: every `block_contains` call independently
/// round-trips to the DB. Mutations are visible on the very next call,
/// confirming there is no stale-read window from caching.
///
/// After adding a `FirewallCache` with periodic refresh, this test
/// should be updated: mutations will NOT be immediately visible — they
/// appear only after the next cache refresh cycle.
#[tokio::test]
async fn scalability_firewall_mutations_visible_immediately() {
    let pool = crate::test_support::firewall_pool().await;

    // Not blocked yet
    assert!(!block_contains(&pool, "10.0.0.1").await.unwrap());

    // Block, immediately visible
    block_add(&pool, "10.0.0.1", "test").await.unwrap();
    assert!(block_contains(&pool, "10.0.0.1").await.unwrap());

    // Unblock, immediately invisible
    block_remove(&pool, "10.0.0.1").await.unwrap();
    assert!(!block_contains(&pool, "10.0.0.1").await.unwrap());

    // Same for allowlist with CIDR
    assert!(!allow_contains(&pool, "172.16.5.10").await.unwrap());
    allow_add(&pool, "172.16.0.0/12", "internal").await.unwrap();
    assert!(allow_contains(&pool, "172.16.5.10").await.unwrap());
    allow_remove(&pool, "172.16.0.0/12").await.unwrap();
    assert!(!allow_contains(&pool, "172.16.5.10").await.unwrap());
}

/// Regression: moving an address that is already allowed failed with a server
/// error and left it on the blocklist. The log keeps its row after a move, so
/// the same address can be moved again.
#[tokio::test]
async fn moving_an_allowed_address_unblocks_it_and_keeps_its_note() {
    let pool = crate::test_support::firewall_pool().await;
    let existing = allow_add(&pool, "5.5.5.5", "pre-existing").await.unwrap();
    block_add(&pool, "5.5.5.5", "flagged").await.unwrap();

    let entry = move_block_to_allow(&pool, "5.5.5.5").await.unwrap();

    assert_eq!(
        (entry.id, entry.note.as_str()),
        (existing.id, "pre-existing")
    );
    assert!(!block_contains(&pool, "5.5.5.5").await.unwrap());
    let again = move_block_to_allow(&pool, "5.5.5.5").await.unwrap();
    assert_eq!(again.id, existing.id);
    assert!(allow_contains(&pool, "5.5.5.5").await.unwrap());
}

/// `move_block_to_allow` is atomic: if the allowlist cannot be written, the
/// address stays blocked.
#[tokio::test]
async fn move_block_to_allow_is_atomic() {
    let pool = crate::test_support::firewall_pool().await;
    block_add(&pool, "5.5.5.5", "flagged").await.unwrap();
    sqlx::query("DROP TABLE allowlist")
        .execute(&pool)
        .await
        .unwrap();

    assert!(move_block_to_allow(&pool, "5.5.5.5").await.is_err());

    assert!(block_contains(&pool, "5.5.5.5").await.unwrap());
}

// ── FirewallSnapshot tests ──────────────────────────────────────────

#[tokio::test]
async fn snapshot_load_and_exact_match() {
    let pool = crate::test_support::firewall_pool().await;
    allow_add(&pool, "1.2.3.4", "trusted").await.unwrap();
    block_add(&pool, "9.8.7.6", "malicious").await.unwrap();

    let snap = FirewallSnapshot::load(&pool).await.unwrap();

    assert!(snap.is_allowed("1.2.3.4"));
    assert!(!snap.is_allowed("5.5.5.5"));
    assert!(snap.is_blocked("9.8.7.6"));
    assert!(!snap.is_blocked("1.1.1.1"));
}

#[tokio::test]
async fn snapshot_cidr_matching() {
    let pool = crate::test_support::firewall_pool().await;
    allow_add(&pool, "10.0.0.0/8", "private").await.unwrap();
    block_add(&pool, "198.51.100.0/24", "test range")
        .await
        .unwrap();

    let snap = FirewallSnapshot::load(&pool).await.unwrap();

    assert!(snap.is_allowed("10.1.2.3"));
    assert!(snap.is_allowed("10.255.255.255"));
    assert!(!snap.is_allowed("11.0.0.1"));

    assert!(snap.is_blocked("198.51.100.1"));
    assert!(snap.is_blocked("198.51.100.254"));
    assert!(!snap.is_blocked("198.51.101.1"));
}

/// The cache serves lookups after the pool is closed — the whole point
/// of the cache is to avoid DB dependency on every request.
#[tokio::test]
async fn snapshot_survives_closed_pool() {
    let pool = crate::test_support::firewall_pool().await;
    block_add(&pool, "10.0.0.1", "test").await.unwrap();
    allow_add(&pool, "192.168.1.0/24", "net").await.unwrap();

    let snap = FirewallSnapshot::load(&pool).await.unwrap();

    // Close the pool — snapshot still works
    pool.close().await;

    assert!(snap.is_blocked("10.0.0.1"));
    assert!(snap.is_allowed("192.168.1.50"));
    assert!(!snap.is_blocked("99.99.99.99"));
}

#[test]
fn snapshot_empty_matches_nothing() {
    let snap = FirewallSnapshot::empty();
    assert!(!snap.is_allowed("1.2.3.4"));
    assert!(!snap.is_blocked("1.2.3.4"));
}

#[test]
fn snapshot_invalid_ip_returns_false() {
    let snap = FirewallSnapshot::empty();
    assert!(!snap.is_allowed("not-an-ip"));
    assert!(!snap.is_blocked("not-an-ip"));
}
