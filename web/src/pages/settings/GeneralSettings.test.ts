import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getInstanceSettings, patchInstanceSettings } from '@/api/client'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import GeneralSettings from './GeneralSettings.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  triggerBuild: vi.fn(async () => ({})), exportSettings: vi.fn(), importSettings: vi.fn(), lastRestartRequired: { value: [] },
}))
const VALUES = { 'site.title': 'Test Blog', base_url: 'http://localhost:4700', 'site.description': 'A test site', 'site.locale': '', 'site.date_format': 'short', registration_open: false, default_role: 'author', invite_ttl_hours: 72 }
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: VALUES, secrets_set: {} })
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})
describe('GeneralSettings', () => {
  it('shows the effective Short date style when the stored default is empty', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...VALUES, 'site.date_format': '' }, secrets_set: {} })
    const w = mount(GeneralSettings); await flushPromises()
    expect(w.get('[data-setting-id="site.date_format"]').findComponent(SearchSelect).props('modelValue')).toBe('short')
  })
  it('renders every scalar as a manifest row and keeps export/import', async () => {
    const w = mount(GeneralSettings); await flushPromises()
    for (const key of Object.keys(VALUES)) expect(w.find(`[data-setting-id="${key}"]`).exists(), key).toBe(true)
    expect(w.find('[data-setting-id="export-import"]').exists()).toBe(true)
  })
  it('commits registration immediately and preserves invite bounds', async () => {
    const w = mount(GeneralSettings); await flushPromises()
    await w.get('[data-setting-id="registration_open"] [role="switch"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ registration_open: true })
    expect(w.get('[data-setting-id="invite_ttl_hours"]').findComponent(NumberStepper).props()).toMatchObject({ min: 1, max: 8760 })
  })
  it('commits a text field on Enter', async () => {
    const w = mount(GeneralSettings); await flushPromises()
    const input = w.get('[data-setting-id="site.title"] input')
    await input.setValue('Nightfall Studio')
    await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.title': 'Nightfall Studio' })
  })
  it('offers all four existing date styles', async () => {
    const w = mount(GeneralSettings); await flushPromises()
    expect(w.get('[data-setting-id="site.date_format"]').findComponent(SearchSelect).props('options')).toHaveLength(4)
  })
})
