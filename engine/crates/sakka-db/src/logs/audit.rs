//! Page audit events with the same per-actor visibility as the existing audit list.
//! The opening maximum ID also excludes later writes with earlier timestamps.

use crate::Db;
use crate::audit::{AuditRow, visibility::visible_select};
use crate::logs::severity::may_match;
use crate::logs::sql::{Column, Render, push_order, push_search, push_window};
use crate::logs::{
    AT_PER_SECOND, LogCategory, LogFilter, LogKey, LogPage, LogPageRow, LogReader, LogSeverity,
    RowKey,
};
use sqlx::QueryBuilder;

const COLUMN: Column<'static> = Column {
    time: "a.created_at",
    key: "a.id",
    collate: "",
    unit: AT_PER_SECOND,
    render: Render::Integer,
    rank: LogCategory::Audit,
};

fn push_filter(
    query: &mut QueryBuilder<Db>,
    filter: &LogFilter<'_>,
    cursor: Option<(&LogKey, crate::logs::LogOrder)>,
) -> anyhow::Result<()> {
    query.push(" AND a.id <= ").push_bind(filter.audit_max_id);
    push_window(query, &COLUMN, filter, cursor)?;
    push_search(
        query,
        &[
            "a.action",
            "a.resource_type",
            "a.resource_id",
            "a.detail",
            "a.username",
            "a.ip_addr",
        ],
        filter.search,
    );
    Ok(())
}

impl LogReader {
    /// The newest audit ID the actor may see, or 0, to bound the pages of the
    /// current list. The newest ID of all would tell how many events are hidden.
    pub async fn audit_max_id(&mut self, actor: i64) -> anyhow::Result<i64> {
        let mut query = visible_select("a.id", actor);
        query.push(" ORDER BY a.id DESC LIMIT 1");
        let query = query.build_query_scalar::<i64>();
        #[cfg(feature = "sqlite")]
        let id = query.fetch_optional(&self.pool).await?;
        #[cfg(feature = "postgres")]
        let id = {
            let mut savepoint = crate::savepoint(&mut self.tx).await?;
            let id = query.fetch_optional(&mut *savepoint).await?;
            savepoint.commit().await?;
            id
        };
        Ok(id.unwrap_or(0))
    }

    pub async fn audit_page(
        &mut self,
        actor: i64,
        page: &LogPage<'_>,
    ) -> anyhow::Result<Vec<LogPageRow<AuditRow>>> {
        if !may_match(LogCategory::Audit, page.filter.severities) {
            return Ok(Vec::new());
        }
        let mut query = visible_select("a.*", actor);
        push_filter(&mut query, &page.filter, page.cursor())?;
        push_order(&mut query, &COLUMN, page.order, page.limit);
        let rows = query.build_query_as::<AuditRow>();
        #[cfg(feature = "sqlite")]
        let rows = rows.fetch_all(&self.pool).await?;
        #[cfg(feature = "postgres")]
        let rows = {
            let mut savepoint = crate::savepoint(&mut self.tx).await?;
            let result = rows.fetch_all(&mut *savepoint).await?;
            savepoint.commit().await?;
            result
        };
        Ok(rows
            .into_iter()
            .map(|row| LogPageRow {
                key: LogKey {
                    at: row.created_at * AT_PER_SECOND,
                    category: LogCategory::Audit,
                    row: RowKey::Id(row.id),
                },
                severity: LogSeverity::Info,
                row,
            })
            .collect())
    }

    pub async fn audit_count(&mut self, actor: i64, filter: &LogFilter<'_>) -> anyhow::Result<i64> {
        if !may_match(LogCategory::Audit, filter.severities) {
            return Ok(0);
        }
        // Instance-wide events never address a post. Count those separately so
        // only scoped rows pay for the space and post visibility checks.
        let mut instance =
            QueryBuilder::<Db>::new("SELECT COUNT(*) FROM audit_log a WHERE a.scope_key = ''");
        let mut scoped = visible_select("COUNT(*)", actor);
        scoped.push(" AND a.scope_key <> ''");
        push_filter(&mut instance, filter, None)?;
        push_filter(&mut scoped, filter, None)?;
        let instance = instance.build_query_scalar::<i64>();
        let scoped = scoped.build_query_scalar::<i64>();
        #[cfg(feature = "sqlite")]
        {
            Ok(instance.fetch_one(&self.pool).await? + scoped.fetch_one(&self.pool).await?)
        }
        #[cfg(feature = "postgres")]
        {
            let mut savepoint = crate::savepoint(&mut self.tx).await?;
            let count = instance.fetch_one(&mut *savepoint).await?
                + scoped.fetch_one(&mut *savepoint).await?;
            savepoint.commit().await?;
            Ok(count)
        }
    }
}
