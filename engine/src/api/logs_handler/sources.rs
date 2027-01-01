//! Read each source's page and counts together. Publish a source's results
//! only when all its requested reads succeeded.

use anyhow::{Context, Result};
use sakka_db::logs::{LogCategory, LogFilter, LogKey, LogPage, LogReader, at_to_ms, firewall};
use std::sync::Arc;

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::api::baitai_admin_handler::VisibleCache;
use crate::api::logs_handler::{
    FailedSource, LogRow, LogTotals, LogsResponse, encode, merge,
    params::LogParams,
    token::{self, ListToken},
};
use crate::serve::AppState;

type Rows = Vec<(LogKey, LogRow)>;

struct Sources<'a> {
    state: &'a Arc<AppState>,
    actor: &'a AuthUser,
    reader: Option<LogReader>,
    hub: Option<Vec<encode::HubJob>>,
    visible: VisibleCache,
}

impl Sources<'_> {
    async fn page(&mut self, category: LogCategory, page: &LogPage<'_>) -> Result<Rows> {
        if category == LogCategory::Firewall {
            let hits = firewall::page(&self.state.firewall_pool, page).await?;
            return Ok(hits
                .into_iter()
                .map(|hit| {
                    let row = LogRow::Firewall {
                        at: at_to_ms(hit.key.at),
                        severity: hit.severity,
                        firewall: hit.row,
                    };
                    (hit.key, row)
                })
                .collect());
        }
        if category == LogCategory::Encode
            && let Some(jobs) = &self.hub
        {
            return Ok(encode::hub_page(jobs, page));
        }
        let reader = self.reader.as_mut().context("missing log reader")?;
        match category {
            LogCategory::Audit => {
                let events = reader.audit_page(self.actor.id, page).await?;
                Ok(events
                    .into_iter()
                    .map(|event| {
                        let row = LogRow::Audit {
                            at: at_to_ms(event.key.at),
                            severity: event.severity,
                            audit: event.row.into(),
                        };
                        (event.key, row)
                    })
                    .collect())
            }
            LogCategory::Honeypot => {
                let hits = reader.honeypot_page(page).await?;
                Ok(hits
                    .into_iter()
                    .map(|hit| {
                        let row = LogRow::Honeypot {
                            at: at_to_ms(hit.key.at),
                            severity: hit.severity,
                            honeypot: hit.row,
                        };
                        (hit.key, row)
                    })
                    .collect())
            }
            LogCategory::Encode => encode::page(self.actor, reader, page, &mut self.visible).await,
            LogCategory::Firewall => unreachable!(),
        }
    }

    /// The rows that pass the page's filter and all the stored rows. A number
    /// that was not asked for is 0.
    async fn counts(
        &mut self,
        category: LogCategory,
        listed: Option<&LogFilter<'_>>,
        stored: Option<&LogFilter<'_>>,
    ) -> Result<(i64, i64)> {
        if category == LogCategory::Encode
            && self.hub.is_none()
            && let Some(filter) = stored.or(listed)
        {
            // Every listed row is a stored one, so one pass gives both numbers.
            let narrower = listed.filter(|_| stored.is_some());
            let reader = self.reader.as_mut().context("missing log reader")?;
            let (count, matching) =
                encode::count(self.actor, reader, filter, narrower, &mut self.visible).await?;
            return Ok((
                if listed.is_some() { matching } else { 0 },
                if stored.is_some() { count } else { 0 },
            ));
        }
        let mut counts = [0, 0];
        for (count, filter) in counts.iter_mut().zip([listed, stored]) {
            if let Some(filter) = filter {
                *count = self.count(category, filter).await?;
            }
        }
        Ok(counts.into())
    }

    async fn count(&mut self, category: LogCategory, filter: &LogFilter<'_>) -> Result<i64> {
        if category == LogCategory::Firewall {
            return firewall::count(&self.state.firewall_pool, filter).await;
        }
        if category == LogCategory::Encode {
            let jobs = self.hub.as_ref().context("missing hub jobs")?;
            return Ok(encode::hub_count(jobs, filter));
        }
        let reader = self.reader.as_mut().context("missing log reader")?;
        match category {
            LogCategory::Audit => reader.audit_count(self.actor.id, filter).await,
            LogCategory::Honeypot => reader.honeypot_count(filter).await,
            LogCategory::Firewall | LogCategory::Encode => unreachable!(),
        }
    }
}

#[derive(Default)]
struct Results {
    rows: Rows,
    total: i64,
    totals: LogTotals,
    failed: Vec<FailedSource>,
}

impl Results {
    fn fail(&mut self, category: LogCategory, reason: &anyhow::Error) {
        let error = ApiError::internal_fault(format!("{} log: {reason:#}", category.as_str())).1;
        self.failed.push(FailedSource { category, error });
    }

