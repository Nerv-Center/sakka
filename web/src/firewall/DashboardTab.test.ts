import { config, mount, flushPromises } from '@vue/test-utils'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
// Vite's `?raw` suffix: the SFC's own source, for the layout rules that only
// exist in its scoped style block (Happy DOM does no layout).
import dashboardSource from './DashboardTab.vue?raw'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getFirewallStatus: vi.fn(),
  getSettings: vi.fn(),
  getInstanceSettings: vi.fn(),
  listAllowlist: vi.fn(),
  listBlocklist: vi.fn(),
  patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(),
  patchSpaceSettings: vi.fn(),
  lastRestartRequired: { value: [] },
}))

import DashboardTab from './DashboardTab.vue'
import * as client from '@/api/client'
import type { FirewallStatus, SettingsResponse } from '@/api/types'
import type { ScopeSettings, PatchSettingsResponse } from '@/api/client'

function makeStatus(overrides: Partial<FirewallStatus> = {}): FirewallStatus {
  return {
    enabled: true, reputation_enabled: true, tor_enabled: true, tor_list_len: 1200,
    vpn_enabled: false, vpn_list_len: null, geoip_enabled: false,
    threshold: 80, counters: { reputation: 0, tor: 0, geo: 0, vpn: 0, allowed: 0, cache_hits: 0, cache_misses: 0 },
    cache_hit_rate: 94.4, recent_blocks: [], hourly_blocks: [], last_block: null,
    // No live provider state by default, matching `makeInstance()`'s
    // nothing-configured default. Tests that care about a provider being
    // paused or over its allowance pass their own array.
    providers: [],
    ...overrides,
  }
}

function makeSettings(rs: Record<string, string> = {}): SettingsResponse {
  return { config: {} as never, themes: [], runtime_settings: { 'security.ip_reputation_enabled': 'true', ...rs } }
}

function makeInstance(secretsSet: Record<string, boolean> = {}): ScopeSettings {
  return { values: {}, secrets_set: secretsSet }
}

const Stub = defineComponent({ template: '<div>stub</div>' })

function makeRouter() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/', component: Stub },
      { path: '/admin/firewall/automated', component: Stub },
      { path: '/admin/firewall/rules', component: Stub },
      { path: '/admin/logs', component: Stub },
      { path: '/admin/settings/integrations', component: Stub },
    ],
  })
  router.push('/')
  return router
}

// DashboardTab sets up two REAL setIntervals per mount (10s status poll, 1s
// clock tick), cleared only in onUnmounted. Every mounted instance is
// tracked here and unmounted in afterEach — otherwise each test leaves its
// timers running for the rest of the file, free to fire mid-assertion in a
// LATER test (a real source of flakiness, not a hypothetical one).
let mountedWrappers: ReturnType<typeof mount>[] = []

async function mountTab() {
  const router = makeRouter()
  await router.isReady()
  const wrapper = mount(DashboardTab, { global: { plugins: [router] } })
  mountedWrappers.push(wrapper)
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 700 })
  vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 504 })
})

afterEach(() => {
  for (const wrapper of mountedWrappers) wrapper.unmount()
  mountedWrappers = []
})

