//! Validate the merged logs filters before opening or resuming a list.

use sakka_db::logs::{LogCategory, LogKey, LogOrder, LogSeverity};

use crate::api::logs_handler::{
    LogsQuery,
    token::{ListToken, decode_cursor, decode_list, params_hash},
};
use crate::api::{ApiError, pagination::clamp_limit};

pub(super) struct LogParams {
    pub list: Option<(String, ListToken)>,
    pub days: i64,
    pub category: Option<LogCategory>,
    pub severities: Vec<LogSeverity>,
    pub q: Option<String>,
    pub order: LogOrder,
    pub cursor: Option<LogKey>,
    pub limit: i64,
    pub totals: bool,
}

pub(super) fn parse(query: LogsQuery, now_ms: i64) -> Result<LogParams, ApiError> {
    let q = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > 200) {
        return Err(ApiError::bad_request("q must be at most 200 characters"));
    }

    // PostgreSQL refuses text that holds a NUL.
    if q.is_some_and(|q| q.contains('\0')) {
        return Err(ApiError::bad_request("q is not valid"));
    }

    let days = query.days.unwrap_or(7);
    if !matches!(days, 1 | 7 | 30 | 90) {
        return Err(ApiError::bad_request("days must be 1, 7, 30 or 90"));
    }

    let category = query
        .category
        .as_deref()
        .map(|value| {
            LogCategory::parse(value).ok_or_else(|| {
                ApiError::bad_request("category must be audit, firewall, honeypot or encode")
            })
        })
        .transpose()?;
    let severities = parse_severities(query.severity.as_deref())?;
    let order = match query.order.as_deref() {
        None => LogOrder::Desc,
        Some(value) => LogOrder::parse(value)
            .ok_or_else(|| ApiError::bad_request("order must be desc or asc"))?,
    };
    let totals = match query.totals.as_deref() {
        None => false,
        Some("1") => true,
        Some(_) => return Err(ApiError::bad_request("totals must be 1")),
    };
    let limit = clamp_limit(query.limit, 50, 100);

    let list = query
        .list
        .map(|text| decode_list(&text, now_ms).map(|token| (text, token)))
        .transpose()?;
    let cursor = match (query.cursor, &list) {
        (None, _) => None,
        (Some(_), None) => return Err(ApiError::bad_request("cursor needs its list")),
        (Some(text), Some((_, token))) => Some(decode_cursor(&text, token, |issued_list| {
            params_hash(issued_list, days, category, &severities, q, order)
        })?),
    };

    Ok(LogParams {
        list,
        days,
        category,
        severities,
        q: q.map(str::to_owned),
        order,
        cursor,
        limit,
        totals,
    })
}

fn parse_severities(value: Option<&str>) -> Result<Vec<LogSeverity>, ApiError> {
    const INVALID: &str = "severity must list info, notice, warning or error, each at most once";

    let mut severities = Vec::new();
    if let Some(value) = value {
        for name in value.split(',') {
            let severity =
                LogSeverity::parse(name).ok_or_else(|| ApiError::bad_request(INVALID))?;
            if severities.contains(&severity) {
                return Err(ApiError::bad_request(INVALID));
            }
            severities.push(severity);
        }
        severities.sort_unstable();
    }
    Ok(severities)
}