    async fn add(
        &mut self,
        sources: &mut Sources<'_>,
        category: LogCategory,
        page: Option<&LogPage<'_>>,
        stored: Option<&LogFilter<'_>>,
    ) -> Result<()> {
        let rows = match page {
            Some(page) => sources.page(category, page).await?,
            None => Vec::new(),
        };
        let listed = page
            .filter(|page| page.after.is_none())
            .map(|page| &page.filter);
        let (count, total) = sources.counts(category, listed, stored).await?;
        if stored.is_some() {
            let total = Some(total);
            match category {
                LogCategory::Audit => self.totals.audit = total,
                LogCategory::Firewall => self.totals.firewall = total,
                LogCategory::Honeypot => self.totals.honeypot = total,
                LogCategory::Encode => self.totals.encode = total,
            }
        }
        self.rows.extend(rows);
        self.total += count;
        Ok(())
    }
}

pub(super) async fn read(
    state: &Arc<AppState>,
    actor: &AuthUser,
    params: LogParams,
    now: i64,
) -> Result<LogsResponse, ApiError> {
    let first = params.cursor.is_none();
    let totals = first && params.totals;
    let opening = params.list.is_none();
    let mut list = params.list.map_or_else(
        || ListToken {
            until_ms: now,
            audit_max_id: 0,
            skip: Vec::new(),
        },
        |(_, token)| token,
    );
    let requested = |category| params.category.is_none_or(|selected| selected == category);
    let active: Vec<_> = LogCategory::ALL
        .into_iter()
        .filter(|&category| (requested(category) || totals) && !list.skip.contains(&category))
        .collect();

    let mut results = Results::default();
    let mut sources = Sources {
        state,
        actor,
        reader: None,
        hub: None,
        visible: VisibleCache::new(),
    };
    let hub = state
        .baitai_hub_url
        .as_deref()
        .zip(state.baitai_admin_key.as_deref());
    // Resolve the remote snapshot and local job IDs before holding a connection.
    if active.contains(&LogCategory::Encode)
        && let Some((url, key)) = hub
    {
        match encode::hub_jobs(state, actor, url, key).await {
            Ok(jobs) => sources.hub = Some(jobs),
            Err(error) => results.fail(LogCategory::Encode, &error),
        }
    }
    let needs_reader = |category: &LogCategory| match category {
        LogCategory::Firewall => false,
        LogCategory::Encode => hub.is_none(),
        _ => true,
    };
    // Later requests of this list may ask for audit events, so it needs their
    // bound whatever this one asks for. Without the bound it leaves them out.
    if opening || active.iter().any(needs_reader) {
        match LogReader::begin(&state.pool).await {
            Ok(mut reader) => {
                if opening {
                    match reader.audit_max_id(actor.id).await {
                        Ok(id) => list.audit_max_id = id,
                        Err(error) => results.fail(LogCategory::Audit, &error),
                    }
                }
                sources.reader = Some(reader);
            }
            Err(error) => {
                for category in LogCategory::ALL {
                    let read = active.contains(&category) && needs_reader(&category);
                    if read || (opening && category == LogCategory::Audit) {
                        results.fail(category, &error);
                    }
                }
            }
        }
    }
    let stored = LogFilter {
        until_ms: list.until_ms,
        audit_max_id: list.audit_max_id,
        since_ms: None,
        severities: &[],
        search: None,
    };
    let page = LogPage {
        filter: LogFilter {
            since_ms: Some(list.until_ms - params.days * 86_400_000),
            severities: &params.severities,
            search: params.q.as_deref(),
            ..stored
        },
        order: params.order,
        after: params.cursor.as_ref(),
        limit: params.limit,
    };
    for &category in &active {
        if results.failed.iter().any(|f| f.category == category) {
            continue;
        }
        if let Err(error) = results
            .add(
                &mut sources,
                category,
                requested(category).then_some(&page),
                totals.then_some(&stored),
            )
            .await
        {
            results.fail(category, &error);
        }
    }
    if let Some(reader) = sources.reader
        && let Err(error) = reader.finish().await
    {
        tracing::warn!(%error, "could not finish log read");
    }
    let mut requested_sources = active.iter().copied().filter(|&c| requested(c)).peekable();
    if requested_sources.peek().is_some()
        && requested_sources.all(|c| results.failed.iter().any(|f| f.category == c))
    {
        return Err(ApiError::internal_fault("every log source failed"));
    }
    results.failed.sort_by_key(|f| f.category);
    list.skip.extend(results.failed.iter().map(|f| f.category));
    let list_text = token::encode_list(&list);
    let (entries, last) = merge::take_page(results.rows, params.order, params.limit as usize);
    let next_cursor = last.map(|key| {
        let hash = token::params_hash(
            &list_text,
            params.days,
            params.category,
            &params.severities,
            params.q.as_deref(),
            params.order,
        );
        token::encode_cursor(&key, &hash, &list.skip)
    });
    Ok(LogsResponse {
        list: list_text,
        entries,
        next_cursor,
        total: first.then_some(results.total),
        totals: totals.then_some(results.totals),
        failed: results.failed,
        encode_newest_only: hub.is_some(),
    })
}
