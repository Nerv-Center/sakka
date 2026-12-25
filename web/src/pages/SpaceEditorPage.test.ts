import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import {
  getSpace, getSettings, listSpaces, listCategories,
  listSpacePermissions, listUsers, getThemeAssignments, listGitRemotes,
  listPosts, deleteCategory, listCategoryDeletions, keepCategory,
} from '@/api/client'
import { listMediaBackends } from '@/api/media'
import en from '@/i18n/locales/en.json'
import messages from '@/i18n/messages'
import type { CategoryDeletion } from '@/api/generated'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import DeleteCategoryModal from '@/components/DeleteCategoryModal.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import SpaceEditorPage from './SpaceEditorPage.vue'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(), updateSpace: vi.fn(), getSettings: vi.fn(),
  listSpaces: vi.fn(), listCategories: vi.fn(), listPosts: vi.fn(),
  createCategory: vi.fn(), updateCategory: vi.fn(), deleteCategory: vi.fn(),
  listSpacePermissions: vi.fn(), setSpacePermission: vi.fn(), deleteSpacePermission: vi.fn(),
  listUsers: vi.fn(), getThemeAssignments: vi.fn(), listGitRemotes: vi.fn(),
  listCategoryDeletions: vi.fn(), stopCategoryDeletion: vi.fn(), resumeCategoryDeletion: vi.fn(), keepCategory: vi.fn(),
}))
vi.mock('@/api/media', () => ({ listMediaBackends: vi.fn() }))
enableAutoUnmount(afterEach)

const space = { name: 'Notes', slug: 'notes', description: '', space_type: 'blog', visibility: 'public' }

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(getSpace).mockResolvedValue(space as never)
  vi.mocked(getSettings).mockResolvedValue({ themes: ['vanilla-base'], config: { default_license: 'CC BY 4.0' } } as never)
  vi.mocked(listSpaces).mockResolvedValue([])
  vi.mocked(listCategories).mockResolvedValue([])
  vi.mocked(listSpacePermissions).mockResolvedValue([])
  vi.mocked(listUsers).mockResolvedValue([])
  vi.mocked(getThemeAssignments).mockResolvedValue([])
  vi.mocked(listGitRemotes).mockResolvedValue([])
  vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', backends: ['bunny', 'local'] })
  vi.mocked(listCategoryDeletions).mockResolvedValue([])
})

function storageSelect(wrapper: ReturnType<typeof mount>) {
  return wrapper.findAllComponents(SearchSelect).find(s => (s.props('options') as { slug: string }[]).some(o => o.slug === 'bunny'))
}

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/spaces/:slug', component: SpaceEditorPage }, { path: '/:rest(.*)*', component: { template: '<div />' } }] })
  await router.push('/admin/spaces/notes')
  const wrapper = mount(SpaceEditorPage, { attachTo: document.body, global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en: messages } })], stubs: { DeleteCategoryModal: true, ConfirmModal: true } } })
  await flushPromises()
  return wrapper
}

describe('space editor instance defaults', () => {
  it('names the instance default backend in the empty option and the placeholder', async () => {
    const wrapper = await render()
    const select = storageSelect(wrapper)!
    expect(select.props('placeholder')).toBe('Instance default (local)')
    expect((select.props('options') as { name: string, slug: string }[])[0]).toEqual({ name: 'Instance default (local)', slug: '' })
  })

  it('hides the media section when there is a single backend', async () => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', backends: ['local'] })
    const wrapper = await render()
    expect(wrapper.text()).not.toContain(en.pages.spaceEditorPage.labelStorageBackend)
  })

  it('names the instance default license in the license placeholder', async () => {
    const wrapper = await render()
    expect(wrapper.getComponent(LicensePicker).props('placeholder')).toBe('Instance default (CC BY 4.0)')
  })
})

