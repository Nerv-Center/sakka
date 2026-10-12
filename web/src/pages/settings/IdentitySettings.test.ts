import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import IdentitySettings from './IdentitySettings.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { getInstanceSettings, patchInstanceSettings } from '@/api/client'
import { useLocale } from '@/composables/useLocale'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  lastRestartRequired: { value: [] },
}))
vi.mock('@/settings/rebuild', () => ({ scheduleRebuild: vi.fn() }))
const values = { 'site.title': 'Example site', 'site.description': 'A small publication.', 'site.locale': 'da-DK', 'site.date_format': 'short' }
const wrappers: ReturnType<typeof mount>[] = []
async function page() {
  const wrapper = mount(IdentitySettings, { attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  return wrapper
}
const example = (locale: string, month: 'numeric' | 'short' | 'long') => new Date('2026-02-19T00:00').toLocaleDateString(locale, { year: 'numeric', month, day: 'numeric' })
beforeEach(() => {
  vi.clearAllMocks()
  useLocale().setLocale(null)
  useLocale().setDateFormat('short')
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...values }, secrets_set: {} })
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: { ...values }, secrets_set: {}, restart_required: [] })
})
afterEach(() => {
  wrappers.splice(0).forEach(wrapper => wrapper.unmount())
  document.body.innerHTML = ''
})

describe('IdentitySettings', () => {
  it('formats every date-style example using the saved locale', async () => {
    const wrapper = await page()
    const picker = wrapper.get('[data-setting-id="site.date_format"]').findComponent(SearchSelect)
    expect(picker.props('options')).toEqual([
      { slug: 'short', name: 'Short', example: example('da-DK', 'short') },
      { slug: 'long', name: 'Long', example: example('da-DK', 'long') },
      { slug: 'numeric', name: 'Numeric', example: example('da-DK', 'numeric') },
      { slug: 'iso', name: 'ISO', example: '2026-02-19' },
    ])
    expect(wrapper.get('[data-testid="identity-date-example"]').text()).toBe(example('da-DK', 'short'))
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('updates the date example after a successful locale save and restores it on Undo', async () => {
    const wrapper = await page()
    const row = wrapper.get('[data-setting-id="site.locale"]')
    await row.findComponent(SearchSelect).vm.$emit('update:modelValue', 'ja-JP')
    await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.locale': 'ja-JP' })
    expect(wrapper.get('[data-testid="identity-date-example"]').text()).toBe(example('ja-JP', 'short'))
    await row.get('[data-action="undo"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid="identity-date-example"]').text()).toBe(example('da-DK', 'short'))
  })

  it('keeps the saved preview when a selection fails and updates it after Retry', async () => {
    vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error('Cannot save format'))
    const wrapper = await page()
    const row = wrapper.get('[data-setting-id="site.date_format"]')
    await row.findComponent(SearchSelect).vm.$emit('update:modelValue', 'iso')
    await flushPromises()
    expect(row.text()).toContain('Cannot save format')
    expect(row.findComponent(SearchSelect).props('modelValue')).toBe('short')
    expect(wrapper.get('[data-testid="identity-date-example"]').text()).toBe(example('da-DK', 'short'))
    await row.get('[data-action="retry"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid="identity-date-example"]').text()).toBe('2026-02-19')
  })

  it('explains Auto and keeps language names separate from example dates', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...values, 'site.locale': '' }, secrets_set: {} })
    const wrapper = await page()
    expect(wrapper.get('[data-testid="identity-format-preview"]').text()).toContain('your browser')
    const options = wrapper.get('[data-setting-id="site.locale"]').findComponent(SearchSelect).props('options')
    expect(options.find(option => option.slug === 'da-DK')?.name).toBe('Dansk')
  })

  it('does not expose blank editable fields when loading fails and supports Retry', async () => {
    vi.mocked(getInstanceSettings).mockRejectedValueOnce(new Error('Settings unavailable'))
    const wrapper = await page()
    expect(wrapper.find('[data-setting-id="site.title"]').exists()).toBe(false)
    expect(wrapper.get('[role="alert"]').text()).toContain('Settings unavailable')
    await wrapper.get('[data-testid="identity-load-retry"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-setting-id="site.title"] input').element).toHaveProperty('value', 'Example site')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('keeps a failed text draft for Retry without saving other fields', async () => {
    vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error('Title unavailable'))
    const wrapper = await page()
    const row = wrapper.get('[data-setting-id="site.title"]')
    await row.get('input').setValue('Changed title')
    await row.get('input').trigger('blur')
    await flushPromises()
    expect(row.get('input').element).toHaveProperty('value', 'Changed title')
    await row.get('[data-action="retry"]').trigger('click')
    await flushPromises()
    expect(patchInstanceSettings).toHaveBeenNthCalledWith(2, { 'site.title': 'Changed title' })
  })
})
