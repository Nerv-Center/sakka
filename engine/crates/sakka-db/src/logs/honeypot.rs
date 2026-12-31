//! Honeypot log pages and counts, with IP keys sorted by byte order.

use anyhow::Result;
use sqlx::QueryBuilder;

use crate::Db;
use crate::honeypot::HoneypotEntry;
use crate::logs::severity::may_match;
use crate::logs::sql::{Column, Render, push_order, push_search, push_window};
use crate::logs::{
    AT_PER_SECOND, LogCategory, LogFilter, LogKey, LogPage, LogPageRow, LogReader, LogSeverity,
    RowKey,
};

const COLUMN: Column<'static> = Column {
    time: "last_seen",
    key: "ip",
    #[cfg(feature = "sqlite")]
    collate: "",
    #[cfg(feature = "postgres")]
    collate: " COLLATE \"C\"",
    unit: AT_PER_SECOND,
    render: Render::Integer,
    rank: LogCategory::Honeypot,
};

const SEARCH_COLUMNS: [&str; 2] = ["ip", "user_agent"];

/// Append the page's SELECT, so that a test can explain the same query.
pub(super) fn push_page(query: &mut QueryBuilder<Db>, page: &LogPage<'_>) -> Result<()> {
    query.push("SELECT ip, user_agent, hits, first_seen, last_seen FROM honeypot_hits WHERE 1 = 1");
    push_window(query, &COLUMN, &page.filter, page.cursor())?;
    push_search(query, &SEARCH_COLUMNS, page.filter.search);
    push_order(query, &COLUMN, page.order, page.limit);
    Ok(())
}

impl LogReader {
    pub async fn honeypot_page(
        &mut self,
        page: &LogPage<'_>,
    ) -> Result<Vec<LogPageRow<HoneypotEntry>>> {
        if !may_match(LogCategory::Honeypot, page.filter.severities) {
            return Ok(Vec::new());
        }
        let mut query = QueryBuilder::<Db>::new("");
        push_page(&mut query, page)?;
        let query = query.build_query_as::<HoneypotEntry>();

        #[cfg(feature = "sqlite")]
        let rows = query.fetch_all(&self.pool).await?;
        #[cfg(feature = "postgres")]
        let rows = {
            let mut savepoint = crate::savepoint(&mut self.tx).await?;
            let rows = query.fetch_all(&mut *savepoint).await?;
            savepoint.commit().await?;
            rows
        };

        Ok(rows
            .into_iter()
            .map(|row| LogPageRow {
                key: LogKey {
                    at: row.last_seen * AT_PER_SECOND,
                    category: LogCategory::Honeypot,
                    row: RowKey::Ip(row.ip.clone()),
                },
                severity: LogSeverity::Warning,
                row,
            })
            .collect())
    }

    pub async fn honeypot_count(&mut self, filter: &LogFilter<'_>) -> Result<i64> {
        if !may_match(LogCategory::Honeypot, filter.severities) {
            return Ok(0);
        }
        let mut query = QueryBuilder::<Db>::new("SELECT COUNT(*) FROM honeypot_hits WHERE 1 = 1");
        push_window(&mut query, &COLUMN, filter, None)?;
        push_search(&mut query, &SEARCH_COLUMNS, filter.search);
        let query = query.build_query_scalar();

        #[cfg(feature = "sqlite")]
        {
            Ok(query.fetch_one(&self.pool).await?)
        }
        #[cfg(feature = "postgres")]
        {
            let mut savepoint = crate::savepoint(&mut self.tx).await?;
            let count = query.fetch_one(&mut *savepoint).await?;
            savepoint.commit().await?;
            Ok(count)
        }
    }
}
