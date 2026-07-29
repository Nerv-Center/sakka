import { describe, it, expect } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import {
  heroState, unavailableLayerCount, reputationLayer, geoLayer, binaryLayer, providerCount,
  LEVEL_PRESETS, levelForThreshold, sumHourly, graphBars, relativeTimeLabel,
  blockReasonLabel, parseCsv,
} from './firewallState'
import type { LayerState } from './firewallState'
import type { BlockEvent, HourlyBucket } from '@/api/types'

// Real EN messages, exactly like logs/adapters.test.ts: the sub/label
// assertions below double as proof every key this module calls actually
// exists in en.json and interpolates — a missing key or a typo'd
// placeholder fails here, not just as raw "pages.firewallPage.x" text in
// the browser.
const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = (key: string, named?: Record<string, unknown>) => (named ? i18n.global.t(key, named) : i18n.global.t(key))

describe('heroState', () => {
  const blocking: LayerState = { kind: 'blocking', label: '', sub: '3 today' }
  const unavailable: LayerState = { kind: 'unavailable', sub: 'list unavailable, retrying' }
  const off: LayerState = { kind: 'off' }
  const notConfigured: LayerState = { kind: 'not-configured', sub: 'no providers' }

  it('master off wins regardless of status', () => {
    expect(heroState(false, false)).toBe('off')
    expect(heroState(false, true)).toBe('off')
  })
  it('master on + status enabled -> protected', () => {
    expect(heroState(true, true)).toBe('protected')
  })
  it('master on + status disabled -> not-protecting (intent vs actuality)', () => {
    expect(heroState(true, false)).toBe('not-protecting')
  })
  it('omitted layers keep the original three-state behaviour', () => {
    expect(heroState(true, true, [])).toBe('protected')
    expect(heroState(true, true)).toBe('protected')
  })
  it('every enforcing layer healthy -> protected; off and not-configured layers are not a fault', () => {
    expect(heroState(true, true, [blocking, off, notConfigured])).toBe('protected')
  })
  it('degraded when a layer is on but enforcing nothing while others still block', () => {
    // The gap `statusEnabled` alone cannot see: the checker is live and the
    // toggle is on, so this used to read a flat PROTECTED while a layer the
    // admin switched on matched nothing.
    expect(heroState(true, true, [blocking, unavailable])).toBe('degraded')
  })
  it('not-protecting when every layer that could enforce is unavailable', () => {
    // Nothing matches anything, so "partly protecting" would be its own lie.
    expect(heroState(true, true, [unavailable, unavailable, off, notConfigured])).toBe('not-protecting')
  })
  it('a dead checker outranks the layers — never degraded when nothing runs at all', () => {
    expect(heroState(true, false, [blocking, unavailable])).toBe('not-protecting')
  })
})

describe('unavailableLayerCount', () => {
  it('counts only the on-but-enforcing-nothing layers', () => {
    expect(unavailableLayerCount([
      { kind: 'blocking', label: '', sub: '' },
      { kind: 'unavailable', sub: 'x' },
      { kind: 'unavailable', sub: 'y' },
      { kind: 'off' },
      { kind: 'not-configured', sub: 'z' },
    ])).toBe(2)
  })
  it('is zero for an empty list', () => {
    expect(unavailableLayerCount([])).toBe(0)
  })
})

