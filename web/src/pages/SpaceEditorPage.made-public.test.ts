import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import {
  getSpace, updateSpace, getSettings, getSpaceScopedSettings, listSpaces, listCategories, listCategoryDeletions,
  listSpacePermissions, listUsers, getThemeAssignments, listGitRemotes,
} from '@/api/client'
import { listMediaBackends } from '@/api/media'
import en from '@/i18n/messages'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SpaceEditorPage from './SpaceEditorPage.vue'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(), updateSpace: vi.fn(), getSettings: vi.fn(), getSpaceScopedSettings: vi.fn(),
  listSpaces: vi.fn(), listCategories: vi.fn(), listCategoryDeletions: vi.fn(), listPosts: vi.fn(),
  createCategory: vi.fn(), updateCategory: vi.fn(), deleteCategory: vi.fn(),
  listSpacePermissions: vi.fn(), setSpacePermission: vi.fn(), deleteSpacePermission: vi.fn(),
  listUsers: vi.fn(), getThemeAssignments: vi.fn(), listGitRemotes: vi.fn(),
}))
vi.mock('@/api/media', () => ({ listMediaBackends: vi.fn() }))
enableAutoUnmount(afterEach)

const space = { name: 'Notes', slug: 'notes', description: '', space_type: 'blog', visibility: 'private' }
const files = (private_files: number) => ({ values: { visibility: 'private' }, private_files })

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(getSpace).mockResolvedValue(space as never)
  vi.mocked(updateSpace).mockImplementation(async (_, data) => ({ ...space, ...data }) as never)
  vi.mocked(getSettings).mockResolvedValue({ themes: [], config: {} } as never)
  for (const list of [listSpaces, listCategories, listCategoryDeletions, listSpacePermissions, listUsers, getThemeAssignments, listGitRemotes]) {
    vi.mocked(list).mockResolvedValue([] as never)
  }
  vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', upload_backend: 'local', private_upload_backend: 'local', backends: ['local'], s3_backends: [] })
})

async function open() {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/spaces/:slug', component: SpaceEditorPage }, { path: '/:rest(.*)*', component: { template: '<div />' } }] })
  await router.push('/admin/spaces/notes')
  const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
  const wrapper = mount(SpaceEditorPage, { attachTo: document.body, global: { plugins: [router, i18n], stubs: { MediaPickerModal: true } } })
  await flushPromises()
  const visibility = wrapper.findAll<HTMLSelectElement>('select')
    .find(select => [...select.element.options].some(option => option.value === 'private'))!
  return {
    wrapper,
    visibility,
    pick: (value: string) => visibility.setValue(value),
    save: async () => {
      await wrapper.findAll('button').find(button => button.text() === i18n.global.t('pages.spaceEditorPage.save'))!.trigger('click')
      await flushPromises()
    },
  }
}

const inBody = <T extends Element>(selector: string) => document.body.querySelector<T>(selector)
async function click(testid: string) {
  inBody<HTMLElement>(`[data-testid="${testid}"]`)!.click()
  await flushPromises()
}
const sent = () => vi.mocked(updateSpace).mock.calls

