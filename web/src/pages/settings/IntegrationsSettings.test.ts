import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; no router in unit
// mount, so stub it to a no-op.
vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  getInstanceSettings: vi.fn(),
  putInstanceSecret: vi.fn(),
  deleteInstanceSecret: vi.fn(),
}))

import { getSettings, updateSettings, getInstanceSettings, putInstanceSecret, deleteInstanceSecret } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import IntegrationsSettings from './IntegrationsSettings.vue'

function makeSettings(rsOverrides: Record<string, string> = {}) {
  return {
    config: {},
    runtime_settings: { ...rsOverrides },
    themes: [],
  }
}

function makeInstanceSettings(secretsSetOverrides: Record<string, boolean> = {}) {
  return {
    values: {},
    secrets_set: { ...secretsSetOverrides },
  }
}

// Each test gets its own harness so ctx is always fresh and local. Teleport
// is stubbed so the ConfirmModal's teleported content (BaseModal renders via
// <Teleport to="body">) stays inside the wrapper's own tree and is reachable
// via w.find/get — same reasoning as ConfirmModal.test.ts.
function mountWithCtx() {
  let ctx!: SettingsSaveContext
  const Harness = defineComponent({
    setup() { ctx = provideSettingsSave(); return () => h(IntegrationsSettings) },
  })
  const wrapper = mount(Harness, { global: { stubs: { Teleport: true } } })
  return { wrapper, get ctx() { return ctx } }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
  vi.mocked(getInstanceSettings).mockResolvedValue(makeInstanceSettings() as never)
  vi.mocked(putInstanceSecret).mockResolvedValue(makeInstanceSettings() as never)
  vi.mocked(deleteInstanceSecret).mockResolvedValue(makeInstanceSettings() as never)
})

describe('IntegrationsSettings — GeoIP database path', () => {
  // Regression test for the dead-GeoIP-field bug: the rendered MMDB path
  // input was missing from the saveSettings payload, so typing a path and
  // saving issued only the secret-backed PUT requests — zero PATCH, and the
  // value never persisted.
  it('typing a path and saving sends geoip_path in the update payload', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    await wrapper.find('[data-testid="geoip-mmdb-path"]').setValue('/data/GeoLite2-City.mmdb')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({ geoip_path: '/data/GeoLite2-City.mmdb' }),
    )
  })

  it('reflects a persisted path and stays clean on load', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({
      'geoip.mmdb_path': '/data/GeoLite2-City.mmdb',
    }) as never)
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect((wrapper.find('[data-testid="geoip-mmdb-path"]').element as HTMLInputElement).value)
      .toBe('/data/GeoLite2-City.mmdb')
    expect(ctx.isDirty.value).toBe(false)
  })
})

describe('IntegrationsSettings — GeoIP country filtering', () => {
  // geoip.blocked_countries / geoip.allowed_countries had a manifest key, a
  // backend read/write path, and a search-index entry, but no control
  // anywhere in the UI — this closes that gap with the same CSV-string
  // pattern as the neighboring mmdb path field.
  it('typing blocked/allowed country lists and saving sends both in the update payload', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    await wrapper.find('[data-testid="geoip-blocked-countries"]').setValue('RU, CN')
    await wrapper.find('[data-testid="geoip-allowed-countries"]').setValue('US, CA')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({ geoip_blocked_countries: 'RU, CN', geoip_allowed_countries: 'US, CA' }),
    )
  })

  it('reflects persisted country lists and stays clean on load', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({
      'geoip.blocked_countries': 'RU, CN',
      'geoip.allowed_countries': 'US, CA',
    }) as never)
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect((wrapper.find('[data-testid="geoip-blocked-countries"]').element as HTMLInputElement).value)
      .toBe('RU, CN')
    expect((wrapper.find('[data-testid="geoip-allowed-countries"]').element as HTMLInputElement).value)
      .toBe('US, CA')
    expect(ctx.isDirty.value).toBe(false)
  })
})

