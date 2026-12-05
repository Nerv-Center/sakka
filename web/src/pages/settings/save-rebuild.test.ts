vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
// A settings save leaves the rebuild to the server: the PATCH starts the one
// build, so a screen must not start a second one of its own afterwards.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import type { Component } from 'vue'
import en from '@/i18n/locales/en.json'
import { getInstanceSettings, getLspStatus, getSettings, patchInstanceSettings, triggerBuild } from '@/api/client'
import { useLocale } from '@/composables/useLocale'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import AppearanceSettings from './AppearanceSettings.vue'
import BrandingSettings from './BrandingSettings.vue'
import ContentSettings from './ContentSettings.vue'
import GeneralSettings from './GeneralSettings.vue'
import IdentitySettings from './IdentitySettings.vue'
import NavigationLinksSettings from './NavigationLinksSettings.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), getSettings: vi.fn(), getLspStatus: vi.fn(),
  patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  triggerBuild: vi.fn(),
}))
vi.mock('@/api/settings-export', () => ({ exportSettings: vi.fn(), importSettings: vi.fn() }))

const VALUES = {
  'site.title': 'Example', 'site.description': '', 'site.locale': '', 'site.date_format': 'short',
  base_url: 'http://localhost', registration_open: false, invite_ttl_hours: 72,
  'site.default_license': '', 'site.default_visibility': '', 'editor.tinymist_lsp': true,
  'site.show_license_footer': true, 'site.show_license_badge': true, 'header.show_title': true,
}
const NAV_LINK = { label: 'About', url: '/about' }
const wrappers: VueWrapper[] = []

function show(page: Component, props: Record<string, unknown> = {}) {
  const wrapper = mount(page, { props, global: { stubs: { RouterLink: { template: '<a><slot /></a>' } } } })
  wrappers.push(wrapper)
  return wrapper
}

async function enter(wrapper: VueWrapper, key: string, text: string) {
  const input = wrapper.get(`[data-setting-id="${key}"] input`)
  await input.setValue(text)
  await input.trigger('keydown', { key: 'Enter' })
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: VALUES, secrets_set: {} })
  vi.mocked(getSettings).mockResolvedValue({
    themes: ['vanilla-base'],
    config: { posts_per_page: 10, default_theme: null, show_license_footer: true, show_license_badge: true },
  } as never)
  vi.mocked(getLspStatus).mockResolvedValue({ path: null, source: null } as never)
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: VALUES, restart_required: [], build_id: 'build-1' })
  vi.mocked(triggerBuild).mockResolvedValue({ status: 'ok', theme_exclusions: [] })
})
afterEach(() => {
  vi.useRealTimers()
  wrappers.splice(0).forEach(wrapper => wrapper.unmount())
  useLocale().setLocale(null)
  useLocale().setDateFormat('short')
})

describe('a settings save leaves the rebuild to the server', () => {
  it.each<[string, () => VueWrapper, (wrapper: VueWrapper) => Promise<void>]>([
    ['the site title', () => show(IdentitySettings), w => enter(w, 'site.title', 'Renamed')],
    ['the site locale', () => show(IdentitySettings),
      async w => { w.get('[data-setting-id="site.locale"]').findComponent(SearchSelect).vm.$emit('update:modelValue', 'ja-JP') }],
    ['the license footer', () => show(AppearanceSettings),
      w => w.get('[data-setting-id="site.show_license_footer"] [role="switch"]').trigger('click')],
    ['the default license', () => show(ContentSettings),
      async w => { w.get('[data-setting-id="site.default_license"]').findComponent(LicensePicker).vm.$emit('update:modelValue', 'CC-BY-4.0') }],
    ['the default visibility', () => show(ContentSettings),
      w => w.get('[data-setting-id="site.default_visibility"]').findAll('[role="radio"]')[1]!.trigger('click')],
    ['the header title switch', () => show(BrandingSettings),
      w => w.get('[data-setting-id="header.show_title"] [role="switch"]').trigger('click')],
    ['the base URL', () => show(GeneralSettings), w => enter(w, 'base_url', 'https://example.org')],
    ['the navigation links', () => show(NavigationLinksSettings, { initialValue: JSON.stringify([NAV_LINK]) }),
      async w => { await w.findAll('input')[0]!.setValue('About us'); await w.get('form').trigger('submit') }],
  ])('saving %s sends one save and starts no build of its own', async (_name, open, save) => {
    const wrapper = open()
    await flushPromises()
    vi.useFakeTimers()

    await save(wrapper)
    await flushPromises()
    await vi.advanceTimersByTimeAsync(10_000)

    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(triggerBuild).not.toHaveBeenCalled()
  })
})
