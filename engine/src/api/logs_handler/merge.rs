//! Merge already-filtered source rows using their shared order key.

use sakka_db::logs::{LogKey, LogOrder};

use crate::api::logs_handler::LogRow;

pub(super) fn take_page(
    mut rows: Vec<(LogKey, LogRow)>,
    order: LogOrder,
    limit: usize,
) -> (Vec<LogRow>, Option<LogKey>) {
    rows.sort_unstable_by(|(left, _), (right, _)| match order {
        LogOrder::Asc => left.cmp(right),
        LogOrder::Desc => right.cmp(left),
    });
    rows.truncate(limit);

    let next = if rows.len() == limit {
        rows.last().map(|(key, _)| key.clone())
    } else {
        None
    };
    let entries = rows.into_iter().map(|(_, row)| row).collect();
    (entries, next)
}