describe('DashboardTab — status panel', () => {
  const title = (w: Awaited<ReturnType<typeof mountTab>>) => w.find('[data-testid="fw-hero"]')
  const badge = (w: Awaited<ReturnType<typeof mountTab>>) => w.find('[data-testid="fw-hero-badge"]')
  const sub = (w: Awaited<ReturnType<typeof mountTab>>) => w.find('[data-testid="fw-hero-sub"]').text()

  it('on and working: title only, no badge, green dot, "Checks every visitor."', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: true }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'true' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({ 'security.abuseipdb_key': true }))

    const wrapper = await mountTab()
    expect(title(wrapper).text()).toBe('Automated blocking')
    expect(title(wrapper).element.tagName).toBe('H3')
    expect(badge(wrapper).exists()).toBe(false)
    expect(sub(wrapper)).toBe('Checks every visitor.')
    expect(wrapper.find('.ck-dot').classes()).not.toContain('off')
  })

  it('off: gray "Off" badge and the manual rule count, regardless of engine status', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(title(wrapper).text()).toBe('Automated blocking')
    expect(badge(wrapper).text()).toBe('Off')
    expect(badge(wrapper).classes()).toContain('badge--gray')
    expect(sub(wrapper)).toBe('Paused. Your 1204 manual rules still apply.')
    expect(wrapper.find('.ck-dot').classes()).toContain('off')
  })

  it('off: the sentence uses the singular for one manual rule', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 1 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })

    const wrapper = await mountTab()
    expect(sub(wrapper)).toBe('Paused. Your 1 manual rule still applies.')
  })

  it('not set up: amber "Not set up" badge when the switch is on but nothing is configured', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'true' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(badge(wrapper).text()).toBe('Not set up')
    expect(badge(wrapper).classes()).toContain('badge--warning')
    expect(sub(wrapper)).toBe('No list or provider is set up. Your 1204 manual rules still apply.')
    expect(wrapper.find('.ck-dot').classes()).toContain('off')
  })

  it('degraded: amber "Partly working" badge and the empty-list count', async () => {
    // `enabled` is true and the toggle is on, so nothing in a two-input
    // status could see this: the Tor layer the admin switched on matches nothing.
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      enabled: true, tor_enabled: true, tor_list_len: 0, vpn_enabled: true, vpn_list_len: 340,
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'true' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({ 'security.abuseipdb_key': true }))

    const wrapper = await mountTab()
    expect(badge(wrapper).text()).toBe('Partly working')
    expect(badge(wrapper).classes()).toContain('badge--warning')
    expect(sub(wrapper)).toBe("1 layer's list is empty, retrying. The other layers check every visitor.")
    expect(wrapper.find('.ck-dot').classes()).toContain('off')
  })

  it('degraded counts both empty lists when Tor and VPN are each on with nothing loaded', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      enabled: true, tor_enabled: true, tor_list_len: 0, vpn_enabled: true, vpn_list_len: 0,
      cache_hit_rate: 94.4,
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'true' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({ 'security.abuseipdb_key': true }))

    const wrapper = await mountTab()
    // Reputation is configured and blocking, so the layers are genuinely partial.
    expect(badge(wrapper).text()).toBe('Partly working')
    expect(sub(wrapper)).toContain("2 layers' lists are empty, retrying")
  })

  it('when every enabled layer has an empty list, the sentence does not send the admin hunting for a setting', async () => {
    // Only Tor and VPN are on, both with nothing loaded, and no provider is
    // configured. The checker is live, but in practice nothing matches.
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      enabled: true, tor_enabled: true, tor_list_len: 0, vpn_enabled: true, vpn_list_len: 0,
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'true' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(sub(wrapper)).toContain('No list has loaded yet, retrying.')
    expect(badge(wrapper).text()).toBe('Not working')
    // These lists have no setup step; telling the admin to configure one
    // would send them looking for a setting that does not exist.
    expect(sub(wrapper)).not.toContain('set up')
  })
})

describe('DashboardTab — status panel surface', () => {
  it('uses the admin surface and no fixed-dark cockpit tokens', () => {
    const card = dashboardSource.match(/\.status-card\s*\{([^}]*)\}/)?.[1] ?? ''
    expect(card).toMatch(/background:\s*var\(--admin-surface\)/)
    expect(card).toMatch(/border:\s*1px solid var\(--admin-border\)/)
    expect(card).toMatch(/border-radius:\s*8px/)
    expect(dashboardSource).not.toMatch(/--fw-/)
    const name = dashboardSource.match(/\.ck-name\s*\{([^}]*)\}/)?.[1] ?? ''
    expect(name).not.toMatch(/uppercase|letter-spacing/)
    expect(name).toMatch(/font-size:\s*15px/)
    expect(name).toMatch(/font-weight:\s*600/)
  })

  it('draws the big total in sans with tabular figures; only the IP is monospace', () => {
    expect(dashboardSource).toMatch(/\.ck-nums\s*\{[^}]*font-variant-numeric:\s*tabular-nums/)
    const bigNum = dashboardSource.match(/\.big-num\s*\{([^}]*)\}/)?.[1] ?? ''
    expect(bigNum).not.toMatch(/monospace/)
    expect(dashboardSource.match(/font-family/g)).toHaveLength(1)
  })

  it('the switch uses the default accent colour', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())
    const wrapper = await mountTab()
    const sw = wrapper.find('[data-testid="fw-hero-switch"]')
    expect(sw.classes()).toContain('bg-admin-accent')
    expect(sw.classes()).not.toContain('bg-emerald-500')
    expect(sw.attributes('aria-label')).toBe('Automated blocking')
  })
})

