import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { type DOMWrapper, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import {
  getSpace, updateSpace, getSettings, listSpaces, listCategories,
  listSpacePermissions, listUsers, getThemeAssignments, listGitRemotes,
  listPosts, createCategory, updateCategory, deleteCategory, countCategoryDeletion, listCategoryDeletions, keepCategory,
} from '@/api/client'
import { listMediaBackends } from '@/api/media'
import messages from '@/i18n/messages'
import type { CategoryDeletion } from '@/api/generated'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import DeleteCategoryModal from '@/components/DeleteCategoryModal.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import App from '@/App.vue'
import SpaceEditorPage from './SpaceEditorPage.vue'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(), updateSpace: vi.fn(), getSettings: vi.fn(),
  listSpaces: vi.fn(), listCategories: vi.fn(), listPosts: vi.fn(),
  getMySpacePermission: vi.fn(async () => null), listPostsLight: vi.fn(async () => []),
  createCategory: vi.fn(), updateCategory: vi.fn(), deleteCategory: vi.fn(), countCategoryDeletion: vi.fn(),
  listSpacePermissions: vi.fn(), setSpacePermission: vi.fn(), deleteSpacePermission: vi.fn(),
  listUsers: vi.fn(), getThemeAssignments: vi.fn(), listGitRemotes: vi.fn(),
  listCategoryDeletions: vi.fn(), stopCategoryDeletion: vi.fn(), resumeCategoryDeletion: vi.fn(), keepCategory: vi.fn(),
}))
vi.mock('@/api/media', () => ({ listMediaBackends: vi.fn() }))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn(async () => []) }))
vi.mock('@/composables/useAuth', () => ({
  useAuth: () => ({
    user: ref({ role: 'admin', username: 'tester', display_name: null }),
    checkFailedOnPage: ref(false), ensureLoaded: vi.fn(), logout: vi.fn(),
  }),
}))
vi.mock('@/composables/useAdminTheme', () => ({
  useAdminTheme: () => ({ mode: ref('dark'), resolvedMode: ref('dark'), setMode: vi.fn() }),
}))
const operator = vi.hoisted(() => ({ value: false, answer: true }))
vi.mock('@/composables/useOperator', () => ({
  useOperator: () => ({
    isOperator: operator,
    refreshOperator: async () => {
      await Promise.resolve()
      operator.value = operator.answer
    },
  }),
}))
enableAutoUnmount(afterEach)

const space = { name: 'Notes', slug: 'notes', description: '', space_type: 'blog', visibility: 'public' }

beforeEach(() => {
  vi.resetAllMocks()
  operator.value = false
  operator.answer = true
  vi.mocked(getSpace).mockResolvedValue(space as never)
  vi.mocked(getSettings).mockResolvedValue({ themes: ['vanilla-base'], config: { default_license: 'CC BY 4.0' } } as never)
  vi.mocked(listSpaces).mockResolvedValue([])
  vi.mocked(listCategories).mockResolvedValue([])
  vi.mocked(listSpacePermissions).mockResolvedValue([])
  vi.mocked(listUsers).mockResolvedValue([])
  vi.mocked(getThemeAssignments).mockResolvedValue([])
  vi.mocked(listGitRemotes).mockResolvedValue([])
  vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', upload_backend: 'local', private_upload_backend: 'local', backends: ['bunny', 'local'], s3_backends: ['bunny'] })
  vi.mocked(listCategoryDeletions).mockResolvedValue([])
})

// The locale files are compiled when they are imported, so an imported
// message is an object. Texts to compare with come from `t`.
const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: messages } })
const { t } = i18n.global

function storageSelect(wrapper: ReturnType<typeof mount>) {
  return wrapper.findAllComponents(SearchSelect).find(s => (s.props('options') as { slug: string }[]).some(o => o.slug === 'bunny'))
}

async function saveChanges(wrapper: ReturnType<typeof mount>) {
  await wrapper.findAll('button').find(button => button.text() === t('pages.spaceEditorPage.save'))!.trigger('click')
  await flushPromises()
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => { resolve = done })
  return { promise, resolve }
}

async function editorSetup() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      {
        path: '/admin/spaces/:slug', name: 'space-editor', component: SpaceEditorPage,
        meta: { requiredRole: 'admin', ownScroll: true },
      },
      { path: '/:rest(.*)*', component: { template: '<div />' } },
    ],
  })
  await router.push('/admin/spaces/notes')
  const options = {
    attachTo: document.body,
    global: { plugins: [router, i18n], stubs: { MediaPickerModal: true, DeleteCategoryModal: true, ConfirmModal: true } },
  }
  return { router, options }
}

