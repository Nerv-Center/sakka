//! Measures log pages and counts against migrated, isolated database fixtures.

#![allow(
    clippy::unwrap_used,
    reason = "a benchmark fails loudly on setup errors"
)]

use criterion::{Criterion, criterion_group, criterion_main};
use sakka_content::dates::now_seconds;
use sakka_db::logs::{LogFilter, LogKey, LogOrder, LogPage, LogPageRow, LogReader, firewall};
use sakka_db::test_support;
use sakka_db::users::{self, Role};
use sakka_db::{Pool, sq};
use tokio::runtime::{Builder, Runtime};

const ROWS: i64 = 100_000;
const SPACES: i64 = 20;
const POSTS_PER_SPACE: i64 = 1_000;
const PAGE_SIZE: i64 = 50;
const ENCODE_WALK_SIZE: i64 = 500;
const SECONDS_PER_DAY: i64 = 86_400;
const MILLIS_PER_SECOND: i64 = 1_000;

#[cfg(feature = "sqlite")]
const SERIES: &str = "WITH RECURSIVE numbers(g) AS (
    SELECT 0 UNION ALL SELECT g + 1 FROM numbers WHERE g < $1 - 1
), seed(g, seed_time) AS (SELECT g, $2 FROM numbers)";
#[cfg(feature = "postgres")]
const SERIES: &str = "WITH seed(g, seed_time) AS (
    SELECT g, $2 FROM generate_series(CAST(0 AS BIGINT), $1 - 1) AS series(g)
)";

fn space_slug(index: &'static str) -> String {
    #[cfg(feature = "sqlite")]
    let slug = format!("printf('s%02d', {index})");
    #[cfg(feature = "postgres")]
    let slug = format!("('s' || lpad(CAST({index} AS TEXT), 2, '0'))");
    slug
}

/// The SQL fragments are fixed fixture expressions. Row count and time are bound.
async fn seed_rows(pool: &Pool, count: i64, now: i64, insert: String) {
    let result = sqlx::query(sq(&format!("{SERIES} {insert}")))
        .bind(count)
        .bind(now)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(i64::try_from(result.rows_affected()).unwrap(), count);
}

