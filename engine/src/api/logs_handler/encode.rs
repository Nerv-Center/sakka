//! Read and count terminal encoding jobs through the queue's source access gate.

use std::{collections::HashMap, sync::Arc};

use anyhow::{Context, Result};
use baitai_types::BaitaiJobView;
use sakka_db::logs::severity::of_encode_status;
use sakka_db::logs::{
    AT_PER_SECOND, LogCategory, LogFilter, LogKey, LogOrder, LogPage, LogReader, LogSeverity,
    RowKey, at_least, at_most, at_to_ms, ms_to_at,
};
use sakka_db::media::MediaRow;

use crate::api::access::media_filename_visible_in;
use crate::api::auth::AuthUser;
use crate::api::baitai_admin_handler::{
    HubView, VisibleCache, job_view, proxied_views, source_visible,
};
use crate::serve::AppState;

use super::LogRow;

pub(super) async fn page(
    actor: &AuthUser,
    reader: &mut LogReader,
    page: &LogPage<'_>,
    cache: &mut VisibleCache,
) -> Result<Vec<(LogKey, LogRow)>> {
    let limit = page.limit as usize;
    let mut rows = Vec::with_capacity(limit);
    let mut after = page.after.cloned();
    loop {
        let batch = reader
            .encode_batch(&LogPage {
                after: after.as_ref(),
                ..*page
            })
            .await?;
        // Advance by the last stored job, including jobs the caller cannot see.
        let Some(last) = batch.last() else {
            return Ok(rows);
        };
        after = Some(last.key.clone());
        let more = batch.len() == limit;
        let filenames: Vec<_> = batch
            .iter()
            .map(|job| job.row.media_filename.clone())
            .collect();
        let media = reader.media(&filenames).await?;
        for job in batch {
            if visible(actor, reader, &job.row.media_filename, &media, cache).await? {
                rows.push(entry(job.key, job.severity, job_view(job.row, &media)));
                if rows.len() == limit {
                    return Ok(rows);
                }
            }
        }
        if !more {
            return Ok(rows);
        }
    }
}

/// Count the visible jobs that pass `filter` and, of those, the ones that also
/// pass `narrower`, in one pass over the stored jobs.
pub(super) async fn count(
    actor: &AuthUser,
    reader: &mut LogReader,
    filter: &LogFilter<'_>,
    narrower: Option<&LogFilter<'_>>,
    cache: &mut VisibleCache,
) -> Result<(i64, i64)> {
    const BATCH: i64 = 500;
    let (mut count, mut matching) = (0, 0);
    let mut after = None;
    loop {
        let batch = reader
            .encode_count_batch(filter, narrower, after.as_ref(), BATCH)
            .await?;
        let filenames: Vec<_> = batch.iter().map(|job| job.media_filename.clone()).collect();
        let media = reader.media(&filenames).await?;
        for job in &batch {
            if visible(actor, reader, &job.media_filename, &media, cache).await? {
                count += 1;
                matching += i64::from(job.matches);
            }
        }
        if (batch.len() as i64) < BATCH {
            return Ok((count, matching));
        }
        after = batch.into_iter().last().map(|job| job.key);
    }
}

async fn visible(
    actor: &AuthUser,
    reader: &mut LogReader,
    filename: &str,
    media: &HashMap<String, MediaRow>,
    cache: &mut VisibleCache,
) -> Result<bool> {
    let row = media.get(filename);
    let check = media_filename_visible_in(reader, actor, filename, row);
    source_visible(filename, row, cache, check)
        .await
        .context("encode visibility")
}

fn entry(key: LogKey, severity: LogSeverity, view: BaitaiJobView) -> (LogKey, LogRow) {
    let at = at_to_ms(key.at);
    (
        key,
        LogRow::Encode {
            severity,
            at,
            encode: view,
        },
    )
}

pub(super) struct HubJob {
    key: LogKey,
    severity: LogSeverity,
    view: BaitaiJobView,
}

/// Fetch one shared hub snapshot for the page and both counts.
pub(super) async fn hub_jobs(
    state: &Arc<AppState>,
    actor: &AuthUser,
    hub_url: &str,
    admin_key: &str,
) -> Result<Vec<HubJob>> {
    let (views, _) = proxied_views(state, actor, hub_url, admin_key, HubView::Logs)
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.1))?;
    let mut jobs = Vec::new();
    for view in views {
        let Some(severity) = of_encode_status(view.status.as_str()) else {
            continue;
        };
        let at = view
            .completed_at
            .unwrap_or(view.created_at)
            .checked_mul(AT_PER_SECOND)
            .context("hub job timestamp out of range")?;
        jobs.push(HubJob {
            key: LogKey {
                at,
                category: LogCategory::Encode,
                row: RowKey::Id(view.id),
            },
            severity,
            view,
        });
    }
    Ok(jobs)
}

pub(super) fn hub_page(jobs: &[HubJob], page: &LogPage<'_>) -> Vec<(LogKey, LogRow)> {
    let mut jobs: Vec<_> = matching_hub_jobs(jobs, &page.filter)
        .filter(|job| {
            page.after.is_none_or(|after| match page.order {
                LogOrder::Desc => job.key < *after,
                LogOrder::Asc => job.key > *after,
            })
        })
        .collect();
    jobs.sort_by(|left, right| match page.order {
        LogOrder::Desc => right.key.cmp(&left.key),
        LogOrder::Asc => left.key.cmp(&right.key),
    });
    jobs.into_iter()
        .take(page.limit as usize)
        .map(|job| entry(job.key.clone(), job.severity, job.view.clone()))
        .collect()
}

pub(super) fn hub_count(jobs: &[HubJob], filter: &LogFilter<'_>) -> i64 {
    matching_hub_jobs(jobs, filter).count() as i64
}

fn matching_hub_jobs<'a>(
    jobs: &'a [HubJob],
    filter: &'a LogFilter<'_>,
) -> impl Iterator<Item = &'a HubJob> {
    let since = filter
        .since_ms
        .map(|since| at_least(ms_to_at(since), AT_PER_SECOND));
    let until = at_most(ms_to_at(filter.until_ms), AT_PER_SECOND);
    let search = filter.search.map(str::to_lowercase);
    jobs.iter().filter(move |job| {
        let at = job.key.at.div_euclid(AT_PER_SECOND);
        at <= until
            && since.is_none_or(|since| at >= since)
            && (filter.severities.is_empty() || filter.severities.contains(&job.severity))
            && search.as_ref().is_none_or(|search| {
                [
                    job.view.media_filename.as_str(),
                    job.view.kind.as_str(),
                    job.view.status.as_str(),
                    job.view.last_error.as_deref().unwrap_or_default(),
                ]
                .iter()
                .any(|value| value.to_lowercase().contains(search.as_str()))
            })
    })
}