describe('taking a space out of private on this page', () => {
  it.each([
    [false, [['notes', { visibility: 'public' }]]],
    [true, [['notes', { visibility: 'public' }, { makeFilesPublic: true }]]],
  ])('asks about the private files before the save, ticked: %s', async (ticked, calls) => {
    const { pick, save, visibility } = await open()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce(files(214))
    await pick('public')
    await save()
    expect(inBody('dialog')!.textContent).toContain('Make this space public?')
    expect(inBody('dialog')!.textContent).toContain('214 files in this space are private.')
    expect(sent()).toEqual([])
    if (ticked) await click('confirm-choice')
    await click('confirm-modal-confirm')
    expect(sent()).toEqual(calls)
    expect(inBody('dialog')).toBeNull()
    expect(visibility.element.value).toBe('public')
  })

  it('saves nothing after Cancel, and asks again with an empty checkbox', async () => {
    const { pick, save } = await open()
    vi.mocked(getSpaceScopedSettings).mockResolvedValue(files(3))
    await pick('unlisted')
    await save()
    await click('confirm-choice')
    await click('confirm-modal-cancel')
    expect(inBody('dialog')).toBeNull()
    expect(sent()).toEqual([])
    await save()
    expect(inBody('dialog')!.textContent).toContain('Make this space unlisted?')
    expect(inBody<HTMLInputElement>('[data-testid="confirm-choice"]')!.checked).toBe(false)
  })

  it('says how many files stayed private', async () => {
    const { wrapper, pick, save } = await open()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce(files(3))
    vi.mocked(updateSpace).mockResolvedValueOnce({ ...space, visibility: 'public', private_files: 2 } as never)
    await pick('public')
    await save()
    await click('confirm-choice')
    await click('confirm-modal-confirm')
    expect(wrapper.get('[role="status"]').text()).toContain('2 files are still private. Make them public on the Media page.')
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce({ values: { visibility: 'public' }, private_files: 2 })
    await pick('unlisted')
    await save()
    expect(inBody('dialog')).toBeNull()
    expect(wrapper.text()).not.toContain('still private')
  })

  it('shows the error of a failed save and says nothing about the files', async () => {
    const { wrapper, pick, save } = await open()
    vi.mocked(getSpaceScopedSettings).mockResolvedValue(files(3))
    vi.mocked(updateSpace).mockRejectedValueOnce(new Error('offline'))
    await pick('public')
    await save()
    await click('confirm-choice')
    await click('confirm-modal-confirm')
    expect(wrapper.text()).toContain('offline')
    expect(getSpaceScopedSettings).toHaveBeenCalledOnce()
  })

  it('saves at once without private files, and without a read when the space stays private', async () => {
    const { wrapper, pick, save } = await open()
    const name = wrapper.findAll<HTMLInputElement>('input').find(input => input.element.value === 'Notes')!
    await name.setValue('Diary')
    await save()
    expect(getSpaceScopedSettings).not.toHaveBeenCalled()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce(files(0))
    await pick('public')
    await save()
    expect(sent()).toEqual([['notes', { name: 'Diary' }], ['notes', { visibility: 'public' }]])
    expect(inBody('dialog')).toBeNull()
  })

  it('keeps the other changes of the page after Cancel and saves them with the space', async () => {
    const { wrapper, pick, save } = await open()
    vi.mocked(getSpaceScopedSettings).mockResolvedValue(files(3))
    const name = wrapper.findAll<HTMLInputElement>('input').find(input => input.element.value === 'Notes')!
    await name.setValue('Diary')
    await pick('public')
    await save()
    await click('confirm-modal-cancel')
    expect(name.element.value).toBe('Diary')
    await save()
    await click('confirm-modal-confirm')
    expect(sent()).toEqual([['notes', { name: 'Diary', visibility: 'public' }]])
  })

  it('keeps the visibility it asks about while the files are counted', async () => {
    const { pick, save, visibility } = await open()
    let count: (value: ReturnType<typeof files>) => void = () => {}
    vi.mocked(getSpaceScopedSettings).mockReturnValueOnce(new Promise(resolve => { count = resolve }))
    await pick('unlisted')
    await save()
    expect(visibility.element.disabled).toBe(true)
    count(files(3))
    await flushPromises()
    expect(visibility.element.disabled).toBe(false)
    await click('confirm-modal-confirm')
    expect(sent()).toEqual([['notes', { visibility: 'unlisted' }]])
  })

  it('asks when another administrator made the space private after the page was opened', async () => {
    vi.mocked(getSpace).mockResolvedValue({ ...space, visibility: 'unlisted' } as never)
    const { pick, save } = await open()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce(files(3))
    await pick('public')
    await save()
    expect(inBody('dialog')!.textContent).toContain('3 files in this space are private.')
    await click('confirm-modal-cancel')
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce(files(3))
    await pick('unlisted')
    await save()
    expect(inBody('dialog')!.textContent).toContain('Make this space unlisted?')
    expect(sent()).toEqual([])
    await click('confirm-modal-confirm')
    expect(sent()).toEqual([['notes', { visibility: 'unlisted' }]])
  })

  it('saves nothing when the files cannot be read', async () => {
    const { wrapper, pick, save } = await open()
    vi.mocked(getSpaceScopedSettings).mockRejectedValueOnce(new Error('settings are unreadable'))
    await pick('public')
    await save()
    expect(wrapper.text()).toContain('settings are unreadable')
    expect(sent()).toEqual([])
    expect(inBody('dialog')).toBeNull()
  })
})

it.each(['before', 'after'] as const)(
  'handles S3 picked %s returning to Private after Cancel',
  async (when) => {
    vi.mocked(getSpace).mockResolvedValue({
      ...space, visibility: 'unlisted', backend_name: 'local',
    } as never)
    vi.mocked(listMediaBackends).mockResolvedValue({
      default_backend: 'local', upload_backend: 'local',
      private_upload_backend: 'local',
      backends: ['local', 'bunny'], s3_backends: ['bunny'],
    })

    const { wrapper, pick, save, visibility } = await open()
    const name = wrapper.findAll<HTMLInputElement>('input')
      .find(input => input.element.value === 'Notes')!
    const storage = wrapper.findAllComponents(SearchSelect)
      .find(s => (s.props('options') as { slug: string }[])
        .some(o => o.slug === 'bunny'))!

    async function pickBunny() {
      expect(storage.props('disabled')).toBe(false)
      storage.vm.$emit('update:modelValue', 'bunny')
      await flushPromises()
      expect(storage.props('modelValue')).toBe('bunny')
    }

    expect(storage.props('modelValue')).toBe('local')
    await name.setValue('Diary')
    if (when === 'before') await pickBunny()

    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce(files(3))
    await pick('public')
    await save()
    expect(inBody('dialog')!.textContent)
      .toContain('Make this space public?')
    await click('confirm-modal-cancel')
    expect(inBody('dialog')).toBeNull()
    expect(visibility.element.disabled).toBe(false)
    expect(sent()).toEqual([])

    await pick('private')
    if (when === 'after') await pickBunny()

    const selected = storage.props('modelValue')
    expect(name.element.value).toBe('Diary')
    await save()

    expect({ selected, calls: sent() }).toEqual({
      selected: when === 'before' ? 'local' : 'bunny',
      calls: [['notes', when === 'before'
        ? { name: 'Diary' }
        : { name: 'Diary', backend_name: 'bunny' }]],
    })
    expect(getSpaceScopedSettings).toHaveBeenCalledOnce()
  },
)
