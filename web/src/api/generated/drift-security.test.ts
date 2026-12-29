// Drift tests for the firewall/honeypot/audit/crawler domain's GENERATED API
// contracts. Same pattern as drift.test.ts: these assert the failure modes a
// hand-written validation layer would have caught (missing field, retyped
// field, malformed nested object, additive forward-compat) - now against the
// schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional AND nullable in the generated
// contract (schemars models serde's deserialization laxity for Option<T>
// uniformly, regardless of skip_serializing_if), so missing-field rejection
// is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  FirewallStatus, AllowEntry, BlocklistEntry, AllowlistResponse, BlocklistResponse, ConnectionLogResponse,
  HoneypotListResponse, RobotsPreviewResponse, CanaryVerifyResponse, AuditEntry, LogsResponse,
} from './index'

it('LogsResponse accepts every row category and refuses an unknown one', () => {
  const timestamp = '2026-01-02T00:00:00Z'
  const response = {
    list: 'L1', total: 4, next_cursor: null, failed: [], encode_newest_only: false,
    totals: { audit: 1, firewall: 1, honeypot: 1, encode: 1 },
    entries: [
      { category: 'audit', severity: 'info', at: 1, audit: { id: 1, action: 'user.login', created_at: 1 } },
      { category: 'firewall', severity: 'error', at: 2, firewall: { id: 1, ip: '203.0.113.9', reason: 'tor', provider: 'tor', hits: 1, first_seen: timestamp, last_seen: timestamp } },
      { category: 'honeypot', severity: 'warning', at: 3, honeypot: { ip: '198.51.100.4', user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } },
      { category: 'encode', severity: 'notice', at: 4, encode: { id: 1, media_filename: 'test.mp4', backend: 'local', kind: 'video', status: 'canceled', progress: 0, attempts: 1, created_at: 1 } },
    ],
  }
  expect(Value.Check(LogsResponse, response)).toBe(true)
  expect(Value.Check(LogsResponse, { ...response, entries: [{ ...response.entries[0], category: 'other' }] })).toBe(false)
})

