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
  return auditUserLabel(row, t) ?? (row.ip_addr || t('pages.logsPage.noRecordedUser'))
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
    { label: t('pages.logsPage.fields.event'), value: row.action, mono: true },
    { label: t('pages.logsPage.fields.scope'), value: t(`pages.logsPage.observation.scopes.${finding.scope}`) },
    { label: t('pages.logsPage.fields.ipAddress'), value: finding.ip },
    { label: t('pages.logsPage.fields.requests'), value: `${finding.counts.requests} / ${finding.limits.requests}` },
    { label: t('pages.logsPage.fields.data'), value: `${formatMiB(finding.counts.bytes)} MiB / ${formatMiB(finding.limits.bytes)} MiB` },
    { label: t('pages.logsPage.fields.concurrent'), value: `${finding.counts.concurrent} / ${finding.limits.concurrent}` },
    { label: t('pages.logsPage.fields.window'), value: `${finding.window_seconds}s` },
    { label: t('pages.logsPage.fields.identity'), value: identity },
  ]
  if (finding.scope !== 'network' && finding.scope !== 'instance') {
    detail.splice(4, 0, { label: t('pages.logsPage.fields.documents'), value: `${finding.counts.documents} / ${finding.limits.documents}` })
  }
  if (finding.account_id != null) {
    detail.push({ label: t('pages.logsPage.fields.user'), value: t('pages.logsPage.userById', { id: finding.account_id }) })
  }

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
    searchText: `${row.action} ${finding.reason}`,
  }
}

/** Audit event keys that have a sentence under `pages.logsPage.events`
 *  (the key with `.` replaced by `_`). The server's action constants live in
 *  engine/crates/sakka-db/src/audit.rs; a key missing here renders as the
 *  key and its item. */
export const AUDIT_EVENT_KEYS = [
  'post.create', 'post.update', 'post.delete', 'post.publish',
  'media.upload', 'media.delete', 'media.move', 'media.migrate',
  'user.login', 'user.logout', 'user.login_fail', 'user.create', 'user.delete',
  'user.role_change', 'user.upload_allowance_change', 'user.password_change',
  'user.password_reset_by_admin', 'user.totp.remove',
  'passkey.add', 'passkey.delete',
  'settings.update',
  'lib.update', 'lib.delete',
  'space.create', 'space.update', 'space.role_ceiling_update', 'space.customization_policy_update',
  'category.create', 'category.update', 'category.delete', 'category.delete_kept',
  'theme.create', 'theme.update', 'theme.delete', 'theme.import', 'theme.export',
  'git.sync', 'git.config',
  'invite.create', 'invite.redeem',
  'crawler.observation', 'crawler.honeypot_hit',
] as const

const AUDIT_EVENT_SET = new Set<string>(AUDIT_EVENT_KEYS)

/** i18n key of the sentence for an audit event key. */
export function auditEventMessageKey(action: string): string {
  return `pages.logsPage.events.${action.replace(/\./g, '_')}`
}

/** Role values that have a label under `roles` in the locale file. */
const KNOWN_ROLES = new Set(['admin', 'user', 'reader', 'author', 'editor', 'space-admin', 'instance-admin'])

/** Detail JSON keys with a fixed label; any other key gets one made from it. */
const DETAIL_KEY_LABELS: Record<string, string> = {
  ip: 'pages.logsPage.fields.ipAddress',
  ip_addr: 'pages.logsPage.fields.ipAddress',
  user_agent: 'pages.logsPage.fields.userAgent',
}

const TOKEN_HASH = /^[0-9a-f]{64}$/i

/** "scope_value" -> "Scope value". */
function labelFromKey(key: string): string {
  const words = key.replace(/_/g, ' ').trim().toLowerCase()
  return words.charAt(0).toUpperCase() + words.slice(1)
}

function detailValueText(value: unknown): string {
  return typeof value === 'string' ? value : JSON.stringify(value)
}

/** Parses an audit row's detail as a JSON object; anything else is null. */
function parseDetailObject(detail: string): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(detail)
    return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null
  } catch {
    return null
  }
}

/** The account a row names. A row keeps its username and account id after
 *  the account is deleted, with `user_id` null; usernames can be taken again,
 *  so those rows add the id and say the account was deleted. A row with no
 *  username may be anonymous or from an account deleted before usernames were
 *  stored, and names no account. */
function auditUserLabel(row: AuditEntry, t: TranslateFn): string | null {
  if (row.user_id == null) {
    if (!row.username) return null
    const id = row.account_id == null ? '' : `#${row.account_id}`
    return t('pages.logsPage.deletedUser', { name: `@${row.username}${id}` })
  }
  return row.username ? `@${row.username}` : t('pages.logsPage.userById', { id: row.user_id })
}

function roleLabel(role: unknown, t: TranslateFn): string {
  const value = detailValueText(role)
  return KNOWN_ROLES.has(value) ? t(`roles.${value}`) : value
}

function scopeLabel(type: unknown, value: unknown, t: TranslateFn): string {
  if (type === 'site') return t('pages.logsPage.scopeSite')
  if (type === 'space' && typeof value === 'string' && value) return t('pages.logsPage.scopeSpace', { space: value })
  const typeText = detailValueText(type)
  return value == null || value === '' ? typeText : `${typeText}: ${detailValueText(value)}`
}

