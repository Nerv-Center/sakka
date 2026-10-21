import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { routeLocationKey } from 'vue-router'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo } from '@/api/types'
import PortalSurface from './PortalSurface.vue'
import { HttpError } from '@/api/http-error'

const api = vi.hoisted(() => ({ getPortalEditor: vi.fn(), getPortalCatalog: vi.fn(), savePortalDraft: vi.fn(), publishPortal: vi.fn(), getPortalPublication: vi.fn(), previewPortal: vi.fn() }))
vi.mock('@/api/space-portals', () => api)
vi.mock('vue-router', async importOriginal => ({ ...await importOriginal<typeof import('vue-router')>(), onBeforeRouteLeave: vi.fn(), onBeforeRouteUpdate: vi.fn() }))
// A space administrator must never need an instance-wide inventory or settings request.
vi.mock('@/api/client', () => ({}))
const space = { slug: 'news', name: 'News', space_type: 'blog' } as SpaceInfo
const draft = () => ({ document: { version: 2, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false,
  sections: [{ id: 'intro', name: 'Intro', type: 'text', title: 'Welcome', body: '<p>News</p>', style: '', reveal: 'none', css: '', css_enabled: false, script: null, script_enabled: false,
    band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' } }] } })
const state = () => ({ space: 'news', public_url: '/blogs/news/', revision: 0, published_revision: null, publication: null, draft: draft() })
beforeEach(() => {
  vi.spyOn(console, 'warn')
  api.getPortalEditor.mockResolvedValue(state())
  api.getPortalCatalog.mockResolvedValue({ types: [], spaces: [{ slug: 'news', name: 'News' }], posts: [], themes: [], styles: {}, snippets: [], allow_custom_js: false, theme: 'vanilla-base', name: 'News' })
  api.savePortalDraft.mockImplementation(async (_space, value, revision) => ({ ...state(), draft: value, revision: revision + 1 }))
  api.publishPortal.mockResolvedValue({ id: 'operation', status: 'succeeded', revision: 1 })
  api.previewPortal.mockResolvedValue({ token: 'portal-preview' })
})
afterEach(() => {
  try {
    expect(vi.mocked(console.warn).mock.calls.filter(([message]) => /Failed to resolve component: router-?link/i.test(String(message)))).toEqual([])
  } finally { vi.restoreAllMocks(); vi.clearAllMocks() }
})
async function render(scope = space, canCustomize = true, hash = '') {
  const wrapper = mount(PortalSurface, { props: { scope, canCustomize }, global: {
    provide: { [routeLocationKey as symbol]: { hash, fullPath: `/s/news/portal${hash}` } },
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { SectionFields: true, BaseModal: true, RouterLink: RouterLinkStub },
  } })
  await flushPromises()
  return wrapper
}
describe('space Portal workspace', () => {
  it('highlights the section workspace when opened from a field search', async () => {
    const scroll = vi.spyOn(HTMLElement.prototype, 'scrollIntoView').mockImplementation(() => {})
    const wrapper = await render(space, true, '#sections')
    try {
      expect(wrapper.get('[data-setting-id=sections]').classes()).toContain('setting-highlight')
      expect(scroll).toHaveBeenCalled()
    } finally { wrapper.unmount() }
  })
  it('saves privately and publishes the saved revision through scoped endpoints', async () => {
    const wrapper = await render()
    try {
      expect(api.getPortalEditor).toHaveBeenCalledWith('news')
      expect(wrapper.text()).toContain('/blogs/news/')
      await wrapper.get('input').setValue('Updated intro')
      await wrapper.get('[data-testid="save-draft"]').trigger('click'); await flushPromises()
      expect(api.savePortalDraft).toHaveBeenLastCalledWith('news', expect.objectContaining({ document: expect.objectContaining({ sections: [expect.objectContaining({ name: 'Updated intro' })] }) }), 0)
      expect(api.publishPortal).not.toHaveBeenCalled()
      await wrapper.get('[data-testid="publish-page"]').trigger('click'); await flushPromises()
      expect(api.publishPortal).toHaveBeenCalledWith('news', 2, expect.any(String))
    } finally { wrapper.unmount() }
  })
  it('retains the input and refreshes permissions when a save is denied', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input').setValue('Keep this work')
      api.savePortalDraft.mockRejectedValueOnce(new HttpError('Restricted', 403))
      await wrapper.get('[data-testid="save-draft"]').trigger('click'); await flushPromises()
      expect(wrapper.emitted('permission-denied')).toHaveLength(1)
      await wrapper.setProps({ canCustomize: false })
      expect(wrapper.get('input').element.value).toBe('Keep this work')
      expect(wrapper.get('[data-testid="save-draft"]').attributes('disabled')).toBeDefined()
      expect(wrapper.text()).toContain('Restricted')
      expect(wrapper.get('[role="alert"]').text()).toContain('Restricted')
    } finally { wrapper.unmount() }
  })
  it('names the instance policy when a space admin may not customize the Portal', async () => {
    const wrapper = await render(space, false)
    try {
      expect(wrapper.text()).toContain('Customization is managed by the instance administrator.')
      expect(wrapper.text()).not.toContain('You need space-admin access')
    } finally { wrapper.unmount() }
  })
  it('does not fetch a locked or non-blog Portal', async () => {
    for (const [scope, allowed] of [[space, false], [{ ...space, space_type: 'wiki' }, true]] as const) {
      const wrapper = await render(scope, allowed)
      expect(wrapper.find('[data-testid="save-draft"]').exists()).toBe(false)
      wrapper.unmount()
    }
    expect(api.getPortalEditor).not.toHaveBeenCalled()
  })
  it('retries load failures and keeps the preview isolated', async () => {
    api.getPortalEditor.mockRejectedValueOnce(new Error('Offline'))
    const wrapper = await render()
    try {
      expect(wrapper.text()).toContain('Offline')
      await wrapper.findAll('button').find(b => b.text() === 'Retry')!.trigger('click'); await flushPromises()
      await wrapper.get('button[aria-label="Refresh preview"]').trigger('click'); await flushPromises()
      expect(api.previewPortal).toHaveBeenCalledWith('news', draft(), false)
      expect(wrapper.get('iframe').attributes('sandbox')).toBe('allow-scripts')
      expect(wrapper.get('iframe').attributes('src')).toBe('/api/preview/html/portal-preview')
    } finally { wrapper.unmount() }
  })
})
