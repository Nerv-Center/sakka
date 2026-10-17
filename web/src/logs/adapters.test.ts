import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { auditToLogEntries, connectionLogToLogEntries, honeypotToLogEntries, encodeToLogEntries } from './adapters'
import type { LogEntry } from './logEntry'

// Real EN messages: the summary/action assertions below double as a check
// that every adapter key exists and interpolates — a missing key or a typo'd
// placeholder shows up here, not just as untranslated text in the browser.
const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = (key: string, named?: Record<string, unknown>) => (named ? i18n.global.t(key, named) : i18n.global.t(key))

describe('auditToLogEntries', () => {
  it('normalizes unix-seconds and marks info severity', () => {
    const [e] = auditToLogEntries([{ id: 5, user_id: 3, action: 'role.update', resource_type: 'user', resource_id: '7', detail: 'editor', ip_addr: '1.2.3.4', created_at: 1_700_000_000 }], t) as [LogEntry]
    expect(e.at).toBe(1_700_000_000_000)
    expect(e.category).toBe('audit'); expect(e.severity).toBe('info')
    expect(e.summary).toContain('role.update'); expect(e.id).toBe('audit:5')
    expect(e.detail.some(d => d.key === 'resource' && d.value.includes('user'))).toBe(true)
  })
  it('shows when no user is recorded', () => {
    const [e] = auditToLogEntries([{ id: 1, user_id: null, action: 'x', created_at: 1 }], t) as [LogEntry]
    expect(e.actor).toBe('No user recorded')
  })
  it('renders observation budget findings as readable audit messages without actions', () => {
    const detail = JSON.stringify({
      reason: 'requests', scope: 'client',
      counts: { requests: 241, documents: 48, bytes: 7340032, concurrent: 2 },
      limits: { requests: 240, documents: 60, bytes: 20971520, concurrent: 8 },
      window_seconds: 600,
      identity: { status: 'verified', provider: 'google' },
      ip: '203.0.113.9', account_id: null,
    })
    const [entry] = auditToLogEntries([{ id: 8, action: 'crawler.observation', detail, created_at: 1_700_000_000 }], t) as [LogEntry]

    expect(entry.summary).toBe('Threshold exceeded for client: 241 requests (limit 240 requests in 10 minutes; observation only)')
    expect(entry.actor).toBe('203.0.113.9')
    expect(entry.actions).toEqual([])
    expect(entry.detail).toEqual(expect.arrayContaining([
      { key: 'action', value: 'crawler.observation' },
      { key: 'documents', value: '48 / 60' },
      { key: 'identity', value: 'Verified (Google)' },
    ]))
  })

  it('explains crawler identity and tracking-capacity findings without ban actions', () => {
    const base = {
      scope: 'ip', counts: { requests: 1, documents: 1, bytes: 1024, concurrent: 1 },
      limits: { requests: 960, documents: 60, bytes: 83886080, concurrent: 32 },
      window_seconds: 600, identity: { status: 'unverified', provider: 'bing' },
      ip: '2001:db8::1', account_id: null,
    }
    const entries = auditToLogEntries([
      { id: 9, action: 'crawler.observation', detail: JSON.stringify({ ...base, reason: 'unverified_crawler' }), created_at: 1 },
      { id: 10, action: 'crawler.observation', detail: JSON.stringify({ ...base, reason: 'tracking_capacity' }), created_at: 2 },
    ], t)

    expect(entries.map(entry => entry.summary)).toEqual([
      'Unverified crawler claim (access unchanged)',
      'Observation capacity reached',
    ])
    expect(entries.every(entry => entry.actions.length === 0)).toBe(true)
    expect(entries.every(entry => entry.actor === '2001:db8::1')).toBe(true)
  })

  it('omits document counts for aggregate scopes that do not track documents', () => {
    const finding = (scope: 'network' | 'instance') => JSON.stringify({
      reason: 'requests', scope,
      counts: { requests: 31, documents: 0, bytes: 4096, concurrent: 2 },
      limits: { requests: 30, documents: 0, bytes: 8192, concurrent: 4 },
      window_seconds: 600,
      identity: { status: 'not_search', provider: null },
      ip: '192.0.2.9', account_id: null,
    })
    const entries = auditToLogEntries([
      { id: 12, action: 'crawler.observation', detail: finding('network'), created_at: 1 },
      { id: 13, action: 'crawler.observation', detail: finding('instance'), created_at: 2 },
    ], t)

    expect(entries).toHaveLength(2)
    expect(entries.every(entry => entry.detail.every(field => field.key !== 'documents'))).toBe(true)
  })

  it('falls back to the generic audit rendering for invalid observation detail', () => {
    const raw = JSON.stringify({ reason: 'requests', legacy_count: 12 })
    const [entry] = auditToLogEntries([{ id: 11, action: 'crawler.observation', detail: raw, created_at: 1 }], t) as [LogEntry]
    expect(entry.summary).toContain(raw)
  })
})

