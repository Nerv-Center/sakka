import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { fakeUseDialog } from '../../../test/fake-use-dialog'
import TagListsSettings from './TagListsSettings.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)

const row = (id: number, name: string, over: Record<string, unknown> = {}) => ({
  id, name, icon: 'catalog', builtin: null, tags: 10, spaces_using: 0, offered_to_all: false, offered_to: [], hidden_offers: 0, ...over,
})
const LISTS = [
  row(1, 'Rating', { icon: 'star', builtin: 'rating', tags: 4 }),
  row(2, 'Subjects', { tags: 412, spaces_using: 3, offered_to_all: true }),
  row(3, 'Places', { tags: 58, spaces_using: 1, offered_to: [{ slug: 'notes', name: 'Field notes' }, { slug: 'gallery', name: 'Gallery' }], hidden_offers: 2 }),
  row(4, 'Seasons'),
]

async function mountPage(path = '/admin/settings/tag-lists') {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/admin/settings/tag-lists', component: TagListsSettings },
      { path: '/admin/settings/tag-lists/:list', component: TagListsSettings },
    ],
  })
  router.push(path)
  await router.isReady()
  const wrapper = mount(TagListsSettings, { global: { plugins: [router], stubs: { Teleport: true } }, attachTo: document.body })
  await flushPromises()
  return { wrapper, router }
}

beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
  vi.mocked(api.listInstanceTagLists).mockResolvedValue({ lists: LISTS } as never)
})

describe('TagListsSettings', () => {
  it('lists the instance lists with where they are used and offered', async () => {
    const { wrapper } = await mountPage()
    const rows = wrapper.findAll('tbody tr').map(r => r.text())
    expect(rows[0]).toContain('Rating')
    expect(rows[0]).toContain('Built in')
    expect(rows[0]).toContain('All spaces')
    expect(rows[1]).toContain('3 spaces')
    expect(rows[1]).toContain('All spaces')
    expect(rows[2]).toContain('1 space')
    expect(rows[2]).toContain('Field notes, Gallery, 2 other spaces')
    expect(rows[3]).toContain('No spaces')
    expect(rows[3]).toContain('None')
  })

  it('offers Edit on every list and opens the editor', async () => {
    const { wrapper, router } = await mountPage()
    await wrapper.get('button[aria-label="Edit Subjects"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/admin/settings/tag-lists/2')
  })

  it('opens the editor of the built-in Rating list from its row', async () => {
    const { wrapper, router } = await mountPage()
    await wrapper.get('button[aria-label="Edit Rating"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/admin/settings/tag-lists/1')
  })

  it('creates a list and opens its editor', async () => {
    vi.mocked(api.createInstanceTagList).mockResolvedValue({ id: 9 })
    const { wrapper, router } = await mountPage()
    await wrapper.findAll('button').find(b => b.text() === 'New list')!.trigger('click')
    await wrapper.get('dialog input').setValue('Colours')
    await wrapper.get('[data-testid="name-save"]').trigger('click')
    await flushPromises()
    expect(api.createInstanceTagList).toHaveBeenCalledWith('Colours')
    expect(router.currentRoute.value.path).toBe('/admin/settings/tag-lists/9')
  })

  it('shows the text of a failed load', async () => {
    vi.mocked(api.listInstanceTagLists).mockRejectedValue(new Error('Forbidden'))
    const { wrapper } = await mountPage()
    expect(wrapper.text()).toContain('Forbidden')
  })

  it('opens the editor of the list the address names', async () => {
    vi.mocked(api.getEditorList).mockResolvedValue({
      id: 2, name: 'Subjects', icon: 'catalog', builtin: null, owner: 'instance', offered_to_all: true, tags: 0,
      kinds: [], other_spaces_using: 0, can_delete_or_merge: true,
    } as never)
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [], total: 0 } as never)
    const { wrapper, router } = await mountPage('/admin/settings/tag-lists/2')
    expect(api.getEditorList).toHaveBeenCalledWith(null, 2)
    expect(api.listInstanceTagLists).not.toHaveBeenCalled()
    expect(wrapper.find('[data-testid="tag-list-editor"]').exists()).toBe(true)
    await wrapper.get('.back-link').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/admin/settings/tag-lists')
    expect(api.listInstanceTagLists).toHaveBeenCalledTimes(1)
  })
})