function genericAuditEntry(row: AuditEntry, t: TranslateFn): LogEntry {
  const resourceId = row.resource_id ?? ''
  const isToken = TOKEN_HASH.test(resourceId)
  // The item a sentence names is the last path segment of the resource
  // ("example/review-image-3.png" -> "review-image-3.png"). Invitation
  // resources are token hashes, which mean nothing to a reader.
  const item = isToken || row.resource_type === 'invitation' ? '' : (resourceId.split('/').pop() ?? '')

  const summary = AUDIT_EVENT_SET.has(row.action)
    ? t(auditEventMessageKey(row.action), { item }).trim()
    : `${row.action} ${item}`.trim()

  const detail: LogDetailField[] = [{ label: t('pages.logsPage.fields.event'), value: row.action, mono: true }]
  const user = auditUserLabel(row, t)
  if (user) detail.push({ label: t('pages.logsPage.fields.user'), value: user })
  if (resourceId && !isToken) detail.push({ label: t('pages.logsPage.fields.item'), value: resourceId })

  const parsed = row.detail ? parseDetailObject(row.detail) : null
  if (parsed && parsed.role != null) detail.push({ label: t('pages.logsPage.fields.role'), value: roleLabel(parsed.role, t) })
  if (parsed && parsed.scope_type != null) {
    detail.push({ label: t('pages.logsPage.fields.scope'), value: scopeLabel(parsed.scope_type, parsed.scope_value, t) })
  }
  if (row.ip_addr) detail.push({ label: t('pages.logsPage.fields.ipAddress'), value: row.ip_addr })
  if (isToken) detail.push({ label: t('pages.logsPage.fields.tokenHash'), value: resourceId, mono: true })

  if (parsed) {
    for (const [key, value] of Object.entries(parsed)) {
      if (key === 'role' || key === 'scope_type' || key === 'scope_value' || value == null) continue
      const labelKey = DETAIL_KEY_LABELS[key]
      detail.push({ label: labelKey ? t(labelKey) : labelFromKey(key), value: detailValueText(value) })
    }
  } else if (row.detail) {
    detail.push({ label: t('pages.logsPage.fields.detail'), value: row.detail })
  }

  return {
    id: `audit:${row.id}`,
    at: toMillis(row.created_at),
    category: 'audit',
    severity: 'info',
    actor: auditActor(row, t),
    summary,
    detail,
    actions: [],
    searchText: [row.action, row.resource_type, row.resource_id, row.detail].filter(Boolean).join(' '),
  }
}

export function auditToLogEntries(rows: AuditEntry[], t: TranslateFn): LogEntry[] {
  return rows.map((row): LogEntry => {
    if (row.action === 'crawler.observation') {
      const finding = parseCrawlerObservation(row.detail)
      if (finding) return observationLogEntry(row, finding, t)
    }
    return genericAuditEntry(row, t)
  })
}

function firewallSeverity(reason: string): LogSeverity {
  if (reason === 'tor' || reason === 'reputation') return 'error'
  if (reason === 'vpn') return 'warning'
  if (reason === 'geo') return 'notice'
  return 'warning'
}

/** ", N hits" suffix shared by the firewall + honeypot summaries, appended
 *  only when a row rolled up more than one hit. */
function hitsSuffix(hits: number, t: TranslateFn): string {
  return hits > 1 ? `, ${t('pages.logsPage.summary.hits', { n: hits })}` : ''
}

export function connectionLogToLogEntries(res: ConnectionLogResponse, t: TranslateFn): LogEntry[] {
  return res.entries.map((row): LogEntry => {
    const detail: LogDetailField[] = [{ label: t('pages.logsPage.fields.reason'), value: row.reason }]
    if (row.score != null) detail.push({ label: t('pages.logsPage.fields.score'), value: String(row.score) })
    detail.push({ label: t('pages.logsPage.fields.provider'), value: row.provider })
    if (row.country != null) detail.push({ label: t('pages.logsPage.fields.country'), value: row.country })
    detail.push({ label: t('pages.logsPage.fields.hits'), value: String(row.hits) })
    detail.push({ label: t('pages.logsPage.fields.firstSeen'), value: row.first_seen })

    return {
      id: `firewall:${row.id}`,
      at: toMillis(row.last_seen),
      category: 'firewall',
      severity: firewallSeverity(row.reason),
      actor: row.ip,
      summary: t('pages.logsPage.summary.firewallBlocked', { reason: row.reason }) + hitsSuffix(row.hits, t),
      detail,
      actions: [{ type: 'move-to-allowlist', ip: row.ip }],
      searchText: '',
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
      { label: t('pages.logsPage.fields.userAgent'), value: row.user_agent },
      { label: t('pages.logsPage.fields.hits'), value: String(row.hits) },
      { label: t('pages.logsPage.fields.firstSeen'), value: formatUtcDateTime(row.first_seen) },
      { label: t('pages.logsPage.fields.lastSeen'), value: formatUtcDateTime(row.last_seen) },
    ],
    actions: [{ type: 'unblock-honeypot', ip: row.ip }],
    searchText: '',
  }))
}

const ENCODE_TERMINAL_STATUSES = new Set(['done', 'failed', 'canceled'])

export function encodeToLogEntries(res: BaitaiJobsResponse, t: TranslateFn): LogEntry[] {
  return res.jobs
    .filter((job) => ENCODE_TERMINAL_STATUSES.has(job.status))
    .map((job): LogEntry => {
      const detail: LogDetailField[] = [
        { label: t('pages.logsPage.fields.kind'), value: job.kind },
        { label: t('pages.logsPage.fields.status'), value: job.status },
        { label: t('pages.logsPage.fields.attempts'), value: String(job.attempts) },
      ]
      // error_log is the per-attempt failure history; only its last entry
      // (the most recent attempt) is relevant to a terminal job's row.
      const errorLog = job.error_log
      const lastError = errorLog && errorLog.length > 0 ? errorLog[errorLog.length - 1] : undefined
      if (lastError) {
        detail.push({ label: t('pages.logsPage.fields.stage'), value: lastError.stage })
        detail.push({ label: t('pages.logsPage.fields.error'), value: lastError.summary })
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
        searchText: '',
      }
    })
}
