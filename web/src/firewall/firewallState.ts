/**
 * Pure, testable state logic for the Firewall Dashboard tab.
 *
 * No API calls, no vue-i18n import, no side effects — DashboardTab.vue reads
 * status/settings, then calls these functions to decide what the cockpit and
 * layer grid should say. Anything that produces user-facing text takes a
 * `TranslateFn` parameter (mirroring web/src/logs/adapters.ts) so the wording
 * stays localizable while the decision logic itself stays unit-testable with
 * a plain function, no vue-i18n plugin required.
 *
 * `heroState` / `providerCount` / `levelForThreshold` return bare data (a
 * union tag or a number) — the caller maps those to copy. `reputationLayer`
 * / `geoLayer` / `binaryLayer` produce ready-to-render `label`/`sub` text
 * because their wording depends on interpolated counts (provider counts,
 * cache %, country counts) that only make sense assembled here, next to the
 * three-state precedence logic that decides which count applies.
 */
import type { TranslateFn } from '@/logs/adapters'
import type { BlockEvent, HourlyBucket, ProviderState } from '@/api/types'

// ── Hero state ───────────────────────────────────────────────────────────

export type HeroState = 'protected' | 'off' | 'not-protecting' | 'degraded'

/**
 * `masterOn` is the user's stored intent (the "Automated blocking" switch,
 * `security.ip_reputation_enabled`). `statusEnabled` is reality
 * (`FirewallStatus.enabled` — whether the engine actually has a live
 * checker). The two can disagree: the switch can be on while nothing is
 * configured, in which case the engine never builds a checker and
 * `statusEnabled` stays false. The hero must never claim PROTECTED while
 * nothing enforces, so that combination reads NOT PROTECTING instead.
 *
 * A live checker is not by itself proof that everything switched on is
 * enforcing, which is why `layers` is read too. A layer can be on and
 * still match nothing — a Tor or VPN blocklist whose fetch has not landed
 * (`kind: 'unavailable'`, see `binaryLayer`). `statusEnabled` stays true
 * throughout that, because the checker exists and the toggle is on, so
 * without looking at the layers the hero would flatly claim PROTECTED
 * while a layer the admin turned on enforced nothing — the same
 * intent-vs-actuality gap this function exists to close, one level down.
 *
 * Hence four states rather than three:
 *
 * - Some layer can't enforce but others still do → DEGRADED. Calling that
 *   NOT PROTECTING would be its own lie: the reputation and geo layers are
 *   judging every visitor exactly as promised.
 * - Every layer that could enforce is unavailable → NOT PROTECTING. The
 *   checker is live and the toggle is on, yet in practice nothing matches.
 *
 * `layers` defaults to empty so a caller that has no layer states to hand
 * gets the original three-state behaviour unchanged.
 */
export function heroState(
  masterOn: boolean,
  statusEnabled: boolean,
  layers: LayerState[] = [],
): HeroState {
  if (!masterOn) return 'off'
  if (!statusEnabled) return 'not-protecting'
  if (!layers.some(l => l.kind === 'unavailable')) return 'protected'
  return layers.some(l => l.kind === 'blocking') ? 'degraded' : 'not-protecting'
}

/** How many layers are switched on but currently enforcing nothing. */
export function unavailableLayerCount(layers: LayerState[]): number {
  return layers.filter(l => l.kind === 'unavailable').length
}

// ── Layer state ──────────────────────────────────────────────────────────

export type LayerState =
  | { kind: 'blocking'; label: string; sub?: string }
  | { kind: 'off'; sub?: string }
  | { kind: 'not-configured'; sub: string }
  // The layer is on and needs no setup, but its list is empty, so it is
  // matching nothing. Distinct from `not-configured` on purpose: there is
  // nothing for the admin to configure here, and saying otherwise would
  // send them looking for a setting that does not exist.
  | { kind: 'unavailable'; sub: string }

/**
 * Reputation layer. Precedence is not-configured > off > blocking: a missing
 * provider is a setup gap that outranks the master switch's own on/off
 * state, because turning the master switch off doesn't change the fact that
 * this specific layer has nothing to enforce with anyway.
 *
 * `providers` counts what is CONFIGURED (from settings). `providerStates`
 * is what those providers are actually doing right now
 * (`FirewallStatus.providers`), and the two can disagree: a provider can be
 * fully set up and still contributing nothing, because its circuit breaker
 * paused it or this instance is at the provider's published call
 * allowance. With every configured provider in that position the layer
 * enforces nothing, so it reports `unavailable` — the same reading
 * `binaryLayer` gives a switched-on blocklist that loaded no entries, and
 * from there `heroState` picks it up.
 *
 * `providerStates` defaults to empty, which reads as "no live information"
 * rather than "nothing is answering" — status that hasn't loaded yet must
 * not raise a false alarm.
 */
