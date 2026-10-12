import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getSettings, getInstanceSettings, getLspStatus, patchInstanceSettings } from '@/api/client'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import ContentSettings from './ContentSettings.vue'
import AppearanceSettings from './AppearanceSettings.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  getSettings: vi.fn(), getLspStatus: vi.fn(), triggerBuild: vi.fn(async () => ({})), lastRestartRequired: { value: [] },
}))
const VALUES = { 'site.default_theme': '', 'site.homepage_theme': '', 'site.posts_per_page': 10, 'site.default_license': '', 'site.default_visibility': '', 'site.show_license_footer': true, 'site.show_license_badge': true, 'editor.tinymist_lsp': true }
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue({ themes: ['vanilla-base', 'dusk'] } as never)
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: VALUES, secrets_set: {} })
  vi.mocked(getLspStatus).mockResolvedValue({ path: null, source: null } as never)
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})
describe('ContentSettings', () => {
  it('moves theme and presentation controls while preserving posts-per-page bounds', async () => {
    const w = mount(AppearanceSettings); await flushPromises()
    for (const key of ['site.default_theme', 'site.homepage_theme', 'site.posts_per_page', 'site.show_license_footer', 'site.show_license_badge']) expect(w.find(`[data-setting-id="${key}"]`).exists(), key).toBe(true)
    expect(w.find('[data-setting-id="site.default_visibility"]').exists()).toBe(false)
    expect(w.get('[data-setting-id="site.posts_per_page"]').findComponent(NumberStepper).props()).toMatchObject({ min: 1, max: 100 })
  })
  it('commits visibility as one key', async () => {
    const w = mount(ContentSettings); await flushPromises()
    await w.get('[data-setting-id="site.default_visibility"]').findAll('[role="radio"]')[1]!.trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.default_visibility': 'unlisted' })
  })
  it('disables the badge row after the footer is turned off', async () => {
    const w = mount(AppearanceSettings); await flushPromises()
    await w.get('[data-setting-id="site.show_license_footer"] [role="switch"]').trigger('click'); await flushPromises()
    expect(w.get('[data-setting-id="site.show_license_badge"] [role="switch"]').attributes('disabled')).toBeDefined()
  })
})
