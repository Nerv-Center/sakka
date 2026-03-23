import { describe, it, expect } from 'vitest'
import type { BlockEvent, FirewallStatus, BlockCounters } from '@/api/types'

// ── Helpers replicated from FirewallPage for testing ──

function formatTime(ts: number): string {
  const diff = Math.floor(Date.now() / 1000) - ts
  if (diff < 60) return 'just now'
  if (diff < 3600) return `${Math.floor(diff / 60)} min ago`
  if (diff < 86400) return `${Math.floor(diff / 3600)} hrs ago`
  return `${Math.floor(diff / 86400)} days ago`
}

function reasonLabel(reason: string): string {
  const map: Record<string, string> = { reputation: 'Reputation', tor: 'Tor Exit', vpn: 'VPN' }
  return map[reason] ?? reason
}

function reasonVariant(reason: string): string {
  const map: Record<string, string> = { reputation: 'red', tor: 'purple', vpn: 'blue' }
  return map[reason] ?? 'gray'
}

function providerVariant(provider: string): string {
  const map: Record<string, string> = { abuseipdb: 'red', crowdsec: 'blue', 'tor-list': 'purple' }
  return map[provider] ?? 'gray'
}

function filterBlocks(
  blocks: BlockEvent[],
  filter: 'all' | 'reputation' | 'tor' | 'vpn',
): BlockEvent[] {
  if (filter === 'all') return blocks
  return blocks.filter(b => b.reason === filter)
}

function cacheHitRate(counters: BlockCounters): number {
  const total = counters.cache_hits + counters.cache_misses
  return total > 0 ? (counters.cache_hits / total) * 100 : 0
}

// ── Tests ──

describe('formatTime', () => {
  it('shows "just now" for recent timestamps', () => {
    const now = Math.floor(Date.now() / 1000)
    expect(formatTime(now)).toBe('just now')
    expect(formatTime(now - 30)).toBe('just now')
  })

  it('shows minutes for <1hr', () => {
    const ts = Math.floor(Date.now() / 1000) - 300 // 5 min ago
    expect(formatTime(ts)).toBe('5 min ago')
  })

  it('shows hours for <24hr', () => {
    const ts = Math.floor(Date.now() / 1000) - 7200 // 2 hrs ago
    expect(formatTime(ts)).toBe('2 hrs ago')
  })

  it('shows days for >24hr', () => {
    const ts = Math.floor(Date.now() / 1000) - 172800 // 2 days ago
    expect(formatTime(ts)).toBe('2 days ago')
  })
})

describe('reasonLabel', () => {
  it('maps known reasons to display labels', () => {
    expect(reasonLabel('reputation')).toBe('Reputation')
    expect(reasonLabel('tor')).toBe('Tor Exit')
    expect(reasonLabel('vpn')).toBe('VPN')
  })

  it('passes through unknown reasons', () => {
    expect(reasonLabel('geo')).toBe('geo')
    expect(reasonLabel('custom')).toBe('custom')
  })
})

describe('reasonVariant', () => {
  it('maps reasons to badge variants', () => {
    expect(reasonVariant('reputation')).toBe('red')
    expect(reasonVariant('tor')).toBe('purple')
    expect(reasonVariant('vpn')).toBe('blue')
  })

  it('falls back to gray for unknown', () => {
    expect(reasonVariant('unknown')).toBe('gray')
  })
})

describe('providerVariant', () => {
  it('maps providers to badge variants', () => {
    expect(providerVariant('abuseipdb')).toBe('red')
    expect(providerVariant('crowdsec')).toBe('blue')
    expect(providerVariant('tor-list')).toBe('purple')
  })

  it('falls back to gray for unknown provider', () => {
    expect(providerVariant('custom-provider')).toBe('gray')
  })
})

