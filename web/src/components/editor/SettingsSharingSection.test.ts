import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SettingsSharingSection from './SettingsSharingSection.vue'
import { useEditorState } from '@/composables/useEditorState'
import { listShares, addShare, removeShare, listSpaceMembers } from '@/api/client'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  listShares: vi.fn(),
  addShare: vi.fn(),
  removeShare: vi.fn(),
  listSpaceMembers: vi.fn(),
}))

// `useEditorState` is a module singleton; unmount each wrapper so a prior
// test's watchers don't keep reacting to the shared state and call the API.
enableAutoUnmount(afterEach)

const state = useEditorState()

beforeEach(() => {
  state.reset()
  vi.clearAllMocks()
  vi.mocked(listShares).mockResolvedValue([])
  vi.mocked(listSpaceMembers).mockResolvedValue([])
  // A SAVED draft → canShare is true.
  state.selectedSpace.value = 'sp'
  state.selectedCategory.value = 'cat'
  state.slug.value = 'my-post'
  state.draft.value = true
})

describe('SettingsSharingSection', () => {
  it('loads shares + members for a saved draft', async () => {
    vi.mocked(listShares).mockResolvedValue([{ user_id: 2, username: 'bob' }])
    const w = mount(SettingsSharingSection)
    await flushPromises()
    expect(listShares).toHaveBeenCalledWith('sp', 'cat', 'my-post')
    expect(listSpaceMembers).toHaveBeenCalledWith('sp')
    expect(w.find('[data-testid="share-list"]').text()).toContain('bob')
  })

  it('adds a user on Enter and reflects the updated list', async () => {
    vi.mocked(addShare).mockResolvedValue([{ user_id: 3, username: 'carol' }])
    const w = mount(SettingsSharingSection)
    await flushPromises()
    const input = w.find('[data-testid="share-add-input"]')
    await input.setValue('carol')
    await input.trigger('keydown.enter')
    await flushPromises()
    expect(addShare).toHaveBeenCalledWith('sp', 'cat', 'my-post', 'carol')
    expect(w.find('[data-testid="share-list"]').text()).toContain('carol')
  })

  it('revokes a user', async () => {
    vi.mocked(listShares).mockResolvedValue([{ user_id: 3, username: 'carol' }])
    vi.mocked(removeShare).mockResolvedValue([])
    const w = mount(SettingsSharingSection)
    await flushPromises()
    await w.find('.shared-row .remove').trigger('click')
    await flushPromises()
    expect(removeShare).toHaveBeenCalledWith('sp', 'cat', 'my-post', 'carol')
    // list now empty → the empty-state placeholder, not the list
    expect(w.find('[data-testid="share-list"]').exists()).toBe(false)
  })

  it('does not call the API for an unsaved draft; prompts to save first', async () => {
    state.slug.value = '' // unsaved → isEditing false
    const w = mount(SettingsSharingSection)
    await flushPromises()
    expect(w.text()).toContain('Save the draft first')
    expect(listShares).not.toHaveBeenCalled()
  })

  it('shows the published note (no picker) when the post is not a draft', async () => {
    state.draft.value = false // published
    const w = mount(SettingsSharingSection)
    await flushPromises()
    expect(w.text()).toContain('published')
    expect(w.find('[data-testid="share-add-input"]').exists()).toBe(false)
    expect(listShares).not.toHaveBeenCalled()
  })
})