async function render() {
  const { options } = await editorSetup()
  const wrapper = mount(SpaceEditorPage, options)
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

  it('marks S3 storages by name and saves the bare name', async () => {
    vi.mocked(updateSpace).mockResolvedValue({ ...space, backend_name: 'bunny' } as never)
    const wrapper = await render()
    const select = storageSelect(wrapper)!
    expect(select.props('options')).toEqual([
      { name: 'Instance default (local)', slug: '' },
      { name: 'bunny (S3)', slug: 'bunny' },
      { name: 'local', slug: 'local' },
    ])
    select.vm.$emit('update:modelValue', 'bunny')
    await flushPromises()
    await saveChanges(wrapper)
    expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({ backend_name: 'bunny' }))
  })

  it('marks an S3 instance default', async () => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'bunny', upload_backend: 'bunny', private_upload_backend: 'local', backends: ['bunny', 'local'], s3_backends: ['bunny'] })
    const select = storageSelect(await render())!
    expect(select.props('placeholder')).toBe('Instance default (bunny (S3))')
  })

  it.each([
    ['both storages', 'bunny', 'local', 'Instance default (bunny (S3))', 'Instance default (local)'],
    ['no private storage', 'bunny', null, 'Instance default (bunny (S3))', 'Instance default'],
    ['no public storage', null, 'local', 'Instance default', 'Instance default (local)'],
  ])('names the storage an upload goes to for the chosen visibility: %s', async (_, upload, privateUpload, open, closed) => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', upload_backend: upload, private_upload_backend: privateUpload, backends: ['bunny', 'local'], s3_backends: ['bunny'] })
    const wrapper = await render()
    const select = storageSelect(wrapper)!
    const visibility = wrapper.findAll('select').find(element => element.element.value === 'public')!
    for (const [value, label] of [['public', open], ['private', closed], ['unlisted', open]] as const) {
      await visibility.setValue(value)
      expect(select.props('placeholder'), value).toBe(label)
      expect((select.props('options') as { name: string }[])[0]!.name, value).toBe(label)
    }
  })

  it('hides the media section when there is a single backend', async () => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', upload_backend: 'local', private_upload_backend: 'local', backends: ['local'], s3_backends: [] })
    const wrapper = await render()
    expect(wrapper.text()).not.toContain(t('pages.spaceEditorPage.labelStorageBackend'))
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
    vi.mocked(listCategories).mockResolvedValue([{ ...general }, { ...travel }, { ...reviews }])
    vi.mocked(listPosts).mockResolvedValue([])
    vi.mocked(countCategoryDeletion).mockImplementation(async (_space, category) =>
      category === 'reviews' ? { posts: 0, drafts: 0 } : { posts: 48213, drafts: 0 })
  })

  type Wrapper = Awaited<ReturnType<typeof render>>
  const row = (wrapper: Wrapper, slug: string) => wrapper.find(`[data-testid="category-row-${slug}"]`)
  const deleteButton = (wrapper: Wrapper, slug: string) => row(wrapper, slug).find(`button[title="Delete category"]`)

  const nameInput = 'input.input-base[type="text"]:not([placeholder])'
  const mirror = {
    codename: 'mirror', remote_url: '', auth_method: '', username: '',
    has_token: false, assigned_spaces: 1, created_at: 0, updated_at: 0,
  }

  it('saves only the current space when the previous deletion list arrives late', async () => {
    const notes = { ...space, visibility: 'public' as const, category_count: 3 }
    const archive = { ...notes, slug: 'archive', name: 'Archive', git_remote: 'mirror' }
    const pending = deferred<CategoryDeletion[]>()
    vi.mocked(getSpace).mockImplementation(slug => Promise.resolve(slug === 'notes' ? notes : archive))
    vi.mocked(listGitRemotes).mockResolvedValue([mirror])
    vi.mocked(listCategoryDeletions).mockImplementation(slug => slug === 'notes' ? pending.promise : Promise.resolve([]))
    vi.mocked(updateSpace).mockResolvedValue({ ...archive, name: 'Renamed' })

    const { router, options } = await editorSetup()
    const wrapper = mount(App, options)
    await flushPromises()
    expect(listCategoryDeletions).toHaveBeenCalledWith('notes')

    await router.push('/admin/spaces/archive')
    await flushPromises()
    expect(router.currentRoute.value.params.slug).toBe('archive')
    pending.resolve([deletion('stopped', { stop_reason: 'stopped_by', stop_detail: 'Mira' })])
    await flushPromises()

    // Check the fresh reads and controls before Save can replace the form.
    // Soft assertions also let a stale editor reveal its write target.
    expect.soft(getSpace).toHaveBeenCalledWith('archive')
    expect.soft(listCategories).toHaveBeenCalledWith('archive')
    expect.soft(listCategoryDeletions).toHaveBeenCalledWith('archive')
    const name = wrapper.get<HTMLInputElement>(nameInput)
    expect.soft(name.element.value).toBe('Archive')
    expect.soft(wrapper.get<HTMLSelectElement>('select.input-base').element.value).toBe('mirror')
    const swatch = wrapper.get('[data-testid="category-row-travel"] .cat-color-swatch')
    expect.soft(swatch.attributes('disabled')).toBeUndefined()

    await name.setValue('Renamed')
    await saveChanges(wrapper)
    expect(updateSpace).toHaveBeenCalledExactlyOnceWith('archive', { name: 'Renamed' })
  })

  it.each([
    { submit: 'Create', rejected: false },
    { submit: 'Create', rejected: true },
    { submit: 'Enter', rejected: false },
    { submit: 'Enter', rejected: true },
  ])('allows writes only after a complete load ($submit, deletion list rejected = $rejected)', async ({ submit, rejected }) => {
    if (rejected) vi.mocked(listCategoryDeletions).mockRejectedValue(new Error('offline'))
    vi.mocked(updateSpace).mockResolvedValue({ ...space, name: 'Diary', visibility: 'public', category_count: 3 })
    vi.mocked(createCategory).mockResolvedValue({ name: 'Work', slug: 'work', post_count: 0 })
    const wrapper = await render()
    expect(listCategoryDeletions).toHaveBeenCalledWith('notes')
    if (rejected) expect(wrapper.getComponent(ErrorBanner).isVisible()).toBe(true)
    else expect(wrapper.findComponent(ErrorBanner).exists()).toBe(false)

    // Each submission method has its own successful control using the same selectors.
    async function edit(selector: string, value: string) {
      const field = wrapper.find<HTMLInputElement>(selector)
      if (!field.exists() || !field.isVisible() || field.element.matches(':disabled, [readonly]')) return
      await field.setValue(value)
      return field
    }
    async function click(label: string) {
      const button = wrapper.findAll('button').find(b => b.text() === label)
      if (button?.isVisible() && !button.element.matches(':disabled')) await button.trigger('click')
    }
    await edit(nameInput, 'Diary')
    await click(t('pages.spaceEditorPage.save'))
    await flushPromises()
    await click(t('pages.spaceEditorPage.new'))
    const category = await edit(`input[placeholder="${t('pages.spaceEditorPage.placeholderCategoryName')}"]`, 'Work')
    if (submit === 'Enter') await category?.trigger('keydown', { key: 'Enter' })
    else await click(t('pages.spaceEditorPage.create'))
    await flushPromises()

    if (rejected) {
      expect(updateSpace).not.toHaveBeenCalled()
      expect(createCategory).not.toHaveBeenCalled()
    } else {
      expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', { name: 'Diary' })
      expect(createCategory).toHaveBeenCalledExactlyOnceWith('notes', { name: 'Work' })
    }
  })

  it.each(['Git remotes', 'categories'])('does not restore a deleted category when %s load slowly', async slow => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      const remotes = deferred<Awaited<ReturnType<typeof listGitRemotes>>>()
      const initial = deferred<Awaited<ReturnType<typeof listCategories>>>()
      vi.mocked(listGitRemotes).mockReturnValue(remotes.promise)
      vi.mocked(listCategories).mockReturnValueOnce(initial.promise)
      if (slow === 'Git remotes') initial.resolve([general, travel, reviews])
      else remotes.resolve([mirror])
      vi.mocked(listCategoryDeletions)
        .mockResolvedValueOnce([deletion('running')])
        .mockResolvedValue([deletion('finished', { remaining: 0, moved_to_general: 48213 })])
      const wrapper = await render()
      expect(listGitRemotes).toHaveBeenCalled()

      // Give a poll a chance both during initialization and after it completes.
      vi.mocked(listCategories).mockResolvedValue([{ ...general, post_count: 48425 }, reviews])
      await vi.advanceTimersByTimeAsync(2000)
      await flushPromises()
      if (slow === 'Git remotes') remotes.resolve([mirror])
      else initial.resolve([general, travel, reviews])
      await flushPromises()
      await vi.advanceTimersByTimeAsync(2000)
      await flushPromises()

      expect(listCategoryDeletions).toHaveBeenNthCalledWith(2, 'notes')
      expect(wrapper.get('option[value="mirror"]').text()).toBe('mirror')
      expect.soft(row(wrapper, 'travel').exists()).toBe(false)
      expect(row(wrapper, 'general').text()).toContain('48,425 posts')
    } finally {
      vi.useRealTimers()
    }
  })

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
    await flushPromises()
    wrapper.findComponent(ConfirmModal).vm.$emit('confirm')
    await flushPromises()
    expect(wrapper.findComponent(ConfirmModal).props('error')).toBe('Gateway Timeout')
    expect(pageErrors(wrapper)).toEqual([])
  })

  it('a category whose only posts are drafts opens the delete dialog with their count', async () => {
    vi.mocked(countCategoryDeletion).mockResolvedValue({ posts: 0, drafts: 3 })
    const wrapper = await render()
    await deleteButton(wrapper, 'reviews').trigger('click')
    await flushPromises()
    expect(wrapper.findComponent(ConfirmModal).exists()).toBe(false)
    expect(wrapper.findComponent(DeleteCategoryModal).props('count')).toEqual({ posts: 0, drafts: 3 })
    expect(countCategoryDeletion).toHaveBeenCalledWith('notes', 'reviews')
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
    await flushPromises()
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

  describe('a refused category action', () => {
    const reason = 'Move non-post files out of the category before deleting it'
    const card = (wrapper: Wrapper) => wrapper.findAllComponents(SectionCard)
      .find(section => section.find('h3').text() === t('pages.spaceEditorPage.sectionCategories'))!
    const alerts = (wrapper: Wrapper) => card(wrapper).findAll('[role="alert"]')

    async function openForm(wrapper: Wrapper) {
      await card(wrapper).findAll('button').find(b => b.text() === t('pages.spaceEditorPage.new'))!.trigger('click')
      return card(wrapper).get(`input[placeholder="${t('pages.spaceEditorPage.placeholderCategoryName')}"]`)
    }

    async function refuseDelete(wrapper: Wrapper) {
      vi.mocked(countCategoryDeletion).mockRejectedValueOnce(new Error(reason))
      await deleteButton(wrapper, 'travel').trigger('click')
      await flushPromises()
    }

    it('shows its reason between the heading and the new category form, and nowhere else', async () => {
      const wrapper = await render()
      await openForm(wrapper)
      await refuseDelete(wrapper)
      expect(pageErrors(wrapper)).toEqual([reason])
      expect(alerts(wrapper).map(alert => alert.text())).toEqual([expect.stringContaining(reason)])
      const alert = alerts(wrapper)[0]!.element
      expect(alert.previousElementSibling!.querySelector('h3')).not.toBeNull()
      expect(alert.nextElementSibling!.querySelector('input')).not.toBeNull()
      await alerts(wrapper)[0]!.get('button').trigger('click')
      expect(pageErrors(wrapper)).toEqual([])
    })

    it('brings its reason into view once it is shown', async () => {
      const original = Element.prototype.scrollIntoView
      const scrolled: unknown[] = []
      Element.prototype.scrollIntoView = function (this: Element, options?: unknown) {
        scrolled.push([this.isConnected && this.textContent!.includes(reason), options])
      }
      try {
        await refuseDelete(await render())
        expect(scrolled).toEqual([[true, { block: 'nearest' }]])
      } finally {
        Element.prototype.scrollIntoView = original
      }
    })

    it('is gone when the next category action starts', async () => {
      const wrapper = await render()
      await refuseDelete(wrapper)
      expect(alerts(wrapper)).toHaveLength(1)
      vi.mocked(countCategoryDeletion).mockReturnValue(deferred<never>().promise)
      await deleteButton(wrapper, 'reviews').trigger('click')
      expect(alerts(wrapper)).toHaveLength(0)
    })

    const actions: Record<string, (wrapper: Wrapper) => Promise<unknown> | void> = {
      create: async (wrapper) => {
        const name = await openForm(wrapper)
        await name.setValue('Work')
        await name.trigger('keydown', { key: 'Enter' })
      },
      rename: async (wrapper) => {
        await row(wrapper, 'travel').get('button[title="Click to rename"]').trigger('click')
        const name = row(wrapper, 'travel').get('input')
        await name.setValue('Trips')
        await name.trigger('keydown', { key: 'Enter' })
      },
      icon: async (wrapper) => {
        await row(wrapper, 'travel').get('.cat-icon-btn').trigger('click')
        wrapper.getComponent(MediaPickerModal).vm.$emit('select', '/media/plane.png')
      },
      colour: async (wrapper) => {
        await row(wrapper, 'travel').get('.cat-color-swatch').trigger('click')
        wrapper.getComponent(ChromePicker).vm.$emit('update:modelValue', '#112233')
      },
    }
    it.each(Object.keys(actions))('shows a failed %s in the card and not at the top of the page', async (action) => {
      vi.mocked(createCategory).mockRejectedValue(new Error('refused'))
      vi.mocked(updateCategory).mockRejectedValue(new Error('refused'))
      const wrapper = await render()
      await actions[action]!(wrapper)
      await flushPromises()
      expect(pageErrors(wrapper)).toEqual(['refused'])
      expect(alerts(wrapper)).toHaveLength(1)
    })

    it.each(['icon', 'colour'])('takes back a refused %s', async (action) => {
      vi.mocked(listCategories).mockResolvedValue([general, { ...travel, icon: 'old.png', color: '#00ff00' }, reviews] as never)
      vi.mocked(updateCategory).mockRejectedValue(new Error('refused'))
      const wrapper = await render()
      const look = () => row(wrapper, 'travel').get('.cat-color-swatch').attributes('style') + row(wrapper, 'travel').get('.cat-icon-btn').html()
      const before = look()
      await actions[action]!(wrapper)
      expect(look()).not.toBe(before)
      await flushPromises()
      expect(look()).toBe(before)
    })

    it('shows a failed list after a finished delete in the card', async () => {
      vi.useFakeTimers()
      try {
        vi.mocked(listCategoryDeletions).mockResolvedValueOnce([deletion('running')]).mockResolvedValue([deletion('finished')])
        const wrapper = await render()
        vi.mocked(listCategories).mockRejectedValue(new Error('offline'))
        await vi.advanceTimersByTimeAsync(2000)
        await flushPromises()
        expect(pageErrors(wrapper)).toEqual(['offline'])
        expect(alerts(wrapper)).toHaveLength(1)
      } finally {
        vi.useRealTimers()
      }
    })

    it.each(['the request', 'the new list'])('shows a failed Keep category in the card: %s', async (failed) => {
      vi.mocked(listCategoryDeletions).mockResolvedValue([deletion('stopped', { stop_reason: 'stopped_by', stop_detail: 'Mira' })])
      vi.mocked(keepCategory).mockResolvedValue(deletion('kept'))
      const wrapper = await render()
      if (failed === 'the request') vi.mocked(keepCategory).mockRejectedValue(new Error('refused'))
      else vi.mocked(listCategories).mockRejectedValue(new Error('refused'))
      await row(wrapper, 'travel').findAll('button').find(b => b.text() === 'Keep category')!.trigger('click')
      await flushPromises()
      expect(pageErrors(wrapper)).toEqual(['refused'])
      expect(alerts(wrapper)).toHaveLength(1)
    })
  })

  // Dragging in the color picker changes the color many times a second.
  it('saves one color at a time and the newest one last', async () => {
    const saves: ReturnType<typeof deferred<unknown>>[] = []
    vi.mocked(updateCategory).mockImplementation((() => {
      saves.push(deferred())
      return saves.at(-1)!.promise
    }) as never)
    const wrapper = await render()
    await row(wrapper, 'travel').get('.cat-color-swatch').trigger('click')
    const pick = (hex: string) => wrapper.getComponent(ChromePicker).vm.$emit('update:modelValue', hex)
    pick('#110000')
    pick('#220000')
    pick('#330000')
    expect(vi.mocked(updateCategory).mock.calls).toEqual([['notes', 'travel', { color: '#110000' }]])
    saves[0]!.resolve({ ...travel, color: '#110000' })
    await flushPromises()
    expect(row(wrapper, 'travel').get<HTMLElement>('.cat-color-swatch').element.style.background).toBe('#330000')
    expect(vi.mocked(updateCategory).mock.calls.slice(1)).toEqual([['notes', 'travel', { color: '#330000' }]])
    saves[1]!.resolve({ ...travel, color: '#330000' })
    await flushPromises()
    expect(updateCategory).toHaveBeenCalledTimes(2)
  })

  it('puts the cursor into the name field of a new category', async () => {
    const wrapper = await render()
    await wrapper.findAll('button').find(b => b.text() === t('pages.spaceEditorPage.new'))!.trigger('click')
    await flushPromises()
    expect(document.activeElement?.getAttribute('placeholder')).toBe(t('pages.spaceEditorPage.placeholderCategoryName'))
  })

  describe('renaming a category', () => {
    async function openRename() {
      const wrapper = await render()
      await row(wrapper, 'travel').get('button[title="Click to rename"]').trigger('click')
      const name = row(wrapper, 'travel').get<HTMLInputElement>('input')
      return { wrapper, name }
    }
    /** A browser takes the focus from the field when it removes it. */
    async function press(name: Omit<DOMWrapper<HTMLInputElement>, 'exists'>, key: string) {
      const field = name.element
      await name.trigger('keydown', { key })
      field.dispatchEvent(new FocusEvent('blur'))
      await flushPromises()
    }

    it('puts the cursor into the field with the name selected', async () => {
      const { name } = await openRename()
      expect(document.activeElement).toBe(name.element)
      expect(name.element.value.slice(name.element.selectionStart!, name.element.selectionEnd!)).toBe('Travel')
    })

    it('saves the name once on Enter', async () => {
      vi.mocked(updateCategory).mockResolvedValueOnce({ ...travel, slug: 'trips', name: 'Trips' } as never)
        .mockRejectedValue(new Error('not found'))
      const { wrapper, name } = await openRename()
      await name.setValue('Trips')
      await press(name, 'Enter')
      expect(updateCategory).toHaveBeenCalledTimes(1)
      expect(row(wrapper, 'trips').text()).toContain('Trips')
      expect(pageErrors(wrapper)).toEqual([])
    })

    it('keeps the old name on Escape', async () => {
      const { wrapper, name } = await openRename()
      await name.setValue('Trips')
      await press(name, 'Escape')
      expect(updateCategory).not.toHaveBeenCalled()
      expect(row(wrapper, 'travel').text()).toContain('Travel')
    })

    it('saves the name when the field loses the focus', async () => {
      vi.mocked(updateCategory).mockResolvedValue({ ...travel, name: 'Trips' } as never)
      const { name } = await openRename()
      await name.setValue('Trips')
      await name.trigger('blur')
      expect(vi.mocked(updateCategory).mock.calls).toEqual([['notes', 'travel', { name: 'Trips' }]])
    })
  })

  // The numbers of moved posts include drafts, the counts in the list do not.
  it('takes the counts after a delete from the server', async () => {
    vi.mocked(deleteCategory).mockResolvedValue({ moved_to_general: 5, moved_to_target: 0 } as never)
    const wrapper = await render()
    await deleteButton(wrapper, 'travel').trigger('click')
    await flushPromises()
    vi.mocked(listCategories).mockResolvedValue([{ ...general, post_count: 214 }, reviews])
    wrapper.getComponent(DeleteCategoryModal).vm.$emit('confirm', [])
    await flushPromises()
    expect(row(wrapper, 'travel').exists()).toBe(false)
    expect(row(wrapper, 'general').text()).toContain('214 posts')
  })

  // Listing the categories of a large space takes a while.
  describe('a list that was read before a change', () => {
    async function deleteWithSlowList() {
      vi.mocked(deleteCategory).mockResolvedValue({ moved_to_general: 1, moved_to_target: 0 } as never)
      const wrapper = await render()
      const slow = deferred<unknown>()
      vi.mocked(listCategories).mockReturnValueOnce(slow.promise as never)
      await deleteButton(wrapper, 'travel').trigger('click')
      await flushPromises()
      wrapper.getComponent(DeleteCategoryModal).vm.$emit('confirm', [])
      await flushPromises()
      const slugs = () => wrapper.findAll('[data-testid^="category-row-"]')
        .map(r => r.attributes('data-testid')!.replace('category-row-', ''))
      return { wrapper, slow, slugs }
    }
    const work = { slug: 'work', name: 'Work', post_count: 0 }
    async function create(wrapper: Wrapper) {
      vi.mocked(createCategory).mockResolvedValue(work as never)
      await wrapper.findAll('button').find(b => b.text() === t('pages.spaceEditorPage.new'))!.trigger('click')
      const name = wrapper.get(`input[placeholder="${t('pages.spaceEditorPage.placeholderCategoryName')}"]`)
      await name.setValue('Work')
      await name.trigger('keydown', { key: 'Enter' })
      await flushPromises()
    }

    it('does not remove a category created since', async () => {
      const { wrapper, slow, slugs } = await deleteWithSlowList()
      await create(wrapper)
      vi.mocked(listCategories).mockResolvedValue([general, reviews, work])
      slow.resolve([general, reviews])
      await flushPromises()
      expect(slugs()).toEqual(['general', 'reviews', 'work'])
    })

    it('does not show a created category twice', async () => {
      const { wrapper, slow, slugs } = await deleteWithSlowList()
      slow.resolve([general, reviews, work])
      await flushPromises()
      await create(wrapper)
      expect(slugs()).toEqual(['general', 'reviews', 'work'])
    })

    it('does not bring back the old name of a category renamed since', async () => {
      const { wrapper, slow, slugs } = await deleteWithSlowList()
      const critique = { ...reviews, slug: 'critique', name: 'Critique' }
      vi.mocked(updateCategory).mockResolvedValue(critique as never)
      await row(wrapper, 'reviews').get('button[title="Click to rename"]').trigger('click')
      await row(wrapper, 'reviews').get('input').setValue('Critique')
      await row(wrapper, 'reviews').get('input').trigger('keydown', { key: 'Enter' })
      await flushPromises()
      vi.mocked(listCategories).mockResolvedValue([general, critique])
      slow.resolve([general, reviews])
      await flushPromises()
      expect(slugs()).toEqual(['general', 'critique'])
    })

    it('does not bring back an empty category deleted since', async () => {
      const { wrapper, slow, slugs } = await deleteWithSlowList()
      await deleteButton(wrapper, 'reviews').trigger('click')
      await flushPromises()
      wrapper.findAllComponents(ConfirmModal).at(-1)!.vm.$emit('confirm')
      await flushPromises()
      vi.mocked(listCategories).mockResolvedValue([general])
      slow.resolve([general, reviews])
      await flushPromises()
      expect(slugs()).toEqual(['general'])
    })
  })

  describe('icon and color saves that overlap', () => {
    type Save = { change: object, resolve: (row: unknown) => void, reject: (reason: Error) => void }
    async function withPendingSaves() {
      const saves: Save[] = []
      vi.mocked(updateCategory).mockImplementation(((_space: string, _category: string, change: object) =>
        new Promise((resolve, reject) => { saves.push({ change, resolve, reject }) })) as never)
      const wrapper = await render()
      const pickIcon = async (file: string) => {
        await row(wrapper, 'travel').get('.cat-icon-btn').trigger('click')
        wrapper.getComponent(MediaPickerModal).vm.$emit('select', `/media/${file}`)
        await flushPromises()
      }
      return { wrapper, saves, pickIcon }
    }

    it('saves the newer value although the older one was refused', async () => {
      const { wrapper, saves, pickIcon } = await withPendingSaves()
      await pickIcon('a.png')
      await pickIcon('b.png')
      saves[0]!.reject(new Error('refused'))
      await flushPromises()
      expect(saves.map(save => save.change)).toEqual([{ icon: 'a.png' }, { icon: 'b.png' }])
      saves[1]!.resolve({ ...travel, icon: 'b.png' })
      await flushPromises()
      expect(row(wrapper, 'travel').get('.cat-icon-btn').html()).toContain('b.png')
      expect(pageErrors(wrapper)).toEqual([])
    })

    it('keeps the reason of a refused icon when a color is saved', async () => {
      const { wrapper, saves, pickIcon } = await withPendingSaves()
      await row(wrapper, 'travel').get('.cat-color-swatch').trigger('click')
      wrapper.getComponent(ChromePicker).vm.$emit('update:modelValue', '#112233')
      await pickIcon('a.png')
      saves[1]!.reject(new Error('refused'))
      await flushPromises()
      saves[0]!.resolve({ ...travel, color: '#112233' })
      await flushPromises()
      expect(pageErrors(wrapper)).toEqual(['refused'])
    })
  })

  it('opens the delete dialog only for the category pressed last', async () => {
    const counts = { travel: deferred<{ posts: number, drafts: number }>(), general: null, reviews: deferred<{ posts: number, drafts: number }>() }
    vi.mocked(countCategoryDeletion).mockImplementation((_space, category) => counts[category as 'travel']!.promise)
    const wrapper = await render()
    await deleteButton(wrapper, 'travel').trigger('click')
    await deleteButton(wrapper, 'reviews').trigger('click')
    counts.travel.resolve({ posts: 3, drafts: 0 })
    await flushPromises()
    expect(wrapper.findComponent(DeleteCategoryModal).exists()).toBe(false)
    counts.reviews.resolve({ posts: 1, drafts: 0 })
    await flushPromises()
    expect(wrapper.getComponent(DeleteCategoryModal).props('category')).toMatchObject({ slug: 'reviews' })
  })

  it('a failed save shows its error at the top of the page and not next to the categories', async () => {
    vi.mocked(updateSpace).mockRejectedValue(new Error('offline'))
    const wrapper = await render()
    await wrapper.get(nameInput).setValue('Diary')
    await saveChanges(wrapper)
    expect(pageErrors(wrapper)).toEqual(['offline'])
    expect(wrapper.findAllComponents(SectionCard).some(section => section.findComponent(ErrorBanner).exists())).toBe(false)
  })
})

