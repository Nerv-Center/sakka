import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo } from '@/api/types'
import SpaceNavigationSurface from './SpaceNavigationSurface.vue'
import { HttpError } from '@/api/http-error'

const api = vi.hoisted(() => ({ getSpaceNavigation: vi.fn(), getNavigationCatalog: vi.fn(), saveSpaceNavigation: vi.fn(), publishSpaceNavigation: vi.fn(), getNavigationPublication: vi.fn(), previewSpaceNavigation: vi.fn() }))
vi.mock('@/api/space-navigation', () => api)
vi.mock('vue-router', () => ({ onBeforeRouteLeave: vi.fn(), onBeforeRouteUpdate: vi.fn() }))
vi.mock('@/api/client', () => ({}))
const scope = { slug: 'news', name: 'News', space_type: 'blog' } as SpaceInfo
const draft = () => ({ version: 1, menus: { header: [{ id: 'home', label: 'Home', target: { kind: 'portal', scope: { kind: 'this_space' } }, section_id: null, new_tab: false, icon: null }] } })
const state = () => ({ space: 'news', revision: 1, published_revision: null, publication: null, draft: draft() })
beforeEach(() => {
  api.getSpaceNavigation.mockResolvedValue(state())
  api.getNavigationCatalog.mockResolvedValue({ slots: [{ id: 'header', label: 'Header' }, { id: 'footer', label: 'Footer' }], theme: 'editorial' })
  api.saveSpaceNavigation.mockImplementation(async (_space, value, revision) => ({ ...state(), draft: value, revision: revision + 1 }))
  api.publishSpaceNavigation.mockResolvedValue({ id: 'job', revision: 2, status: 'succeeded' })
  api.previewSpaceNavigation.mockResolvedValue({ token: 'preview' })
})
afterEach(() => { vi.useRealTimers(); vi.clearAllMocks() })
const render = () => mount(SpaceNavigationSurface, { props: { scope, canCustomize: true }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { DestinationField: true, DestinationPicker: true } } })
it('saves and publishes scoped navigation independently of later edits', async () => {
  const wrapper = render()
  try {
    await flushPromises()
    await wrapper.get('input').setValue('Portal')
    await wrapper.get('[data-testid=publish-navigation]').trigger('click'); await flushPromises()
    expect(api.publishSpaceNavigation).not.toHaveBeenCalled()
    await wrapper.get('[data-testid=save-navigation]').trigger('click'); await flushPromises()
    expect(api.saveSpaceNavigation).toHaveBeenCalledWith('news', expect.objectContaining({ menus: { header: [expect.objectContaining({ label: 'Portal' })] } }), 1)
    await wrapper.get('[data-testid=publish-navigation]').trigger('click'); await flushPromises()
    expect(api.publishSpaceNavigation).toHaveBeenCalledWith('news', 2, expect.any(String))
    expect(api.saveSpaceNavigation).toHaveBeenCalledTimes(1)
  } finally { wrapper.unmount() }
})
it('retains edits after a permission denial and locks the workspace', async () => {
  const wrapper = render()
  try {
    await flushPromises(); await wrapper.get('input').setValue('Keep this label')
    api.saveSpaceNavigation.mockRejectedValueOnce(new HttpError('Customization disabled', 403))
    await wrapper.get('[data-testid=save-navigation]').trigger('click'); await flushPromises()
    expect(wrapper.emitted('permission-denied')).toHaveLength(1)
    await wrapper.setProps({ canCustomize: false })
    expect(wrapper.get('input').element.value).toBe('Keep this label')
    expect(wrapper.get('fieldset').attributes('disabled')).toBeDefined()
  } finally { wrapper.unmount() }
})
it('keeps one preview in flight and then sends only the newest menu', async () => {
  vi.useFakeTimers()
  const answers: ((value: { token: string }) => void)[] = []
  api.previewSpaceNavigation.mockImplementation(() => new Promise(resolve => { answers.push(resolve) }))
  const wrapper = render()
  try {
    await vi.advanceTimersByTimeAsync(450)
    expect(api.previewSpaceNavigation).toHaveBeenCalledTimes(1)
    for (const label of ['Second', 'Third']) {
      await wrapper.get('input').setValue(label)
      await vi.advanceTimersByTimeAsync(450)
    }
    expect(api.previewSpaceNavigation).toHaveBeenCalledTimes(1)
    answers[0]!({ token: 'stale' }); await vi.advanceTimersByTimeAsync(0)
    expect(wrapper.find('iframe').exists()).toBe(false)
    expect(api.previewSpaceNavigation).toHaveBeenCalledTimes(2)
    expect(api.previewSpaceNavigation.mock.calls[1]![1].menus.header[0].label).toBe('Third')
    answers[1]!({ token: 'current' }); await vi.advanceTimersByTimeAsync(0)
    expect(wrapper.get('iframe').attributes('src')).toBe('/api/preview/html/current')
  } finally { wrapper.unmount() }
})
