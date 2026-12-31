//! Terminal-job batches and the media and space facts used to check their visibility.
//! The caller applies the same access rules as the encoding queue.

use anyhow::Result;
use sqlx::QueryBuilder;
use std::collections::HashMap;

use crate::Db;
use crate::baitai_jobs::JobRow;
use crate::logs::severity::{encode_statuses, of_encode_status};
use crate::logs::sql::{Column, Render, push_order, push_search, push_window};
use crate::logs::{
    AT_PER_SECOND, LogCategory, LogFilter, LogKey, LogOrder, LogPage, LogPageRow, LogReader, RowKey,
};
use crate::{media, permissions, spaces};

const COLUMN: Column<'static> = Column {
    time: "COALESCE(completed_at, created_at)",
    key: "id",
    collate: "",
    unit: AT_PER_SECOND,
    render: Render::Integer,
    rank: LogCategory::Encode,
};

/// What counting needs of a terminal job.
pub struct EncodeCountRow {
    pub key: LogKey,
    pub media_filename: String,
    /// Whether the job passes the narrower filter of the request.
    pub matches: bool,
}

const SEARCH_COLUMNS: [&str; 4] = ["media_filename", "kind", "status", "last_error"];

/// The filter's severities as stored statuses. No status matches an empty list.
fn push_statuses(query: &mut QueryBuilder<Db>, statuses: Vec<&'static str>) {
    if statuses.is_empty() {
        query.push("1 = 0");
        return;
    }
    query.push("status IN (");
    let mut values = query.separated(", ");
    for status in statuses {
        values.push_bind(status);
    }
    query.push(")");
}

impl LogReader {
    /// Use the open reader so concurrent page requests never need a second
    /// PostgreSQL connection for permission checks.
    pub async fn media(
        &mut self,
        filenames: &[String],
    ) -> Result<HashMap<String, media::MediaRow>> {
        #[cfg(feature = "sqlite")]
        {
            media::find_many(&self.pool, filenames).await
        }
        #[cfg(feature = "postgres")]
        {
            let mut tx = crate::savepoint(&mut self.tx).await?;
            let rows = media::find_many_in(&mut tx, filenames).await?;
            tx.commit().await?;
            Ok(rows)
        }
    }

    /// Read the stored space and explicit role without inferring access.
    pub async fn space_access(
        &mut self,
        user_id: i64,
        slug: &str,
    ) -> Result<(
        Option<spaces::SpaceRow>,
        Option<permissions::SpacePermission>,
    )> {
        #[cfg(feature = "sqlite")]
        {
            let space = spaces::get(&self.pool, slug).await?;
            let permission = permissions::get(&self.pool, user_id, slug).await?;
            Ok((space, permission))
        }
        #[cfg(feature = "postgres")]
        {
            let mut tx = crate::savepoint(&mut self.tx).await?;
            let space = spaces::get_in(&mut tx, slug).await?;
            let permission = permissions::get_with(&mut *tx, user_id, slug).await?;
            tx.commit().await?;
            Ok((space, permission))
        }
    }

    /// Fetch one batch of jobs to count, newest first, and mark those that also
    /// pass `narrower`. The caller filters them by visibility.
    pub async fn encode_count_batch(
        &mut self,
        filter: &LogFilter<'_>,
        narrower: Option<&LogFilter<'_>>,
        after: Option<&LogKey>,
        limit: i64,
    ) -> Result<Vec<EncodeCountRow>> {
        let statuses = encode_statuses(filter.severities);
        if statuses.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = QueryBuilder::<Db>::new("SELECT id, media_filename, ");
        query.push(COLUMN.time).push(", CASE WHEN ");
        match narrower {
            Some(narrower) => {
                push_statuses(&mut query, encode_statuses(narrower.severities));
                push_window(&mut query, &COLUMN, narrower, None)?;
                push_search(&mut query, &SEARCH_COLUMNS, narrower.search);
            }
            None => {
                query.push("1 = 1");
            }
        }
        query.push(" THEN TRUE ELSE FALSE END FROM baitai_jobs WHERE ");
        push_statuses(&mut query, statuses);
        let cursor = after.map(|key| (key, LogOrder::Desc));
        push_window(&mut query, &COLUMN, filter, cursor)?;
        push_search(&mut query, &SEARCH_COLUMNS, filter.search);
        push_order(&mut query, &COLUMN, LogOrder::Desc, limit);
        let query = query.build_query_as::<(i64, String, i64, bool)>();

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
            .map(|(id, media_filename, ended_at, matches)| EncodeCountRow {
                key: LogKey {
                    at: ended_at * AT_PER_SECOND,
                    category: LogCategory::Encode,
                    row: RowKey::Id(id),
                },
                media_filename,
                matches,
            })
            .collect())
    }

    /// Fetch one batch of terminal jobs for the caller to filter by visibility.
    pub async fn encode_batch(&mut self, page: &LogPage<'_>) -> Result<Vec<LogPageRow<JobRow>>> {
        let statuses = encode_statuses(page.filter.severities);
        if statuses.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = QueryBuilder::<Db>::new("SELECT * FROM baitai_jobs WHERE ");
        push_statuses(&mut query, statuses);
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
