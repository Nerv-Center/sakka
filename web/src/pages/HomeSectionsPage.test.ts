import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getHomeSections: vi.fn(),
  getPortalConfig: vi.fn(),
  listSpaces: vi.fn(),
  listAllPosts: vi.fn(),
  getSettings: vi.fn(),
  getHeroStyles: vi.fn(),
  previewHomeSections: vi.fn(),
  updatePortalConfig: vi.fn(),
  triggerBuild: vi.fn(),
}))

import {
  getHomeSections, getPortalConfig, listSpaces, listAllPosts, getSettings, getHeroStyles,
  updatePortalConfig, triggerBuild, previewHomeSections,
} from '@/api/client'
import HomeSectionsPage from './HomeSectionsPage.vue'

const HERO_SECTION_TYPES = [
  {
    name: 'hero',
    label: 'Hero',
    fields: [
      { name: 'source', label: 'Post source', field_type: 'select', default: 'spaces', options: ['spaces', 'recent'] },
      { name: 'hero_style', label: 'Hero style', field_type: 'hero_style', default: 'focus' },
      { name: 'decorator', label: 'Decorator', field_type: 'hero_decorator', default: '' },
      { name: 'limit', label: 'Item count', field_type: 'number', default: 5 },
    ],
  },
]

function makePortalConfig() {
  return {
    nav_links: [{ label: 'About', url: '/about', icon: '' }],
    header: { logo_url: '', logo_position: 'left', logo_size: 'medium', show_title: 'true' },
    footer: { text: 'Custom footer' },
  }
}

async function mountPage() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/', component: { template: '<div/>' } }],
  })

  vi.mocked(getSettings).mockResolvedValue({ config: { default_theme: 'vanilla-base' } } as never)
  vi.mocked(getHomeSections).mockResolvedValue({
    sections: [{ type: 'hero', source: 'spaces' }],
    types: HERO_SECTION_TYPES,
    layout_fields: [],
  } as never)
  vi.mocked(getPortalConfig).mockResolvedValue(makePortalConfig() as never)
  vi.mocked(listSpaces).mockResolvedValue([
    { slug: 'blog', name: 'My Blog', description: 'A blog', space_type: 'blog', visibility: 'public', layout: null, sections: null, theme: null },
  ] as never)
  vi.mocked(listAllPosts).mockResolvedValue([
    { title: 'Post One', summary: 'Summary', date: '2026-01-01', slug: 'post-one', space: 'blog', category: 'news', tags: ['tech'], draft: false, publish_at: null, visibility: 'public', sticky: false, cover: null },
  ] as never)
  vi.mocked(getHeroStyles).mockResolvedValue([['focus', 'focus'], ['carousel', 'carousel']])
  vi.mocked(updatePortalConfig).mockResolvedValue(undefined as never)
  vi.mocked(triggerBuild).mockResolvedValue(undefined as never)

  const wrapper = mount(HomeSectionsPage, {
    global: {
      plugins: [router],
      stubs: {
        // Stub heavy child components so we test shell behaviour only.
        SectionsEditor: {
          name: 'SectionsEditor',
          template: '<div data-testid="sections-editor-stub" />',
          props: ['scope', 'modelValue', 'sectionTypes', 'layoutFields', 'posts', 'spaces',
            'heroModes', 'theme', 'brand', 'previewHeader', 'previewFooter'],
          emits: ['update:modelValue'],
        },
      },
    },
  })
  await flushPromises()
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
    ok: true,
    json: async () => ({ token: 'tok' }),
  }))
})

afterEach(() => { vi.restoreAllMocks() })

