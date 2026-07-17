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
}))

import { getSettings, updateSettings } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import IntegrationsSettings from './IntegrationsSettings.vue'

function makeSettings(rsOverrides: Record<string, string> = {}) {
  return {
    config: {},
    runtime_settings: { ...rsOverrides },
    themes: [],
  }
}

// Each test gets its own harness so ctx is always fresh and local.
function mountWithCtx() {
  let ctx!: SettingsSaveContext
  const Harness = defineComponent({
    setup() { ctx = provideSettingsSave(); return () => h(IntegrationsSettings) },
  })
  const wrapper = mount(Harness)
  return { wrapper, get ctx() { return ctx } }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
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

describe('IntegrationsSettings — save payload completeness', () => {
  // Every rendered input must reach the save payload — this is the same bug
  // class as the GeoIP omission above, checked across all five fields at once.
  it('carries every rendered field in the save payload', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    await wrapper.find('[data-testid="abuseipdb-key"]').setValue('abuse-key')
    await wrapper.find('[data-testid="crowdsec-url"]').setValue('https://crowdsec.example.com')
    await wrapper.find('[data-testid="crowdsec-key"]').setValue('crowdsec-secret')
    await wrapper.find('[data-testid="geoip-mmdb-path"]').setValue('/data/GeoLite2-City.mmdb')
    await wrapper.find('[data-testid="getipintel-email"]').setValue('ops@example.com')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({
        abuseipdb_key: 'abuse-key',
        crowdsec_url: 'https://crowdsec.example.com',
        crowdsec_key: 'crowdsec-secret',
        geoip_path: '/data/GeoLite2-City.mmdb',
        getipintel_email: 'ops@example.com',
      }),
    )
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
