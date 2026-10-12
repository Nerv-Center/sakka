/**
 * Pure adapters turning the four backend log-ish feeds into LogEntry[].
 *
 * No API calls, no side effects — each function is a straight data mapping
 * from its source response shape to the shared LogEntry model. Anything
 * that varies per-category (summary wording, severity mapping, which
 * action a row supports) lives here so the logs page only ever renders
 * LogEntry and interprets LogAction descriptors.
 */
import type { AuditEntry, ConnectionLogResponse, HoneypotListResponse, BaitaiJobsResponse } from '@/api/types'
import type { CrawlerObservation } from '@/api/types'
import { CrawlerObservation as CrawlerObservationSchema } from '@/api/generated'
import { FormatRegistry } from '@sinclair/typebox'
import { Value } from '@sinclair/typebox/value'
import { toMillis } from './logEntry'
import type { LogEntry, LogDetailField, LogSeverity } from './logEntry'

/** Minimal translator the copy-authoring adapters accept, so they stay pure
 *  (no vue-i18n import, no global lookup) while the summary/action wording
 *  they emit is localized. The logs page passes its own `t` in. Compatible
 *  with vue-i18n's `t(key)` and `t(key, named)` call shapes. */
export type TranslateFn = (key: string, named?: Record<string, unknown>) => string

function isIpv4(value: string): boolean {
  const parts = value.split('.')
  return parts.length === 4 && parts.every(part => /^\d{1,3}$/.test(part) && Number(part) <= 255)
}

function isIpv6(value: string): boolean {
  if (!value.includes(':') || /[[\]/\s%]/.test(value)) return false
  try {
    return new URL(`http://[${value}]/`).hostname.startsWith('[')
  } catch {
    return false
  }
}

// schemars uses the single `ip` format for Rust's IpAddr. TypeBox does not
// ship that format, so register it before validating generated audit detail.
if (!FormatRegistry.Has('ip')) {
  FormatRegistry.Set('ip', value => typeof value === 'string' && (isIpv4(value) || isIpv6(value)))
}

function parseCrawlerObservation(detail: string | null | undefined): CrawlerObservation | null {
  if (!detail) return null
  try {
    const value: unknown = JSON.parse(detail)
    return Value.Check(CrawlerObservationSchema, value) ? value as CrawlerObservation : null
  } catch {
    return null
  }
}

function formatMiB(bytes: number): string {
  const value = bytes / (1024 * 1024)
  return Number.isInteger(value) ? String(value) : value.toFixed(1)
}

function observationMeasure(finding: CrawlerObservation, t: TranslateFn): { count: string; limit: string } {
  switch (finding.reason) {
    case 'requests': return { count: t('pages.logsPage.observation.requests', { count: finding.counts.requests }), limit: t('pages.logsPage.observation.requests', { count: finding.limits.requests }) }
    case 'documents': return { count: t('pages.logsPage.observation.documents', { count: finding.counts.documents }), limit: t('pages.logsPage.observation.documents', { count: finding.limits.documents }) }
    case 'bytes': return { count: t('pages.logsPage.observation.bytes', { count: formatMiB(finding.counts.bytes) }), limit: t('pages.logsPage.observation.bytes', { count: formatMiB(finding.limits.bytes) }) }
    case 'concurrent': return { count: t('pages.logsPage.observation.concurrent', { count: finding.counts.concurrent }), limit: t('pages.logsPage.observation.concurrent', { count: finding.limits.concurrent }) }
    default: return { count: '', limit: '' }
  }
}

function auditActor(row: AuditEntry, t: TranslateFn): string {
  if (row.user_id != null) {
    return row.username ? `@${row.username}` : t('pages.logsPage.userById', { id: row.user_id })
  }
  // NULL also covers anonymous requests and accounts removed since the event.
  return row.ip_addr || t('pages.logsPage.noRecordedUser')
}

