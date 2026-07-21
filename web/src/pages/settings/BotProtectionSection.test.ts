import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; no router in
// unit mounts, so stub it to a no-op — matching every per-section test file
// in this directory.
vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  listHoneypot: vi.fn(),
  unblockHoneypot: vi.fn(),
  getRobotsPreview: vi.fn(),
  verifyCanary: vi.fn(),
}))

import { getSettings, updateSettings, listHoneypot, getRobotsPreview } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import BotProtectionSection from './BotProtectionSection.vue'

function makeSettings(rsOverrides: Record<string, string> = {}) {
  return {
    config: {},
    runtime_settings: { ...rsOverrides },
    themes: [],
  }
}

// BotProtectionSection carries no provideSettingsSave of its own — the hub's
// SettingsPage.vue provides it, and BotProtectionSettings.vue registers as a
// consumer child underneath. This harness stands in for that ancestor
// provider, matching section-anchors.test.ts's mountSection() pattern.
function mountWithCtx() {
  let ctx!: SettingsSaveContext
  const Harness = defineComponent({
    setup() { ctx = provideSettingsSave(); return () => h(BotProtectionSection) },
  })
  const wrapper = mount(Harness)
  return { wrapper, get ctx() { return ctx } }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
  vi.mocked(listHoneypot).mockResolvedValue({ entries: [], total: 0 } as never)
  vi.mocked(getRobotsPreview).mockResolvedValue({ policy: 'standard', robots_txt: 'User-agent: *\n' } as never)
})

describe('BotProtectionSection', () => {
  it('renders the settings tier picker', async () => {
    const { wrapper } = mountWithCtx()
    await flushPromises()

    // BotProtectionSection is a thin wrapper — BotProtectionSettings.vue's
    // tier picker with presets is its entire content.
    expect(wrapper.find('[data-testid="radio-card-standard"]').exists()).toBe(true)
  })

  it('does not provide its own settings-save context — BotProtectionSettings registers under the ambient one', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    // Selecting a different tier dirties the AMBIENT context provided by the
    // harness (standing in for the hub's SettingsPage.vue), proving
    // BotProtectionSettings.vue's useSettingsSave() call registered against
    // it rather than a provider of its own.
    await wrapper.find('[data-testid="radio-card-restrictive"]').trigger('click')
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)
  })
})
