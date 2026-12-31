use crate::Pool;
use crate::logs::severity::of_firewall;
use crate::logs::{AT_PER_SECOND, LogFilter, LogKey, LogOrder, LogPage, LogSeverity, RowKey};
use crate::test_support::{firewall_pool, logs::firewall_row};

const T: i64 = 1_798_300_000;

fn filter(until: i64) -> LogFilter<'static> {
    LogFilter {
        until_ms: until * 1_000,
        audit_max_id: 0,
        since_ms: Some((until - 86_400) * 1_000),
        severities: &[],
        search: None,
    }
}

#[tokio::test]
async fn cursors_beyond_the_end_of_the_window_return_no_rows() {
    let pool = firewall_pool().await;
    firewall_row(&pool, "203.0.113.1", "geo", "p", None, T * AT_PER_SECOND).await;
    for (order, at) in [
        (LogOrder::Asc, 9_000_000_000_000_000_000),
        (LogOrder::Desc, -9_000_000_000_000_000_000),
    ] {
        let key = LogKey {
            at,
            category: crate::logs::LogCategory::Firewall,
            row: RowKey::Id(1),
        };
        let page = LogPage {
            filter: filter(T + 10),
            order,
            after: Some(&key),
            limit: 1,
        };
        assert!(
            crate::logs::firewall::page(&pool, &page)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

async fn collect_keys(pool: &Pool, order: LogOrder, limit: i64) -> Vec<LogKey> {
    let mut keys = Vec::new();
    loop {
        let rows = crate::logs::firewall::page(
            pool,
            &LogPage {
                filter: filter(T + 10),
                after: keys.last(),
                order,
                limit,
            },
        )
        .await
        .unwrap();
        let count = rows.len();
        for row in rows {
            if let Some(last) = keys.last() {
                match order {
                    LogOrder::Desc => assert!(last > &row.key),
                    LogOrder::Asc => assert!(last < &row.key),
                }
            }
            keys.push(row.key);
        }
        if count < limit as usize {
            return keys;
        }
    }
}

fn ids(keys: &[LogKey]) -> Vec<i64> {
    keys.iter()
        .map(|key| match key.row {
            RowKey::Id(id) => id,
            RowKey::Ip(_) => panic!("firewall row should have an integer key"),
        })
        .collect()
}

#[tokio::test]
async fn firewall_pages_follow_the_key_in_both_orders() {
    let pool = firewall_pool().await;
    let first = firewall_row(&pool, "203.0.113.1", "tor", "p", None, T * AT_PER_SECOND).await;
    let second = firewall_row(&pool, "203.0.113.2", "tor", "p", None, T * AT_PER_SECOND).await;
    let third = firewall_row(
        &pool,
        "203.0.113.3",
        "tor",
        "p",
        None,
        (T + 1) * AT_PER_SECOND,
    )
    .await;

    assert_eq!(
        ids(&collect_keys(&pool, LogOrder::Desc, 1).await),
        [third, second, first]
    );
    assert_eq!(
        ids(&collect_keys(&pool, LogOrder::Asc, 1).await),
        [first, second, third]
    );
}

#[tokio::test]
async fn firewall_rows_within_one_second_page_once_in_stored_order() {
    let pool = firewall_pool().await;
    let later = firewall_row(
        &pool,
        "203.0.113.1",
        "tor",
        "p",
        None,
        T * AT_PER_SECOND + 900,
    )
    .await;
    let earlier = firewall_row(
        &pool,
        "203.0.113.2",
        "tor",
        "p",
        None,
        T * AT_PER_SECOND + 100,
    )
    .await;

    let keys = collect_keys(&pool, LogOrder::Desc, 1).await;
    assert_eq!(keys.len(), 2);
    #[cfg(feature = "postgres")]
    assert_eq!(ids(&keys), [later, earlier]);
    #[cfg(feature = "sqlite")]
    assert_eq!(ids(&keys), [earlier, later]);
}

async fn filtered_ids(pool: &Pool, severities: &[LogSeverity], search: Option<&str>) -> Vec<i64> {
    let page = LogPage {
        filter: LogFilter {
            severities,
            search,
            ..filter(T + 10)
        },
        after: None,
        order: LogOrder::Asc,
        limit: 50,
    };
    crate::logs::firewall::page(pool, &page)
        .await
        .unwrap()
        .into_iter()
        .map(|entry| {
            assert_eq!(entry.severity, of_firewall(&entry.row.reason));
            entry.row.id
        })
        .collect()
}

#[tokio::test]
async fn firewall_severity_and_search_filter_in_sql() {
    use LogSeverity::{Error, Notice, Warning};

    let pool = firewall_pool().await;
    let tor = firewall_row(&pool, "203.0.113.1", "tor", "p", None, T * AT_PER_SECOND).await;
    let geo = firewall_row(
        &pool,
        "203.0.113.2",
        "geo",
        "50X",
        Some("DE"),
        T * AT_PER_SECOND,
    )
    .await;
    let vpn = firewall_row(
        &pool,
        "203.0.113.3",
        "vpn",
        "abuse50%",
        None,
        T * AT_PER_SECOND,
    )
    .await;

    assert_eq!(filtered_ids(&pool, &[Error], None).await, [tor]);
    assert_eq!(filtered_ids(&pool, &[Notice], None).await, [geo]);
    assert_eq!(filtered_ids(&pool, &[Warning], None).await, [vpn]);
    assert_eq!(
        filtered_ids(&pool, &[Error, Warning], None).await,
        [tor, vpn]
    );
    assert_eq!(filtered_ids(&pool, &[], Some("VPN")).await, [vpn]);
    assert_eq!(filtered_ids(&pool, &[], Some("50%")).await, [vpn]);
    assert_eq!(filtered_ids(&pool, &[], Some("de")).await, [geo]);
    let filter = LogFilter {
        severities: &[Error, Notice],
        ..filter(T + 10)
    };
    assert_eq!(
        crate::logs::firewall::count(&pool, &filter).await.unwrap(),
        2
    );
}

#[tokio::test]
async fn a_firewall_row_seen_again_leaves_the_later_pages() {
    let pool = firewall_pool().await;
    let t = sakka_content::dates::now_seconds() - 100;
    let ips = ["203.0.113.1", "203.0.113.2", "203.0.113.3", "203.0.113.4"];
    let mut ids = Vec::new();
    for (ip, time) in ips.into_iter().zip(t - 4..t) {
        ids.push(firewall_row(&pool, ip, "tor", "p", None, time * AT_PER_SECOND).await);
    }

    let page = LogPage {
        filter: filter(t),
        after: None,
        order: LogOrder::Desc,
        limit: 2,
    };
    let first = crate::logs::firewall::page(&pool, &page).await.unwrap();
    assert_eq!(
        first.iter().map(|row| row.row.id).collect::<Vec<_>>(),
        [ids[3], ids[2]]
    );
    crate::firewall::log_block(&pool, ips[1], "tor", None, "p", None, 1)
        .await
        .unwrap();
    let next = LogPage {
        after: Some(&first[1].key),
        ..page
    };
    let second = crate::logs::firewall::page(&pool, &next).await.unwrap();
    assert_eq!(
        second.iter().map(|row| row.row.id).collect::<Vec<_>>(),
        [ids[0]]
    );
}
