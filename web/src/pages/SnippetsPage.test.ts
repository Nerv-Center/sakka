import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SnippetsPage from './SnippetsPage.vue'

const api = vi.hoisted(() => ({ getSettings: vi.fn(), updateSettings: vi.fn().mockResolvedValue({}), triggerBuild: vi.fn().mockResolvedValue({}) }))
vi.mock('@/api/client', () => api)
const snippet = { id: 'script-1', name: 'Interaction', type: 'js', code: 'root.dataset.ready = "true"', enabled: true, sort_order: 0 }
async function render(placement?: 'site' | 'pages') {
  api.getSettings.mockResolvedValue({ runtime_settings: { 'site.custom_snippets': JSON.stringify([{ ...snippet, ...(placement ? { placement } : {}) }]) }, config: { allow_custom_js: true } })
  const wrapper = mount(SnippetsPage, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' } },
  } })
  await flushPromises()
  await wrapper.find('[draggable="true"]').trigger('click')
  return wrapper
}
function button(wrapper: Awaited<ReturnType<typeof render>>, text: string) { return wrapper.findAll('button').find(b => b.text() === text)! }
afterEach(() => { vi.clearAllMocks() })
describe('managed JavaScript placement', () => {
  it('defaults old snippets to Site-wide and persists Selected pages', async () => {
    const wrapper = await render()
    expect(wrapper.find('#snippet-placement').element).toHaveProperty('value', 'site')
    await wrapper.find('#snippet-placement').setValue('pages')
    await button(wrapper, 'Save').trigger('click')
    await button(wrapper, 'Save & Build').trigger('click'); await flushPromises()
    const saved = JSON.parse(api.updateSettings.mock.calls[0]![0].custom_snippets)
    expect(saved[0].placement).toBe('pages')
    expect(saved[0].enabled).toBe(true)
    wrapper.unmount()
  })
  it('converting a selected-pages script to CSS restores Site-wide placement', async () => {
    const wrapper = await render('pages')
    await wrapper.findAll('select')[0]!.setValue('css')
    expect(wrapper.find('#snippet-placement').exists()).toBe(false)
    await button(wrapper, 'Save').trigger('click')
    await button(wrapper, 'Save & Build').trigger('click'); await flushPromises()
    const saved = JSON.parse(api.updateSettings.mock.calls[0]![0].custom_snippets)
    expect(saved[0]).toMatchObject({ type: 'css', placement: 'site' })
    wrapper.unmount()
  })
})
