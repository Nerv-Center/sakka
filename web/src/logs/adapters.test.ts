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
    const [e] = auditToLogEntries([{ id: 5, user_id: 3, action: 'role.update', resource_type: 'user', resource_id: '7', detail: 'editor', ip_addr: '1.2.3.4', created_at: 1_700_000_000 }]) as [LogEntry]
    expect(e.at).toBe(1_700_000_000_000)
    expect(e.category).toBe('audit'); expect(e.severity).toBe('info')
    expect(e.summary).toContain('role.update'); expect(e.id).toBe('audit:5')
    expect(e.detail.some(d => d.key === 'resource' && d.value.includes('user'))).toBe(true)
  })
  it('falls back to a system actor when user_id is null', () => {
    const [e] = auditToLogEntries([{ id: 1, user_id: null, action: 'x', created_at: 1 }]) as [LogEntry]
    expect(e.actor).toBe('system')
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
  })
})

describe('encodeToLogEntries', () => {
  const job = (over: Record<string, unknown>) => ({ id: 1, media_filename: 'a.mp4', backend: 'b', kind: 'video', status: 'done', progress: 100, attempts: 1, created_at: 1_700_000_000, completed_at: 1_700_000_050, ...over })
  it('includes only terminal jobs', () => {
    const res = { encoder_online: true, jobs: [job({ id: 1, status: 'done' }), job({ id: 2, status: 'processing' }), job({ id: 3, status: 'pending' }), job({ id: 4, status: 'failed' }), job({ id: 5, status: 'canceled' })] } as any
    const out = encodeToLogEntries(res, t)
    expect(out.map(e => e.id).sort()).toEqual(['encode:1', 'encode:4', 'encode:5'])
  })
  it('maps status to severity and uses completed_at (else created_at)', () => {
    const res = { encoder_online: true, jobs: [job({ id: 4, status: 'failed', completed_at: null })] } as any
    const [e] = encodeToLogEntries(res, t) as [LogEntry]
    expect(e.severity).toBe('error'); expect(e.at).toBe(1_700_000_000_000)  // fell back to created_at
    expect(e.summary).toBe('Encode job #4 failed')
    expect(e.actions).toEqual([{ type: 'link', label: 'View in Encoder Queue', to: '/admin/baitai' }])
  })
})
