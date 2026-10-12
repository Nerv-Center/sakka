import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import AppearanceSettings from './AppearanceSettings.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { getSettings, getInstanceSettings, patchInstanceSettings } from '@/api/client'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(), getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(), lastRestartRequired: { value: [] },
}))
vi.mock('@/settings/rebuild', () => ({ scheduleRebuild: vi.fn() }))
const wrappers: ReturnType<typeof mount>[] = []
async function page() {
  const wrapper = mount(AppearanceSettings, { attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  return wrapper
}
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue({ themes: ['vanilla-base', 'journal'], config: { posts_per_page: null, default_theme: null, show_license_footer: true, show_license_badge: true } } as never)
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: {}, secrets_set: {} })
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: {}, secrets_set: {}, restart_required: [] })
})
afterEach(() => {
  wrappers.splice(0).forEach(wrapper => wrapper.unmount())
  document.body.innerHTML = ''
})

describe('AppearanceSettings', () => {
  it('shows effective defaults without writing settings on load', async () => {
    const wrapper = await page()
    expect(wrapper.get('[data-setting-id="site.posts_per_page"] input').element).toHaveProperty('value', '10')
    expect(wrapper.get('[data-setting-id="site.show_license_footer"] [role="switch"]').attributes('aria-checked')).toBe('true')
    expect(wrapper.get('[data-setting-id="site.show_license_badge"] [role="switch"]').attributes('aria-checked')).toBe('true')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('uses resolved configuration when the raw count is empty and preserves explicit false flags', async () => {
    vi.mocked(getSettings).mockResolvedValue({ themes: ['journal'], config: { posts_per_page: 24, default_theme: 'journal', show_license_footer: false, show_license_badge: false } } as never)
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: { 'site.posts_per_page': '', 'site.show_license_footer': false, 'site.show_license_badge': false }, secrets_set: {} })
    const wrapper = await page()
    expect(wrapper.get('[data-setting-id="site.posts_per_page"] input').element).toHaveProperty('value', '24')
    expect(wrapper.get('[data-setting-id="site.default_theme"]').findComponent(SearchSelect).props('modelValue')).toBe('journal')
    expect(wrapper.get('[data-setting-id="site.show_license_footer"] [role="switch"]').attributes('aria-checked')).toBe('false')
    expect(wrapper.get('[data-setting-id="site.show_license_badge"] [role="switch"]').attributes('disabled')).toBeDefined()
  })

  it('keeps the saved badge preference when the footer is switched off and restored with Undo', async () => {
    const wrapper = await page()
    const footer = wrapper.get('[data-setting-id="site.show_license_footer"]')
    const badge = wrapper.get('[data-setting-id="site.show_license_badge"]')
    await footer.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.show_license_footer': false })
    expect(badge.get('[role="switch"]').attributes('disabled')).toBeDefined()
    expect(badge.get('[role="switch"]').attributes('aria-checked')).toBe('true')
    expect(badge.text()).toContain('preference is kept')
    await footer.get('[data-action="undo"]').trigger('click')
    await flushPromises()
    expect(badge.get('[role="switch"]').attributes('disabled')).toBeUndefined()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(2)
  })

  it('keeps the dependent badge available after a failed footer save, then updates it on Retry', async () => {
    vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error('Save unavailable'))
    const wrapper = await page()
    const footer = wrapper.get('[data-setting-id="site.show_license_footer"]')
    const badge = wrapper.get('[data-setting-id="site.show_license_badge"] [role="switch"]')
    await footer.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(footer.get('[role="switch"]').attributes('aria-checked')).toBe('true')
    expect(badge.attributes('disabled')).toBeUndefined()
    await footer.get('[data-action="retry"]').trigger('click')
    await flushPromises()
    expect(badge.attributes('disabled')).toBeDefined()
  })

  it('offers an explicit built-in site theme and keeps existing unlisted choices visible', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: { 'site.default_theme': 'private-theme' }, secrets_set: {} })
    const wrapper = await page()
    const picker = wrapper.get('[data-setting-id="site.default_theme"]').findComponent(SearchSelect)
    expect(picker.props('options').some(option => option.slug === 'private-theme')).toBe(true)
    expect(picker.props('options').some(option => option.slug === 'vanilla-base')).toBe(true)
    await picker.vm.$emit('update:modelValue', 'vanilla-base')
    await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.default_theme': 'vanilla-base' })
    await wrapper.get('[data-setting-id="site.default_theme"] [data-action="undo"]').trigger('click')
    await flushPromises()
    expect(picker.props('modelValue')).toBe('private-theme')
  })

  it('hides editable fields after failed loading and supports Retry', async () => {
    vi.mocked(getSettings).mockRejectedValueOnce(new Error('Themes unavailable'))
    const wrapper = await page()
    expect(wrapper.find('[data-setting-id="site.default_theme"]').exists()).toBe(false)
    expect(wrapper.get('[role="alert"]').text()).toContain('Themes unavailable')
    await wrapper.get('[data-testid="appearance-load-retry"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-setting-id="site.default_theme"]').exists()).toBe(true)
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
})
