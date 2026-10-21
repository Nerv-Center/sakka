import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getInstanceSettings, patchInstanceSettings } from '@/api/client'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import BrandingSettings from './BrandingSettings.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  triggerBuild: vi.fn(async () => ({})), lastRestartRequired: { value: [] },
}))
const VALUES = { 'header.logo_url': '/media/site/logo.svg', 'header.logo_position': 'left', 'header.logo_size': 'medium', 'header.show_title': true, 'site.footer_text': '© Test Site', 'site.admin_bar_style': 'floating', 'site.nav_links': JSON.stringify([{ label: 'About', url: '/about', icon: '' }]) }
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: VALUES, secrets_set: {} })
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})
function mountPage() { return mount(BrandingSettings, { global: { stubs: { RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' } } } }) }
describe('BrandingSettings', () => {
  it('owns navigation links directly and keeps the snippets link', async () => {
    const w = mountPage(); await flushPromises()
    for (const key of Object.keys(VALUES).filter(key => key !== 'site.nav_links')) expect(w.find(`[data-setting-id="${key}"]`).exists(), key).toBe(true)
    expect(w.find('a[href="/admin/portal"]').exists()).toBe(false)
    expect(w.get<HTMLInputElement>('[data-setting-id="nav-links"] input').element.value).toBe('About')
    expect(w.get('[data-setting-id="custom-snippets"] a').attributes('href')).toBe('/admin/snippets')
  })
  it('keeps all four logo sizes and commits the empty default value', async () => {
    const w = mountPage(); await flushPromises()
    const segmented = w.get('[data-setting-id="header.logo_size"]').findComponent(SegmentedControl)
    expect(segmented.props('options')).toHaveLength(4)
    await segmented.vm.$emit('update:modelValue', ''); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'header.logo_size': '' })
  })
  it('commits show-title immediately', async () => {
    const w = mountPage(); await flushPromises()
    await w.get('[data-setting-id="header.show_title"] [role="switch"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'header.show_title': false })
  })
  it('selects the floating admin bar the site uses when no style is stored', async () => {
    const { 'site.admin_bar_style': _unset, ...stored } = VALUES
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: stored, secrets_set: {} })
    const w = mountPage(); await flushPromises()
    const row = w.get('[data-setting-id="site.admin_bar_style"]')
    expect(row.findAll('[role="radio"][aria-checked="true"]').map(option => option.text())).toEqual(['Floating'])
    await row.findAll('[role="radio"]').find(option => option.text() === 'Strip')!.trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.admin_bar_style': 'strip' })
  })
})