it('waits for the operator rights before it leaves out the git remotes', async () => {
  vi.mocked(listGitRemotes).mockResolvedValue([{ codename: 'mirror' }] as never)
  const wrapper = await render()
  expect(wrapper.text()).toContain(t('pages.spaceEditorPage.sectionGitRemote'))
})

// The server answers the list of git remotes only for operators.
it('opens for an administrator who is not an operator', async () => {
  operator.answer = false
  vi.mocked(getSpace).mockResolvedValue({ ...space, visibility: 'private' } as never)
  vi.mocked(listGitRemotes).mockRejectedValue(new Error('Operator permission required'))
  const wrapper = await render()
  expect(listGitRemotes).not.toHaveBeenCalled()
  expect(wrapper.text()).not.toContain('Operator permission required')
  expect(wrapper.text()).not.toContain(t('pages.spaceEditorPage.sectionGitRemote'))
  const values = wrapper.findAll<HTMLSelectElement>('select').map(select => select.element.value)
  expect(values).toContain('private')
})

it('clears the optional settings that were emptied', async () => {
  const filled = {
    ...space, description: 'About', default_visibility: 'unlisted', default_license: 'MIT',
    backend_name: 'bunny', git_remote: 'mirror',
  }
  vi.mocked(getSpace).mockResolvedValue(filled as never)
  vi.mocked(listGitRemotes).mockResolvedValue([{ codename: 'mirror' }] as never)
  vi.mocked(updateSpace).mockResolvedValue(space as never)
  const wrapper = await render()
  const fields = wrapper.findAll<HTMLInputElement>('input, select, textarea')
  const field = (value: string) => fields.find(element => element.element.value === value)!
  await field('About').setValue('')
  await field('unlisted').setValue('')
  await field('mirror').setValue('')
  wrapper.getComponent(LicensePicker).vm.$emit('update:modelValue', '')
  storageSelect(wrapper)!.vm.$emit('update:modelValue', '')
  await flushPromises()
  await saveChanges(wrapper)
  expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({
    description: '', default_visibility: '', default_license: '', backend_name: '', git_remote: '',
  }))
})

