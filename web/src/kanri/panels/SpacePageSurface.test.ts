import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo } from '@/api/types'
import SpacePageSurface from './SpacePageSurface.vue'

const api = vi.hoisted(() => ({ getSpacePageEditor: vi.fn(), getSpacePageCatalog: vi.fn(), saveSpacePage: vi.fn(), publishSpacePage: vi.fn(), getSpacePagePublication: vi.fn(), previewSpacePage: vi.fn() }))
vi.mock('@/api/space-pages', () => api)
vi.mock('vue-router', () => ({ onBeforeRouteLeave: vi.fn(), onBeforeRouteUpdate: vi.fn() }))
vi.mock('@/api/client', () => ({}))
const scope = { slug: 'news', name: 'News', space_type: 'blog' } as SpaceInfo
const draft = () => ({ title: 'Characters', slug: 'characters', sidebar: 'inherit', document: { version: 3, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false, sections: [] } })
const state = () => ({ key: 'page-key', space: 'news', public_url: '/blogs/news/characters/', revision: 1, published_revision: null, publication: null, draft: draft() })
beforeEach(() => {
  api.getSpacePageEditor.mockResolvedValue(state())
  api.getSpacePageCatalog.mockResolvedValue({ types: [], spaces: [{ slug: 'news', name: 'News' }], posts: [], themes: [], styles: {}, snippets: [], allow_custom_js: false, theme: 'editorial', name: 'News' })
  api.saveSpacePage.mockImplementation(async (_space, _key, value, revision) => ({ ...state(), draft: value, revision: revision + 1 }))
  api.publishSpacePage.mockResolvedValue({ id: 'job', revision: 2, status: 'succeeded' })
  api.previewSpacePage.mockResolvedValue({ token: 'preview' })
})
afterEach(() => vi.clearAllMocks())
it('uses inherited theme, an editable local path and only explicit draft saving', async () => {
  const wrapper = mount(SpacePageSurface, { props: { scope, pageKey: 'page-key', canCustomize: true }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { SectionFields: true, BaseModal: true, RouterLink: true } } })
  try {
    await flushPromises()
    expect(api.getSpacePageEditor).toHaveBeenCalledWith('news', 'page-key')
    expect(wrapper.text()).toContain('From News')
    await wrapper.get('input[aria-label="URL path"]').setValue('cast')
    await wrapper.get('[data-testid="publish-page"]').trigger('click'); await flushPromises()
    expect(api.publishSpacePage).not.toHaveBeenCalled()
    expect(api.saveSpacePage).not.toHaveBeenCalled()
    await wrapper.get('[data-testid="save-draft"]').trigger('click'); await flushPromises()
    expect(api.saveSpacePage).toHaveBeenCalledWith('news', 'page-key', expect.objectContaining({ slug: 'cast', document: expect.objectContaining({ theme: null, space: null }) }), 1)
    await wrapper.get('[data-testid="publish-page"]').trigger('click'); await flushPromises()
    expect(api.publishSpacePage).toHaveBeenCalledWith('news', 'page-key', 2, expect.any(String))
    expect(api.saveSpacePage).toHaveBeenCalledTimes(1)
  } finally { wrapper.unmount() }
})