describe('DashboardTab — layers grid', () => {
  it('reputation cell reads "Not configured" / "no providers" when no provider is set up', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance()) // nothing configured

    const wrapper = await mountTab()
    const cell = wrapper.find('[data-testid="fw-layer-reputation"]')
    expect(cell.text()).toContain('Not configured')
    expect(cell.text()).toContain('no providers')
  })

  it('reputation cell reads "Blocking: Standard" with provider count + cache when configured', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ cache_hit_rate: 94.4 }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({
      'security.ip_reputation_enabled': 'true',
      'security.ip_reputation_threshold': '80',
      'security.crowdsec_url': 'https://crowdsec.example.com',
    }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({
      'security.abuseipdb_key': true,
      'security.crowdsec_key': true,
    }))

    const wrapper = await mountTab()
    const cell = wrapper.find('[data-testid="fw-layer-reputation"]')
    expect(cell.text()).toContain('Blocking: Standard')
    expect(cell.text()).toContain('2 providers, 94% cache')
  })

  it('geo cell reads "Not configured" / "no GeoIP database" when no mmdb path is set', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'geoip.blocked_countries': 'CN,RU' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    const cell = wrapper.find('[data-testid="fw-layer-geo"]')
    expect(cell.text()).toContain('Not configured')
    expect(cell.text()).toContain('no GeoIP database')
  })

  it('tor/vpn cells read plain "Blocking" (no qualifier) or "Off"', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ tor_enabled: true, vpn_enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-layer-tor"]').text()).toContain('Blocking')
    expect(wrapper.find('[data-testid="fw-layer-vpn"]').text()).toContain('Off')
  })

  it('tor cell reads "Not blocking" / "list unavailable" when enabled but the list loaded zero entries, while a healthy vpn list still reads "Blocking" in the same render', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      tor_enabled: true, tor_list_len: 0, vpn_enabled: true, vpn_list_len: 340,
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    const torCell = wrapper.find('[data-testid="fw-layer-tor"]')
    expect(torCell.text()).toContain('Not blocking')
    expect(torCell.text()).not.toContain('Not configured') // nothing for the admin to configure here
    expect(torCell.text()).toContain('list unavailable')
    expect(wrapper.find('[data-testid="fw-layer-vpn"]').text()).toContain('Blocking')
  })

  it('reputation cell reads "Not blocking" when every configured provider is paused or over its allowance', async () => {
    // `reputation_enabled` is true and both keys are set, so nothing in the
    // configured-only view could see this — the cell read a confident
    // "Blocking: Standard" while no visitor was being scored at all.
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      providers: [{ name: 'abuseipdb', state: 'quota-spent' }, { name: 'crowdsec', state: 'paused' }],
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({
      'security.ip_reputation_enabled': 'true',
      'security.crowdsec_url': 'https://crowdsec.example.com',
    }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({
      'security.abuseipdb_key': true, 'security.crowdsec_key': true,
    }))

    const wrapper = await mountTab()
    const cell = wrapper.find('[data-testid="fw-layer-reputation"]')
    expect(cell.text()).toContain('Not blocking')
    expect(cell.text()).toContain('no provider answering')
    expect(cell.text()).not.toContain('Not configured') // both providers ARE configured
  })

  it('the data-sources line names which provider is holding back and why', async () => {
    // "Call allowance spent" and "Paused" ask different things of an admin
    // — a bigger plan versus a look at the logs — so neither may read as
    // the flat "Connected" this line used to show for anything set up.
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      providers: [
        { name: 'abuseipdb', state: 'quota-spent' },
        { name: 'crowdsec', state: 'paused' },
        { name: 'getipintel', state: 'active' },
      ],
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({
      'security.crowdsec_url': 'https://crowdsec.example.com',
    }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({
      'security.abuseipdb_key': true, 'security.crowdsec_key': true, 'security.getipintel_email': true,
    }))

    const wrapper = await mountTab()
    const sources = wrapper.find('[data-testid="fw-sources"]').text()
    expect(sources).toContain('Call allowance spent')
    expect(sources).toContain('Paused, retrying')
    expect(sources).toContain('Connected')
  })

  it('an unknown live state still reads Connected, as it did before there was one', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ providers: [] }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({ 'security.abuseipdb_key': true }))

    const wrapper = await mountTab()
    const sources = wrapper.find('[data-testid="fw-sources"]').text()
    expect(sources).toContain('Connected')
    expect(sources).not.toContain('Paused')
  })

  it('manual cell shows the allow+block total and links to the Rules tab; automated cells link to Automated', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 3 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 4 })

    const wrapper = await mountTab()
    const manual = wrapper.find('[data-testid="fw-layer-manual"]')
    expect(manual.text()).toContain('7 rules')
    expect(manual.attributes('href')).toBe('/admin/firewall/rules')
    expect(wrapper.find('[data-testid="fw-layer-reputation"]').attributes('href')).toBe('/admin/firewall/automated')
    expect(wrapper.find('[data-testid="fw-layer-geo"]').attributes('href')).toBe('/admin/firewall/automated')
  })

  it('wraps the five layer cells into rows on a narrow screen instead of squeezing five columns', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    const cells = ['manual', 'reputation', 'tor', 'vpn', 'geo'].map(id => wrapper.get(`[data-testid="fw-layer-${id}"]`))
    const container = cells[0]!.element.parentElement!
    expect(container.classList).toContain('flex-wrap')
    expect(container.classList).not.toContain('grid-cols-5')
    for (const cell of cells) {
      expect(cell.element.parentElement).toBe(container)
      // A cell keeps 7.5rem, enough for "Reputation" and "Not configured";
      // the last cell of a row grows to fill it.
      expect(cell.classes()).toContain('flex-[1_1_7.5rem]')
    }
  })
})

