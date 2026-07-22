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
import { toMillis } from './logEntry'
import type { LogEntry, LogDetailField, LogSeverity } from './logEntry'

/** Minimal translator the copy-authoring adapters accept, so they stay pure
 *  (no vue-i18n import, no global lookup) while the summary/action wording
 *  they emit is localized. The logs page passes its own `t` in. Compatible
 *  with vue-i18n's `t(key)` and `t(key, named)` call shapes. */
export type TranslateFn = (key: string, named?: Record<string, unknown>) => string

export function auditToLogEntries(rows: AuditEntry[]): LogEntry[] {
  return rows.map((row): LogEntry => {
    const resource = `${row.resource_type ?? ''} ${row.resource_id ?? ''}`.trim()
    const detail: LogDetailField[] = []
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
      actor: row.user_id != null ? `#${row.user_id}` : 'system',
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
    ],
    actions: [],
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