async fn seed_content(pool: &Pool, now: i64) -> i64 {
    let mut ids = Vec::new();
    for (name, role) in [("u1", Role::Admin), ("u2", Role::User), ("u3", Role::User)] {
        ids.push(users::create(pool, name, "$2b$hash", role).await.unwrap());
    }
    assert_eq!(ids, [1, 2, 3]);
    let actor = ids[0];

    let slug = space_slug("g");
    seed_rows(
        pool,
        SPACES,
        now,
        format!(
            "INSERT INTO spaces (slug, name, visibility)
             SELECT {slug}, {slug}, CASE WHEN g % 2 = 0 THEN 'public' ELSE 'private' END
             FROM seed"
        ),
    )
    .await;
    sqlx::query(
        "INSERT INTO content_references (key, kind, slug, state)
         SELECT 'ref-' || s.slug, 'space', s.slug, 0 FROM spaces AS s
         WHERE NOT EXISTS (SELECT 1 FROM content_references AS r
             WHERE r.kind = 'space' AND r.slug = s.slug AND r.state = 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(sq(
        "INSERT INTO space_permissions (space_slug, user_id, role)
         VALUES ('s01', $1, 'space-admin'), ('s03', $1, 'space-admin')",
    ))
    .bind(actor)
    .execute(pool)
    .await
    .unwrap();

    let space = space_slug("g / 1000");
    seed_rows(
        pool,
        SPACES * POSTS_PER_SPACE,
        now,
        format!(
            "INSERT INTO posts (space, category, slug, title, date, draft, visibility, author_id, file_mtime)
             SELECT {space}, 'c', 'p' || (g % 1000), 'x', 'x', g % 10 = 0, 'public', 2, 0
             FROM seed"
        ),
    )
    .await;
    seed_audit(pool, now).await;
    seed_honeypot(pool, now).await;
    seed_encode(pool, now).await;
    sqlx::query("ANALYZE").execute(pool).await.unwrap();
    actor
}

async fn seed_audit(pool: &Pool, now: i64) {
    let post_space = space_slug("(g * 31) % 20");
    seed_rows(
        pool,
        ROWS,
        now,
        format!(
            ", audit_rows AS (
                SELECT g, seed_time, (g * 7919) % 100 AS event_kind, {post_space} AS ps,
                       CASE WHEN (g * 13) % 100 < 5 THEN 'gone' || g
                            ELSE 'p' || ((g * 17) % 1000) END AS slug
                FROM seed
            )
            INSERT INTO audit_log
                (action, resource_type, resource_id, user_id, username, ip_addr, created_at,
                 scope_key, post_space, post_category, post_slug)
            SELECT CASE WHEN event_kind < 10 THEN 'media.upload' WHEN event_kind < 50 THEN 'post.update'
                        ELSE 'settings.update' END,
                   CASE WHEN event_kind < 10 THEN 'media' WHEN event_kind < 50 THEN 'post' ELSE 'settings' END,
                   CASE WHEN event_kind < 10 THEN 'harbour-' || g || '.jpg'
                        WHEN event_kind < 50 THEN ps || '/c/' || slug END,
                   CASE WHEN event_kind BETWEEN 10 AND 49 THEN 1 + g % 3 ELSE 1 END,
                   'mira', '192.0.2.10', seed_time - g * 77,
                   CASE WHEN event_kind < 10 THEN 'user:' || (1 + g % 3)
                        WHEN event_kind < 50 THEN (SELECT key FROM content_references AS r
                            WHERE r.kind = 'space' AND r.slug = ps AND r.state = 0)
                        ELSE '' END,
                   CASE WHEN event_kind BETWEEN 10 AND 49 THEN ps END,
                   CASE WHEN event_kind BETWEEN 10 AND 49 THEN 'c' END,
                   CASE WHEN event_kind BETWEEN 10 AND 49 THEN slug END
            FROM audit_rows"
        ),
    )
    .await;
}

async fn seed_firewall(pool: &Pool, now: i64) {
    #[cfg(feature = "sqlite")]
    let timestamp =
        |seconds: &str| format!("strftime('%Y-%m-%dT%H:%M:%SZ', {seconds}, 'unixepoch')");
    #[cfg(feature = "postgres")]
    let timestamp = |seconds: &str| format!("to_timestamp({seconds}) AT TIME ZONE 'UTC'");

    let first_seen = timestamp("seed_time - g * 77 - 3600");
    let last_seen = timestamp("seed_time - g * 77");
    seed_rows(
        pool,
        ROWS,
        now,
        format!(
            "INSERT INTO connection_log (ip, reason, provider, hits, first_seen, last_seen)
             SELECT '10.' || ((g >> 16) & 255) || '.' || ((g >> 8) & 255) || '.' || (g & 255),
                    CASE (g * 7) % 5 WHEN 0 THEN 'tor' WHEN 1 THEN 'reputation' WHEN 2 THEN 'vpn'
                                     WHEN 3 THEN 'geo' ELSE 'rate' END,
                    'abuseipdb', 1 + g % 40, {first_seen}, {last_seen}
             FROM seed"
        ),
    )
    .await;
    sqlx::query("ANALYZE").execute(pool).await.unwrap();
}

async fn seed_honeypot(pool: &Pool, now: i64) {
    seed_rows(
        pool,
        ROWS,
        now,
        "INSERT INTO honeypot_hits (ip, user_agent, hits, first_seen, last_seen)
         SELECT '172.' || ((g >> 16) & 255) || '.' || ((g >> 8) & 255) || '.' || (g & 255),
                'curl/8.5', 1 + g % 9, seed_time - g * 25 - 60, seed_time - g * 25
         FROM seed"
            .into(),
    )
    .await;
}

async fn seed_encode(pool: &Pool, now: i64) {
    let space = space_slug("g % 20");
    seed_rows(
        pool,
        ROWS,
        now,
        format!(
            "INSERT INTO baitai_jobs (media_filename, backend, kind, status, created_at, completed_at)
             SELECT {space} || '/harbour-' || g || '.jpg', 'x', 'x',
                    CASE WHEN g % 11 < 8 THEN 'done' WHEN g % 11 = 8 THEN 'failed'
                         WHEN g % 11 = 9 THEN 'canceled' ELSE 'pending' END,
                    seed_time - g * 77 - 120,
                    CASE WHEN g % 11 < 10 THEN seed_time - g * 77 - 30 END
             FROM seed"
        ),
    )
    .await;
}

fn filter(until: i64, max_id: i64, days: i64) -> LogFilter<'static> {
    LogFilter {
        until_ms: until * MILLIS_PER_SECOND,
        audit_max_id: max_id,
        since_ms: Some((until - days * SECONDS_PER_DAY) * MILLIS_PER_SECOND),
        severities: &[],
        search: None,
    }
}

fn page<'a>(filter: LogFilter<'a>, after: Option<&'a LogKey>, limit: i64) -> LogPage<'a> {
    LogPage {
        filter,
        after,
        order: LogOrder::Desc,
        limit,
    }
}