describe('DashboardTab — status panel telemetry', () => {
  it('shows "No blocks recorded yet" when last_block is absent', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ last_block: null }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-live-line"]').text()).toBe('No blocks recorded yet')
  })

  it('renders the last block\'s ip, reason, and relative time when present', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      last_block: { ip: '203.0.113.99', reason: 'tor', provider: 'internal', timestamp: Math.floor(Date.now() / 1000) - 2, hits: 1 },
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    const text = wrapper.find('[data-testid="fw-live-line"]').text()
    expect(text).toContain('203.0.113.99')
    expect(wrapper.find('.live-ip').text()).toBe('203.0.113.99')
    expect(text).toContain('tor exit')
    expect(text).toMatch(/\ds ago/)
  })

  it('renders exactly 24 graph bars, even with a sparse hourly_blocks array', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      hourly_blocks: [{ hour_start: Math.floor(Date.now() / 1000 / 3600) * 3600, reputation: 3, tor: 1, vpn: 0, geo: 0 }],
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    const bars = wrapper.findAll('[data-testid="fw-graph-bar"]')
    expect(bars).toHaveLength(24)
    // The 23 hours with no data render at exactly 0% height (self-review:
    // missing hours must render zero-height, not a fudged minimum).
    const zeroHeightBars = bars.filter(b => (b.attributes('style') ?? '').includes('height: 0%'))
    expect(zeroHeightBars.length).toBe(23)
  })

  it('draws an hour with no blocks as a neutral baseline, keeping red for hours that blocked someone', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      hourly_blocks: [{ hour_start: Math.floor(Date.now() / 1000 / 3600) * 3600, reputation: 0, tor: 2, vpn: 0, geo: 0 }],
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    const bars = wrapper.findAll('[data-testid="fw-graph-bar"]')
    expect(bars.filter(b => b.classes('bar--empty'))).toHaveLength(23)
    expect(bars.at(-1)!.classes()).not.toContain('bar--empty')
    const emptyRule = dashboardSource.match(/\.graph i\.bar--empty\s*\{([^}]*)\}/)?.[1] ?? ''
    expect(emptyRule).toMatch(/border-top:\s*2px solid var\(--admin-border\)/)
    const barRule = dashboardSource.match(/\.graph i\s*\{([^}]*)\}/)?.[1] ?? ''
    expect(barRule).toMatch(/background:\s*var\(--admin-danger\)/)
  })

  it('moves the 24h totals under the graph when the panel is too narrow for both', () => {
    // A grid with an auto-width totals column left the graph about 50 px
    // on a phone, so the axis caption ran together as "-24h-12hnow".
    expect(dashboardSource).toMatch(/\.ck-body\s*\{[^}]*display:\s*flex[^}]*flex-wrap:\s*wrap/)
    expect(dashboardSource).toMatch(/\.ck-graph-col\s*\{[^}]*flex:\s*1 1 \d+(\.\d+)?rem/)
    expect(dashboardSource).toMatch(/\.ck-nums\s*\{[^}]*margin-left:\s*auto/)
    expect(dashboardSource).not.toMatch(/\.num-split\s*\{[^}]*white-space:\s*nowrap/)
  })

  it('gives each hour an equal share of the axis width instead of a fixed bar width', () => {
    // Fixed 8 px bars covered under a third of a wide axis and ran past the
    // panel on a phone.
    expect(dashboardSource).toMatch(/\.bar-wrap\s*\{[^}]*flex:\s*1 1 0/)
    expect(dashboardSource).toMatch(/\.graph i\s*\{[^}]*width:\s*100%/)
    expect(dashboardSource).not.toMatch(/\.graph i\s*\{[^}]*width:\s*\d+px/)
  })

  it('each bar carries a hover tooltip with the per-reason split, beyond the bare title fallback', async () => {
    const hourStart = Math.floor(Date.now() / 1000 / 3600) * 3600
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({
      hourly_blocks: [{ hour_start: hourStart, reputation: 3, tor: 1, vpn: 0, geo: 2 }],
    }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    const lastBar = wrapper.findAll('.bar-wrap').at(-1)
    expect(lastBar).toBeDefined()
    const tooltip = lastBar!.find('.bar-tooltip')
    expect(tooltip.exists()).toBe(true)
    expect(tooltip.text()).toContain('6 blocked')
    expect(tooltip.text()).toContain('Tor 1')
    expect(tooltip.text()).toContain('Reputation 3')
    expect(tooltip.text()).toContain('Country 2')
    expect(tooltip.text()).toContain('VPN 0')
  })

  it('data-sources line reports Connected/Not configured per provider', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.crowdsec_url': 'https://crowdsec.example.com' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({
      'security.abuseipdb_key': true,
      'security.crowdsec_key': true,
      // getipintel left unset
    }))

    const wrapper = await mountTab()
    const sources = wrapper.find('[data-testid="fw-sources"]').text()
    expect(sources).toContain('AbuseIPDB Connected')
    expect(sources).toContain('CrowdSec Connected')
    expect(sources).toContain('GetIPIntel Not configured')
    const link = wrapper.get('[data-testid="fw-sources"] a')
    expect(link.text()).toBe('Integrations')
    expect(link.attributes('href')).toBe('/admin/settings/integrations')
  })
})

