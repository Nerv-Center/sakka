//! Raw terminal-job batches for the caller's visibility check.

use anyhow::Result;
use sqlx::QueryBuilder;

use crate::Db;
use crate::baitai_jobs::JobRow;
use crate::logs::severity::{encode_statuses, of_encode_status};
use crate::logs::sql::{Column, Render, push_order, push_search, push_window};
use crate::logs::{AT_PER_SECOND, LogCategory, LogKey, LogPage, LogPageRow, LogReader, RowKey};

const COLUMN: Column<'static> = Column {
    time: "COALESCE(completed_at, created_at)",
    key: "id",
    collate: "",
    unit: AT_PER_SECOND,
    render: Render::Integer,
    rank: LogCategory::Encode,
};

const SEARCH_COLUMNS: [&str; 4] = ["media_filename", "kind", "status", "last_error"];

impl LogReader {
    /// Fetch one batch of terminal jobs for the caller to filter by visibility.
    pub async fn encode_batch(&mut self, page: &LogPage<'_>) -> Result<Vec<LogPageRow<JobRow>>> {
        let statuses = encode_statuses(page.filter.severities);
        if statuses.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = QueryBuilder::<Db>::new("SELECT * FROM baitai_jobs WHERE status IN (");
        let mut status_values = query.separated(", ");
        for status in statuses {
            status_values.push_bind(status);
        }
        query.push(")");
        push_window(&mut query, &COLUMN, &page.filter, page.cursor())?;
        push_search(&mut query, &SEARCH_COLUMNS, page.filter.search);
        push_order(&mut query, &COLUMN, page.order, page.limit);
        let query = query.build_query_as::<JobRow>();

        #[cfg(feature = "sqlite")]
        let rows = query.fetch_all(&self.pool).await?;
        #[cfg(feature = "postgres")]
        let rows = {
            let mut savepoint = crate::savepoint(&mut self.tx).await?;
            let rows = query.fetch_all(&mut *savepoint).await?;
            savepoint.commit().await?;
            rows
        };

        rows.into_iter()
            .map(|row| {
                let severity = of_encode_status(&row.status)
                    .ok_or_else(|| anyhow::anyhow!("unexpected encode status {}", row.status))?;
                Ok(LogPageRow {
                    key: LogKey {
                        at: row.completed_at.unwrap_or(row.created_at) * AT_PER_SECOND,
                        category: LogCategory::Encode,
                        row: RowKey::Id(row.id),
                    },
                    severity,
                    row,
                })
            })
            .collect()
    }
}