describe('FirewallStatus (getFirewallStatus)', () => {
  const blockEvent = {
    ip: '203.0.113.7', reason: 'reputation', score: 92, provider: 'abuseipdb',
    timestamp: 1700000000, hits: 3, country: 'US',
  }
  const hourlyBucket = { hour_start: 1700000000, reputation: 2, tor: 1, vpn: 0, geo: 0 }
  const valid = {
    enabled: true, reputation_enabled: true, tor_enabled: false, tor_list_len: null,
    vpn_enabled: false, vpn_list_len: null, geoip_enabled: true, threshold: 80,
    counters: { reputation: 12, tor: 3, geo: 0, vpn: 1, allowed: 40, cache_hits: 900, cache_misses: 15 },
    cache_hit_rate: 98.4,
    providers: [{ name: 'abuseipdb', state: 'active' }, { name: 'getipintel', state: 'quota-spent' }],
    recent_blocks: [blockEvent],
    hourly_blocks: [hourlyBucket],
    last_block: blockEvent,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(FirewallStatus, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { threshold: _t, ...drifted } = valid
    expect(Value.Check(FirewallStatus, drifted)).toBe(false)
  })
  it('rejects a malformed nested block event (the TypeBox fidelity win)', () => {
    expect(Value.Check(FirewallStatus, { ...valid, recent_blocks: [{ ...blockEvent, hits: '3' }] })).toBe(false)
  })
  it('rejects an out-of-enum reason value', () => {
    expect(Value.Check(FirewallStatus, { ...valid, recent_blocks: [{ ...blockEvent, reason: 'bogus' }] })).toBe(false)
  })
  it('rejects an out-of-enum provider state', () => {
    expect(Value.Check(FirewallStatus, { ...valid, providers: [{ name: 'abuseipdb', state: 'sleepy' }] })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(FirewallStatus, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('ConnectionLogResponse (getConnectionLog)', () => {
  const entry = {
    id: 1, ip: '203.0.113.9', reason: 'reputation', score: 88, provider: 'abuseipdb',
    country: 'DE', hits: 5, first_seen: '2026-01-01T00:00:00Z', last_seen: '2026-01-02T00:00:00Z',
  }
  const valid = { entries: [entry], total: 1, page: 1, limit: 50 }
  it('accepts a complete payload', () => {
    expect(Value.Check(ConnectionLogResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { total: _t, ...drifted } = valid
    expect(Value.Check(ConnectionLogResponse, drifted)).toBe(false)
  })
  it('rejects a malformed nested log entry (the TypeBox fidelity win)', () => {
    expect(Value.Check(ConnectionLogResponse, { ...valid, entries: [{ ...entry, hits: '5' }] })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(ConnectionLogResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('HoneypotListResponse (listHoneypot)', () => {
  const entry = { ip: '198.51.100.4', user_agent: 'BadBot/1.0', hits: 6, first_seen: 1700000000, last_seen: 1700003600 }
  const valid = { entries: [entry], total: 1 }
  it('accepts a complete payload', () => {
    expect(Value.Check(HoneypotListResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { total: _t, ...drifted } = valid
    expect(Value.Check(HoneypotListResponse, drifted)).toBe(false)
  })
  it('rejects a malformed nested honeypot entry (the TypeBox fidelity win)', () => {
    expect(Value.Check(HoneypotListResponse, { ...valid, entries: [{ ...entry, hits: '6' }] })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(HoneypotListResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('AuditEntry (listAudit)', () => {
  it('validates resolved usernames and allows missing identities', () => {
    const entry = { id: 1, action: 'user.login', created_at: 1700000000 }
    expect(Value.Check(AuditEntry, { ...entry, username: 'alice' })).toBe(true)
    expect(Value.Check(AuditEntry, { ...entry, username: null })).toBe(true)
    expect(Value.Check(AuditEntry, { ...entry, username: 3 })).toBe(false)
  })
  const valid = {
    id: 1, user_id: 2, username: 'alice', action: 'post.delete', resource_type: 'post',
    resource_id: 'blog/general/hello', detail: 'deleted by admin',
    ip_addr: '203.0.113.1', created_at: 1700000000,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(AuditEntry, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { action: _a, ...drifted } = valid
    expect(Value.Check(AuditEntry, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(AuditEntry, { ...valid, created_at: '1700000000' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(AuditEntry, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat/container shapes — slim pairs (accept-complete + a discriminating rejection). ──

describe('AllowEntry (listAllowlist, addAllowlist, moveBlockToAllow)', () => {
  const valid = { id: 1, ip: '10.0.0.1', note: 'trusted office IP', created_at: '2026-01-01T00:00:00Z' }
  it('accepts a complete payload', () => {
    expect(Value.Check(AllowEntry, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(AllowEntry, { ...valid, id: '1' })).toBe(false)
  })
})

describe('BlocklistEntry (listBlocklist, addBlocklist)', () => {
  const valid = { id: 1, ip: '203.0.113.5', reason: 'spam source', created_at: '2026-01-01T00:00:00Z' }
  it('accepts a complete payload', () => {
    expect(Value.Check(BlocklistEntry, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(BlocklistEntry, { ...valid, id: '1' })).toBe(false)
  })
})

describe('AllowlistResponse (listAllowlist)', () => {
  const entry = { id: 1, ip: '10.0.0.1', note: 'trusted office IP', created_at: '2026-01-01T00:00:00Z' }
  const valid = { entries: [entry], total: 1 }
  it('accepts a complete payload', () => {
    expect(Value.Check(AllowlistResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(AllowlistResponse, { ...valid, total: '1' })).toBe(false)
  })
})

describe('BlocklistResponse (listBlocklist)', () => {
  const entry = { id: 1, ip: '203.0.113.5', reason: 'spam source', created_at: '2026-01-01T00:00:00Z' }
  const valid = { entries: [entry], total: 1 }
  it('accepts a complete payload', () => {
    expect(Value.Check(BlocklistResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(BlocklistResponse, { ...valid, total: '1' })).toBe(false)
  })
})

describe('RobotsPreviewResponse (getRobotsPreview)', () => {
  const valid = { policy: 'standard', robots_txt: 'User-agent: *\nDisallow:\n', effective: { seo_index: true, ai_robots: true, ai_403: false, ai_x_robots: true, honeypot: false, tarpit: false } }
  it('accepts a complete payload', () => {
    expect(Value.Check(RobotsPreviewResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(RobotsPreviewResponse, { ...valid, robots_txt: 42 })).toBe(false)
  })
})

describe('CanaryVerifyResponse (verifyCanary)', () => {
  const valid = { found: true, verified: true, fingerprint: 'a1b2c3d4' }
  it('accepts a complete payload', () => {
    expect(Value.Check(CanaryVerifyResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CanaryVerifyResponse, { ...valid, found: 'yes' })).toBe(false)
  })
})
