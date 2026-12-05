import { config, mount, flushPromises } from '@vue/test-utils'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { FirewallStatus, SettingsResponse } from '@/api/types'
// Vite's `?raw` suffix: the SFC's own source, for the layout rules that only
// exist in its scoped style block (Happy DOM does no layout).
import automatedSource from './AutomatedTab.vue?raw'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  getInstanceSettings: vi.fn(),
  getFirewallStatus: vi.fn(),
  patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(),
  patchSpaceSettings: vi.fn(),
  lastRestartRequired: { value: [] },
}))

import AutomatedTab from './AutomatedTab.vue'
import * as client from '@/api/client'
import type { ScopeSettings, PatchSettingsResponse } from '@/api/client'

function makeSettings(rs: Record<string, string> = {}): SettingsResponse {
  return {
    config: {} as never,
    themes: [],
    runtime_settings: {
      'security.ip_reputation_enabled': 'true',
      'security.ip_reputation_threshold': '80',
      ...rs,
    },
  }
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
      { path: '/admin/settings/integrations', component: Stub },
    ],
  })
  router.push('/')
  return router
}

function settledPatch(): Promise<PatchSettingsResponse> {
  return Promise.resolve({ values: {}, secrets_set: {}, restart_required: [] })
}

// BaseModal (CountriesSheet) uses <Teleport to="body">, so its content lands
// in document.body, not under the wrapper's own root — attachTo is required
// for that content to be part of the live document at all, and `q()` queries
// it directly since wrapper.find() only walks the wrapper's own subtree.
// Same pattern as RulesTab.test.ts.
let mountedWrappers: ReturnType<typeof mount>[] = []

async function mountTab() {
  const router = makeRouter()
  await router.isReady()
  const wrapper = mount(AutomatedTab, { global: { plugins: [router] }, attachTo: document.body })
  mountedWrappers.push(wrapper)
  await flushPromises()
  return wrapper
}

function q(sel: string): HTMLElement | null {
  return document.body.querySelector(sel)
}

function setInputValue(el: Element | null, value: string) {
  const input = el as HTMLInputElement
  input.value = value
  input.dispatchEvent(new Event('input'))
}

function pressKey(el: Element | null, key: string) {
  el?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(client.getSettings).mockResolvedValue(makeSettings())
  vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({ 'security.abuseipdb_key': true }))
  vi.mocked(client.getFirewallStatus).mockResolvedValue({ providers: [] } as unknown as FirewallStatus)
})

afterEach(() => {
  for (const wrapper of mountedWrappers) wrapper.unmount()
  mountedWrappers = []
})

describe('AutomatedTab — load', () => {
  it('shows a load error instead of crashing when the initial fetch fails', async () => {
    vi.mocked(client.getSettings).mockRejectedValue(new Error('backend unreachable'))
    const wrapper = await mountTab()
    expect(wrapper.text()).toContain('backend unreachable')
    expect(wrapper.find('[data-testid="fw-master-switch"]').exists()).toBe(false)
  })
})

describe('AutomatedTab — master row', () => {
  it('renders the title and reflects security.ip_reputation_enabled', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    const wrapper = await mountTab()
    expect(wrapper.text()).toContain('Automated blocking')
    expect(wrapper.find('[data-testid="fw-master-switch"]').attributes('aria-checked')).toBe('false')
  })

  it('toggling the master switch PATCHes security.ip_reputation_enabled, optimistically before the PATCH resolves', async () => {
    let resolvePatch!: (v: PatchSettingsResponse) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((resolve) => { resolvePatch = resolve }))

    const wrapper = await mountTab() // master on by default
    await wrapper.find('[data-testid="fw-master-switch"]').trigger('click')

    // Optimistic: already flipped while the PATCH is still pending.
    expect(wrapper.find('[data-testid="fw-master-switch"]').attributes('aria-checked')).toBe('false')

    resolvePatch(await settledPatch())
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.ip_reputation_enabled': false })
  })

  it('a failed master toggle reverts the switch and shows fw-action-error', async () => {
    let rejectPatch!: (e: Error) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((_resolve, reject) => { rejectPatch = reject }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-master-switch"]').trigger('click')
    expect(wrapper.find('[data-testid="fw-master-switch"]').attributes('aria-checked')).toBe('false')

    rejectPatch(new Error('network down'))
    await flushPromises()

    expect(wrapper.find('[data-testid="fw-master-switch"]').attributes('aria-checked')).toBe('true')
    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('network down')
  })
})