function observationLogEntry(row: AuditEntry, finding: CrawlerObservation, t: TranslateFn): LogEntry {
  let summary: string
  if (finding.reason === 'unverified_crawler') {
    summary = t('pages.logsPage.observation.unverifiedCrawler')
  } else if (finding.reason === 'tracking_capacity') {
    summary = t('pages.logsPage.observation.trackingCapacity')
  } else {
    const measure = observationMeasure(finding, t)
    summary = t('pages.logsPage.observation.thresholdExceeded', {
      scope: t(`pages.logsPage.observation.scopes.${finding.scope}`),
      count: measure.count,
      limit: measure.limit,
      minutes: Math.max(1, Math.round(finding.window_seconds / 60)),
    })
  }

  const identityStatus = t(`pages.logsPage.observation.identityStatuses.${finding.identity.status}`)
  const identity = finding.identity.provider
    ? t('pages.logsPage.observation.identityProvider', {
      status: identityStatus,
      provider: t(`pages.logsPage.observation.providers.${finding.identity.provider}`),
    })
    : identityStatus
  const detail: LogDetailField[] = [
    { key: 'action', value: row.action },
    { key: 'scope', value: finding.scope },
    { key: 'ip', value: finding.ip },
    { key: 'requests', value: `${finding.counts.requests} / ${finding.limits.requests}` },
    { key: 'bytes', value: `${formatMiB(finding.counts.bytes)} MiB / ${formatMiB(finding.limits.bytes)} MiB` },
    { key: 'concurrent', value: `${finding.counts.concurrent} / ${finding.limits.concurrent}` },
    { key: 'window', value: `${finding.window_seconds}s` },
    { key: 'identity', value: identity },
  ]
  if (finding.scope !== 'network' && finding.scope !== 'instance') {
    detail.splice(4, 0, { key: 'documents', value: `${finding.counts.documents} / ${finding.limits.documents}` })
  }
  if (finding.account_id != null) detail.push({ key: 'user_id', value: String(finding.account_id) })

  return {
    id: `audit:${row.id}`,
    at: toMillis(row.created_at),
    category: 'audit',
    severity: 'info',
    actor: finding.account_id == null ? finding.ip
      : row.user_id === finding.account_id ? auditActor(row, t)
      : t('pages.logsPage.userById', { id: finding.account_id }),
    summary,
    detail,
    actions: [],
  }
}

export function auditToLogEntries(rows: AuditEntry[], t: TranslateFn): LogEntry[] {
  return rows.map((row): LogEntry => {
    if (row.action === 'crawler.observation') {
      const finding = parseCrawlerObservation(row.detail)
      if (finding) return observationLogEntry(row, finding, t)
    }
    const resource = `${row.resource_type ?? ''} ${row.resource_id ?? ''}`.trim()
    const detail: LogDetailField[] = []
    if (row.user_id != null) detail.push({ key: 'user_id', value: String(row.user_id) })
    if (resource) detail.push({ key: 'resource', value: resource })
    if (row.ip_addr) detail.push({ key: 'ip', value: row.ip_addr })
    if (row.detail) detail.push({ key: 'detail', value: row.detail })

    const summary =
      row.action +
      (row.resource_type ? ` ${row.resource_type}${row.resource_id ? ' ' + row.resource_id : ''}` : '') +
      (row.detail ? ` — ${row.detail}` : '')

    return {
      id: `audit:${row.id}`,
      at: toMillis(row.created_at),
      category: 'audit',
      severity: 'info',
      actor: auditActor(row, t),
      summary,
      detail,
      actions: [],
    }
  })
}

function firewallSeverity(reason: string): LogSeverity {
  if (reason === 'tor' || reason === 'reputation') return 'error'
  if (reason === 'vpn') return 'warning'
  if (reason === 'geo') return 'notice'
  return 'warning'
}

/** " · N hits" suffix shared by the firewall + honeypot summaries, appended
 *  only when a row rolled up more than one hit. */