describe('IntegrationsSettings — CrowdSec API URL load path', () => {
  // Regression test for a second, independently-discovered dead-field bug:
  // loadSettings() read `ip_reputation.crowdsec_url`, a key that never
  // existed anywhere in the settings manifest or the backend (the real key
  // is `security.crowdsec_url`) — so a saved URL always rendered blank again
  // after a reload, even though it round-tripped correctly server-side.
  it('reads the persisted URL back from the manifest-mapped key on load', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({
      'security.crowdsec_url': 'https://crowdsec.example.com',
    }) as never)
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect((wrapper.find('[data-testid="crowdsec-url"]').element as HTMLInputElement).value)
      .toBe('https://crowdsec.example.com')
    expect(ctx.isDirty.value).toBe(false)
  })
})

describe('IntegrationsSettings — footer save payload', () => {
  // Secrets are immediate PUT/DELETE actions now, not footer state: the
  // footer PATCH payload must carry only the two non-secret fields, and must
  // never re-introduce the three secret fields (the mixed secrets+PATCH
  // adapter path this task removes).
  it('carries only the two non-secret fields, never the three secret fields', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    await wrapper.find('[data-testid="crowdsec-url"]').setValue('https://crowdsec.example.com')
    await wrapper.find('[data-testid="geoip-mmdb-path"]').setValue('/data/GeoLite2-City.mmdb')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledTimes(1)
    const payload = vi.mocked(updateSettings).mock.calls[0]![0]
    expect(payload).toEqual({
      crowdsec_url: 'https://crowdsec.example.com',
      geoip_path: '/data/GeoLite2-City.mmdb',
    })
    expect(payload).not.toHaveProperty('abuseipdb_key')
    expect(payload).not.toHaveProperty('crowdsec_key')
    expect(payload).not.toHaveProperty('getipintel_email')
  })
})

describe('IntegrationsSettings — secrets_set survives reload (the bug this task fixes)', () => {
  // The core bug: `runtime_settings` has ALWAYS filtered secrets server-side,
  // so a "Connected" badge keyed off a value read back from it was
  // permanently "Not configured" after any reload. `secrets_set` is the only
  // signal the backend ever gives back about a secret.
  it('renders every row as configured from secrets_set alone, with runtime_settings carrying nothing for secrets', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue(makeInstanceSettings({
      'security.abuseipdb_key': true,
      'security.crowdsec_key': true,
      'security.getipintel_email': true,
    }) as never)
    const { wrapper } = mountWithCtx()
    await flushPromises()

    expect(wrapper.findAll('[data-testid="secret-input"]').length).toBe(0)
    expect(wrapper.findAll('[data-testid="secret-rotate"]').length).toBe(3)
    expect(wrapper.findAll('[data-testid="secret-clear"]').length).toBe(3)
    expect(wrapper.text().match(/Connected/g)?.length).toBe(3)
  })

  it('ignores any secret value present in runtime_settings — secrets_set is the only source of truth', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({
      // Even if the legacy endpoint ever carried something here, the page
      // must never read or render it — this is the exact bug being closed.
      'security.abuseipdb_key': 'leaked-legacy-value',
    }) as never)
    vi.mocked(getInstanceSettings).mockResolvedValue(makeInstanceSettings() as never) // backend says: not configured

    const { wrapper } = mountWithCtx()
    await flushPromises()

    const inputs = wrapper.findAll('[data-testid="secret-input"]')
    expect(inputs.length).toBe(3)
    expect((inputs[0]!.element as HTMLInputElement).value).toBe('')
    expect(wrapper.text()).not.toContain('leaked-legacy-value')
    expect(wrapper.findAll('[data-testid="secret-rotate"]').length).toBe(0)
  })
})