describe('reputationLayer', () => {
  it('not-configured beats off: zero providers + master off is still not-configured', () => {
    const s = reputationLayer(false, 0, 'Standard', null, t)
    expect(s).toEqual({ kind: 'not-configured', sub: 'no providers' })
  })
  it('not-configured when zero providers even with master on', () => {
    const s = reputationLayer(true, 0, 'Standard', 94, t)
    expect(s.kind).toBe('not-configured')
  })
  it('off when providers exist but master is off', () => {
    const s = reputationLayer(false, 2, 'Standard', 94, t)
    expect(s).toEqual({ kind: 'off' })
  })
  it('blocking with providers + master on: label is the bare level, sub carries count and cache', () => {
    const s = reputationLayer(true, 2, 'Standard', 94.4, t)
    expect(s).toEqual({ kind: 'blocking', label: 'Standard', sub: '2 providers · 94% cache' })
  })
  // Configured is not the same as answering. A provider paused by its
  // circuit breaker, or one this instance has stopped calling because it
  // is at the provider's published allowance, used to count exactly like
  // one answering every request.
  it('unavailable when every configured provider is idle — nothing is being scored', () => {
    const s = reputationLayer(true, 2, 'Standard', 94, t, ['paused', 'quota-spent'])
    expect(s).toEqual({ kind: 'unavailable', sub: 'no provider answering, retrying' })
  })
  it('still blocking when only some providers are idle, and says how many', () => {
    const s = reputationLayer(true, 3, 'Standard', 94, t, ['active', 'paused', 'quota-spent'])
    expect(s).toEqual({ kind: 'blocking', label: 'Standard', sub: '3 providers · 2 not answering' })
  })
  it('no live states means no live information, not an alarm', () => {
    // Status that has not loaded yet must not make a healthy layer look broken.
    expect(reputationLayer(true, 2, 'Standard', 94, t, [])).toEqual({
      kind: 'blocking', label: 'Standard', sub: '2 providers · 94% cache',
    })
    expect(reputationLayer(true, 2, 'Standard', 94, t)).toEqual({
      kind: 'blocking', label: 'Standard', sub: '2 providers · 94% cache',
    })
  })
  it('all-active reads exactly as it did before there were live states', () => {
    expect(reputationLayer(true, 2, 'Standard', 94.4, t, ['active', 'active'])).toEqual({
      kind: 'blocking', label: 'Standard', sub: '2 providers · 94% cache',
    })
  })
  it('a setup gap still outranks live state — not-configured beats everything', () => {
    expect(reputationLayer(true, 0, 'Standard', 94, t, ['paused']).kind).toBe('not-configured')
  })

  it('singular provider count pluralizes correctly', () => {
    const s = reputationLayer(true, 1, 'Strict', 50, t)
    expect(s.kind).toBe('blocking')
    if (s.kind === 'blocking') expect(s.sub).toBe('1 provider · 50% cache')
  })
  it('null cache percentage omits the cache fragment', () => {
    const s = reputationLayer(true, 3, 'Relaxed', null, t)
    expect(s.kind).toBe('blocking')
    if (s.kind === 'blocking') expect(s.sub).toBe('3 providers')
  })
})

describe('geoLayer', () => {
  it('not-configured beats off: no mmdb + master off is still not-configured', () => {
    const s = geoLayer(false, false, [], [], 0, t)
    expect(s).toEqual({ kind: 'not-configured', sub: 'no GeoIP database' })
  })
  it('not-configured when mmdb missing even with lists populated and master on', () => {
    const s = geoLayer(true, false, ['CN', 'RU'], [], 5, t)
    expect(s.kind).toBe('not-configured')
  })
  it('off when mmdb set but master is off', () => {
    const s = geoLayer(false, true, ['CN'], [], 0, t)
    expect(s).toEqual({ kind: 'off' })
  })
  it('off when mmdb set + master on but both lists are empty (nothing to enforce)', () => {
    const s = geoLayer(true, true, [], [], 0, t)
    expect(s).toEqual({ kind: 'off' })
  })
  it('blocking with a blocked-country list: label counts the blocked list', () => {
    const s = geoLayer(true, true, ['CN', 'RU', 'KP'], [], 22, t)
    expect(s).toEqual({ kind: 'blocking', label: '3 countries', sub: '22 today' })
  })
  it('blocking with only an allowed-country list: label counts the allowed list', () => {
    const s = geoLayer(true, true, [], ['US', 'CA'], 0, t)
    expect(s.kind).toBe('blocking')
    if (s.kind === 'blocking') expect(s.label).toBe('2 countries')
  })
  it('singular country count pluralizes correctly', () => {
    const s = geoLayer(true, true, ['CN'], [], 1, t)
    expect(s.kind).toBe('blocking')
    if (s.kind === 'blocking') expect(s.label).toBe('1 country')
  })
})

