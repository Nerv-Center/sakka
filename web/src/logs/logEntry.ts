/**
 * Shared log entry model consumed by the unified logs page.
 *
 * The four source adapters (adapters.ts) normalize heterogeneous backend
 * feeds — audit trail, firewall connection log, honeypot hits, encode
 * queue — into this one shape. Adapters are pure (no API calls, no side
 * effects); category-specific behavior (which action a row supports, how
 * its timestamp is stored) is resolved at adapter time so the page only
 * ever renders LogEntry.
 */

export type LogSeverity = 'info' | 'notice' | 'warning' | 'error'
export type LogCategory = 'audit' | 'firewall' | 'honeypot' | 'encode'

export interface LogDetailField { key: string; value: string }

/** Descriptor the page turns into a button/link — adapters never call the API. */
export type LogAction =
  | { type: 'move-to-allowlist'; ip: string }
  | { type: 'link'; label: string; to: string }

export interface LogEntry {
  id: string          // stable dedupe/render key, `${category}:${nativeId}`
  at: number          // unix MILLISECONDS
  category: LogCategory
  severity: LogSeverity
  actor: string
  summary: string
  detail: LogDetailField[]
  actions: LogAction[]
}

/** unix seconds (number) OR ISO string -> unix ms. */
export function toMillis(v: number | string): number {
  if (typeof v === 'number') return v * 1000
  // A timezone-less datetime (the connection_log DB default `datetime('now')`
  // for a single-hit row, e.g. "2026-07-21 14:29:00") must be read as UTC, not
  // the browser's local zone. ISO strings that already carry Z/offset parse as-is.
  const hasZone = /[zZ]$|[+-]\d\d:?\d\d$/.test(v)
  return Date.parse(hasZone ? v : v.replace(' ', 'T') + 'Z')
}

export interface LogCategoryMeta { key: LogCategory; label: string; icon: string }
export const LOG_CATEGORIES: LogCategoryMeta[] = [
  { key: 'audit',    label: 'Audit',    icon: 'i-carbon-activity' },
  { key: 'firewall', label: 'Firewall', icon: 'i-carbon-security' },
  { key: 'honeypot', label: 'Honeypot', icon: 'i-carbon-bot' },
  { key: 'encode',   label: 'Encode',   icon: 'i-carbon-task' },
]