describe('AutomatedTab — reputation level (providers configured)', () => {
  it('renders all four rows with the strict-level warning and score values, Standard selected by default', async () => {
    const wrapper = await mountTab() // threshold 80
    expect(wrapper.find('[data-testid="fw-level-relaxed"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-level-standard"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-level-strict"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-level-custom"]').exists()).toBe(true)

    expect((wrapper.find('[data-testid="fw-level-standard"]').element as HTMLInputElement).checked).toBe(true)
    expect((wrapper.find('[data-testid="fw-level-relaxed"]').element as HTMLInputElement).checked).toBe(false)

    expect(wrapper.text()).toContain('score ≥ 95')
    expect(wrapper.text()).toContain('score ≥ 80')
    expect(wrapper.text()).toContain('score ≥ 65')
    expect(wrapper.text()).toContain('Some legitimate visitors may be blocked.')
  })

  it('selecting Strict PATCHes security.ip_reputation_threshold: 65, optimistically before the PATCH resolves', async () => {
    let resolvePatch!: (v: PatchSettingsResponse) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((resolve) => { resolvePatch = resolve }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-level-strict"]').setValue()

    expect((wrapper.find('[data-testid="fw-level-strict"]').element as HTMLInputElement).checked).toBe(true)

    resolvePatch(await settledPatch())
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.ip_reputation_threshold': 65 })
  })

  it('a failed level change reverts the selection and shows fw-action-error', async () => {
    let rejectPatch!: (e: Error) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((_resolve, reject) => { rejectPatch = reject }))

    const wrapper = await mountTab() // Standard(80) default
    await wrapper.find('[data-testid="fw-level-strict"]').setValue()
    expect((wrapper.find('[data-testid="fw-level-strict"]').element as HTMLInputElement).checked).toBe(true)

    rejectPatch(new Error('rejected by engine'))
    await flushPromises()

    expect((wrapper.find('[data-testid="fw-level-standard"]').element as HTMLInputElement).checked).toBe(true)
    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('rejected by engine')
  })

  it('a stored threshold of 85 renders Custom selected with the stepper showing 85', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_threshold': '85' }))
    const wrapper = await mountTab()

    expect((wrapper.find('[data-testid="fw-level-custom"]').element as HTMLInputElement).checked).toBe(true)
    const stepperInput = wrapper.find('[data-testid="fw-custom-threshold"] [data-testid="stepper-value"]')
    expect((stepperInput.element as HTMLInputElement).value).toBe('85')
  })

  it('clicking Custom while a preset is active reveals the stepper without patching anything (nothing has changed yet)', async () => {
    const wrapper = await mountTab() // Standard(80)
    expect(wrapper.find('[data-testid="fw-custom-threshold"]').exists()).toBe(false)

    await wrapper.find('[data-testid="fw-level-custom"]').setValue()

    expect((wrapper.find('[data-testid="fw-level-custom"]').element as HTMLInputElement).checked).toBe(true)
    const stepperInput = wrapper.find('[data-testid="fw-custom-threshold"] [data-testid="stepper-value"]')
    expect((stepperInput.element as HTMLInputElement).value).toBe('80')
    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('editing the custom threshold stepper PATCHes the new value', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_threshold': '85' }))
    vi.mocked(client.patchInstanceSettings).mockResolvedValue(await settledPatch())

    const wrapper = await mountTab()
    const stepperInput = wrapper.find('[data-testid="fw-custom-threshold"] [data-testid="stepper-value"]')
    await stepperInput.setValue('90')

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.ip_reputation_threshold': 90 })
  })

  it('disables the custom threshold stepper while a commit is in flight, so a second step cannot silently diverge the shown value from what was actually committed', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_threshold': '85' }))
    let resolvePatch!: (v: PatchSettingsResponse) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((resolve) => { resolvePatch = resolve }))

    const wrapper = await mountTab()
    const stepperValue = () => wrapper.find('[data-testid="fw-custom-threshold"] [data-testid="stepper-value"]')
    const stepperInc = () => wrapper.find('[data-testid="fw-custom-threshold"] [data-testid="stepper-inc"]')

    await stepperInc().trigger('click') // 85 -> 86; the commit is now pending.

    expect((stepperValue().element as HTMLInputElement).value).toBe('86')
    expect(stepperValue().attributes('disabled')).toBeDefined()

    // A second attempted step while the first commit is still in flight must
    // be blocked at the stepper itself, not just dropped downstream while
    // the displayed value keeps advancing — that would show 87 in the UI
    // while the server (and the one in-flight PATCH) only ever received 86,
    // a silent display/server divergence on a security control.
    await stepperInc().trigger('click')
    expect((stepperValue().element as HTMLInputElement).value).toBe('86')
    expect(client.patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.ip_reputation_threshold': 86 })

    resolvePatch(await settledPatch())
    await flushPromises()

    expect(stepperValue().attributes('disabled')).toBeUndefined()
    expect((stepperValue().element as HTMLInputElement).value).toBe('86')
  })

  it('selecting a preset after Custom was clicked returns to that preset (no stale Custom selection)', async () => {
    vi.mocked(client.patchInstanceSettings).mockResolvedValue(await settledPatch())
    const wrapper = await mountTab() // Standard(80)

    await wrapper.find('[data-testid="fw-level-custom"]').setValue()
    expect(wrapper.find('[data-testid="fw-custom-threshold"]').exists()).toBe(true)

    await wrapper.find('[data-testid="fw-level-relaxed"]').setValue()
    await flushPromises()

    expect((wrapper.find('[data-testid="fw-level-relaxed"]').element as HTMLInputElement).checked).toBe(true)
    expect(wrapper.find('[data-testid="fw-custom-threshold"]').exists()).toBe(false)
  })
})