describe('binaryLayer (Tor/VPN)', () => {
  it('off when master is off, even if the layer itself is enabled', () => {
    expect(binaryLayer(false, true, 40, 78, t)).toEqual({ kind: 'off' })
  })
  it('off when master on but the layer itself is disabled', () => {
    expect(binaryLayer(true, false, null, 0, t)).toEqual({ kind: 'off' })
  })
  it('blocking with an empty label (no qualifier) and a today count', () => {
    expect(binaryLayer(true, true, 40, 78, t)).toEqual({ kind: 'blocking', label: '', sub: '78 today' })
  })
  it('unavailable — not "not-configured" — when on but the list loaded zero entries (dead/broken list URL)', () => {
    // These lists have no setup step, so "Not configured" would send the
    // admin looking for a setting that does not exist. The layer is on and
    // simply matching nothing.
    expect(binaryLayer(true, true, 0, 78, t)).toEqual({ kind: 'unavailable', sub: 'list unavailable, retrying' })
  })
  it('unavailable when on but listLen is unknown — treat missing data as unconfirmed, not a false "Blocking"', () => {
    expect(binaryLayer(true, true, null, 78, t)).toEqual({ kind: 'unavailable', sub: 'list unavailable, retrying' })
    expect(binaryLayer(true, true, undefined, 78, t)).toEqual({ kind: 'unavailable', sub: 'list unavailable, retrying' })
  })
})

describe('providerCount', () => {
  it('zero when nothing configured', () => {
    expect(providerCount({ abuseipdbKey: '', crowdsecUrl: '', crowdsecKey: '', getipintelEmail: '' })).toBe(0)
  })
  it('counts abuseipdb alone', () => {
    expect(providerCount({ abuseipdbKey: 'x', crowdsecUrl: '', crowdsecKey: '', getipintelEmail: '' })).toBe(1)
  })
  it('crowdsec needs BOTH url and key — url alone does not count (matches has_any_provider in ip_reputation.rs)', () => {
    expect(providerCount({ abuseipdbKey: '', crowdsecUrl: 'https://crowdsec.example.com', crowdsecKey: '', getipintelEmail: '' })).toBe(0)
  })
  it('crowdsec key alone (no url) does not count either', () => {
    expect(providerCount({ abuseipdbKey: '', crowdsecUrl: '', crowdsecKey: 'x', getipintelEmail: '' })).toBe(0)
  })
  it('crowdsec counts once both url and key are present', () => {
    expect(providerCount({ abuseipdbKey: '', crowdsecUrl: 'https://crowdsec.example.com', crowdsecKey: 'x', getipintelEmail: '' })).toBe(1)
  })
  it('all three configured -> 3', () => {
    expect(providerCount({ abuseipdbKey: 'a', crowdsecUrl: 'u', crowdsecKey: 'k', getipintelEmail: 'e' })).toBe(3)
  })
})

describe('LEVEL_PRESETS / levelForThreshold', () => {
  it('maps every preset threshold to its key', () => {
    expect(levelForThreshold(95)).toBe('relaxed')
    expect(levelForThreshold(80)).toBe('standard')
    expect(levelForThreshold(65)).toBe('strict')
  })
  it('falls back to custom for a non-preset threshold', () => {
    expect(levelForThreshold(85)).toBe('custom')
    expect(levelForThreshold(0)).toBe('custom')
  })
  it('LEVEL_PRESETS carries exactly the three ratified thresholds', () => {
    expect(LEVEL_PRESETS).toEqual([
      { key: 'relaxed', threshold: 95 },
      { key: 'standard', threshold: 80 },
      { key: 'strict', threshold: 65 },
    ])
  })
})

describe('sumHourly', () => {
  it('all zero for an empty bucket list', () => {
    expect(sumHourly([])).toEqual({ reputation: 0, tor: 0, vpn: 0, geo: 0, total: 0 })
  })
  it('sums each reason across buckets and totals them', () => {
    const buckets: HourlyBucket[] = [
      { hour_start: 100, reputation: 2, tor: 5, vpn: 0, geo: 1 },
      { hour_start: 200, reputation: 1, tor: 3, vpn: 2, geo: 0 },
    ]
    expect(sumHourly(buckets)).toEqual({ reputation: 3, tor: 8, vpn: 2, geo: 1, total: 14 })
  })
})

