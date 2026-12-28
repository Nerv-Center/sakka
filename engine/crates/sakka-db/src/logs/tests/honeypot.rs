use crate::logs::{LogFilter, LogKey, LogOrder, LogPage, LogReader, LogSeverity, RowKey};
use crate::test_support::{logs::honeypot_row, pool};

const T: i64 = 1_798_300_000;
const FILTER: LogFilter<'static> = LogFilter {
    until_ms: (T + 10) * 1_000,
    audit_max_id: 0,
    since_ms: Some((T + 10 - 86_400) * 1_000),
    severities: &[],
    search: None,
};

async fn collect(
    reader: &mut LogReader,
    filter: LogFilter<'_>,
    order: LogOrder,
    limit: i64,
) -> Vec<String> {
    let mut ips = Vec::new();
    let mut after: Option<LogKey> = None;
    loop {
        let rows = reader
            .honeypot_page(&LogPage {
                filter,
                after: after.as_ref(),
                order,
                limit,
            })
            .await
            .unwrap();
        let count = rows.len();
        for entry in rows {
            assert_eq!(entry.key.row, RowKey::Ip(entry.row.ip.clone()));
            assert_eq!(entry.severity, LogSeverity::Warning);
            if let Some(last) = &after {
                match order {
                    LogOrder::Desc => assert!(last > &entry.key),
                    LogOrder::Asc => assert!(last < &entry.key),
                }
            }
            after = Some(entry.key);
            ips.push(entry.row.ip);
        }
        if count < limit as usize {
            return ips;
        }
    }
}

#[tokio::test]
async fn honeypot_rows_page_in_byte_order_of_ip() {
    let pool = pool().await;
    honeypot_row(&pool, "2001:db8::a", "curl/8", T).await;
    honeypot_row(&pool, "2001:DB8::b", "curl/8", T).await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert_eq!(
        collect(&mut reader, FILTER, LogOrder::Desc, 1).await,
        ["2001:db8::a", "2001:DB8::b"]
    );
    assert_eq!(
        collect(&mut reader, FILTER, LogOrder::Asc, 1).await,
        ["2001:DB8::b", "2001:db8::a"]
    );
    reader.finish().await.unwrap();
}

#[tokio::test]
async fn honeypot_pages_and_counts_keep_to_the_window_and_search() {
    let pool = pool().await;
    honeypot_row(&pool, "198.51.100.1", "curl/8", T).await;
    honeypot_row(&pool, "198.51.100.2", "bot/1", T - 5).await;
    honeypot_row(&pool, "198.51.100.3", "curl/8", T + 11).await;
    honeypot_row(&pool, "198.51.100.4", "curl/8", T - 86_401).await;
    let mut reader = LogReader::begin(&pool).await.unwrap();
    assert_eq!(
        collect(&mut reader, FILTER, LogOrder::Desc, 50).await,
        ["198.51.100.1", "198.51.100.2"]
    );
    assert_eq!(reader.honeypot_count(&FILTER).await.unwrap(), 2);
    let search = LogFilter {
        search: Some("CURL"),
        ..FILTER
    };
    assert_eq!(
        collect(&mut reader, search, LogOrder::Desc, 50).await,
        ["198.51.100.1"]
    );
    assert_eq!(reader.honeypot_count(&search).await.unwrap(), 1);
    reader.finish().await.unwrap();
}
