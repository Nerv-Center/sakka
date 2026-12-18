import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { fakeUseDialog } from '../../../test/fake-use-dialog'
import TagListTagsTab from './TagListTagsTab.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)

const KINDS = [{ id: 1, key: 'animal', name: 'Animal', hue: 'green', cardinality: 'many', sort: 0, tags: 1 }]
const KESTREL = { id: 21, kind: 1, name: 'kestrel', canonical: 'kestrel', aliases: ['falco tinnunculus'], implies: [{ id: 22, name: 'bird' }], media_items: 22 }

async function mountTab() {
  vi.mocked(api.searchTags).mockResolvedValue({ tags: [KESTREL], total: 1 } as never)
  const wrapper = mount(TagListTagsTab, {
    props: { space: null, list: 7, kinds: KINDS, canDeleteOrMerge: true, builtin: false },
    global: { stubs: { Teleport: true } },
    attachTo: document.body,
  })
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

describe('TagListTagsTab', () => {
  it('delete_confirmation_shows_counts', async () => {
    vi.mocked(api.getTagImpact).mockResolvedValue({ visible_items: 18, other_items: 4, implications: 2 })
    vi.mocked(api.deleteTag).mockResolvedValue(undefined)
    const wrapper = await mountTab()
    await wrapper.get('button[aria-label="Delete kestrel"]').trigger('click')
    await flushPromises()
    expect(api.getTagImpact).toHaveBeenCalledWith(null, 7, 21)
    const modal = wrapper.get('dialog')
    expect(modal.text()).toContain('Delete the tag "kestrel"?')
    expect(modal.text()).toContain('18 media items in spaces you can see and 4 in other spaces lose this tag.')
    expect(modal.findAll('p').map(p => p.text())).toHaveLength(2)
    expect(modal.text()).toContain('2 implications that name it are removed.')
    expect(api.deleteTag).not.toHaveBeenCalled()
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(api.deleteTag).toHaveBeenCalledWith(null, 7, 21)
  })

  it('leaves counts that are zero out of the delete confirmation', async () => {
    vi.mocked(api.getTagImpact).mockResolvedValue({ visible_items: 3, other_items: 0, implications: 0 })
    const wrapper = await mountTab()
    await wrapper.get('button[aria-label="Delete kestrel"]').trigger('click')
    await flushPromises()
    const text = wrapper.get('dialog').text()
    expect(text).toContain('3 media items in spaces you can see lose this tag.')
    expect(text).not.toContain('other spaces')
    expect(text).not.toContain('implication')
  })

  it('shows the error text of a refused delete and keeps the tag listed', async () => {
    vi.mocked(api.getTagImpact).mockResolvedValue({ visible_items: 0, other_items: 0, implications: 0 })
    vi.mocked(api.deleteTag).mockRejectedValue(new Error('used by 2 other spaces'))
    const wrapper = await mountTab()
    await wrapper.get('button[aria-label="Delete kestrel"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Tag not deleted: used by 2 other spaces')
    expect(wrapper.text()).toContain('kestrel')
  })

  it('creates a tag of the chosen kind and reloads the table', async () => {
    vi.mocked(api.createTag).mockResolvedValue({ id: 30 })
    const wrapper = await mountTab()
    await wrapper.findAll('button').find(b => b.text() === 'New tag')!.trigger('click')
    await wrapper.get('dialog input').setValue('heron')
    await wrapper.get('[data-testid="name-save"]').trigger('click')
    await flushPromises()
    expect(api.createTag).toHaveBeenCalledWith(null, 7, { name: 'heron', kind: 1 })
    expect(api.searchTags).toHaveBeenCalledTimes(2)
    expect(wrapper.emitted('changed')).toHaveLength(1)
  })

  it('searches the list by name after typing', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = await mountTab()
      await wrapper.get('input[placeholder="Search tags..."]').setValue('kest')
      await vi.advanceTimersByTimeAsync(300)
      expect(api.searchTags).toHaveBeenLastCalledWith(null, 7, { q: 'kest', kind: null, limit: 50, offset: 0 })
    } finally { vi.useRealTimers() }
  })

  it('offers only Edit on a built-in list', async () => {
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [KESTREL], total: 1 } as never)
    const wrapper = mount(TagListTagsTab, {
      props: { space: null, list: 1, kinds: KINDS, canDeleteOrMerge: false, builtin: true },
      global: { stubs: { Teleport: true } }, attachTo: document.body,
    })
    await flushPromises()
    expect(wrapper.find('button[aria-label="Edit tag kestrel"]').exists()).toBe(true)
    expect(wrapper.find('button[aria-label="Merge kestrel"]').exists()).toBe(false)
    expect(wrapper.find('button[aria-label="Delete kestrel"]').exists()).toBe(false)
    expect(wrapper.findAll('button').map(b => b.text())).not.toContain('New tag')
  })

  it('steps back a page when the last tag of the last page is deleted', async () => {
    const second = { ...KESTREL, id: 51, name: 'wren', canonical: 'wren' }
    vi.mocked(api.searchTags).mockImplementation(async (_s, _l, params) => {
      const offset = params?.offset ?? 0
      if (offset === 0) return { tags: [KESTREL], total: deleted ? 50 : 51 } as never
      return { tags: deleted ? [] : [second], total: deleted ? 50 : 51 } as never
    })
    let deleted = false
    vi.mocked(api.getTagImpact).mockResolvedValue({ visible_items: 0, other_items: 0, implications: 0 })
    vi.mocked(api.deleteTag).mockImplementation(async () => { deleted = true })
    const wrapper = mount(TagListTagsTab, {
      props: { space: null, list: 7, kinds: KINDS, canDeleteOrMerge: true, builtin: false },
      global: { stubs: { Teleport: true } }, attachTo: document.body,
    })
    await flushPromises()
    await wrapper.findAll('button').find(b => b.text() === '\u2192')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('wren')
    await wrapper.get('button[aria-label="Delete wren"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('kestrel')
    expect(wrapper.text()).not.toContain('No tags.')
    expect(vi.mocked(api.searchTags).mock.calls.at(-1)![2]).toMatchObject({ offset: 0 })
  })

  it('sends no search after it is gone', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = await mountTab()
      await wrapper.get('input[placeholder="Search tags..."]').setValue('kest')
      wrapper.unmount()
      await vi.advanceTimersByTimeAsync(500)
      expect(api.searchTags).toHaveBeenCalledTimes(1)
    } finally { vi.useRealTimers() }
  })

  it('keeps the reason on the disabled Merge and Delete of a phone card', async () => {
    vi.spyOn(window, 'matchMedia').mockReturnValue({
      matches: true, media: '', onchange: null,
      addEventListener: vi.fn(), removeEventListener: vi.fn(),
      addListener: vi.fn(), removeListener: vi.fn(), dispatchEvent: vi.fn(),
    })
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [KESTREL], total: 1 } as never)
    const wrapper = mount(TagListTagsTab, {
      props: { space: null, list: 7, kinds: KINDS, canDeleteOrMerge: false, builtin: false },
      global: { stubs: { Teleport: true } }, attachTo: document.body,
    })
    await flushPromises()
    expect(wrapper.find('table').exists()).toBe(false)
    for (const label of ['Merge kestrel', 'Delete kestrel']) {
      const button = wrapper.get(`button[aria-label="${label}"]`)
      expect(button.attributes('disabled')).toBeDefined()
      expect(button.element.parentElement!.getAttribute('title')).toBe('Only an instance admin can do this')
    }
  })

  it('says Tag not deleted when the server gives no reason', async () => {
    vi.mocked(api.getTagImpact).mockResolvedValue({ visible_items: 0, other_items: 0, implications: 0 })
    vi.mocked(api.deleteTag).mockRejectedValue(new Error(''))
    const wrapper = await mountTab()
    await wrapper.get('button[aria-label="Delete kestrel"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Tag not deleted.')
    expect(wrapper.text()).not.toContain('Tag lists not loaded')
  })
})