describe('filterBlocks', () => {
  const blocks: BlockEvent[] = [
    { ip: '1.1.1.1', reason: 'reputation', score: 95, provider: 'abuseipdb', timestamp: 1000, hits: 5 },
    { ip: '2.2.2.2', reason: 'tor', score: null, provider: 'tor-list', timestamp: 2000, hits: 1 },
    { ip: '3.3.3.3', reason: 'reputation', score: 88, provider: 'crowdsec', timestamp: 3000, hits: 2 },
    { ip: '4.4.4.4', reason: 'vpn', score: null, provider: 'vpn', timestamp: 4000, hits: 1 },
  ]

  it('returns all blocks when filter is "all"', () => {
    expect(filterBlocks(blocks, 'all')).toEqual(blocks)
  })

  it('filters to reputation only', () => {
    const result = filterBlocks(blocks, 'reputation')
    expect(result).toHaveLength(2)
    expect(result.every(b => b.reason === 'reputation')).toBe(true)
  })

  it('filters to tor only', () => {
    const result = filterBlocks(blocks, 'tor')
    expect(result).toHaveLength(1)
    expect(result[0].ip).toBe('2.2.2.2')
  })

  it('filters to vpn only', () => {
    const result = filterBlocks(blocks, 'vpn')
    expect(result).toHaveLength(1)
    expect(result[0].ip).toBe('4.4.4.4')
  })

  it('returns empty array when no matches', () => {
    const repOnly: BlockEvent[] = [
      { ip: '1.1.1.1', reason: 'reputation', score: 95, provider: 'abuseipdb', timestamp: 1000, hits: 1 },
    ]
    expect(filterBlocks(repOnly, 'tor')).toEqual([])
  })
})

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

describe('FirewallStatus type', () => {
  it('represents disabled state', () => {
    const status: FirewallStatus = {
      enabled: false,
      reputation_enabled: false,
      tor_enabled: false,
      vpn_enabled: false,
      geoip_enabled: false,
      threshold: 80,
      counters: { reputation: 0, tor: 0, geo: 0, vpn: 0, allowed: 0, cache_hits: 0, cache_misses: 0 },
      cache_hit_rate: 0,
      recent_blocks: [],
    }
    expect(status.enabled).toBe(false)
    expect(status.recent_blocks).toEqual([])
  })

  it('represents fully active state with blocks', () => {
    const status: FirewallStatus = {
      enabled: true,
      reputation_enabled: true,
      tor_enabled: true,
      vpn_enabled: false,
      geoip_enabled: false,
      threshold: 80,
      counters: { reputation: 47, tor: 12, geo: 0, vpn: 0, allowed: 12841, cache_hits: 500, cache_misses: 9 },
      cache_hit_rate: 98.2,
      recent_blocks: [
        { ip: '185.220.101.34', reason: 'tor', score: null, provider: 'tor-list', timestamp: 1000, hits: 342 },
        { ip: '91.132.147.89', reason: 'reputation', score: 97, provider: 'abuseipdb', timestamp: 900, hits: 28 },
      ],
    }
    expect(status.enabled).toBe(true)
    expect(status.recent_blocks).toHaveLength(2)
    expect(status.counters.reputation + status.counters.tor).toBe(59)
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

describe('filterBlocks with geo reason', () => {
  const blocks: BlockEvent[] = [
    { ip: '1.1.1.1', reason: 'reputation', score: 95, provider: 'abuseipdb', timestamp: 1000, hits: 1 },
    { ip: '2.2.2.2', reason: 'tor', score: null, provider: 'tor-list', timestamp: 2000, hits: 1 },
    { ip: '3.3.3.3', reason: 'geo', score: null, provider: 'geoip', timestamp: 3000, hits: 1 },
    { ip: '4.4.4.4', reason: 'vpn', score: null, provider: 'vpn-list', timestamp: 4000, hits: 1 },
  ]

  it('filters all shows all reasons including geo', () => {
    expect(filterBlocks(blocks, 'all')).toHaveLength(4)
  })

  it('filters reputation excludes geo', () => {
    const result = filterBlocks(blocks, 'reputation')
    expect(result).toHaveLength(1)
    expect(result[0].reason).toBe('reputation')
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