describe('graphBars', () => {
  const HOUR = 3600

  it('always produces exactly 24 bars, oldest first, ending at the current hour', () => {
    const nowSec = 1_700_100_000
    const bars = graphBars([], nowSec)
    expect(bars).toHaveLength(24)
    const currentHourStart = Math.floor(nowSec / HOUR) * HOUR
    expect(bars[23]!.hourStart).toBe(currentHourStart)
    expect(bars[0]!.hourStart).toBe(currentHourStart - 23 * HOUR)
  })

  it('a missing hour renders zero-height (total 0), not a gap or a carried-over value', () => {
    const nowSec = 1_700_100_000
    const currentHourStart = Math.floor(nowSec / HOUR) * HOUR
    // Only the current hour has data; the other 23 must all be zero.
    const bars = graphBars([{ hour_start: currentHourStart, reputation: 4, tor: 6, vpn: 0, geo: 2 }], nowSec)
    const missing = bars.slice(0, 23)
    expect(missing.every(b => b.total === 0)).toBe(true)
    expect(bars[23]).toEqual({ hourStart: currentHourStart, reputation: 4, tor: 6, vpn: 0, geo: 2, total: 12 })
  })

  it('status reporting fewer than 24 buckets (e.g. a freshly-started server) still yields 24 bars', () => {
    const nowSec = 1_700_100_000
    const currentHourStart = Math.floor(nowSec / HOUR) * HOUR
    const bars = graphBars([{ hour_start: currentHourStart, reputation: 1, tor: 0, vpn: 0, geo: 0 }], nowSec)
    expect(bars).toHaveLength(24)
    expect(bars.filter(b => b.total > 0)).toHaveLength(1)
  })

  it('ignores a bucket whose hour_start falls outside the 24h window', () => {
    const nowSec = 1_700_100_000
    const currentHourStart = Math.floor(nowSec / HOUR) * HOUR
    const ancientHour = currentHourStart - 100 * HOUR
    const bars = graphBars([{ hour_start: ancientHour, reputation: 9, tor: 0, vpn: 0, geo: 0 }], nowSec)
    expect(bars.every(b => b.total === 0)).toBe(true)
  })
})

describe('relativeTimeLabel', () => {
  it('under a minute -> seconds', () => {
    expect(relativeTimeLabel(1000, 3000, t)).toBe('2s ago')
  })
  it('under an hour -> minutes', () => {
    expect(relativeTimeLabel(0, 90_000, t)).toBe('1m ago')
  })
  it('under a day -> hours', () => {
    expect(relativeTimeLabel(0, 3_661_000, t)).toBe('1h ago')
  })
  it('a day or more -> days', () => {
    expect(relativeTimeLabel(0, 90_000_000, t)).toBe('1d ago')
  })
  it('clamps a future timestamp to "0s ago" instead of a negative number', () => {
    expect(relativeTimeLabel(5000, 1000, t)).toBe('0s ago')
  })
})

describe('blockReasonLabel', () => {
  const base: BlockEvent = { ip: '203.0.113.1', reason: 'tor', provider: 'internal', timestamp: 0, hits: 1 }

  it('tor -> "tor exit"', () => {
    expect(blockReasonLabel({ ...base, reason: 'tor' }, t)).toBe('tor exit')
  })
  it('vpn -> "VPN exit"', () => {
    expect(blockReasonLabel({ ...base, reason: 'vpn' }, t)).toBe('VPN exit')
  })
  it('geo with a country -> "blocked · {country}"', () => {
    expect(blockReasonLabel({ ...base, reason: 'geo', country: 'DE' }, t)).toBe('blocked · DE')
  })
  it('geo without a country falls back to the generic phrase', () => {
    expect(blockReasonLabel({ ...base, reason: 'geo', country: null }, t)).toBe('blocked country')
  })
  it('reputation with a score -> "score {n}"', () => {
    expect(blockReasonLabel({ ...base, reason: 'reputation', score: 92 }, t)).toBe('score 92')
  })
  it('reputation without a score falls back to the generic phrase', () => {
    expect(blockReasonLabel({ ...base, reason: 'reputation', score: null }, t)).toBe('reputation')
  })
})

describe('parseCsv', () => {
  it('splits, trims, and drops empties', () => {
    expect(parseCsv('CN, RU, KP')).toEqual(['CN', 'RU', 'KP'])
  })
  it('empty string -> empty array', () => {
    expect(parseCsv('')).toEqual([])
  })
  it('whitespace-only -> empty array', () => {
    expect(parseCsv('   ')).toEqual([])
  })
  it('tolerates a trailing comma', () => {
    expect(parseCsv('CN,')).toEqual(['CN'])
  })
})
