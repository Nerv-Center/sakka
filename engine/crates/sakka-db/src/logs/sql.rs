//! Build indexed time bounds and keyset predicates in each source's native units.
//! SQL identifiers here are fixed by the source. Values always use bindings.

use crate::Db;
use crate::logs::{
    LogCategory, LogFilter, LogKey, LogOrder, RowKey, above, at_least, at_most, below,
    like_pattern, ms_to_at,
};
use sqlx::QueryBuilder;

pub(super) enum Render {
    Integer,
    #[cfg(feature = "sqlite")]
    FirewallText,
    #[cfg(feature = "postgres")]
    FirewallTimestamp,
}

pub(super) struct Column<'c> {
    pub time: &'c str,
    pub key: &'c str,
    pub collate: &'c str,
    pub unit: i64,
    pub render: Render,
    pub rank: LogCategory,
}

impl Column<'_> {
    fn bind_time(&self, query: &mut QueryBuilder<Db>, value: i64) -> anyhow::Result<()> {
        match self.render {
            Render::Integer => {
                query.push_bind(value);
            }
            #[cfg(feature = "sqlite")]
            Render::FirewallText => {
                query.push_bind(crate::firewall::log_time(jiff::Timestamp::from_second(
                    value,
                )?));
            }
            #[cfg(feature = "postgres")]
            Render::FirewallTimestamp => {
                let timestamp = jiff::Timestamp::from_microsecond(value)?;
                query
                    .push("CAST(")
                    .push_bind(crate::firewall::log_time(timestamp))
                    .push(" AS TIMESTAMP)");
            }
        }
        Ok(())
    }
}

/// Fold the cursor into the time window so a deep page starts at the
/// tighter bound. With two separate bounds SQLite can scan from the start
/// of the list and test every earlier row against the cursor.
pub(super) fn push_window(
    query: &mut QueryBuilder<Db>,
    col: &Column<'_>,
    filter: &LogFilter<'_>,
    cursor: Option<(&LogKey, LogOrder)>,
) -> anyhow::Result<()> {
    let mut lower = filter.since_ms.map(|ms| at_least(ms_to_at(ms), col.unit));
    let mut upper = Some(at_most(ms_to_at(filter.until_ms), col.unit));
    if let Some((key, order)) = cursor {
        // A cursor outside the far end of the window cannot yield a row.
        // Discard it before converting it to the firewall's calendar type.
        let past_end = match order {
            LogOrder::Asc => key.at > ms_to_at(filter.until_ms),
            LogOrder::Desc => filter
                .since_ms
                .is_some_and(|since| key.at < ms_to_at(since)),
        };
        if past_end {
            query.push(" AND 1 = 0");
            return Ok(());
        }
        let time = key.at.div_euclid(col.unit);
        let same_source = col.rank == key.category;
        // SQLite uses the COALESCE index for ordering but cannot seek on
        // the expression inside a row comparison. Give it the inclusive
        // cursor time as well. The strict row bound still breaks ties.
        let seek_time =
            (cfg!(feature = "sqlite") && col.rank == LogCategory::Encode).then_some(time);
        match order {
            LogOrder::Desc if upper.is_none_or(|until| time <= until) => {
                if same_source {
                    push_row_bound(query, col, key, time, " < ")?;
                    upper = seek_time;
                } else {
                    upper = Some(if col.rank < key.category {
                        time
                    } else {
                        below(key.at, col.unit)
                    });
                }
            }
            LogOrder::Asc if lower.is_none_or(|since| time >= since) => {
                if same_source {
                    push_row_bound(query, col, key, time, " > ")?;
                    lower = seek_time;
                } else {
                    lower = Some(if col.rank > key.category {
                        at_least(key.at, col.unit)
                    } else {
                        above(key.at, col.unit)
                    });
                }
            }
            _ => {}
        }
    }
    for (op, bound) in [(" >= ", lower), (" <= ", upper)] {
        if let Some(value) = bound {
            query.push(" AND ").push(col.time).push(op);
            col.bind_time(query, value)?;
        }
    }
    Ok(())
}

/// Only matching sources need the row key to break a timestamp tie.
fn push_row_bound(
    query: &mut QueryBuilder<Db>,
    col: &Column<'_>,
    key: &LogKey,
    time: i64,
    op: &str,
) -> anyhow::Result<()> {
    query
        .push(" AND (")
        .push(col.time)
        .push(", ")
        .push(col.key)
        .push(col.collate)
        .push(")")
        .push(op)
        .push("(");
    col.bind_time(query, time)?;
    query.push(", ");
    match &key.row {
        RowKey::Id(id) => {
            query.push_bind(*id);
        }
        RowKey::Ip(ip) => {
            query.push_bind(ip.clone());
        }
    }
    query.push(")");
    Ok(())
}

pub(super) fn push_search(query: &mut QueryBuilder<Db>, columns: &[&str], search: Option<&str>) {
    let Some(search) = search else { return };
    let pattern = like_pattern(search);
    query.push(" AND (");
    for (index, column) in columns.iter().enumerate() {
        if index != 0 {
            query.push(" OR ");
        }
        query
            .push("LOWER(")
            .push(column)
            .push(") LIKE LOWER(")
            .push_bind(pattern.clone())
            .push(r") ESCAPE '\'");
    }
    query.push(")");
}

pub(super) fn push_order(
    query: &mut QueryBuilder<Db>,
    col: &Column<'_>,
    order: LogOrder,
    limit: i64,
) {
    let direction = match order {
        LogOrder::Desc => " DESC",
        LogOrder::Asc => " ASC",
    };
    query
        .push(" ORDER BY ")
        .push(col.time)
        .push(direction)
        .push(", ")
        .push(col.key)
        .push(col.collate)
        .push(direction)
        .push(" LIMIT ")
        .push_bind(limit);
}