describe('connectionLogToLogEntries', () => {
  const base = { entries: [], total: 0, page: 1, limit: 50 }
  it('parses ISO last_seen to ms and maps reason->severity', () => {
    const res = { ...base, entries: [{ id: 9, ip: '203.0.113.5', reason: 'tor', score: 92, provider: 'sfs', country: 'DE', hits: 47, first_seen: '2026-07-19T09:12:00Z', last_seen: '2026-07-21T14:29:00Z' }] }
    const [e] = connectionLogToLogEntries(res, t) as [LogEntry]
    expect(e.at).toBe(Date.parse('2026-07-21T14:29:00Z'))
    expect(e.severity).toBe('error')      // tor
    expect(e.actor).toBe('203.0.113.5')
    expect(e.summary).toBe('Blocked — tor · 47 hits')
    expect(e.actions).toEqual([{ type: 'move-to-allowlist', ip: '203.0.113.5' }])
    expect(e.detail.some(d => d.key === 'score' && d.value === '92')).toBe(true)
  })
  it('maps vpn->warning and geo->notice', () => {
    const mk = (reason: string) => connectionLogToLogEntries({ ...base, entries: [{ id: 1, ip: 'x', reason, provider: 'p', hits: 1, first_seen: '2026-01-01T00:00:00Z', last_seen: '2026-01-01T00:00:00Z' }] }, t)[0]!
    expect(mk('vpn').severity).toBe('warning')
    expect(mk('geo').severity).toBe('notice')
  })
  it('reads a timezone-less last_seen (single-hit row, sqlite datetime default) as UTC', () => {
    // A single-hit row never takes the dedup UPDATE path that stamps an
    // ISO-Z last_seen — it keeps the DB's naive `datetime('now')` default,
    // e.g. "2026-07-21 14:29:00" (no Z, no offset).
    const res = { ...base, entries: [{ id: 2, ip: '198.51.100.9', reason: 'reputation', provider: 'sfs', hits: 1, first_seen: '2026-07-21 14:29:00', last_seen: '2026-07-21 14:29:00' }] }
    const [e] = connectionLogToLogEntries(res, t) as [LogEntry]
    expect(e.at).toBe(Date.parse('2026-07-21T14:29:00Z'))
  })
})

describe('honeypotToLogEntries', () => {
  it('is warning severity with an unblock-linked IP actor', () => {
    const [e] = honeypotToLogEntries({ entries: [{ ip: '185.220.101.44', user_agent: 'curl/8', hits: 12, first_seen: 1_700_000_000, last_seen: 1_700_000_500 }], total: 1 }, t) as [LogEntry]
    expect(e.category).toBe('honeypot'); expect(e.severity).toBe('warning')
    expect(e.summary).toBe('Bot tripped honeypot · 12 hits')
    expect(e.at).toBe(1_700_000_500_000); expect(e.actor).toBe('185.220.101.44')
    expect(e.detail.some(d => d.key === 'user_agent')).toBe(true)
    // first_seen renders as a readable UTC datetime (matching the firewall
    // adapter's detail format), not the raw epoch integer.
    expect(e.detail.some(d => d.key === 'first_seen' && d.value === '2023-11-14 22:13:20')).toBe(true)
    expect(e.detail.some(d => d.key === 'first_seen' && d.value === '1700000000')).toBe(false)
    expect(e.detail.some(d => d.key === 'last_seen' && d.value === '2023-11-14 22:21:40')).toBe(true)
    expect(e.actions).toEqual([{ type: 'unblock-honeypot', ip: '185.220.101.44' }])
  })
})