describe('AutomatedTab — reputation level (no providers)', () => {
  it('renders fw-level-hint and none of the fw-level-* radios when zero providers are configured', async () => {
    vi.mocked(client.getInstanceSettings).mockResolvedValue(makeInstance({})) // no secrets set
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({})) // no crowdsec_url either

    const wrapper = await mountTab()

    expect(wrapper.find('[data-testid="fw-level-hint"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-level-relaxed"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="fw-level-standard"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="fw-level-strict"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="fw-level-custom"]').exists()).toBe(false)
    const hint = wrapper.get('[data-testid="fw-level-hint"]')
    expect(hint.text()).toContain('No reputation provider set up')
    expect(hint.get('a').text()).toBe('Set up')
    expect(hint.get('a').attributes('href')).toBe('/admin/settings/integrations')
    expect(hint.text()).not.toContain('needs an intelligence provider')
  })
})

describe('AutomatedTab — block categories: Tor / VPN', () => {
  it('reflects security.block_tor and PATCHes on toggle', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.block_tor': 'false' }))
    let resolvePatch!: (v: PatchSettingsResponse) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((resolve) => { resolvePatch = resolve }))

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-tor-toggle"]').attributes('aria-checked')).toBe('false')

    await wrapper.find('[data-testid="fw-tor-toggle"]').trigger('click')
    expect(wrapper.find('[data-testid="fw-tor-toggle"]').attributes('aria-checked')).toBe('true')

    resolvePatch(await settledPatch())
    await flushPromises()
    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.block_tor': true })
  })

  it('a failed Tor toggle reverts and shows fw-action-error', async () => {
    let rejectPatch!: (e: Error) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((_resolve, reject) => { rejectPatch = reject }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-tor-toggle"]').trigger('click')

    rejectPatch(new Error('rebuild failed'))
    await flushPromises()

    expect(wrapper.find('[data-testid="fw-tor-toggle"]').attributes('aria-checked')).toBe('false')
    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('rebuild failed')
  })

  it('reflects security.block_vpn and PATCHes on toggle', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.block_vpn': 'true' }))
    vi.mocked(client.patchInstanceSettings).mockResolvedValue(await settledPatch())

    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-vpn-toggle"]').attributes('aria-checked')).toBe('true')

    await wrapper.find('[data-testid="fw-vpn-toggle"]').trigger('click')
    await flushPromises()
    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'security.block_vpn': false })
  })
})

describe('AutomatedTab — countries row', () => {
  it('reads the state with a Set up link to Integrations when no GeoIP database is configured', async () => {
    const wrapper = await mountTab() // no geoip.mmdb_path
    const row = wrapper.find('[data-testid="fw-countries-row"]')
    expect(row.text()).toContain('No GeoIP database')
    expect(row.text()).toContain('Set up')
    expect(row.text()).not.toContain('Settings ›')
    expect(row.attributes('href')).toBe('/admin/settings/integrations')
  })

  it('links the sources line to Integrations', async () => {
    const wrapper = await mountTab()
    const link = wrapper.get('[data-testid="fw-sources"] a')
    expect(link.text()).toBe('Integrations')
    expect(link.attributes('href')).toBe('/admin/settings/integrations')
  })
})