function hitsSuffix(hits: number, t: TranslateFn): string {
  return hits > 1 ? ` ${t('pages.logsPage.summary.hits', { n: hits })}` : ''
}

export function connectionLogToLogEntries(res: ConnectionLogResponse, t: TranslateFn): LogEntry[] {
  return res.entries.map((row): LogEntry => {
    const detail: LogDetailField[] = [{ key: 'reason', value: row.reason }]
    if (row.score != null) detail.push({ key: 'score', value: String(row.score) })
    detail.push({ key: 'provider', value: row.provider })
    if (row.country != null) detail.push({ key: 'country', value: row.country })
    detail.push({ key: 'hits', value: String(row.hits) })
    detail.push({ key: 'first_seen', value: row.first_seen })

    return {
      id: `firewall:${row.id}`,
      at: toMillis(row.last_seen),
      category: 'firewall',
      severity: firewallSeverity(row.reason),
      actor: row.ip,
      summary: t('pages.logsPage.summary.firewallBlocked', { reason: row.reason }) + hitsSuffix(row.hits, t),
      detail,
      actions: [{ type: 'move-to-allowlist', ip: row.ip }],
    }
  })
}

/** unix seconds -> "YYYY-MM-DD HH:MM:SS" UTC, matching the firewall adapter's
 *  first_seen wire format (an ISO datetime string) so the detail rail reads
 *  the same across categories instead of a raw epoch integer. */
function formatUtcDateTime(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toISOString().replace('T', ' ').slice(0, 19)
}

export function honeypotToLogEntries(res: HoneypotListResponse, t: TranslateFn): LogEntry[] {
  return res.entries.map((row): LogEntry => ({
    id: `honeypot:${row.ip}`,
    at: toMillis(row.last_seen),
    category: 'honeypot',
    severity: 'warning',
    actor: row.ip,
    summary: t('pages.logsPage.summary.honeypotTripped') + hitsSuffix(row.hits, t),
    detail: [
      { key: 'user_agent', value: row.user_agent },
      { key: 'hits', value: String(row.hits) },
      { key: 'first_seen', value: formatUtcDateTime(row.first_seen) },
      { key: 'last_seen', value: formatUtcDateTime(row.last_seen) },
    ],
    actions: [{ type: 'unblock-honeypot', ip: row.ip }],
  }))
}

const ENCODE_TERMINAL_STATUSES = new Set(['done', 'failed', 'canceled'])

export function encodeToLogEntries(res: BaitaiJobsResponse, t: TranslateFn): LogEntry[] {
  return res.jobs
    .filter((job) => ENCODE_TERMINAL_STATUSES.has(job.status))
    .map((job): LogEntry => {
      const detail: LogDetailField[] = [
        { key: 'kind', value: job.kind },
        { key: 'status', value: job.status },
        { key: 'attempts', value: String(job.attempts) },
      ]
      // error_log is the per-attempt failure history; only its last entry
      // (the most recent attempt) is relevant to a terminal job's row.
      const errorLog = job.error_log
      const lastError = errorLog && errorLog.length > 0 ? errorLog[errorLog.length - 1] : undefined
      if (lastError) {
        detail.push({ key: 'stage', value: lastError.stage })
        detail.push({ key: 'summary', value: lastError.summary })
      }

      return {
        id: `encode:${job.id}`,
        at: toMillis(job.completed_at ?? job.created_at),
        category: 'encode',
        severity: job.status === 'failed' ? 'error' : job.status === 'canceled' ? 'notice' : 'info',
        actor: job.media_filename,
        summary: t('pages.logsPage.summary.encodeJob', { id: job.id, status: job.status })
          + (job.status === 'failed' && job.last_error ? ` — ${job.last_error}` : ''),
        detail,
        actions: [{ type: 'link', label: t('pages.logsPage.summary.viewInEncoder'), to: '/admin/baitai' }],
      }
    })
}
