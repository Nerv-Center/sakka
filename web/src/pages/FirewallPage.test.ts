import { config, mount, flushPromises } from '@vue/test-utils'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createRouter, createMemoryHistory } from 'vue-router'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
// Vite's `?raw` suffix: the SFC's own source, for the layout rules that only
// exist in its scoped style block (Happy DOM does no layout).
import firewallPageSource from './FirewallPage.vue?raw'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// FirewallPage renders DashboardTab for the default tab, which fetches on
// mount — mocked here (not stubbed) so the real DashboardTab renders and
// this suite can assert the shell correctly shows/hides it per route,
// exactly like LogsPage.test.ts mocks the client rather than stubbing
// LogFeed.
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
  addAllowlist: vi.fn(),
  addBlocklist: vi.fn(),
  removeAllowlist: vi.fn(),
  removeBlocklist: vi.fn(),
  moveBlockToAllow: vi.fn(),
}))

// RulesTab (the real component on the /rules route below) observes its
// scroll-bottom sentinel via IntersectionObserver, which jsdom doesn't
// implement — stub it so mounting that route doesn't throw. No assertions
// here need it to actually fire.
class IntersectionObserverStub {
  observe = vi.fn()
  unobserve = vi.fn()
  disconnect = vi.fn()
  constructor(_cb: IntersectionObserverCallback, _options?: IntersectionObserverInit) {}
}
vi.stubGlobal('IntersectionObserver', IntersectionObserverStub)

import FirewallPage from './FirewallPage.vue'
import * as client from '@/api/client'
import type { FirewallStatus } from '@/api/types'

function makeStatus(overrides: Partial<FirewallStatus> = {}): FirewallStatus {
  return {
    enabled: true, reputation_enabled: true, tor_enabled: true, vpn_enabled: false, geoip_enabled: false,
    threshold: 80, counters: { reputation: 0, tor: 0, geo: 0, vpn: 0, allowed: 0, cache_hits: 0, cache_misses: 0 },
    cache_hit_rate: 94, recent_blocks: [], hourly_blocks: [], last_block: null,
    // Kept in step with DashboardTab.test.ts's fixture: an enabled layer
    // reports a loaded list, so a test added here doesn't start out looking
    // like the empty-list failure state.
    tor_list_len: 1200, vpn_list_len: null,
    providers: [],
    ...overrides,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.spyOn(console, 'warn')
  vi.mocked(client.getFirewallStatus).mockResolvedValue(makeStatus())
  vi.mocked(client.getSettings).mockResolvedValue({
    config: {} as never, themes: [],
    runtime_settings: { 'security.ip_reputation_enabled': 'true' },
  })
  vi.mocked(client.getInstanceSettings).mockResolvedValue({ values: {}, secrets_set: { 'security.abuseipdb_key': true } })
  vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 12 })
  vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 8 })
})

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/admin/firewall', component: FirewallPage, meta: { fwTab: 'dashboard' } },
      { path: '/admin/firewall/rules', component: FirewallPage, meta: { fwTab: 'rules' } },
      { path: '/admin/firewall/automated', component: FirewallPage, meta: { fwTab: 'automated' } },
      { path: '/admin/logs', component: { template: '<div />' } },
      { path: '/admin/settings/integrations', component: { template: '<div />' } },
    ],
  })
}

// The dashboard route mounts the real DashboardTab, which sets up two REAL
// setIntervals (10s poll, 1s clock) cleared only on unmount — every mount
// here is tracked and unmounted in afterEach so a later test's assertions
// can't race a stray timer left ticking from an earlier one.
let mountedWrappers: ReturnType<typeof mount>[] = []

async function mountPage(startPath: string) {
  const router = makeRouter()
  router.push(startPath)
  await router.isReady()
  const wrapper = mount(FirewallPage, { global: { plugins: [router] } })
  mountedWrappers.push(wrapper)
  await flushPromises()
  return { wrapper, router }
}

afterEach(() => {
  for (const wrapper of mountedWrappers) wrapper.unmount()
  mountedWrappers = []
  try { expect(console.warn).not.toHaveBeenCalled() }
  finally { vi.restoreAllMocks() }
})