export function reputationLayer(
  masterOn: boolean,
  providers: number,
  levelLabel: string,
  cachePct: number | null,
  t: TranslateFn,
  providerStates: ProviderState[] = [],
): LayerState {
  if (providers === 0) {
    return { kind: 'not-configured', sub: t('pages.firewallPage.subNoProviders') }
  }
  if (!masterOn) {
    return { kind: 'off' }
  }

  const idle = providerStates.filter(s => s !== 'active').length
  if (providerStates.length > 0 && idle === providerStates.length) {
    // Every configured provider is paused or over its allowance, so no
    // visitor is being scored — "Blocking" would be a lie.
    return { kind: 'unavailable', sub: t('pages.firewallPage.subNoProviderAnswering') }
  }
  if (idle > 0) {
    return {
      kind: 'blocking',
      label: levelLabel,
      sub: t('pages.firewallPage.subProvidersSomeIdle', { n: providers, idle }),
    }
  }

  const sub = cachePct == null
    ? t('pages.firewallPage.subProviders', { n: providers })
    : t('pages.firewallPage.subProvidersCache', { n: providers, cache: Math.round(cachePct) })
  return { kind: 'blocking', label: levelLabel, sub }
}

/**
 * Geo layer. Same not-configured > off > blocking precedence: no MMDB file
 * is a setup gap, independent of the master switch. With an MMDB file but
 * both country lists empty, the layer has nothing to enforce — that's "off"
 * by configuration, not a missing prerequisite.
 */
export function geoLayer(
  masterOn: boolean,
  mmdbSet: boolean,
  blocked: string[],
  allowed: string[],
  todayCount: number,
  t: TranslateFn,
): LayerState {
  if (!mmdbSet) {
    return { kind: 'not-configured', sub: t('pages.firewallPage.subNoGeoDatabase') }
  }
  if (!masterOn || (blocked.length === 0 && allowed.length === 0)) {
    return { kind: 'off' }
  }
  // Both lists populated is a real, if unusual, config (the sheet exposes
  // them as two independent chip editors). Blocked counts first — it's the
  // more common of the two and the one the mockup's own label counts.
  const n = blocked.length > 0 ? blocked.length : allowed.length
  return {
    kind: 'blocking',
    label: t('pages.firewallPage.countriesLabel', { n }),
    sub: t('pages.firewallPage.subToday', { n: todayCount }),
  }
}

/**
 * Tor/VPN layers. Unlike reputation/geo, there's no user-facing setup step
 * gating them — the exit-node/VPN-range lists are fetched automatically the
 * moment the layer turns on. `label` is the empty-string sentinel for "no
 * qualifier word": the caller renders bare "Blocking" instead of
 * "Blocking · <label>" when label is ''.
 *
 * `listLen` is `FirewallStatus.tor_list_len`/`vpn_list_len`: `null`/
 * `undefined` while the layer is off, and a count once it's on. A count of
 * exactly 0 means the layer is on but nothing has loaded — first fetch
 * still pending, or every fetch since has come back empty/failed and been
 * rejected by `apply_fetch_result` (engine/crates/sakka-security/src/ip_reputation.rs)
 * — which used to render identically to a healthy list, since the toggle
 * was the only signal this function had. Report that as `unavailable`
 * rather than `blocking` (which would be a lie) or `not-configured`
 * (which would send the admin hunting for a setting that does not exist —
 * these lists have no setup step; a failed fetch retries on its own).
 */
export function binaryLayer(
  masterOn: boolean,
  layerOn: boolean,
  listLen: number | null | undefined,
  todayCount: number,
  t: TranslateFn,
): LayerState {
  if (!masterOn || !layerOn) return { kind: 'off' }
  if (listLen == null || listLen === 0) {
    return { kind: 'unavailable', sub: t('pages.firewallPage.subListUnavailable') }
  }
  return { kind: 'blocking', label: '', sub: t('pages.firewallPage.subToday', { n: todayCount }) }
}

// ── Provider count ───────────────────────────────────────────────────────

/**
 * Mirrors `IpReputationConfig::has_any_provider` in
 * engine/crates/sakka-security/src/ip_reputation.rs: AbuseIPDB and
 * GetIPIntel each need only their own key/email, but CrowdSec needs BOTH
 * its Local API URL and its bouncer key — a URL with no key (or a key with
 * no URL) can't reach a CrowdSec instance, so it doesn't count as
 * configured.
 */
export function providerCount(s: {
  abuseipdbKey: string
  crowdsecUrl: string
  crowdsecKey: string
  getipintelEmail: string
}): number {
  let n = 0
  if (s.abuseipdbKey) n++
  if (s.crowdsecUrl && s.crowdsecKey) n++
  if (s.getipintelEmail) n++
  return n
}

// ── Reputation level presets ─────────────────────────────────────────────

export const LEVEL_PRESETS = [
  { key: 'relaxed', threshold: 95 },
  { key: 'standard', threshold: 80 },
  { key: 'strict', threshold: 65 },
] as const

