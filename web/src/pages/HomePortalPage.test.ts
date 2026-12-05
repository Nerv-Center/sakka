import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { defineComponent, h } from 'vue'
import en from '@/i18n/locales/en.json'
import { useDestinationOwner } from '@/components/navigation/destination-context'
import HomePortalPage from './HomePortalPage.vue'

const api = vi.hoisted(() => ({ getHomePortalEditor: vi.fn(), getHomePortalCatalog: vi.fn(), saveHomePortalDraft: vi.fn(), publishHomePortal: vi.fn(), getHomePortalPublication: vi.fn(), previewHomePortal: vi.fn() }))
vi.mock('@/api/home-portal', () => api)
vi.mock('vue-router', async importOriginal => ({ ...await importOriginal<typeof import('vue-router')>(), onBeforeRouteLeave: vi.fn(), onBeforeRouteUpdate: vi.fn() }))

const band = { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }
const draft = () => ({ document: { version: 3, theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false,
  sections: [{ id: 'latest', name: 'Latest', type: 'posts', title: '', source: 'recent', space: null, count: 6, slugs: [], pagination: false,
    presentation: { kind: 'cards', layout: 'cards' }, allocation: 'independent', style: '', reveal: 'none', css: '', css_enabled: false, script: null, script_enabled: false, band }] } })
const state = () => ({ public_url: '/', revision: 0, published_revision: null, publication: null, draft: draft() })
const postsType = { name: 'posts', label: 'Posts', fields: [{ name: 'title', label: 'Title' }, { name: 'pagination', label: 'Pagination' }] }

// Records what the workspace hands the section fields: the props and the
// destination owner it provides.
const SectionFieldsProbe = defineComponent({
  name: 'SectionFields',
  props: { section: Object, defaultSpace: String, definition: Object },
  setup(props) {
    const owner = useDestinationOwner()
    return () => h('div', {
      'data-testid': 'section-fields',
      'data-default-space': String(props.defaultSpace),
      'data-owner': String(owner?.value),
      'data-fields': ((props.definition?.fields ?? []) as { name: string }[]).map(field => field.name).join(','),
    })
  },
})

beforeEach(() => {
  api.getHomePortalEditor.mockResolvedValue(state())
  api.getHomePortalCatalog.mockResolvedValue({ types: [postsType], spaces: [{ slug: 'news', name: 'News' }], posts: [], categories: [], themes: [{ slug: 'vanilla-base', name: 'Vanilla' }], styles: {}, snippets: [], allow_custom_js: false, theme: 'vanilla-base', name: 'Site' })
  api.saveHomePortalDraft.mockImplementation(async (value, revision) => ({ ...state(), draft: value, revision: revision + 1 }))
  api.publishHomePortal.mockResolvedValue({ id: 'operation', status: 'succeeded', revision: 1, details: null })
  api.previewHomePortal.mockResolvedValue({ token: 'home-preview' })
})
afterEach(() => { vi.clearAllMocks() })

async function render() {
  const wrapper = mount(HomePortalPage, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { SectionFields: SectionFieldsProbe, BaseModal: true, RouterLink: RouterLinkStub },
  } })
  await flushPromises()
  return wrapper
}

describe('home Portal page', () => {
  it('loads the home Portal and its catalog through the home client', async () => {
    const wrapper = await render()
    try {
      expect(api.getHomePortalEditor).toHaveBeenCalledTimes(1)
      expect(api.getHomePortalCatalog).toHaveBeenCalledTimes(1)
      expect(wrapper.get('h1').text()).toBe('Portal')
      expect(wrapper.findComponent(RouterLinkStub).exists()).toBe(false)
      expect(wrapper.find('.back').exists()).toBe(false)
    } finally { wrapper.unmount() }
  })

  it('saves a draft with the revision, then publishes it', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input').setValue('Newest posts')
      await wrapper.get('[data-testid="save-draft"]').trigger('click'); await flushPromises()
      expect(api.saveHomePortalDraft).toHaveBeenLastCalledWith(expect.objectContaining({ document: expect.objectContaining({ sections: [expect.objectContaining({ name: 'Newest posts' })] }) }), 0)
      expect(api.publishHomePortal).not.toHaveBeenCalled()
      await wrapper.get('[data-testid="publish-page"]').trigger('click'); await flushPromises()
      expect(api.publishHomePortal).toHaveBeenCalledWith(2, expect.any(String))
    } finally { wrapper.unmount() }
  })

  it('gives a posts section no pagination field and no space of its own', async () => {
    const wrapper = await render()
    try {
      const fields = wrapper.get('[data-testid="section-fields"]')
      expect(fields.attributes('data-fields')).toBe('title')
      expect(fields.attributes('data-default-space')).toBe('undefined')
      expect(fields.attributes('data-owner')).toBe('undefined')
    } finally { wrapper.unmount() }
  })

  it('shows the theme read-only and offers no space choice in Portal settings', async () => {
    const wrapper = await render()
    try {
      await wrapper.findAll('button').find(button => button.text() === 'Portal settings')!.trigger('click')
      const labels = wrapper.findAll('label.field')
      expect(labels.some(label => label.find('span').text() === 'Space')).toBe(false)
      const theme = labels.find(label => label.find('span').text() === 'Theme')!
      expect(theme.find('select').exists()).toBe(false)
      expect(theme.get('input').attributes('readonly')).toBeDefined()
      expect(theme.get('input').element.value).toBe('vanilla-base')
    } finally { wrapper.unmount() }
  })
})