describe('FirewallPage — shell', () => {
  it('renders a tab bar with all three tabs, dashboard active by default', async () => {
    const { wrapper } = await mountPage('/admin/firewall')

    expect(wrapper.find('[data-testid="fw-tab-dashboard"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-tab-rules"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-tab-automated"]').exists()).toBe(true)

    expect(wrapper.find('[data-testid="fw-tab-dashboard"]').classes()).toContain('fw-tab--active')
    expect(wrapper.find('[data-testid="fw-tab-rules"]').classes()).not.toContain('fw-tab--active')
    expect(wrapper.find('[data-testid="fw-tab-dashboard"]').attributes('aria-selected')).toBe('true')
  })

  it('renders the real DashboardTab content on the dashboard route', async () => {
    const { wrapper } = await mountPage('/admin/firewall')
    expect(wrapper.find('[data-testid="fw-hero"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-rules-stub"]').exists()).toBe(false)
  })

  it('renders the real RulesTab and marks that tab active on /admin/firewall/rules', async () => {
    const { wrapper } = await mountPage('/admin/firewall/rules')
    expect(wrapper.find('[data-testid="fw-rule-add"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-hero"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="fw-tab-rules"]').classes()).toContain('fw-tab--active')
  })

  it('renders the real AutomatedTab and marks that tab active on /admin/firewall/automated', async () => {
    const { wrapper } = await mountPage('/admin/firewall/automated')
    expect(wrapper.find('[data-testid="fw-master-switch"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-hero"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="fw-tab-automated"]').classes()).toContain('fw-tab--active')
  })

  it('clicking a tab navigates to that tab\'s route', async () => {
    const { wrapper, router } = await mountPage('/admin/firewall')
    await wrapper.find('[data-testid="fw-tab-automated"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/admin/firewall/automated')
  })

  it('renders the page title and mockup-verbatim subtitle via PageHeader', async () => {
    const { wrapper } = await mountPage('/admin/firewall')
    expect(wrapper.text()).toContain('Firewall')
    expect(wrapper.text()).toContain('Decides which visitors reach your site.')
  })

  it('never renders SaveFooter — every control on this page commits instantly', async () => {
    const { wrapper } = await mountPage('/admin/firewall')
    expect(wrapper.findAll('button').some(button => /^(Save|Discard)$/.test(button.text()))).toBe(false)
  })

  it('wraps the tab strip on a narrow screen instead of cutting off the last tab', () => {
    expect(firewallPageSource).toMatch(/\.fw-tabs\s*\{[^}]*flex-wrap:\s*wrap/)
    // The space between tabs is the strip's column gap: a right margin on
    // every tab would also count after the last one and wrap it early.
    expect(firewallPageSource).toMatch(/\.fw-tabs\s*\{[^}]*column-gap:/)
    expect(firewallPageSource).not.toMatch(/\.fw-tab\s*\{[^}]*margin-right/)
  })
})

describe('FirewallPage — tab/panel ARIA pairing', () => {
  it('each tab carries a stable id, and its aria-controls points at the shared panel', async () => {
    const { wrapper } = await mountPage('/admin/firewall')

    const panel = wrapper.find('#fw-tabpanel')
    expect(panel.exists()).toBe(true)
    const panelId = panel.attributes('id')!

    for (const id of ['dashboard', 'rules', 'automated']) {
      const tab = wrapper.find(`[data-testid="fw-tab-${id}"]`)
      expect(tab.attributes('id')).toBe(`fw-tab-${id}`)
      expect(tab.attributes('aria-controls')).toBe(panelId)
    }
  })

  it('the panel has role="tabpanel" and aria-labelledby pointing at the ACTIVE tab, updating when the active tab changes', async () => {
    const { wrapper, router } = await mountPage('/admin/firewall')

    const panel = wrapper.find('#fw-tabpanel')
    expect(panel.attributes('role')).toBe('tabpanel')
    expect(panel.attributes('aria-labelledby')).toBe('fw-tab-dashboard')

    await wrapper.find('[data-testid="fw-tab-rules"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('#fw-tabpanel').attributes('aria-labelledby')).toBe('fw-tab-rules')
    expect(router.currentRoute.value.path).toBe('/admin/firewall/rules')
  })
})
