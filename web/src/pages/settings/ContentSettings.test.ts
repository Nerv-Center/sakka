import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, type VueWrapper, config } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; there's no router
// in this unit mount, so stub it to a no-op.
vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  getLspStatus: vi.fn(),
  updateSettings: vi.fn(),
  triggerBuild: vi.fn(),
}))

import { getSettings, getLspStatus, updateSettings, triggerBuild } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import ContentSettings from './ContentSettings.vue'

function makeSettings(configOverrides: Record<string, unknown> = {}) {
  return {
    config: {
      default_theme: '', posts_per_page: 10, default_license: '',
      default_visibility: null, show_license_footer: true, show_license_badge: true,
      editor: { tinymist_lsp: true },
      ...configOverrides,
    },
    runtime_settings: {},
    themes: [],
  }
}

// Mount ContentSettings inside a SettingsPage-like provider so its registered
// dirty state + save fn are reachable — exactly how SettingsPage drives the tab.
let ctx: SettingsSaveContext
const Harness = defineComponent({
  setup() { ctx = provideSettingsSave(); return () => h(ContentSettings) },
})

function mountTab() {
  return mount(Harness, { global: { stubs: { LicensePicker: true } } })
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(getLspStatus).mockResolvedValue({ path: null, source: null } as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
  vi.mocked(triggerBuild).mockResolvedValue(undefined as never)
})

describe('ContentSettings — site default post visibility', () => {
  it('falls back to public when the instance default is unset', async () => {
    const wrapper = mountTab()
    await flushPromises()
    const vis = wrapper.findComponent('[data-testid="default-visibility"]') as VueWrapper
    expect((vis.props() as Record<string, unknown>)['modelValue']).toBe('public')
  })

  it('changing it marks the form dirty and carries it in the save payload', async () => {
    const wrapper = mountTab()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    // Selecting an option emits update:modelValue, exactly as the SearchSelect does.
    ;(wrapper.findComponent('[data-testid="default-visibility"]') as VueWrapper).vm.$emit('update:modelValue', 'unlisted')
    await flushPromises()
    // The change must surface as dirty — this is what makes the Save footer appear.
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({ default_visibility: 'unlisted' }),
    )
  })

  it('reflects a persisted non-public default and stays clean on load', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({ default_visibility: 'unlisted' }) as never)
    const wrapper = mountTab()
    await flushPromises()
    const vis = wrapper.findComponent('[data-testid="default-visibility"]') as VueWrapper
    expect((vis.props() as Record<string, unknown>)['modelValue']).toBe('unlisted')
    expect(ctx.isDirty.value).toBe(false)
  })
})