describe('IntegrationsSettings — saving a secret', () => {
  // Row order in the template: 0 = AbuseIPDB key, 1 = CrowdSec bouncer key,
  // 2 = GetIPIntel email.
  it('typing a new AbuseIPDB key and clicking Set calls putInstanceSecret and flips that row + badge to configured', async () => {
    const { wrapper } = mountWithCtx()
    await flushPromises()
    expect(wrapper.text()).not.toContain('Connected')

    vi.mocked(putInstanceSecret).mockResolvedValue(makeInstanceSettings({
      'security.abuseipdb_key': true,
    }) as never)

    const inputs = wrapper.findAll('[data-testid="secret-input"]')
    const setBtns = wrapper.findAll('[data-testid="secret-set"]')
    await inputs[0]!.setValue('abuse-key-value')
    await setBtns[0]!.trigger('click')
    await flushPromises()

    expect(putInstanceSecret).toHaveBeenCalledWith('security.abuseipdb_key', 'abuse-key-value')
    // The AbuseIPDB row flips to configured; the other two remain unset.
    expect(wrapper.findAll('[data-testid="secret-input"]').length).toBe(2)
    expect(wrapper.findAll('[data-testid="secret-rotate"]').length).toBe(1)
    expect(wrapper.text()).toContain('Connected')
  })

  it('a failed save shows an error banner and leaves the row unset', async () => {
    const { wrapper } = mountWithCtx()
    await flushPromises()
    vi.mocked(putInstanceSecret).mockRejectedValue(new Error('boom'))

    const inputs = wrapper.findAll('[data-testid="secret-input"]')
    const setBtns = wrapper.findAll('[data-testid="secret-set"]')
    await inputs[0]!.setValue('abuse-key-value')
    await setBtns[0]!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('boom')
    expect(wrapper.findAll('[data-testid="secret-input"]').length).toBe(3)
    expect(wrapper.text()).not.toContain('Connected')
  })
})

describe('IntegrationsSettings — clearing a secret is guarded by a confirm modal', () => {
  function mountWithAbuseipdbConfigured() {
    vi.mocked(getInstanceSettings).mockResolvedValue(makeInstanceSettings({
      'security.abuseipdb_key': true,
    }) as never)
    return mountWithCtx()
  }

  it('clicking Clear opens the modal without calling deleteInstanceSecret; cancel leaves the secret untouched', async () => {
    const { wrapper } = mountWithAbuseipdbConfigured()
    await flushPromises()

    await wrapper.find('[data-testid="secret-clear"]').trigger('click')
    await flushPromises()
    expect(deleteInstanceSecret).not.toHaveBeenCalled()
    expect(wrapper.find('[data-testid="confirm-modal-confirm"]').exists()).toBe(true)

    await wrapper.find('[data-testid="confirm-modal-cancel"]').trigger('click')
    await flushPromises()
    expect(deleteInstanceSecret).not.toHaveBeenCalled()
    expect(wrapper.find('[data-testid="confirm-modal-confirm"]').exists()).toBe(false)
    // Still configured — untouched by the cancelled action.
    expect(wrapper.findAll('[data-testid="secret-rotate"]').length).toBe(1)
  })

  it('confirming the modal calls deleteInstanceSecret and un-configures the row', async () => {
    const { wrapper } = mountWithAbuseipdbConfigured()
    await flushPromises()
    vi.mocked(deleteInstanceSecret).mockResolvedValue(makeInstanceSettings() as never)

    await wrapper.find('[data-testid="secret-clear"]').trigger('click')
    await flushPromises()
    await wrapper.find('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()

    expect(deleteInstanceSecret).toHaveBeenCalledWith('security.abuseipdb_key')
    expect(wrapper.find('[data-testid="confirm-modal-confirm"]').exists()).toBe(false)
    expect(wrapper.findAll('[data-testid="secret-rotate"]').length).toBe(0)
    expect(wrapper.findAll('[data-testid="secret-input"]').length).toBe(3)
  })

  // The "stays pending + surfaces the error on failure" contract for
  // useConfirmAction.execute() (which this page's executeClear relies on,
  // matching the MediaSettings/GitSettings catch-and-rethrow idiom) is
  // covered directly at the composable level in useConfirmAction.test.ts —
  // not duplicated here via a simulated click, which would exercise Vue's
  // async event-error handling rather than this page's own logic.
})