describe('DashboardTab — master switch (instant apply)', () => {
  it('clicking the switch flips it optimistically, before the PATCH resolves, and stays flipped on success', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    // A manually-controlled (deferred) promise, not mockResolvedValue's
    // already-settled one: an already-settled promise's `await` continuation
    // can race ahead of this test's own post-trigger() microtask, which
    // would make "checked right after the click" pass even for a
    // wait-then-commit implementation — not a real proof of optimism. A
    // promise that's still genuinely pending when the assertion runs is.
    let resolvePatch!: (value: PatchSettingsResponse) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(
      new Promise<PatchSettingsResponse>((resolve) => { resolvePatch = resolve }),
    )

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-hero-badge"]').text()).toBe('Off')
    expect(wrapper.find('[data-testid="fw-hero-switch"]').attributes('aria-checked')).toBe('false')

    await wrapper.find('[data-testid="fw-hero-switch"]').trigger('click')

    // Optimistic: the switch has already moved while the PATCH is still
    // genuinely pending — this is what "instant apply" means.
    expect(wrapper.find('[data-testid="fw-hero-switch"]').attributes('aria-checked')).toBe('true')

    resolvePatch({ values: {}, secrets_set: {}, restart_required: [] })
    await flushPromises()

    // Stays flipped once the PATCH resolves — no flicker-back on success.
    expect(wrapper.find('[data-testid="fw-hero-switch"]').attributes('aria-checked')).toBe('true')
    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.ip_reputation_enabled': true })
    // getFirewallStatus is re-polled immediately after a successful toggle.
    expect(client.getFirewallStatus).toHaveBeenCalledTimes(2)
  })

  it('a failed toggle reverts the optimistic switch position and surfaces an inline error, without hiding the rest of the dashboard', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    // Same deferred-promise reasoning as the success test above — a
    // pre-rejected mock can settle before this test's post-trigger()
    // assertion runs, which would make the revert look like it never
    // flipped at all rather than proving the optimistic-then-revert order.
    let rejectPatch!: (reason: Error) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(
      new Promise<PatchSettingsResponse>((_resolve, reject) => { rejectPatch = reject }),
    )

    const wrapper = await mountTab()
    const toggleSwitch = wrapper.find('[data-testid="fw-hero-switch"]')
    expect(toggleSwitch.attributes('aria-checked')).toBe('false')

    await toggleSwitch.trigger('click')

    // Optimistic: flips immediately, same as the success path, while the
    // PATCH is still pending.
    expect(wrapper.find('[data-testid="fw-hero-switch"]').attributes('aria-checked')).toBe('true')

    rejectPatch(new Error('network down'))
    await flushPromises()

    // Reverted once the PATCH rejects.
    expect(wrapper.find('[data-testid="fw-hero-switch"]').attributes('aria-checked')).toBe('false')
    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('network down')
    // The rest of the dashboard (hero, layers) must still be visible — only
    // the page-load error path replaces the whole view.
    expect(wrapper.find('[data-testid="fw-hero"]').exists()).toBe(true)
  })

  it('keeps a successful toggle and releases its busy guard when the live status refresh later fails', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValueOnce(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())
    vi.mocked(client.patchInstanceSettings).mockResolvedValue({ values: {}, secrets_set: {}, restart_required: [] })

    let rejectRefresh!: (reason: Error) => void
    vi.mocked(client.getFirewallStatus).mockReturnValueOnce(
      new Promise<FirewallStatus>((_resolve, reject) => { rejectRefresh = reject }),
    )

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-hero-switch"]').trigger('click')
    await flushPromises()

    const toggle = wrapper.find('[data-testid="fw-hero-switch"]')
    expect(toggle.attributes('aria-checked')).toBe('true')
    expect(toggle.attributes('disabled')).toBeUndefined()

    rejectRefresh(new Error('status temporarily unavailable'))
    await flushPromises()

    expect(wrapper.find('[data-testid="fw-hero-switch"]').attributes('aria-checked')).toBe('true')
    expect(wrapper.find('[data-testid="fw-action-error"]').exists()).toBe(false)
  })
})

describe('DashboardTab — no SaveFooter', () => {
  it('never renders SaveFooter — every control commits instantly', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(wrapper.findAll('button').some(button => /^(Save|Discard)$/.test(button.text()))).toBe(false)
  })
})