describe('settings in a save', () => {
  const optional = ['description', 'default_visibility', 'default_license', 'backend_name', 'git_remote']
  const sent = () => vi.mocked(updateSpace).mock.calls.map(([, data]) => optional.filter(key => key in data))
  const field = (wrapper: ReturnType<typeof mount>, value: string) =>
    wrapper.findAll<HTMLInputElement>('input, select, textarea').find(element => element.element.value === value)!

  it('leaves out the visibility, name and type when only the description changed', async () => {
    vi.mocked(getSpace).mockResolvedValue({ ...space, description: 'About' } as never)
    vi.mocked(updateSpace).mockResolvedValue(space as never)
    const wrapper = await render()
    await field(wrapper, 'About').setValue('News')
    await saveChanges(wrapper)
    expect(vi.mocked(updateSpace).mock.calls).toEqual([['notes', { description: 'News' }]])
  })

  it('sends only the visibility when only that changed', async () => {
    vi.mocked(updateSpace).mockResolvedValue({ ...space, visibility: 'private' } as never)
    const wrapper = await render()
    await field(wrapper, 'public').setValue('private')
    await saveChanges(wrapper)
    expect(vi.mocked(updateSpace).mock.calls).toEqual([['notes', { visibility: 'private' }]])
  })

  it('leaves out empty settings when only the name changed', async () => {
    vi.mocked(updateSpace).mockResolvedValue(space as never)
    const wrapper = await render()
    await field(wrapper, 'Notes').setValue('Diary')
    await saveChanges(wrapper)
    expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({ name: 'Diary' }))
    expect(sent()).toEqual([[]])
  })

  it('sends only the emptied setting, and only once', async () => {
    vi.mocked(getSpace).mockResolvedValue({ ...space, description: 'About', default_license: 'MIT', backend_name: 'bunny' } as never)
    vi.mocked(updateSpace).mockResolvedValue({ ...space, default_license: 'MIT', backend_name: 'bunny' } as never)
    const wrapper = await render()
    await field(wrapper, 'About').setValue('')
    await saveChanges(wrapper)
    expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({ description: '' }))
    await field(wrapper, 'Notes').setValue('Diary')
    await saveChanges(wrapper)
    expect(sent()).toEqual([['description'], []])
  })

  it('sends a changed setting again after a failed save', async () => {
    vi.mocked(getSpace).mockResolvedValue({ ...space, description: 'About' } as never)
    vi.mocked(updateSpace).mockRejectedValueOnce(new Error('offline')).mockResolvedValue(space as never)
    const wrapper = await render()
    await field(wrapper, 'About').setValue('')
    await saveChanges(wrapper)
    await saveChanges(wrapper)
    expect(sent()).toEqual([['description'], ['description']])
  })
})

