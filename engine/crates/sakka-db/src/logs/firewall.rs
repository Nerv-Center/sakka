//! Firewall log pages and counts on the separate firewall database.

use anyhow::Result;
use sqlx::QueryBuilder;

use crate::firewall::ConnectionLogEntry;
use crate::logs::severity::{
    FIREWALL_ERROR_REASONS, FIREWALL_NOTICE_REASONS, may_match, of_firewall,
};
use crate::logs::sql::{Column, Render, push_order, push_search, push_window};
use crate::logs::{
    LogCategory, LogFilter, LogKey, LogPage, LogPageRow, LogSeverity, RowKey, column_unit,
};
use crate::{Db, Pool};

const SEARCH_COLUMNS: [&str; 4] = ["ip", "reason", "provider", "country"];

#[cfg(feature = "sqlite")]
const LOG_AT: &str = "CAST(strftime('%s', last_seen) AS INTEGER)";
#[cfg(feature = "postgres")]
const LOG_AT: &str = "CAST(EXTRACT(EPOCH FROM last_seen) * 1000000 AS BIGINT)";

#[derive(sqlx::FromRow)]
struct FirewallRow {
    #[sqlx(flatten)]
    row: ConnectionLogEntry,
    log_at: i64,
}

fn column() -> Column<'static> {
    Column {
        time: "connection_log.last_seen",
        key: "id",
        collate: "",
        unit: column_unit(LogCategory::Firewall),
        #[cfg(feature = "sqlite")]
        render: Render::FirewallText,
        #[cfg(feature = "postgres")]
        render: Render::FirewallTimestamp,
        rank: LogCategory::Firewall,
    }
}

pub async fn page(pool: &Pool, page: &LogPage<'_>) -> Result<Vec<LogPageRow<ConnectionLogEntry>>> {
    if !may_match(LogCategory::Firewall, page.filter.severities) {
        return Ok(Vec::new());
    }
    let column = column();
    let mut query = QueryBuilder::<Db>::new(
        "SELECT id, ip, reason, score, provider, country, hits,
         CAST(first_seen AS TEXT) AS first_seen, CAST(last_seen AS TEXT) AS last_seen, ",
    );
    query
        .push(LOG_AT)
        .push(" AS log_at FROM connection_log WHERE 1 = 1");
    push_window(&mut query, &column, &page.filter, page.cursor())?;
    push_severity(&mut query, page.filter.severities);
    push_search(&mut query, &SEARCH_COLUMNS, page.filter.search);
    push_order(&mut query, &column, page.order, page.limit);
    let rows = query
        .build_query_as::<FirewallRow>()
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|entry| LogPageRow {
            key: LogKey {
                at: entry.log_at * column.unit,
                category: LogCategory::Firewall,
                row: RowKey::Id(entry.row.id),
            },
            severity: of_firewall(&entry.row.reason),
            row: entry.row,
        })
        .collect())
}

pub async fn count(pool: &Pool, filter: &LogFilter<'_>) -> Result<i64> {
    if !may_match(LogCategory::Firewall, filter.severities) {
        return Ok(0);
    }
    let mut query = QueryBuilder::<Db>::new("SELECT COUNT(*) FROM connection_log WHERE 1 = 1");
    push_window(&mut query, &column(), filter, None)?;
    push_severity(&mut query, filter.severities);
    push_search(&mut query, &SEARCH_COLUMNS, filter.search);
    Ok(query.build_query_scalar().fetch_one(pool).await?)
}

fn push_severity(query: &mut QueryBuilder<Db>, severities: &[LogSeverity]) {
    let error = severities.contains(&LogSeverity::Error);
    let notice = severities.contains(&LogSeverity::Notice);
    let warning = severities.contains(&LogSeverity::Warning);
    if severities.is_empty() || (error && notice && warning) {
        return;
    }

    // Warning covers every reason outside the Error and Notice lists.
    // When Warning is selected, exclude only the unselected known reasons.
    query.push(if warning {
        " AND reason NOT IN ("
    } else {
        " AND reason IN ("
    });
    let mut reasons = query.separated(", ");
    for (selected, list) in [
        (error, FIREWALL_ERROR_REASONS.as_slice()),
        (notice, FIREWALL_NOTICE_REASONS.as_slice()),
    ] {
        if selected != warning {
            for reason in list {
                reasons.push_bind(*reason);
            }
        }
    }
    query.push(")");
}