describe('AutomatedTab — data sources line', () => {
  it('names each provider and what it is doing, as the Dashboard does', async () => {
    vi.mocked(client.getFirewallStatus).mockResolvedValue(
      { providers: [{ name: 'abuseipdb', state: 'paused' }] } as unknown as FirewallStatus)
    const wrapper = await mountTab()
    expect(wrapper.get('[data-testid="fw-sources"]').text()).toBe(
      'Data sources: AbuseIPDB Paused, retrying, CrowdSec Not configured, GetIPIntel Not configured. Integrations')
  })

  it('reads a configured provider as Connected when the firewall status cannot be read, and still loads the tab', async () => {
    vi.mocked(client.getFirewallStatus).mockRejectedValue(new Error('status unavailable'))
    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-master-switch"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="fw-sources"]').text()).toContain('AbuseIPDB Connected')
  })

  it('reads "Off" when the database is configured but no country lists are set', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'geoip.mmdb_path': '/data/geo.mmdb' }))
    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-countries-row"]').text()).toContain('Off')
  })

  it('reads the blocked-country summary when geoip.blocked_countries is set', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({
      'geoip.mmdb_path': '/data/geo.mmdb',
      'geoip.blocked_countries': 'CN,RU',
    }))
    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-countries-row"]').text()).toContain('CN, RU blocked')
  })

  it('reads the allowed-only summary when only geoip.allowed_countries is set', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({
      'geoip.mmdb_path': '/data/geo.mmdb',
      'geoip.allowed_countries': 'DE,AT',
    }))
    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-countries-row"]').text()).toContain('Allowed only: DE, AT')
  })

  it('opens the CountriesSheet when the database is configured', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'geoip.mmdb_path': '/data/geo.mmdb' }))
    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-countries-row"]').trigger('click')
    expect(q('[data-testid="fw-countries-sheet"]')).not.toBeNull()
  })

  it('keeps the Countries label clear of its value, which wraps in the space left beside it', async () => {
    // The value never shrank and the label could, so on a phone the label
    // printed over "No GeoIP database".
    const wrapper = await mountTab()
    const row = wrapper.get('[data-testid="fw-countries-row"]')
    expect(row.get('.r-main').text()).toBe('Countries')
    expect(row.get('.r-value').text()).toBe('No GeoIP database Set up')
    expect(automatedSource).toMatch(/\.countries-row \.r-main\s*\{[^}]*flex:\s*none/)
    const valueRule = automatedSource.match(/\.countries-row \.r-value\s*\{([^}]*)\}/)?.[1] ?? ''
    expect(valueRule).toMatch(/min-width:\s*0/)
    expect(valueRule).toMatch(/white-space:\s*normal/)
  })
})

describe('AutomatedTab — narrow screens', () => {
  it('wraps a long row title instead of running it under the switch beside it', () => {
    // "VPN & datacenter IPs" needs about 150 px; a 320 px screen leaves the
    // title about 115 px next to its switch.
    expect(automatedSource).not.toMatch(/\.r-title\s*\{[^}]*white-space:\s*nowrap/)
  })

  it('moves a level\'s score or threshold stepper under its label when the row is too narrow for both', () => {
    expect(automatedSource).toMatch(/\.level-row\s*\{[^}]*flex-wrap:\s*wrap/)
    expect(automatedSource).toMatch(/\.level-row-select\s*\{[^}]*flex:\s*1 1 \d+(\.\d+)?rem/)
  })
})

