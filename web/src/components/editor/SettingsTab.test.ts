import { describe, it, expect, beforeEach, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import SettingsTab from './SettingsTab.vue'
import { useEditorState } from '@/composables/useEditorState'
import type { SpaceInfo } from '@/api/types'

const routeMock = { query: {} as Record<string, string | undefined> }
const replaceMock = vi.fn()
vi.mock('vue-router', () => ({
  useRoute: () => routeMock,
  useRouter: () => ({ replace: replaceMock }),
}))

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

function space(slug: string, space_type: string): SpaceInfo {
  return {
    slug, name: slug, description: null, theme: null, space_type,
    category_count: 0,
    layout: null, cover: null, cover_remix_id: null,
    visibility: 'public', default_visibility: null, default_license: null,
    backend_name: null, git_remote: null,
  }
}

const state = useEditorState()

beforeEach(() => {
  state.reset()
  routeMock.query = {}
  replaceMock.mockClear()
})

describe('SettingsTab — nav items', () => {
  it('edits the complete mobile title and summary in the shared document', async () => {
    state.allSpaces.value = [space('b', 'blog')]
    state.selectedSpace.value = 'b'
    state.title.value = 'A long article title '.repeat(12)
    state.summary.value = 'A complete article summary '.repeat(20)
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    const title = w.get<HTMLTextAreaElement>('[data-testid="settings-article-title"]')
    const summary = w.get<HTMLTextAreaElement>('[data-testid="settings-article-summary"]')
    expect(title.element.value).toBe(state.title.value)
    expect(summary.element.value).toBe(state.summary.value)
    await title.setValue('Changed title')
    await summary.setValue('Changed summary')
    expect(state.title.value).toBe('Changed title')
    expect(state.summary.value).toBe('Changed summary')
    for (const control of [title, summary]) {
      expect(w.get(`label[for="${control.attributes('id')}"]`).text()).not.toBe('')
    }
    w.unmount()
  })
  it('shows Publishing nav item in blog mode', () => {
    state.allSpaces.value = [space('b', 'blog')]
    state.selectedSpace.value = 'b'
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    expect(w.find('[data-testid="settings-nav-publishing"]').exists()).toBe(true)
  })

  it('hides Publishing nav item in notes mode', () => {
    state.allSpaces.value = [space('n', 'notes')]
    state.selectedSpace.value = 'n'
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    expect(w.find('[data-testid="settings-nav-publishing"]').exists()).toBe(false)
  })

  it('keeps Identity, Presentation, Danger nav items in notes mode', () => {
    state.allSpaces.value = [space('n', 'notes')]
    state.selectedSpace.value = 'n'
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    expect(w.find('[data-testid="settings-nav-identity"]').exists()).toBe(true)
    expect(w.find('[data-testid="settings-nav-presentation"]').exists()).toBe(true)
    expect(w.find('[data-testid="settings-nav-danger"]').exists()).toBe(true)
  })

  it('shows the post location with no Move action', () => {
    state.allSpaces.value = [space('n', 'notes')]
    state.selectedSpace.value = 'n'
    routeMock.query = {}
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    const identity = w.findComponent({ name: 'PostIdentitySection' })
    expect(identity.text()).toContain('Space / Category')
    expect(identity.text()).not.toContain('Move')
  })

  it('defaults active section to Identity in notes mode (not Publishing)', () => {
    state.allSpaces.value = [space('n', 'notes')]
    state.selectedSpace.value = 'n'
    routeMock.query = {}  // no ?section= → fallback
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    // Identity content should render
    expect(w.findComponent({ name: 'PostIdentitySection' }).exists()).toBe(true)
  })

  it('redirects ?section=publishing to Identity in notes mode', () => {
    state.allSpaces.value = [space('n', 'notes')]
    state.selectedSpace.value = 'n'
    routeMock.query = { section: 'publishing' }
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    expect(w.findComponent({ name: 'PostIdentitySection' }).exists()).toBe(true)
    expect(w.findComponent({ name: 'SettingsPublishingSection' }).exists()).toBe(false)
  })

  // Wiki mode parallels notes: always-live, no publish workflow.

  it('hides Publishing nav item in wiki mode', () => {
    state.allSpaces.value = [space('w', 'wiki')]
    state.selectedSpace.value = 'w'
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    expect(w.find('[data-testid="settings-nav-publishing"]').exists()).toBe(false)
  })

  it('defaults active section to Identity in wiki mode (not Publishing)', () => {
    state.allSpaces.value = [space('w', 'wiki')]
    state.selectedSpace.value = 'w'
    routeMock.query = {}
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    expect(w.findComponent({ name: 'PostIdentitySection' }).exists()).toBe(true)
  })

  it('redirects ?section=publishing to Identity in wiki mode', () => {
    state.allSpaces.value = [space('w', 'wiki')]
    state.selectedSpace.value = 'w'
    routeMock.query = { section: 'publishing' }
    const w = mount(SettingsTab, { global: { plugins: [i18n] } })
    expect(w.findComponent({ name: 'PostIdentitySection' }).exists()).toBe(true)
    expect(w.findComponent({ name: 'SettingsPublishingSection' }).exists()).toBe(false)
  })
})