describe('space editor category delete', () => {
  const travel = { slug: 'travel', name: 'Travel', post_count: 48213 }
  const general = { slug: 'general', name: 'General', post_count: 212 }
  const reviews = { slug: 'reviews', name: 'Reviews', post_count: 0 }
  const deletion = (state: string, fields: Partial<CategoryDeletion> = {}): CategoryDeletion => ({
    id: 1, space: 'notes', category: 'travel', state, phase: 'posts', acting_name: 'Mira', started_at: 0,
    moved_to_general: 19500, moved_to_target: 0, remaining: 28713, ...fields,
  })

  beforeEach(() => {
    vi.mocked(listCategories).mockResolvedValue([general, travel, reviews])
    vi.mocked(listPosts).mockResolvedValue([])
  })

  type Wrapper = Awaited<ReturnType<typeof render>>
  const row = (wrapper: Wrapper, slug: string) => wrapper.find(`[data-testid="category-row-${slug}"]`)
  const deleteButton = (wrapper: Wrapper, slug: string) => row(wrapper, slug).find(`button[title="Delete category"]`)

  it('a 202 closes the dialog and shows the row\'s progress', async () => {
    vi.mocked(deleteCategory).mockResolvedValue({ deletion: deletion('running') })
    const wrapper = await render()
    await deleteButton(wrapper, 'travel').trigger('click')
    await flushPromises()
    wrapper.findComponent(DeleteCategoryModal).vm.$emit('confirm', [])
    await flushPromises()
    expect(wrapper.findComponent(DeleteCategoryModal).exists()).toBe(false)
    expect(row(wrapper, 'travel').text()).toContain('Deleting: 19,500 of 48,213 posts moved')
    expect(row(wrapper, 'general').text()).toContain('212 posts')
  })

  const pageErrors = (wrapper: Wrapper) => wrapper.findAllComponents(ErrorBanner).map(banner => banner.props('message'))

  async function failDelete(wrapper: Wrapper) {
    await deleteButton(wrapper, 'travel').trigger('click')
    await flushPromises()
    wrapper.findComponent(DeleteCategoryModal).vm.$emit('confirm', [])
    await flushPromises()
  }

  it('a failed delete shows its error in the dialog and not on the page', async () => {
    vi.mocked(deleteCategory).mockRejectedValue(new Error('Gateway Timeout'))
    const wrapper = await render()
    await failDelete(wrapper)
    expect(wrapper.findComponent(DeleteCategoryModal).props('error')).toBe('Gateway Timeout')
    expect(pageErrors(wrapper)).toEqual([])
    expect(row(wrapper, 'travel').text()).toContain('48,213 posts')
  })

  it('a failed delete of an empty category shows its error in the dialog and not on the page', async () => {
    vi.mocked(deleteCategory).mockRejectedValue(new Error('Gateway Timeout'))
    const wrapper = await render()
    await deleteButton(wrapper, 'reviews').trigger('click')
    wrapper.findComponent(ConfirmModal).vm.$emit('confirm')
    await flushPromises()
    expect(wrapper.findComponent(ConfirmModal).props('error')).toBe('Gateway Timeout')
    expect(pageErrors(wrapper)).toEqual([])
  })

  it('a delete that started although its request failed closes the dialog and shows the row\'s progress', async () => {
    vi.mocked(deleteCategory).mockRejectedValue(new Error('Gateway Timeout'))
    const wrapper = await render()
    vi.mocked(listCategoryDeletions).mockResolvedValue([deletion('running')])
    await failDelete(wrapper)
    expect(wrapper.findComponent(DeleteCategoryModal).exists()).toBe(false)
    expect(row(wrapper, 'travel').text()).toContain('Deleting: 19,500 of 48,213 posts moved')
    expect(pageErrors(wrapper)).toEqual([])
  })

  it('a delete that finished although its request failed closes the dialog and removes the row', async () => {
    vi.mocked(deleteCategory).mockRejectedValue(new Error('Gateway Timeout'))
    const wrapper = await render()
    vi.mocked(listCategories).mockResolvedValue([{ ...general, post_count: 48425 }, reviews])
    await failDelete(wrapper)
    expect(wrapper.findComponent(DeleteCategoryModal).exists()).toBe(false)
    expect(row(wrapper, 'travel').exists()).toBe(false)
    expect(row(wrapper, 'general').text()).toContain('48,425 posts')
    expect(pageErrors(wrapper)).toEqual([])
  })

  it('an empty category whose delete continues in the background keeps its row', async () => {
    vi.mocked(deleteCategory).mockResolvedValue({ deletion: deletion('running', { category: 'reviews', moved_to_general: 0, remaining: 0, phase: 'records' }) })
    const wrapper = await render()
    await deleteButton(wrapper, 'reviews').trigger('click')
    wrapper.findComponent(ConfirmModal).vm.$emit('confirm')
    await flushPromises()
    expect(wrapper.findComponent(ConfirmModal).exists()).toBe(false)
    expect(row(wrapper, 'reviews').text()).toContain('Deleting: finishing up')
  })

  it('a deleting row disables rename, colour, icon and delete', async () => {
    vi.mocked(listCategories).mockResolvedValue([general, { ...travel, icon: 'plane.png', deleting: true }])
    vi.mocked(listCategoryDeletions).mockResolvedValue([deletion('running')])
    const wrapper = await render()
    const travelRow = row(wrapper, 'travel')
    for (const selector of ['.cat-color-swatch', '.cat-icon-btn', 'button[title="Click to rename"]'])
      expect(travelRow.get(selector).attributes('disabled'), selector).toBe('')
    expect(travelRow.find('.cat-icon-remove').exists()).toBe(false)
    expect(deleteButton(wrapper, 'travel').exists()).toBe(false)
    expect(travelRow.text()).toContain('28,713 posts')
    expect(row(wrapper, 'general').get('.cat-color-swatch').attributes('disabled')).toBeUndefined()
  })

  it('the finished notice names where the posts went', async () => {
    vi.useFakeTimers()
    try {
      vi.mocked(listCategoryDeletions)
        .mockResolvedValueOnce([deletion('running', { target_space: 'old', target_category: 'archive' })])
        .mockResolvedValue([deletion('finished', {
          target_space: 'old', target_space_name: 'Old site', target_category: 'archive', target_category_name: 'Archive',
          moved_to_target: 1, moved_to_general: 48212, remaining: 0,
        })])
      const wrapper = await render()
      vi.mocked(listCategories).mockResolvedValue([{ ...general, post_count: 48424 }, reviews])
      await vi.advanceTimersByTimeAsync(2000)
      await flushPromises()
      const notice = wrapper.get('[data-testid="category-deleted-notice"]')
      expect(notice.text()).toBe('Deleted “Travel”. 1 post moved to “Archive” in Old site. 48,212 posts moved to General.')
      expect(row(wrapper, 'travel').exists()).toBe(false)
      expect(row(wrapper, 'general').text()).toContain('48,424 posts')
      await notice.get('button[aria-label="Dismiss"]').trigger('click')
      expect(wrapper.find('[data-testid="category-deleted-notice"]').exists()).toBe(false)
    } finally {
      vi.useRealTimers()
    }
  })

  it('Keep category returns the row to normal with the posts it still holds', async () => {
    vi.mocked(listCategoryDeletions).mockResolvedValue([deletion('stopped', { stop_reason: 'stopped_by', stop_detail: 'Mira' })])
    vi.mocked(keepCategory).mockResolvedValue(deletion('kept'))
    const wrapper = await render()
    vi.mocked(listCategories).mockResolvedValue([general, { ...travel, post_count: 28713 }])
    await row(wrapper, 'travel').findAll('button').find(b => b.text() === 'Keep category')!.trigger('click')
    await flushPromises()
    expect(keepCategory).toHaveBeenCalledWith('notes', 'travel')
    expect(row(wrapper, 'travel').text()).not.toContain('Delete stopped')
    expect(row(wrapper, 'travel').text()).toContain('28,713 posts')
    expect(deleteButton(wrapper, 'travel').exists()).toBe(true)
  })
})
