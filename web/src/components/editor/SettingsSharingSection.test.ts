import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SettingsSharingSection from './SettingsSharingSection.vue'
import { useEditorState } from '@/composables/useEditorState'
import { listShares, addShare, removeShare, listSpaceMembers } from '@/api/client'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// The signed-in viewer is user 1.
vi.mock('@/composables/useAuth', async () => {
  const { ref } = await import('vue')
  const user = ref({ id: 1, username: 'me', role: 'user' })
  return { useAuth: () => ({ user, ensureLoaded: async () => {} }) }
})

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
    await input.trigger('keydown', { key: 'Enter' })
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
    expect(w.text()).toContain('Save the draft to share it.')
    expect(listShares).not.toHaveBeenCalled()
  })

  it('shows the published note (no picker) when the post is not a draft', async () => {
    state.draft.value = false // published
    const w = mount(SettingsSharingSection)
    await flushPromises()
    expect(w.text()).toContain('drafts only')
    expect(w.find('[data-testid="share-add-input"]').exists()).toBe(false)
    expect(listShares).not.toHaveBeenCalled()
  })
})

it('uses Arrow keys and Enter to add the highlighted member instead of the partial query', async () => {
  vi.mocked(listSpaceMembers).mockResolvedValue([
    { user_id: 2, username: 'alice', role: 'author' },
    { user_id: 3, username: 'albert', role: 'author' },
  ])
  vi.mocked(addShare).mockResolvedValue([{ user_id: 3, username: 'albert' }])
  const w = mount(SettingsSharingSection)
  await flushPromises()
  const input = w.get('[data-testid="share-add-input"]')
  await input.trigger('focus')
  await input.setValue('al')
  expect(input.attributes('role')).toBe('combobox')
  expect(input.attributes('aria-controls')).toBe(w.get('[role="listbox"]').attributes('id'))
  await input.trigger('keydown', { key: 'ArrowDown' })
  await input.trigger('keydown', { key: 'ArrowDown' })
  expect(input.attributes('aria-activedescendant')).toBe(w.findAll('[role="option"]')[1]!.attributes('id'))
  await input.trigger('keydown', { key: 'Enter' })
  await flushPromises()
  expect(w.get('[data-testid="share-list"]').text()).toContain('albert')
  expect(addShare).toHaveBeenCalledWith('sp', 'cat', 'my-post', 'albert')
})

it('leaves the viewer out of the share suggestions', async () => {
  vi.mocked(listSpaceMembers).mockResolvedValue([
    { user_id: 1, username: 'me', role: 'author' },
    { user_id: 2, username: 'mira', role: 'author' },
  ])
  const w = mount(SettingsSharingSection)
  await flushPromises()
  const input = w.get('[data-testid="share-add-input"]')
  await input.trigger('focus')
  await input.setValue('m')
  const options = w.findAll('[role="option"]').map(o => o.text())
  expect(options).toHaveLength(1)
  expect(options[0]).toContain('mira')
})
