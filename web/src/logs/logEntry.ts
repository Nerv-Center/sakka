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

/** One labelled value in an opened row. `label` is already translated;
 *  `mono` renders the value in the code font (event keys, hashes). */
export interface LogDetailField { label: string; value: string; mono?: boolean }

/** Descriptor the page turns into a button/link — adapters never call the API. */
export type LogAction =
  | { type: 'move-to-allowlist'; ip: string }
  | { type: 'unblock-honeypot'; ip: string }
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
  /** Extra text search matches but the row never shows, such as the audit
   *  event key behind a sentence summary. */
  searchText: string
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

export interface LogCategoryMeta { key: LogCategory; icon: string }
export const LOG_CATEGORIES: LogCategoryMeta[] = [
  { key: 'audit',    icon: 'i-carbon-activity' },
  { key: 'firewall', icon: 'i-carbon-security' },
  { key: 'honeypot', icon: 'i-carbon-bot' },
  { key: 'encode',   icon: 'i-carbon-task' },
]

/** i18n message key for a category's display label. This module stays
 *  i18n-agnostic — the caller resolves the key through its own `t`. */
export function categoryLabelKey(category: LogCategory): string {
  return `pages.logsPage.categories.${category}`
}