/// Capture the requested cursors by paging through the real query once.
async fn cursors<T, const N: usize>(
    filter: LogFilter<'_>,
    depths: [usize; N],
    mut fetch: impl AsyncFnMut(&LogPage<'_>) -> Vec<LogPageRow<T>>,
) -> [LogKey; N] {
    let mut after = None;
    let mut depth = 0;
    let mut keys = Vec::with_capacity(N);
    for target in depths {
        while depth < target {
            let mut rows = fetch(&page(filter, after.as_ref(), PAGE_SIZE)).await;
            assert_eq!(i64::try_from(rows.len()).unwrap(), PAGE_SIZE);
            after = rows.pop().map(|row| row.key);
            depth += 1;
        }
        keys.push(after.clone().unwrap());
    }
    keys.try_into().unwrap()
}

fn bench_read<T>(
    criterion: &mut Criterion,
    name: &str,
    runtime: &Runtime,
    pool: &Pool,
    mut read: impl AsyncFnMut(&mut LogReader) -> T,
) {
    criterion.bench_function(name, |b| {
        b.iter(|| {
            runtime.block_on(async {
                let mut reader = LogReader::begin(pool).await.unwrap();
                let result = read(&mut reader).await;
                reader.finish().await.unwrap();
                result
            })
        });
    });
}

async fn encode_walk(reader: &mut LogReader, filter: LogFilter<'_>) -> usize {
    let mut total = 0;
    let mut after = None;
    loop {
        let mut rows = reader
            .encode_batch(&page(filter, after.as_ref(), ENCODE_WALK_SIZE))
            .await
            .unwrap();
        total += rows.len();
        if i64::try_from(rows.len()).unwrap() < ENCODE_WALK_SIZE {
            return total;
        }
        after = rows.pop().map(|row| row.key);
    }
}

fn log_pages(criterion: &mut Criterion) {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let until = now_seconds();
    let (main, firewall_pool, actor, max_id) = runtime.block_on(async {
        let main = test_support::pool().await;
        let firewall_pool = test_support::firewall_pool().await;
        let actor = seed_content(&main, until).await;
        seed_firewall(&firewall_pool, until).await;
        let mut reader = LogReader::begin(&main).await.unwrap();
        let max_id = reader.audit_max_id(actor).await.unwrap();
        reader.finish().await.unwrap();
        (main, firewall_pool, actor, max_id)
    });
    let week = filter(until, max_id, 7);
    let month = filter(until, max_id, 30);
    let quarter = filter(until, max_id, 90);
    let all_stored = LogFilter {
        since_ms: None,
        ..quarter
    };
    let search = LogFilter {
        search: Some("harbour-77"),
        ..quarter
    };

    let (audit_65, audit_50k, firewall_65, honeypot_65, encode_65) = runtime.block_on(async {
        let mut reader = LogReader::begin(&main).await.unwrap();
        let [audit_65, audit_50k] = cursors(quarter, [64, 1_000], async |query| {
            reader.audit_page(actor, query).await.unwrap()
        })
        .await;
        let [firewall_65] = cursors(quarter, [64], async |query| {
            firewall::page(&firewall_pool, query).await.unwrap()
        })
        .await;
        let [honeypot_65] = cursors(month, [64], async |query| {
            reader.honeypot_page(query).await.unwrap()
        })
        .await;
        let [encode_65] = cursors(quarter, [64], async |query| {
            reader.encode_batch(query).await.unwrap()
        })
        .await;
        reader.finish().await.unwrap();
        (audit_65, audit_50k, firewall_65, honeypot_65, encode_65)
    });

    for (name, query) in [
        ("audit page 1, 7 days", page(week, None, PAGE_SIZE)),
        (
            "audit page 65, 90 days",
            page(quarter, Some(&audit_65), PAGE_SIZE),
        ),
        (
            "audit page at row 50,000, 90 days",
            page(quarter, Some(&audit_50k), PAGE_SIZE),
        ),
        (
            "audit search page 1, 90 days",
            page(search, None, PAGE_SIZE),
        ),
    ] {
        bench_read(criterion, name, &runtime, &main, async |reader| {
            reader.audit_page(actor, &query).await.unwrap()
        });
    }
    for (name, filter) in [
        ("audit count, 90 days", quarter),
        ("audit count, all stored", all_stored),
    ] {
        bench_read(criterion, name, &runtime, &main, async |reader| {
            reader.audit_count(actor, &filter).await.unwrap()
        });
    }
    let firewall_page = page(quarter, Some(&firewall_65), PAGE_SIZE);
    criterion.bench_function("firewall page 65, 90 days", |b| {
        b.iter(|| {
            runtime.block_on(async {
                firewall::page(&firewall_pool, &firewall_page)
                    .await
                    .unwrap()
            })
        });
    });
    criterion.bench_function("firewall count, 90 days", |b| {
        b.iter(|| {
            runtime.block_on(async { firewall::count(&firewall_pool, &quarter).await.unwrap() })
        });
    });
    for (name, query) in [
        ("honeypot page 1, 30 days", page(month, None, PAGE_SIZE)),
        (
            "honeypot page 65, 30 days",
            page(month, Some(&honeypot_65), PAGE_SIZE),
        ),
    ] {
        bench_read(criterion, name, &runtime, &main, async |reader| {
            reader.honeypot_page(&query).await.unwrap()
        });
    }
    for (name, query) in [
        ("encode batch 1, 90 days", page(quarter, None, PAGE_SIZE)),
        (
            "encode batch 65, 90 days",
            page(quarter, Some(&encode_65), PAGE_SIZE),
        ),
    ] {
        bench_read(criterion, name, &runtime, &main, async |reader| {
            reader.encode_batch(&query).await.unwrap()
        });
    }
    bench_read(
        criterion,
        "encode walk, 90 days, batches of 500",
        &runtime,
        &main,
        async |reader| encode_walk(reader, quarter).await,
    );

    runtime.block_on(async {
        test_support::cleanup(main).await;
        test_support::cleanup(firewall_pool).await;
    });
}

criterion_group!(benches, log_pages);
criterion_main!(benches);