export function levelForThreshold(threshold: number): 'relaxed' | 'standard' | 'strict' | 'custom' {
  const preset = LEVEL_PRESETS.find(p => p.threshold === threshold)
  return preset ? preset.key : 'custom'
}

// ── 24h graph + ticker ───────────────────────────────────────────────────

export interface HourlySums {
  reputation: number
  tor: number
  vpn: number
  geo: number
  total: number
}

/** Sums every hourly bucket's reasons — feeds both the ticker under the big
 *  count and the Tor/Geo layer cells' "N today" subtext, so the two always
 *  agree (same 24h window, computed once). */
export function sumHourly(buckets: HourlyBucket[]): HourlySums {
  const sums = { reputation: 0, tor: 0, vpn: 0, geo: 0, total: 0 }
  for (const b of buckets) {
    sums.reputation += b.reputation
    sums.tor += b.tor
    sums.vpn += b.vpn
    sums.geo += b.geo
  }
  sums.total = sums.reputation + sums.tor + sums.vpn + sums.geo
  return sums
}

export interface GraphBar {
  hourStart: number
  reputation: number
  tor: number
  vpn: number
  geo: number
  total: number
}

const HOUR_SECONDS = 3600
const GRAPH_HOURS = 24

/**
 * Builds exactly 24 hourly bars ending at the current hour, oldest first.
 * `hourly_blocks` is a sparse ring (an hour with zero blocks is simply
 * absent, and the status may report fewer than 24 buckets on a
 * freshly-started server) — every slot with no matching bucket renders as
 * an explicit zero, not a gap, so the bar graph never silently shrinks or
 * misaligns against the "-24h / -12h / now" axis caption.
 */
export function graphBars(buckets: HourlyBucket[], nowSec: number): GraphBar[] {
  const currentHourStart = Math.floor(nowSec / HOUR_SECONDS) * HOUR_SECONDS
  const byHour = new Map(buckets.map(b => [b.hour_start, b]))
  const bars: GraphBar[] = []
  for (let i = GRAPH_HOURS - 1; i >= 0; i--) {
    const hourStart = currentHourStart - i * HOUR_SECONDS
    const b = byHour.get(hourStart)
    bars.push({
      hourStart,
      reputation: b?.reputation ?? 0,
      tor: b?.tor ?? 0,
      vpn: b?.vpn ?? 0,
      geo: b?.geo ?? 0,
      total: (b?.reputation ?? 0) + (b?.tor ?? 0) + (b?.vpn ?? 0) + (b?.geo ?? 0),
    })
  }
  return bars
}

// ── Relative time (cockpit live line) ───────────────────────────────────

/**
 * Second-granularity relative time for the cockpit's live line ("2s ago"),
 * finer than logs/LogFeed.vue's own `timeAgo` (which starts at "just now"
 * under a minute) — the live line polls every 10s and a block can be
 * seconds old, where minute-granularity would read as stale. `nowMs` is
 * threaded in rather than read from `Date.now()` so the ticking display and
 * its tests stay deterministic.
 */
export function relativeTimeLabel(atMs: number, nowMs: number, t: TranslateFn): string {
  const diffMs = Math.max(0, nowMs - atMs)
  const s = Math.floor(diffMs / 1000)
  if (s < 60) return t('pages.firewallPage.secondsAgo', { n: s })
  const m = Math.floor(s / 60)
  if (m < 60) return t('pages.firewallPage.minutesAgo', { n: m })
  const h = Math.floor(m / 60)
  if (h < 24) return t('pages.firewallPage.hoursAgo', { n: h })
  const d = Math.floor(h / 24)
  return t('pages.firewallPage.daysAgo', { n: d })
}

// ── Block reason phrasing (cockpit live line) ───────────────────────────

export function blockReasonLabel(event: BlockEvent, t: TranslateFn): string {
  switch (event.reason) {
    case 'tor':
      return t('pages.firewallPage.reasonTor')
    case 'vpn':
      return t('pages.firewallPage.reasonVpn')
    case 'geo':
      return event.country
        ? t('pages.firewallPage.reasonGeoCountry', { country: event.country })
        : t('pages.firewallPage.reasonGeo')
    case 'reputation':
      return event.score != null
        ? t('pages.firewallPage.reasonReputationScore', { score: event.score })
        : t('pages.firewallPage.reasonReputation')
    default:
      return event.reason
  }
}

// ── Country-list parsing ─────────────────────────────────────────────────

/** `geoip.blocked_countries` / `geoip.allowed_countries` are stored as CSV
 *  strings (matching the backend's `load_csv` read path) — split, trim, and
 *  drop empties so a trailing comma or stray whitespace doesn't produce a
 *  bogus empty country code. */
export function parseCsv(value: string): string[] {
  return value.split(',').map(s => s.trim()).filter(s => s.length > 0)
}