describe('AutomatedTab — countries sheet', () => {
  async function openSheet(overrides: Record<string, string> = {}) {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'geoip.mmdb_path': '/data/geo.mmdb', ...overrides }))
    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-countries-row"]').trigger('click')
    return wrapper
  }

  it('the blocked and allowed chip inputs each have an aria-label, since their placeholder alone is not an accessible name', async () => {
    await openSheet()
    expect(q('[data-testid="fw-countries-blocked-input"]')?.getAttribute('aria-label')).toBe('Add a blocked country code')
    expect(q('[data-testid="fw-countries-allowed-input"]')?.getAttribute('aria-label')).toBe('Add an allowed country code')
  })

  it('adding a valid blocked code PATCHes the CSV and renders the new chip', async () => {
    vi.mocked(client.patchInstanceSettings).mockResolvedValue(await settledPatch())
    await openSheet()

    setInputValue(q('[data-testid="fw-countries-blocked-input"]'), 'cn')
    pressKey(q('[data-testid="fw-countries-blocked-input"]'), 'Enter')
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'geoip.blocked_countries': 'CN' })
    expect(q('[data-testid="fw-countries-blocked-chip"]')?.textContent).toContain('CN')
  })

  it('adding to the allowed-only field PATCHes geoip.allowed_countries, splitting on comma', async () => {
    vi.mocked(client.patchInstanceSettings).mockResolvedValue(await settledPatch())
    await openSheet()

    setInputValue(q('[data-testid="fw-countries-allowed-input"]'), 'de')
    pressKey(q('[data-testid="fw-countries-allowed-input"]'), ',')
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'geoip.allowed_countries': 'DE' })
  })

  it('appends to an existing list rather than replacing it', async () => {
    vi.mocked(client.patchInstanceSettings).mockResolvedValue(await settledPatch())
    await openSheet({ 'geoip.blocked_countries': 'RU' })

    setInputValue(q('[data-testid="fw-countries-blocked-input"]'), 'cn')
    pressKey(q('[data-testid="fw-countries-blocked-input"]'), 'Enter')
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'geoip.blocked_countries': 'RU,CN' })
  })

  it('removing a chip PATCHes the CSV with that code removed', async () => {
    vi.mocked(client.patchInstanceSettings).mockResolvedValue(await settledPatch())
    await openSheet({ 'geoip.blocked_countries': 'CN,RU' })

    const chip = Array.from(document.body.querySelectorAll('[data-testid="fw-countries-blocked-chip"]'))
      .find(el => el.textContent?.includes('CN'))!
    ;(chip.querySelector('.chip-x') as HTMLElement).click()
    await flushPromises()

    expect(client.patchInstanceSettings).toHaveBeenCalledWith({ 'geoip.blocked_countries': 'RU' })
  })

  it('rejects an invalid code inline without patching, leaving the list unchanged', async () => {
    await openSheet()

    setInputValue(q('[data-testid="fw-countries-blocked-input"]'), 'usa')
    pressKey(q('[data-testid="fw-countries-blocked-input"]'), 'Enter')
    await flushPromises()

    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
    expect(q('[data-testid="fw-countries-blocked-error"]')?.textContent).toContain('2-letter')
    expect(q('[data-testid="fw-countries-blocked-chip"]')).toBeNull()
  })

  it('adding a code that is already present is a silent no-op (no duplicate PATCH)', async () => {
    await openSheet({ 'geoip.blocked_countries': 'CN' })

    setInputValue(q('[data-testid="fw-countries-blocked-input"]'), 'CN')
    pressKey(q('[data-testid="fw-countries-blocked-input"]'), 'Enter')
    await flushPromises()

    expect(client.patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('a failed country PATCH reverts the chip and shows fw-action-error inside the sheet', async () => {
    let rejectPatch!: (e: Error) => void
    vi.mocked(client.patchInstanceSettings).mockReturnValue(new Promise((_resolve, reject) => { rejectPatch = reject }))
    await openSheet()

    setInputValue(q('[data-testid="fw-countries-blocked-input"]'), 'cn')
    pressKey(q('[data-testid="fw-countries-blocked-input"]'), 'Enter')
    await flushPromises()

    // Optimistic: chip already rendered while the PATCH is still pending.
    expect(q('[data-testid="fw-countries-blocked-chip"]')?.textContent).toContain('CN')

    rejectPatch(new Error('write failed'))
    await flushPromises()

    expect(q('[data-testid="fw-countries-blocked-chip"]')).toBeNull()
    expect(q('[data-testid="fw-action-error"]')?.textContent).toContain('write failed')
  })

  it('Done closes the sheet', async () => {
    await openSheet()
    expect(q('[data-testid="fw-countries-sheet"]')).not.toBeNull()

    q('[data-testid="fw-countries-done"]')!.click()
    await flushPromises()

    expect(q('[data-testid="fw-countries-sheet"]')).toBeNull()
  })
})

describe('AutomatedTab — master-off dimming', () => {
  it('dims the level and categories groups but keeps the master row interactive when master is off', async () => {
    vi.mocked(client.getSettings).mockResolvedValue(makeSettings({ 'security.ip_reputation_enabled': 'false' }))
    const wrapper = await mountTab()

    expect(wrapper.find('[data-testid="fw-level-group"]').classes()).toContain('pointer-events-none')
    expect(wrapper.find('[data-testid="fw-level-group"]').classes()).toContain('opacity-50')
    expect(wrapper.find('[data-testid="fw-categories-group"]').classes()).toContain('pointer-events-none')

    const masterSwitch = wrapper.find('[data-testid="fw-master-switch"]')
    expect(masterSwitch.attributes('disabled')).toBeUndefined()
  })

  it('does not dim the groups when master is on', async () => {
    const wrapper = await mountTab() // master on by default
    expect(wrapper.find('[data-testid="fw-level-group"]').classes()).not.toContain('pointer-events-none')
    expect(wrapper.find('[data-testid="fw-categories-group"]').classes()).not.toContain('pointer-events-none')
  })
})