it('warns while a private space stores its files on S3', async () => {
  vi.mocked(getSpace).mockResolvedValue({ ...space, visibility: 'private', backend_name: 'bunny' } as never)
  const wrapper = await render()
  const warning = 'These files can be opened by anyone on the internet with the link.'
  expect(wrapper.text()).toContain(warning)
  const select = storageSelect(wrapper)!
  for (const [storage, warns] of [['local', false], ['', false], ['bunny', true]] as const) {
    select.vm.$emit('update:modelValue', storage)
    await flushPromises()
    expect(wrapper.text().includes(warning), storage).toBe(warns)
  }
  const visibility = wrapper.findAll('select').find(element => element.element.value === 'private')!
  await visibility.setValue('public')
  expect(wrapper.text()).not.toContain(warning)
})

it('stores an uploaded category icon in the space', async () => {
  vi.mocked(listCategories).mockResolvedValue([{ slug: 'general', name: 'General', icon: null, color: null, post_count: 0 }] as never)
  const wrapper = await render()
  await wrapper.get('.cat-icon-btn').trigger('click')
  expect(wrapper.getComponent(MediaPickerModal).props('uploadSpace')).toBe('notes')
})

describe('making a space private on this page', () => {
  const warning = () => t('pages.spaceEditorPage.privateToS3Warning')
  const visibility = (wrapper: ReturnType<typeof mount>) => wrapper.findAll<HTMLSelectElement>('select')
    .find(select => [...select.element.options].some(option => option.value === 'private'))!
  const stored = (wrapper: ReturnType<typeof mount>) => storageSelect(wrapper)!.props('modelValue')

  async function pickStorage(wrapper: ReturnType<typeof mount>, name: string) {
    storageSelect(wrapper)!.vm.$emit('update:modelValue', name)
    await flushPromises()
  }

  async function renderSaved(backend_name: string | null, answered: string | null = null) {
    vi.mocked(getSpace).mockResolvedValue({ ...space, backend_name } as never)
    vi.mocked(updateSpace).mockResolvedValue({ ...space, visibility: 'private', backend_name: answered } as never)
    return render()
  }

  const sent = () => vi.mocked(updateSpace).mock.calls

  it('takes the S3 storage out of the field and leaves its removal to the server', async () => {
    const wrapper = await renderSaved('bunny')
    await visibility(wrapper).setValue('private')
    expect(stored(wrapper)).toBe('')
    expect(wrapper.text()).not.toContain(warning())
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private' }]])
    expect(stored(wrapper)).toBe('')
  })

  it('warns and sends S3 picked after Private, also the storage that was saved', async () => {
    const wrapper = await renderSaved('bunny', 'bunny')
    await visibility(wrapper).setValue('private')
    await pickStorage(wrapper, 'bunny')
    expect(wrapper.text()).toContain(warning())
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private', backend_name: 'bunny' }]])
    expect(stored(wrapper)).toBe('bunny')
  })

  it('takes out S3 picked before Private', async () => {
    const wrapper = await renderSaved(null)
    await pickStorage(wrapper, 'bunny')
    await visibility(wrapper).setValue('private')
    expect(stored(wrapper)).toBe('')
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private' }]])
  })

  it('keeps a saved local storage when S3 replaced it in the form before Private', async () => {
    const wrapper = await renderSaved('local', 'local')
    await pickStorage(wrapper, 'bunny')
    await visibility(wrapper).setValue('private')
    expect(stored(wrapper)).toBe('local')
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private' }]])
  })

  it('brings the storage back when the space is not made private after all', async () => {
    const wrapper = await renderSaved('bunny')
    await visibility(wrapper).setValue('private')
    await visibility(wrapper).setValue('public')
    expect(stored(wrapper)).toBe('bunny')
  })

  it('shows what the server stored after a save', async () => {
    vi.mocked(updateSpace).mockResolvedValue({ ...space, name: 'Diary', backend_name: 'local' } as never)
    const wrapper = await render()
    const name = wrapper.findAll<HTMLInputElement>('input').find(input => input.element.value === 'Notes')!
    await name.setValue('Diary ')
    await saveChanges(wrapper)
    expect(name.element.value).toBe('Diary')
    expect(stored(wrapper)).toBe('local')
  })
})
