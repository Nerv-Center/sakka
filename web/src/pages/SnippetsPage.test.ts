import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SnippetsPage from './SnippetsPage.vue'

const api = vi.hoisted(() => ({
  getSettings: vi.fn(),
  patchInstanceSettings: vi.fn(),
  waitForBuild: vi.fn(),
  triggerBuild: vi.fn(),
}))
vi.mock('@/api/client', () => api)
const snippet = { id: 'script-1', name: 'Interaction', type: 'js', code: 'root.dataset.ready = "true"', enabled: true, sort_order: 0 }
async function render(placement?: 'site' | 'pages') {
  api.patchInstanceSettings.mockResolvedValue({ values: {}, restart_required: [], build_id: 'build-7' })
  api.waitForBuild.mockResolvedValue({ status: 'ok', theme_exclusions: [] })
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
describe('snippet type chip', () => {
  // Badge carries the dark and high contrast colours of the named variants.
  it.each([['js', 'amber'], ['css', 'blue']])('draws %s as the %s Badge', async (type, variant) => {
    api.getSettings.mockResolvedValue({ runtime_settings: { 'site.custom_snippets': JSON.stringify([{ ...snippet, type }]) }, config: { allow_custom_js: true } })
    const wrapper = mount(SnippetsPage, { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    await flushPromises()
    const chip = wrapper.findAll('[class*="badge--"]').find(el => el.text() === type)
    expect(chip, type).toBeDefined()
    expect(chip!.classes()).toContain(`badge--${variant}`)
    wrapper.unmount()
  })
})
describe('managed JavaScript placement', () => {
  it('defaults old snippets to Site-wide and persists Selected pages', async () => {
    const wrapper = await render()
    expect(wrapper.find('#snippet-placement').element).toHaveProperty('value', 'site')
    await wrapper.find('#snippet-placement').setValue('pages')
    await button(wrapper, 'Save').trigger('click')
    await button(wrapper, 'Publish').trigger('click'); await flushPromises()
    const saved = JSON.parse(api.patchInstanceSettings.mock.calls[0]![0]['site.custom_snippets'])
    expect(saved[0].placement).toBe('pages')
    expect(saved[0].enabled).toBe(true)
    wrapper.unmount()
  })
  it('converting a selected-pages script to CSS restores Site-wide placement', async () => {
    const wrapper = await render('pages')
    await wrapper.findAll('select')[0]!.setValue('css')
    expect(wrapper.find('#snippet-placement').exists()).toBe(false)
    await button(wrapper, 'Save').trigger('click')
    await button(wrapper, 'Publish').trigger('click'); await flushPromises()
    const saved = JSON.parse(api.patchInstanceSettings.mock.calls[0]![0]['site.custom_snippets'])
    expect(saved[0]).toMatchObject({ type: 'css', placement: 'site' })
    wrapper.unmount()
  })
})

describe('Publish', () => {
  it('waits for the build its save started instead of starting another', async () => {
    const wrapper = await render()
    expect(wrapper.get('[data-testid="publish-state"]').text()).toBe('Published')
    await button(wrapper, 'Save').trigger('click')
    expect(wrapper.get('[data-testid="publish-state"]').text()).toBe('Unpublished changes')
    await button(wrapper, 'Publish').trigger('click'); await flushPromises()

    expect(api.patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(api.waitForBuild).toHaveBeenCalledWith('build-7')
    expect(api.triggerBuild).not.toHaveBeenCalled()
    expect(wrapper.get('[data-testid="publish-state"]').text()).toBe('Published')
    wrapper.unmount()
  })

  it('shows a failed build', async () => {
    const wrapper = await render()
    api.waitForBuild.mockRejectedValueOnce(new Error('Build failed. Check the server logs.'))
    await button(wrapper, 'Save').trigger('click')
    await button(wrapper, 'Publish').trigger('click'); await flushPromises()

    expect(wrapper.text()).toContain('Build failed. Check the server logs.')
    expect(wrapper.get('[data-testid="publish-state"]').text()).toBe('Publish failed. The previous version is still live.')
    wrapper.unmount()
  })

  it('keeps an edit made while the build runs as an unpublished change', async () => {
    const wrapper = await render()
    let finish!: () => void
    api.waitForBuild.mockReturnValueOnce(new Promise(resolve => { finish = () => resolve({ status: 'ok', theme_exclusions: [] }) }))
    await wrapper.get('input[placeholder="Snippet name..."]').setValue('First')
    await button(wrapper, 'Save').trigger('click')
    await button(wrapper, 'Publish').trigger('click'); await flushPromises()

    await wrapper.find('[draggable="true"]').trigger('click')
    await wrapper.get('input[placeholder="Snippet name..."]').setValue('Second')
    await button(wrapper, 'Save').trigger('click')
    finish(); await flushPromises()

    expect(wrapper.get('[data-testid="publish-state"]').text()).toBe('Unpublished changes')
    wrapper.unmount()
  })
})

describe('snippets page with no snippets', () => {
  it('shows the rail icon above one empty line', async () => {
    api.getSettings.mockResolvedValue({ runtime_settings: {}, config: { allow_custom_js: true } })
    const wrapper = mount(SnippetsPage, { global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' } },
    } })
    await flushPromises()
    expect(wrapper.text()).toContain('No snippets yet.')
    expect(wrapper.find('.i-carbon-terminal.text-3xl').exists()).toBe(true)
    wrapper.unmount()
  })
})