describe('HomeSectionsPage — sections and preview ownership', () => {
  it.each([
    ['preview-token', '/api/preview/html/preview-token'],
    ['preview/token?#', '/api/preview/html/preview%2Ftoken%3F%23'],
  ])('opens server preview at the returned token URL: %s', async (token, url) => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    vi.mocked(previewHomeSections).mockResolvedValue({ token })
    const wrapper = await mountPage()
    await wrapper.findAll('.preview-action')[0]!.trigger('click')
    await flushPromises()
    expect(open).toHaveBeenCalledWith(url, '_blank')
  })

  it('opens the sections editor without a redundant tab row or migration notice', async () => {
    const wrapper = await mountPage()
    expect(wrapper.find('.editor-tabs').exists()).toBe(false)
    expect(wrapper.find('.branding-moved-link').exists()).toBe(false)
    expect(wrapper.find('[data-testid="sections-editor-stub"]').exists()).toBe(true)
  })

  it('passes :scope="null" to SectionsEditor', async () => {
    const wrapper = await mountPage()
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    expect(se.exists()).toBe(true)
    expect(se.props('scope')).toBeNull()
  })

  it('passes sections v-model, sectionTypes, posts, spaces, heroModes, theme, brand to SectionsEditor', async () => {
    const wrapper = await mountPage()
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    expect(se.props('modelValue')).toEqual([{ type: 'hero', source: 'spaces' }])
    expect(se.props('sectionTypes')).toHaveLength(1)
    expect(se.props('posts')).toHaveLength(1)
    expect(se.props('spaces')).toHaveLength(1)
    expect(se.props('heroModes')).toEqual({ focus: 'focus', carousel: 'carousel' })
    expect(se.props('theme')).toBe('vanilla-base')
    expect(se.props('brand')).toBe('Homepage')
  })

  it('passes previewHeader and previewFooter (non-empty when showHeader/Footer are true)', async () => {
    const wrapper = await mountPage()
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    // Both defaults are true so both chrome strings should be non-empty.
    expect(typeof se.props('previewHeader')).toBe('string')
    expect((se.props('previewHeader') as string).length).toBeGreaterThan(0)
    expect(typeof se.props('previewFooter')).toBe('string')
    expect((se.props('previewFooter') as string).length).toBeGreaterThan(0)
  })

  it('previewHeader contains site-header markup', async () => {
    const wrapper = await mountPage()
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    expect(se.props('previewHeader')).toContain('site-header')
    expect(se.props('previewHeader')).toContain('Homepage Preview')
  })

  it('previewFooter contains site-footer markup with custom text', async () => {
    const wrapper = await mountPage()
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    // makePortalConfig sets footer.text = 'Custom footer'
    expect(se.props('previewFooter')).toContain('site-footer')
    expect(se.props('previewFooter')).toContain('Custom footer')
  })

  it('reads saved navigation links for the preview without owning their editor', async () => {
    const wrapper = await mountPage()
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    expect(se.props('previewHeader')).toContain('href="/about"')
    expect(se.props('previewHeader')).toContain('About')
    expect(wrapper.find('.nav-link-list').exists()).toBe(false)
  })

  it('preview-only toggles do not enable Save', async () => {
    const wrapper = await mountPage()
    await wrapper.find('.preview-toggle').trigger('click')
    expect(wrapper.find('.btn-primary').attributes('disabled')).toBeDefined()
  })

  it('save is disabled when not dirty', async () => {
    const wrapper = await mountPage()
    const saveBtn = wrapper.find('.btn-primary')
    expect(saveBtn.attributes('disabled')).toBeDefined()
  })

  it('save round-trip: calls updatePortalConfig + triggerBuild', async () => {
    const wrapper = await mountPage()

    // Make it dirty by simulating a section update from SectionsEditor (v-model emit).
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    await se.vm.$emit('update:modelValue', [
      { type: 'hero', source: 'spaces' },
      { type: 'text', title: 'New section' },
    ])
    await flushPromises()

    const saveBtn = wrapper.find('.btn-primary')
    expect(saveBtn.attributes('disabled')).toBeUndefined()

    await saveBtn.trigger('click')
    await flushPromises()

    expect(vi.mocked(updatePortalConfig)).toHaveBeenCalledTimes(1)
    expect(vi.mocked(updatePortalConfig)).toHaveBeenCalledWith(
      expect.objectContaining({ sections: expect.arrayContaining([expect.objectContaining({ type: 'hero' })]) }),
    )
    expect(vi.mocked(triggerBuild)).toHaveBeenCalledTimes(1)
  })

  it('save sends only sections so stale Portal previews cannot overwrite Branding', async () => {
    const wrapper = await mountPage()

    // Make dirty by mutating section list.
    const se = wrapper.findComponent({ name: 'SectionsEditor' })
    await se.vm.$emit('update:modelValue', [{ type: 'text' }])
    await flushPromises()

    await wrapper.find('.btn-primary').trigger('click')
    await flushPromises()

    const call = vi.mocked(updatePortalConfig).mock.calls[0]![0] as Record<string, unknown>
    expect(call).not.toHaveProperty('nav_links')
    expect(call).toHaveProperty('sections')
    expect(call).not.toHaveProperty('header')
    expect(call).not.toHaveProperty('footer')
    expect(Object.keys(call).sort()).toEqual(['sections'])
  })
})
