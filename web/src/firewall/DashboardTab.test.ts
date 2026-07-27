import { config, mount, flushPromises } from '@vue/test-utils'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getFirewallStatus: vi.fn(),
  getSettings: vi.fn(),
  getInstanceSettings: vi.fn(),
  listAllowlist: vi.fn(),
  listBlocklist: vi.fn(),
  patchInstanceSettings: vi.fn(),
}))

import DashboardTab from './DashboardTab.vue'
import * as client from '@/api/client'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import type { FirewallStatus, SettingsResponse } from '@/api/types'
import type { ScopeSettings } from '@/api/client'

function makeStatus(overrides: Partial<FirewallStatus> = {}): FirewallStatus {
  return {
    enabled: true, reputation_enabled: true, tor_enabled: true, vpn_enabled: false, geoip_enabled: false,
    threshold: 80, counters: { reputation: 0, tor: 0, geo: 0, vpn: 0, allowed: 0, cache_hits: 0, cache_misses: 0 },
    cache_hit_rate: 94.4, recent_blocks: [], hourly_blocks: [], last_block: null,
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

async function mountTab() {
  const router = makeRouter()
  await router.isReady()
  const wrapper = mount(DashboardTab, { global: { plugins: [router] } })
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 700 })
  vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 504 })
})

afterEach(() => {
  vi.useRealTimers()
})

describe('DashboardTab — hero states', () => {
  it('PROTECTED: master on + status enabled', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: true }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'true' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({ 'security.abuseipdb_key': true }))

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-hero"]').text()).toBe('Protected')
    expect(wrapper.find('.ck-dot').classes()).not.toContain('off')
  })

  it('OFF: master switch is off, regardless of engine status', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-hero"]').text()).toBe('Off')
    expect(wrapper.find('.ck-dot').classes()).toContain('off')
  })

  it('NOT PROTECTING: master on but the engine has no live checker (nothing configured)', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'true' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-hero"]').text()).toBe('Not protecting')
    // The dot stays the "off" gray — only the state word carries the warning colour.
    expect(wrapper.find('.ck-dot').classes()).toContain('off')
    expect(wrapper.find('[data-testid="fw-hero-sub"]').text()).toContain('no list or provider is set up yet')
  })

  it('off/not-protecting sub-copy pluralizes the manual rule count from allow+block totals', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 700 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 504 })

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-hero-sub"]').text()).toContain('1204 rules remain enforced')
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

  it('reputation cell reads "Blocking · Standard" with provider count + cache when configured', async () => {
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
    expect(cell.text()).toContain('Blocking · Standard')
    expect(cell.text()).toContain('2 providers · 94% cache')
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
})

describe('DashboardTab — cockpit telemetry', () => {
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
    expect(tooltip.text()).toContain('TOR 1')
    expect(tooltip.text()).toContain('REP 3')
    expect(tooltip.text()).toContain('GEO 2')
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
    expect(sources).toContain('AbuseIPDB — Connected')
    expect(sources).toContain('CrowdSec — Connected')
    expect(sources).toContain('GetIPIntel — Not configured')
  })
})

describe('DashboardTab — master switch (instant apply)', () => {
  it('clicking the switch PATCHes the setting and flips state without a save button', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())
    vi.mocked(client.patchInstanceSettings).mockResolvedValue({ values: {}, secrets_set: {}, restart_required: [] })

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-hero"]').text()).toBe('Off')

    await wrapper.find('[data-testid="fw-hero-switch"]').trigger('click')
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.ip_reputation_enabled': true })
    // getFirewallStatus is re-polled immediately after a successful toggle.
    expect(client.getFirewallStatus).toHaveBeenCalledTimes(2)
  })

  it('a failed toggle surfaces an inline error without hiding the rest of the dashboard', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus({ enabled: false }))
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())
    vi.mocked(client.patchInstanceSettings).mockRejectedValue(new Error('network down'))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-hero-switch"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('network down')
    // The rest of the dashboard (hero, layers) must still be visible — only
    // the page-load error path replaces the whole view.
    expect(wrapper.find('[data-testid="fw-hero"]').exists()).toBe(true)
  })
})

describe('DashboardTab — no SaveFooter', () => {
  it('never renders SaveFooter — every control commits instantly', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance())

    const wrapper = await mountTab()
    expect(wrapper.findComponent(SaveFooter).exists()).toBe(false)
  })
})
