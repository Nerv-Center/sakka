import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { AUDIT_EVENT_KEYS, auditEventMessageKey, logRowsToLogEntries } from './adapters'
import type { LogRow } from '@/api/logs'
import type { LogEntry } from './logEntry'

// Real EN messages: the summary/action assertions below double as a check
// that every adapter key exists and interpolates — a missing key or a typo'd
// placeholder shows up here, not just as untranslated text in the browser.
const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = (key: string, named?: Record<string, unknown>) => (named ? i18n.global.t(key, named) : i18n.global.t(key))

function auditEntries(rows: Extract<LogRow, { category: 'audit' }>['audit'][], translate: typeof t) {
  return logRowsToLogEntries(rows.map(audit => ({ category: 'audit', severity: 'info', at: 1_700_000_000_000, audit })), translate)
}

describe('audit entries', () => {
  it('renders an unknown action with the resource ID', () => {
    const [e] = auditEntries([{ id: 5, user_id: 3, action: 'role.update', resource_type: 'user', resource_id: '7', detail: 'editor', ip_addr: '1.2.3.4', created_at: 1_700_000_000 }], t) as [LogEntry]
    expect(e.at).toBe(1_700_000_000_000)
    expect(e.category).toBe('audit'); expect(e.severity).toBe('info')
    expect(e.summary).toBe('role.update 7'); expect(e.id).toBe('audit:5')
    expect(e.detail).toContainEqual({ label: 'Item', value: '7' })
  })
  it('shows when no user is recorded', () => {
    const [e] = auditEntries([{ id: 1, user_id: null, action: 'x', created_at: 1 }], t) as [LogEntry]
    expect(e.actor).toBe('No user recorded')
  })
  it('marks a deleted account only on rows that recorded its username', () => {
    const [deleted, later, anonymous, unnamed] = auditEntries([
      { id: 1, user_id: null, username: 'alice', account_id: 42, action: 'post.update', ip_addr: '203.0.113.5', created_at: 1 },
      { id: 2, user_id: null, username: 'alice', account_id: 57, action: 'post.update', ip_addr: '203.0.113.5', created_at: 1 },
      { id: 3, user_id: null, username: null, action: 'user.login_fail', ip_addr: '203.0.113.6', created_at: 1 },
      { id: 4, user_id: null, action: 'post.update', created_at: 1 },
    ], t) as [LogEntry, LogEntry, LogEntry, LogEntry]
    expect(deleted.actor).toBe('@alice#42 (deleted account)')
    expect(deleted.detail).toContainEqual({ label: 'User', value: '@alice#42 (deleted account)' })
    expect(later.actor).toBe('@alice#57 (deleted account)')
    expect(anonymous.actor).toBe('203.0.113.6')
    expect(unnamed.actor).toBe('No user recorded')
    expect([anonymous, unnamed].flatMap(entry => entry.detail).map(item => item.label)).not.toContain('User')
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
    const [entry] = auditEntries([{ id: 8, action: 'crawler.observation', detail, created_at: 1_700_000_000 }], t) as [LogEntry]

    expect(entry.summary).toBe('Threshold exceeded for client: 241 requests (limit 240 requests in 10 min; observation only)')
    expect(entry.actor).toBe('203.0.113.9')
    expect(entry.actions).toEqual([])
    expect(entry.detail).toEqual(expect.arrayContaining([
      { label: 'Event', value: 'crawler.observation', mono: true },
      { label: 'Documents', value: '48 / 60' },
      { label: 'Identity', value: 'Verified (Google)' },
    ]))
  })

  it('explains crawler identity and tracking-capacity findings without ban actions', () => {
    const base = {
      scope: 'ip', counts: { requests: 1, documents: 1, bytes: 1024, concurrent: 1 },
      limits: { requests: 960, documents: 60, bytes: 83886080, concurrent: 32 },
      window_seconds: 600, identity: { status: 'unverified', provider: 'bing' },
      ip: '2001:db8::1', account_id: null,
    }
    const entries = auditEntries([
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
    const entries = auditEntries([
      { id: 12, action: 'crawler.observation', detail: finding('network'), created_at: 1 },
      { id: 13, action: 'crawler.observation', detail: finding('instance'), created_at: 2 },
    ], t)

    expect(entries).toHaveLength(2)
    expect(entries.every(entry => entry.detail.every(field => field.label !== 'Documents'))).toBe(true)
  })

  it('falls back to the generic audit rendering for invalid observation detail', () => {
    const raw = JSON.stringify({ reason: 'requests', legacy_count: 12 })
    const [entry] = auditEntries([{ id: 11, action: 'crawler.observation', detail: raw, created_at: 1 }], t) as [LogEntry]
    expect(entry.summary).toBe('Recorded a crawler observation')
    expect(entry.detail).toEqual([
      { label: 'Event', value: 'crawler.observation', mono: true },
      { label: 'Reason', value: 'requests' },
      { label: 'Legacy count', value: '12' },
    ])
  })
})

describe('audit sentences', () => {
  const TOKEN = '91bd6a6b16e947439f5b234e227db20557a6ca39d6d43f657d58cf9dc6ff8d9b'
  const audit = (over: Partial<import('@/api/types').AuditEntry>) =>
    auditEntries([{ id: 1, action: 'x', created_at: 1, ...over }], t)[0]!

  it('writes each known event as a sentence naming the last segment of its resource', () => {
    expect(audit({ action: 'media.upload', resource_type: 'media', resource_id: 'example/review-image-3.png' }).summary)
      .toBe('Uploaded review-image-3.png')
    expect(audit({ action: 'user.create', resource_type: 'user', resource_id: 'a_really_long_username_for_layout_testing' }).summary)
      .toBe('Created user a_really_long_username_for_layout_testing')
    expect(audit({ action: 'post.create', resource_type: 'post', resource_id: 'kyoto/general/where-to-find-yuzu' }).summary)
      .toBe('Created post where-to-find-yuzu')
  })

  it('names no item for an invitation and keeps its token hash and JSON out of the sentence', () => {
    const entry = audit({
      action: 'invite.redeem', resource_type: 'invitation', resource_id: TOKEN,
      detail: JSON.stringify({ role: 'user', scope_type: 'site', scope_value: null }),
    })
    expect(entry.summary).toBe('Accepted an invitation')
    expect(entry.summary).not.toContain(TOKEN)
    expect(entry.summary).not.toContain('{')
  })

  it('shows an unknown event key with its item and never the detail JSON', () => {
    const entry = audit({ action: 'widget.frobnicate', resource_type: 'widget', resource_id: 'shelf/blue-widget', detail: '{"colour":"blue"}' })
    expect(entry.summary).toBe('widget.frobnicate blue-widget')
  })

  it('lists the opened fields of an invitation in order with sentence-case labels', () => {
    const entry = audit({
      action: 'invite.redeem', user_id: 14, username: 'a_really_long_username_for_layout_testing',
      resource_type: 'invitation', resource_id: TOKEN,
      detail: JSON.stringify({ role: 'user', scope_type: 'site', scope_value: null }),
    })
    expect(entry.detail).toEqual([
      { label: 'Event', value: 'invite.redeem', mono: true },
      { label: 'User', value: '@a_really_long_username_for_layout_testing' },
      { label: 'Role', value: 'User' },
      { label: 'Scope', value: 'Entire site' },
      { label: 'Token hash', value: TOKEN, mono: true },
    ])
  })

  it('labels a space scope, the IP address and the full resource as the item', () => {
    const entry = audit({
      action: 'invite.create', resource_type: 'invitation', resource_id: TOKEN, ip_addr: '192.0.2.44',
      detail: JSON.stringify({ role: 'author', scope_type: 'space', scope_value: 'tech', note: 'for the review team' }),
    })
    expect(entry.detail.map(field => field.label)).toEqual(['Event', 'Role', 'Scope', 'IP address', 'Token hash', 'Note'])
    expect(entry.detail).toContainEqual({ label: 'Scope', value: 'Space: tech' })
    expect(audit({ action: 'post.create', resource_type: 'post', resource_id: 'kyoto/general/yuzu' }).detail)
      .toContainEqual({ label: 'Item', value: 'kyoto/general/yuzu' })
  })

  it('shows a detail that is not JSON under Detail', () => {
    const entry = audit({ action: 'space.role_ceiling_update', resource_type: 'space', resource_id: 'example', detail: 'role_ceiling set to space-admin' })
    expect(entry.summary).toBe('Changed the role ceiling of space example')
    expect(entry.detail).toContainEqual({ label: 'Detail', value: 'role_ceiling set to space-admin' })
  })

  it('writes a move as a move and keeps the old name under Detail', () => {
    const entry = audit({
      action: 'media.move', resource_type: 'media', resource_id: 'example/review-image-3.png',
      detail: 'moved from review-image-3.png',
    })
    expect(entry.summary).toBe('Moved review-image-3.png')
    expect(entry.detail).toContainEqual({ label: 'Item', value: 'example/review-image-3.png' })
    expect(entry.detail).toContainEqual({ label: 'Detail', value: 'moved from review-image-3.png' })
  })

  it('has an English sentence for every known event key', () => {
    for (const key of AUDIT_EVENT_KEYS) {
      expect(i18n.global.te(auditEventMessageKey(key)), key).toBe(true)
    }
  })
})

const tor = {
  id: 9, ip: '203.0.113.5', reason: 'tor' as const, score: 92, provider: 'sfs',
  country: 'DE', hits: 47, first_seen: '2026-07-19T09:12:00Z', last_seen: '2026-07-21T14:29:00Z',
}
const hit = { ip: '185.220.101.44', user_agent: 'curl/8', hits: 12, first_seen: 1_700_000_000, last_seen: 1_700_000_500 }
const job = {
  id: 4, media_filename: 'a.mp4', backend: 'b', kind: 'video', status: 'failed' as const,
  progress: 0, attempts: 1, created_at: 1_700_000_000, completed_at: null,
}

describe('logRowsToLogEntries', () => {
  it('takes severity and time from the server row', () => {
    const [entry] = logRowsToLogEntries([{ category: 'firewall', severity: 'notice', at: 1_700_000_000_123, firewall: tor }], t)
    expect([entry!.severity, entry!.at]).toEqual(['notice', 1_700_000_000_123])
    expect(entry!.actor).toBe('203.0.113.5')
    expect(entry!.summary).toBe('Blocked: tor, 47 hits')
    expect(entry!.actions).toEqual([{ type: 'move-to-allowlist', ip: '203.0.113.5' }])
    expect(entry!.detail.map(d => d.label)).toEqual(['Reason', 'Score', 'Provider', 'Country', 'Hits', 'First seen'])
    expect(entry!.detail).toContainEqual({ label: 'Score', value: '92' })
  })

  it('keeps the server row order across categories', () => {
    const entries = logRowsToLogEntries([
      { category: 'honeypot', severity: 'warning', at: 1, honeypot: hit },
      { category: 'encode', severity: 'error', at: 3, encode: job },
      { category: 'audit', severity: 'info', at: 2, audit: { id: 1, action: 'user.login', created_at: 1 } },
      { category: 'firewall', severity: 'notice', at: 4, firewall: tor },
    ], t)
    expect(entries.map(entry => entry.category)).toEqual(['honeypot', 'encode', 'audit', 'firewall'])
  })

  it('shows honeypot detail times and offers Unblock', () => {
    const [entry] = logRowsToLogEntries([{ category: 'honeypot', severity: 'warning', at: 1, honeypot: hit }], t) as [LogEntry]
    expect(entry.summary).toBe('Bot tripped honeypot, 12 hits')
    expect(entry.actor).toBe('185.220.101.44')
    expect(entry.detail.map(d => d.label)).toEqual(['User agent', 'Hits', 'First seen', 'Last seen'])
    expect(entry.detail).toContainEqual({ label: 'First seen', value: '2023-11-14 22:13:20' })
    expect(entry.detail).toContainEqual({ label: 'Last seen', value: '2023-11-14 22:21:40' })
    expect(entry.actions).toEqual([{ type: 'unblock-honeypot', ip: '185.220.101.44' }])
  })

  it('links from failed encode jobs to the encoder queue', () => {
    const [entry] = logRowsToLogEntries([{ category: 'encode', severity: 'error', at: 1, encode: job }], t) as [LogEntry]
    expect(entry.summary).toBe('Encode job #4 failed')
    expect(entry.actions).toEqual([{ type: 'link', label: 'View in encoder queue', to: '/admin/baitai' }])
    expect(entry.detail.map(d => d.label)).toEqual(['Kind', 'Status', 'Attempts'])
  })
})

describe('audit user identity', () => {
  it('shows the username as the actor and in the User field', () => {
    const row = { id: 1, user_id: 3, username: 'alice', action: 'settings.update', created_at: 1 }
    const [entry] = auditEntries([row], t) as [LogEntry]
    expect(entry.actor).toBe('@alice')
    expect(entry.detail).toContainEqual({ label: 'User', value: '@alice' })
  })

  it('labels an unresolved user ID rather than displaying a bare number', () => {
    const [entry] = auditEntries([{ id: 1, user_id: 3, action: 'settings.update', created_at: 1 }], t) as [LogEntry]
    expect(entry.actor).toBe('User #3')
  })

  it('does not call an event with no recorded user a system action', () => {
    const entries = auditEntries([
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
    expect(auditEntries([row], t)[0]!.actor).toBe('@alice')
    expect(auditEntries([{ ...row, user_id: 4 }], t)[0]!.actor).toBe('User #3')
  })
})

it('has a sentence for a kept category delete', () => {
  expect(AUDIT_EVENT_KEYS).toContain('category.delete_kept')
  expect(auditEventMessageKey('category.delete_kept')).toBe('pages.logsPage.events.category_delete_kept')
})
