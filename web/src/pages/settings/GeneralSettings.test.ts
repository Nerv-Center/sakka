import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/messages'
import { getInstanceSettings, patchInstanceSettings } from '@/api/client'
import { importSettings } from '@/api/settings-export'
import type { PatchSettingsResponse } from '@/api/client'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import GeneralSettings from './GeneralSettings.vue'
import IdentitySettings from './IdentitySettings.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const operator = ref(true)
vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: operator }) }))
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  triggerBuild: vi.fn(async () => ({})), lastRestartRequired: { value: [] },
}))
vi.mock('@/api/settings-export', () => ({ exportSettings: vi.fn(), importSettings: vi.fn() }))
const VALUES = { 'site.title': 'Test Blog', base_url: 'http://localhost:4700', 'site.description': 'A test site', 'site.locale': '', 'site.date_format': 'short', registration_open: false, invite_ttl_hours: 72 }
beforeEach(() => {
  operator.value = true
  vi.clearAllMocks()
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: VALUES, secrets_set: {} })
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})
describe('GeneralSettings', () => {
  it('keeps operator settings locked and import/export unavailable to an ordinary admin', async () => {
    operator.value = false
    const w = mount(GeneralSettings); await flushPromises()
    expect(w.get('[data-setting-id="base_url"] input').attributes('disabled')).toBeDefined()
    expect(w.find('[data-setting-id="export-import"]').exists()).toBe(false)
    expect(w.find('[data-setting-id="registration_open"]').exists()).toBe(true)
  })
  it('shows the effective Short date style when the stored default is empty', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...VALUES, 'site.date_format': '' }, secrets_set: {} })
    const w = mount(IdentitySettings); await flushPromises()
    expect(w.get('[data-setting-id="site.date_format"]').findComponent(SearchSelect).props('modelValue')).toBe('short')
  })
  it('keeps deployment and registration fields with export/import', async () => {
    const w = mount(GeneralSettings); await flushPromises()
    for (const key of ['base_url', 'registration_open', 'invite_ttl_hours']) expect(w.find(`[data-setting-id="${key}"]`).exists(), key).toBe(true)
    expect(w.find('[data-setting-id="default_role"]').exists()).toBe(false)
    expect(w.find('[data-setting-id="site.title"]').exists()).toBe(false)
    expect(w.find('[data-setting-id="export-import"]').exists()).toBe(true)
  })
  it('shows the server message when a base URL is refused', async () => {
    const reason = 'must be an absolute URL that starts with http:// or https://'
    vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error(`'base_url': ${reason}`))
    const w = mount(GeneralSettings); await flushPromises()
    const input = w.get('[data-setting-id="base_url"] input')
    await input.setValue('example.com')
    await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ base_url: 'example.com' })
    expect(w.get('[data-setting-id="base_url"] [data-description]').text()).toContain(`Not saved: ${reason}`)
    expect(w.get('[data-setting-id="base_url"] [data-description]').text()).not.toContain("'base_url'")
    expect(input.attributes('aria-invalid')).toBe('true')
    expect((input.element as HTMLInputElement).value).toBe('example.com')
  })
  it('shows the stored base URL after saving one with a trailing slash', async () => {
    vi.mocked(patchInstanceSettings).mockResolvedValueOnce({ values: { ...VALUES, base_url: 'https://example.com' }, restart_required: ['base_url'] })
    const w = mount(GeneralSettings); await flushPromises()
    const input = w.get('[data-setting-id="base_url"] input')
    await input.setValue('https://example.com/')
    await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ base_url: 'https://example.com/' })
    expect((input.element as HTMLInputElement).value).toBe('https://example.com')
  })
  it('commits registration immediately and preserves invite bounds', async () => {
    const w = mount(GeneralSettings); await flushPromises()
    await w.get('[data-setting-id="registration_open"] [role="switch"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ registration_open: true })
    expect(w.get('[data-setting-id="invite_ttl_hours"]').findComponent(NumberStepper).props()).toMatchObject({ min: 1, max: 8760 })
  })
  it('saves the whole typed invite lifetime and then shows the saved value', async () => {
    let resolve!: (v: PatchSettingsResponse) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise<PatchSettingsResponse>(r => { resolve = r }))
    const w = mount(GeneralSettings); await flushPromises()
    const input = w.get('[data-setting-id="invite_ttl_hours"] [data-testid="stepper-value"]')
    await input.trigger('focus')
    for (const typed of ['1', '16', '168']) await input.setValue(typed)
    await input.trigger('keydown', { key: 'Enter' })
    resolve({ values: { ...VALUES, invite_ttl_hours: 168 }, restart_required: [] })
    await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(patchInstanceSettings).toHaveBeenCalledWith({ invite_ttl_hours: 168 })
    expect((input.element as HTMLInputElement).value).toBe('168')
  })
  it.each(['0', '-5', 'abc', '100000', '1.5'])('shows an error and saves nothing for invite lifetime %s', async (typed) => {
    const w = mount(GeneralSettings); await flushPromises()
    const row = w.get('[data-setting-id="invite_ttl_hours"]')
    const input = row.get('[data-testid="stepper-value"]')
    await input.trigger('focus')
    await input.setValue(typed)
    await input.trigger('blur'); await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    expect(row.get('[data-description]').text()).toBe('Not saved: enter a whole number from 1 to 8760')
    expect(input.attributes('aria-invalid')).toBe('true')
    expect((input.element as HTMLInputElement).value).toBe(typed)
  })
  it('refreshes a mounted row when import restores its original value', async () => {
    let stored = false
    vi.mocked(getInstanceSettings).mockImplementation(async () => ({
      values: { ...VALUES, registration_open: stored }, secrets_set: {},
    }))
    vi.mocked(patchInstanceSettings).mockImplementation(async () => {
      stored = true
      return { values: { ...VALUES, registration_open: stored }, restart_required: [] }
    })
    vi.mocked(importSettings).mockImplementation(async () => {
      stored = false
      return { imported: 1, skipped_secrets: 0 }
    })

    const w = mount(GeneralSettings)
    await flushPromises()
    const switchSelector = '[data-setting-id="registration_open"] [role="switch"]'
    await w.get(switchSelector).trigger('click')
    await flushPromises()
    expect(w.get(switchSelector).attributes('aria-checked')).toBe('true')

    const file = new File([
      JSON.stringify({ version: 2, exported_at: '2026-01-01T00:00:00Z', settings: { registration_open: 'false' } }),
    ], 'settings.json', { type: 'application/json' })
    const input = w.get('input[type="file"]')
    Object.defineProperty(input.element, 'files', { configurable: true, value: [file] })
    await input.trigger('change')
    await vi.waitFor(() => expect(w.text()).toContain('Confirm import'))
    const confirm = w.findAll('button').find(button => button.text().trim() === 'Confirm import')
    expect(confirm).toBeDefined()
    await confirm!.trigger('click')
    await flushPromises()

    expect(importSettings).toHaveBeenCalledWith(expect.objectContaining({
      settings: { registration_open: 'false' },
    }))
    expect(getInstanceSettings).toHaveBeenCalledTimes(2)
    expect(w.get(switchSelector).attributes('aria-checked')).toBe('false')
  })

  it('commits a text field on Enter', async () => {
    const w = mount(IdentitySettings); await flushPromises()
    const input = w.get('[data-setting-id="site.title"] input')
    await input.setValue('Nightfall Studio')
    await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.title': 'Nightfall Studio' })
  })
  it('offers all four existing date styles', async () => {
    const w = mount(IdentitySettings); await flushPromises()
    expect(w.get('[data-setting-id="site.date_format"]').findComponent(SearchSelect).props('options')).toHaveLength(4)
  })
})
