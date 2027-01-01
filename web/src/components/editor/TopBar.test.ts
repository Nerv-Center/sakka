import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'

beforeEach(() => { vi.spyOn(console, 'warn') })
afterEach(() => {
  try { expect(console.warn).not.toHaveBeenCalled() }
  finally { vi.restoreAllMocks() }
})

// listEveryReadablePost + listSpaces are called by useCommandPalette.open() — mock
// so the test doesn't try a real fetch.
vi.mock('@/api/client', () => ({ listSpaces: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn().mockResolvedValue([]) }))
const otherUser = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { windowClosed: ref(false), signedInNow: ref('unknown'), signIn: vi.fn() }
})
vi.mock('@/composables/useOtherUser', () => ({ useOtherUser: () => otherUser }))
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import TopBar from './TopBar.vue'
import { useEditorState } from '@/composables/useEditorState'
import type { SpaceInfo } from '@/api/types'

// Create a test instance of i18n
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/', component: { template: '<div />' } }] })
const globalPlugins = { plugins: [i18n, router] }

function mkSpace(slug: string, space_type: string, name: string = slug): SpaceInfo {
  return {
    slug, name, description: null, theme: null, space_type,
    category_count: 0,
    layout: null, cover: null, cover_remix_id: null,
    visibility: 'public', default_visibility: null, default_license: null,
    backend_name: null, git_remote: null,
  }
}

describe('TopBar while another user is signed in', () => {
  it('offers the sign-in once the window is closed', async () => {
    const wrapper = mount(TopBar, { props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '' }, global: globalPlugins })
    const status = () => wrapper.find('[data-testid="other-user-status"]')
    expect(status().exists()).toBe(false)
    otherUser.windowClosed.value = true
    await flushPromises()
    expect(status().get('[role=status]').text()).toBe('Another user signed in')
    otherUser.windowClosed.value = false
    wrapper.unmount()
  })
})

describe('TopBar — blog mode (default behavior)', () => {
  beforeEach(() => {
    const s = useEditorState()
    s.allSpaces.value = [mkSpace('drafts', 'blog', 'Drafts Blog')]
    s.selectedSpace.value = 'drafts'
  })

  afterEach(() => {
    const s = useEditorState()
    s.allSpaces.value = []
    s.selectedSpace.value = ''
  })

  it('renders slug (not name) in blog mode', () => {
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '2m ago' },
      global: globalPlugins,
    })
    expect(wrapper.find('[data-testid="top-bar-crumb-space"]').text()).toBe('drafts')
    expect(wrapper.text()).toContain('essays')
    expect(wrapper.text()).toContain('borrow')
  })

  it('renders saved-at text', () => {
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '2m ago' },
      global: globalPlugins,
    })
    expect(wrapper.text()).toContain('2m ago')
  })

  it('emits navigate when breadcrumb space clicked in blog mode', async () => {
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '' },
      global: globalPlugins,
    })
    await wrapper.find('[data-testid="top-bar-crumb-space"]').trigger('click')
    expect(wrapper.emitted('navigate')?.[0]).toEqual([{ space: 'drafts' }])
    expect(wrapper.emitted('navigate-space')).toBeFalsy()
  })

  it('clicking the search field opens the command palette', async () => {
    const { useCommandPalette } = await import('@/composables/useCommandPalette')
    const { paletteOpen, close } = useCommandPalette()
    close()
    expect(paletteOpen.value).toBe(false)
    const wrapper = mount(TopBar, {
      props: { space: 'drafts', category: 'essays', slug: 'borrow', savedAt: '' },
      global: globalPlugins,
    })
    await wrapper.find('[data-testid="top-bar-search"]').trigger('click')
    await flushPromises()
    expect(paletteOpen.value).toBe(true)
    close()
  })
})

describe('TopBar — notes mode breadcrumb', () => {
  beforeEach(() => {
    const s = useEditorState()
    s.allSpaces.value = [mkSpace('my-notes', 'notes', 'My Knowledge Base')]
    s.selectedSpace.value = 'my-notes'
  })

  afterEach(() => {
    const s = useEditorState()
    s.allSpaces.value = []
    s.selectedSpace.value = ''
  })

  it('renders space name (not slug) in notes mode', () => {
    const wrapper = mount(TopBar, {
      props: { space: 'my-notes', category: 'general', slug: 'rust-ownership', savedAt: '' },
      global: globalPlugins,
    })
    const spaceCrumb = wrapper.find('[data-testid="top-bar-crumb-space"]')
    expect(spaceCrumb.text()).toBe('My Knowledge Base')
    expect(spaceCrumb.text()).not.toBe('my-notes')
  })

  it('falls back to slug when space not found in allSpaces', () => {
    const s = useEditorState()
    s.allSpaces.value = [] // empty — space not found
    const wrapper = mount(TopBar, {
      props: { space: 'my-notes', category: 'general', slug: 'rust-ownership', savedAt: '' },
      global: globalPlugins,
    })
    expect(wrapper.find('[data-testid="top-bar-crumb-space"]').text()).toBe('my-notes')
  })

  it('emits navigate-space (not navigate) when space clicked in notes mode', async () => {
    const wrapper = mount(TopBar, {
      props: { space: 'my-notes', category: 'general', slug: 'rust-ownership', savedAt: '' },
      global: globalPlugins,
    })
    await wrapper.find('[data-testid="top-bar-crumb-space"]').trigger('click')
    expect(wrapper.emitted('navigate-space')).toBeTruthy()
    expect(wrapper.emitted('navigate')).toBeFalsy()
  })

  it('renders category and slug segments normally in notes mode', () => {
    const wrapper = mount(TopBar, {
      props: { space: 'my-notes', category: 'general', slug: 'rust-ownership', savedAt: '' },
      global: globalPlugins,
    })
    expect(wrapper.find('[data-testid="top-bar-crumb-category"]').text()).toBe('general')
    expect(wrapper.find('[data-testid="top-bar-crumb-slug"]').text()).toBe('rust-ownership')
  })
})
