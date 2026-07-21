import { describe, it, expect } from 'vitest'
import type { BlockCounters } from '@/api/types'

// ── Helpers replicated from FirewallPage for testing ──

function cacheHitRate(counters: BlockCounters): number {
  const total = counters.cache_hits + counters.cache_misses
  return total > 0 ? (counters.cache_hits / total) * 100 : 0
}

/** UI sensitivity (0–100) maps to backend threshold (100–0). */
function sensitivityToThreshold(sensitivity: number): number {
  return 100 - sensitivity
}

// ── Tests ──

describe('cacheHitRate', () => {
  it('returns 0 when no cache activity', () => {
    const counters: BlockCounters = {
      reputation: 0, tor: 0, geo: 0, vpn: 0,
      allowed: 0, cache_hits: 0, cache_misses: 0,
    }
    expect(cacheHitRate(counters)).toBe(0)
  })

  it('calculates correct percentage', () => {
    const counters: BlockCounters = {
      reputation: 10, tor: 5, geo: 0, vpn: 0,
      allowed: 100, cache_hits: 90, cache_misses: 10,
    }
    expect(cacheHitRate(counters)).toBe(90)
  })

  it('handles 100% hit rate', () => {
    const counters: BlockCounters = {
      reputation: 0, tor: 0, geo: 0, vpn: 0,
      allowed: 50, cache_hits: 50, cache_misses: 0,
    }
    expect(cacheHitRate(counters)).toBe(100)
  })

  it('handles 0% hit rate (all misses)', () => {
    const counters: BlockCounters = {
      reputation: 0, tor: 0, geo: 0, vpn: 0,
      allowed: 10, cache_hits: 0, cache_misses: 10,
    }
    expect(cacheHitRate(counters)).toBe(0)
  })
})

describe('sensitivity ↔ threshold inversion', () => {
  it('sensitivity 0 → threshold 100 (lenient)', () => {
    expect(sensitivityToThreshold(0)).toBe(100)
  })

  it('sensitivity 20 → threshold 80 (recommended)', () => {
    expect(sensitivityToThreshold(20)).toBe(80)
  })

  it('sensitivity 100 → threshold 0 (aggressive)', () => {
    expect(sensitivityToThreshold(100)).toBe(0)
  })

  it('round-trips correctly', () => {
    for (const s of [0, 10, 20, 50, 75, 100]) {
      const t = sensitivityToThreshold(s)
      expect(100 - t).toBe(s)
    }
  })
})

describe('config dirty tracking', () => {
  it('detects changes via JSON comparison', () => {
    const initial = {
      enabled: false, threshold: 80,
      abuseipdbKey: '', crowdsecUrl: '', crowdsecKey: '',
      blockTor: false, blockVpn: false,
    }
    const snapshot = JSON.stringify(initial)

    // No change
    expect(JSON.stringify(initial) !== snapshot).toBe(false)

    // Change threshold
    const modified = { ...initial, threshold: 50 }
    expect(JSON.stringify(modified) !== snapshot).toBe(true)

    // Change toggle
    const toggled = { ...initial, blockTor: true }
    expect(JSON.stringify(toggled) !== snapshot).toBe(true)

    // Revert to original
    const reverted = { ...toggled, blockTor: false }
    expect(JSON.stringify(reverted) !== snapshot).toBe(false)
  })
})

describe('AllowEntry and BlocklistEntry types', () => {
  it('AllowEntry has expected shape', () => {
    const entry: import('@/api/types').AllowEntry = {
      id: 1, ip: '10.0.0.0/8', note: 'internal', created_at: '2026-03-23T00:00:00Z',
    }
    expect(entry.ip).toBe('10.0.0.0/8')
  })

  it('BlocklistEntry has expected shape', () => {
    const entry: import('@/api/types').BlocklistEntry = {
      id: 1, ip: '91.132.147.89', reason: 'abuse', created_at: '2026-03-23T00:00:00Z',
    }
    expect(entry.reason).toBe('abuse')
  })
})
