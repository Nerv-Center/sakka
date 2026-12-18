import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import type { SpaceInfo } from '@/api/types'
import { fakeUseDialog } from '../../../test/fake-use-dialog'
import SpaceMediaTagsSurface from './SpaceMediaTagsSurface.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const push = vi.hoisted(() => vi.fn())
vi.mock('vue-router', async importOriginal => ({ ...await importOriginal<typeof import('vue-router')>(), useRouter: () => ({ push }) }))
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)

const GALLERY = {
  slug: 'gallery', name: 'Gallery', description: null, theme: null, space_type: 'blog', category_count: 0,
  layout: null, cover: null, cover_remix_id: null, visibility: 'public', default_visibility: null,
  default_license: null, backend_name: null, git_remote: null,
} as SpaceInfo

const row = (id: number, name: string, owner: unknown, over: Record<string, unknown> = {}) => ({ id, name, icon: 'catalog', builtin: null, tags: 5, owner, ...over })
const LISTS = {
  lists: [
    row(1, 'Rating', { kind: 'instance' }, { icon: 'star', builtin: 'rating', tags: 4 }),
    row(2, 'Subjects', { kind: 'instance' }, { tags: 412 }),
    row(3, 'Gallery characters', { kind: 'this_space' }, { icon: 'user', tags: 37 }),
    row(4, 'Places', { kind: 'hidden_space' }, { tags: 58 }),
  ],
  offered: [row(5, 'Seasons', { kind: 'space', slug: 'notes', name: 'Field notes' }, { tags: 4 })],
}

async function mountSurface() {
  vi.mocked(api.listSpaceTagLists).mockResolvedValue(LISTS as never)
  const wrapper = mount(SpaceMediaTagsSurface, { props: { scope: GALLERY }, global: { stubs: { Teleport: true } }, attachTo: document.body })
  await flushPromises()
  return wrapper
}

const rowOf = (wrapper: Awaited<ReturnType<typeof mountSurface>>, name: string) =>
  wrapper.findAll('[data-testid="space-list-row"]').find(r => r.text().includes(name))!

beforeEach(() => {
  vi.resetAllMocks()
  push.mockReset()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

describe('SpaceMediaTagsSurface', () => {
  it('remove_asks_then_removes', async () => {
    vi.mocked(api.getAttachmentImpact).mockResolvedValue({ media_items: 96 })
    vi.mocked(api.removeListFromSpace).mockResolvedValue(undefined)
    const wrapper = await mountSurface()
    await rowOf(wrapper, 'Subjects').get('button[aria-label="Remove Subjects"]').trigger('click')
    await flushPromises()
    expect(api.getAttachmentImpact).toHaveBeenCalledWith('gallery', 2)
    const modal = wrapper.get('dialog')
    expect(modal.text()).toContain('Remove "Subjects" from Gallery?')
    expect(modal.text()).toContain('Its tags are hidden on 96 media items in Gallery until the list is added again.')
    expect(api.removeListFromSpace).not.toHaveBeenCalled()
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(api.removeListFromSpace).toHaveBeenCalledWith('gallery', 2)
    expect(api.listSpaceTagLists).toHaveBeenCalledTimes(2)
  })

  it('own_list_has_edit_not_remove', async () => {
    const wrapper = await mountSurface()
    const own = rowOf(wrapper, 'Gallery characters')
    expect(own.find('button[aria-label="Edit Gallery characters"]').exists()).toBe(true)
    expect(own.find('button[aria-label="Remove Gallery characters"]').exists()).toBe(false)
    const rating = rowOf(wrapper, 'Rating')
    expect(rating.findAll('button')).toHaveLength(0)
    expect(rating.text()).toContain('Built in')
    const instance = rowOf(wrapper, 'Subjects')
    expect(instance.find('button[aria-label="Remove Subjects"]').exists()).toBe(true)
    expect(instance.find('button[aria-label="Edit Subjects"]').exists()).toBe(false)
    await own.get('button[aria-label="Edit Gallery characters"]').trigger('click')
    expect(push).toHaveBeenCalledWith('/s/gallery/media-tags/3')
  })

  it('names the owner of each list and offers the lists that are not added', async () => {
    vi.mocked(api.addListToSpace).mockResolvedValue(undefined)
    const wrapper = await mountSurface()
    expect(rowOf(wrapper, 'Subjects').text()).toContain('Instance, 412 tags')
    expect(rowOf(wrapper, 'Gallery characters').text()).toContain('This space, 37 tags')
    expect(rowOf(wrapper, 'Places').text()).toContain('Another space, 58 tags')
    const offered = wrapper.get('[data-testid="offered-list-row"]')
    expect(offered.text()).toContain('Field notes, 4 tags')
    await offered.get('button[aria-label="Add Seasons"]').trigger('click')
    await flushPromises()
    expect(api.addListToSpace).toHaveBeenCalledWith('gallery', 5)
  })

  it('shows the error text of a failed removal', async () => {
    vi.mocked(api.getAttachmentImpact).mockResolvedValue({ media_items: 0 })
    vi.mocked(api.removeListFromSpace).mockRejectedValue(new Error('the server returned 500'))
    const wrapper = await mountSurface()
    await rowOf(wrapper, 'Places').get('button[aria-label="Remove Places"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Could not remove "Places": the server returned 500')
  })

  it('says the media count was not loaded, not that the removal failed', async () => {
    vi.mocked(api.getAttachmentImpact).mockRejectedValue(new Error('the server returned 500'))
    const wrapper = await mountSurface()
    await rowOf(wrapper, 'Places').get('button[aria-label="Remove Places"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Media count for "Places" not loaded: the server returned 500')
    expect(wrapper.text()).not.toContain('Could not remove')
    expect(api.removeListFromSpace).not.toHaveBeenCalled()
  })

  it('loads no lists while an editor is shown, and does when the lists page returns', async () => {
    vi.mocked(api.listSpaceTagLists).mockResolvedValue(LISTS as never)
    vi.mocked(api.getEditorList).mockResolvedValue({
      id: 3, name: 'Gallery characters', icon: 'user', builtin: null, owner: 'space', offered_to_all: false, tags: 0,
      kinds: [], other_spaces_using: 0, can_delete_or_merge: true,
    } as never)
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [], total: 0 } as never)
    const wrapper = mount(SpaceMediaTagsSurface, { props: { scope: GALLERY, listKey: '3' }, global: { stubs: { Teleport: true } }, attachTo: document.body })
    await flushPromises()
    expect(api.getEditorList).toHaveBeenCalledWith('gallery', 3)
    expect(api.listSpaceTagLists).not.toHaveBeenCalled()
    await wrapper.setProps({ listKey: undefined })
    await flushPromises()
    expect(api.listSpaceTagLists).toHaveBeenCalledTimes(1)
  })
})