describe('encodeToLogEntries', () => {
  const job = (over: Partial<import('@/api/types').BaitaiJobView>): import('@/api/types').BaitaiJobView => ({ id: 1, media_filename: 'a.mp4', backend: 'b', kind: 'video', status: 'done', progress: 100, attempts: 1, created_at: 1_700_000_000, completed_at: 1_700_000_050, ...over })
  it('includes only terminal jobs', () => {
    const res = { encoder_online: true, jobs: [job({ id: 1, status: 'done' }), job({ id: 2, status: 'processing' }), job({ id: 3, status: 'pending' }), job({ id: 4, status: 'failed' }), job({ id: 5, status: 'canceled' })] }
    const out = encodeToLogEntries(res, t)
    expect(out.map(e => e.id).sort()).toEqual(['encode:1', 'encode:4', 'encode:5'])
  })
  it('maps status to severity and uses completed_at (else created_at)', () => {
    const res = { encoder_online: true, jobs: [job({ id: 4, status: 'failed', completed_at: null })] }
    const [e] = encodeToLogEntries(res, t) as [LogEntry]
    expect(e.severity).toBe('error'); expect(e.at).toBe(1_700_000_000_000)  // fell back to created_at
    expect(e.summary).toBe('Encode job #4 failed')
    expect(e.actions).toEqual([{ type: 'link', label: 'View in Encoder Queue', to: '/admin/baitai' }])
  })
})

describe('audit user identity', () => {
  it('shows the username and preserves the numeric ID in the details', () => {
    const row = { id: 1, user_id: 3, username: 'alice', action: 'settings.update', created_at: 1 }
    const [entry] = auditToLogEntries([row], t) as [LogEntry]
    expect(entry.actor).toBe('@alice')
    expect(entry.detail).toContainEqual({ key: 'user_id', value: '3' })
  })

  it('labels an unresolved user ID rather than displaying a bare number', () => {
    const [entry] = auditToLogEntries([{ id: 1, user_id: 3, action: 'settings.update', created_at: 1 }], t) as [LogEntry]
    expect(entry.actor).toBe('User #3')
  })

  it('does not call an event with no recorded user a system action', () => {
    const entries = auditToLogEntries([
      { id: 1, user_id: null, action: 'user.login_fail', ip_addr: '203.0.113.5', created_at: 1 },
      { id: 2, user_id: null, action: 'post.update', created_at: 1 },
    ], t)
    expect(entries.map(entry => entry.actor)).toEqual(['203.0.113.5', 'No user recorded'])
  })

  it('resolves observation accounts only when the audited user matches', () => {
    const detail = JSON.stringify({
      reason: 'requests', scope: 'account',
      counts: { requests: 241, documents: 48, bytes: 1024, concurrent: 2 },
      limits: { requests: 240, documents: 60, bytes: 20971520, concurrent: 8 },
      window_seconds: 600, identity: { status: 'not_search', provider: null },
      ip: '203.0.113.9', account_id: 3,
    })
    const row = { id: 1, user_id: 3, username: 'alice', action: 'crawler.observation', detail, created_at: 1 }
    expect(auditToLogEntries([row], t)[0]!.actor).toBe('@alice')
    expect(auditToLogEntries([{ ...row, user_id: 4 }], t)[0]!.actor).toBe('User #3')
  })
})
