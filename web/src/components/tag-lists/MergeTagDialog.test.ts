import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

import MergeTagDialog from './MergeTagDialog.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

const KITTY = { id: 11, kind: 1, name: 'kitty', canonical: 'kitty', aliases: [], implies: [], media_items: 40 }
const CAT = { id: 12, kind: 1, name: 'cat', canonical: 'cat', aliases: [], implies: [], media_items: 112 }

async function mountDialog() {
  vi.mocked(api.searchTags).mockResolvedValue({ tags: [KITTY, CAT], total: 2 } as never)
  vi.mocked(api.getTagImpact).mockResolvedValue({ visible_items: 37, other_items: 3, implications: 0 })
  vi.mocked(api.mergeTag).mockResolvedValue(undefined)
  const wrapper = mount(MergeTagDialog, {
    props: { space: 'gallery', list: 7, tag: KITTY, kinds: [{ id: 1, key: 'animal', name: 'Animal', hue: 'green', cardinality: 'many', sort: 0, tags: 2 }] },
    global: { stubs: { Teleport: true } }, attachTo: document.body,
  })
  await flushPromises()
  return wrapper
}

describe('MergeTagDialog', () => {
  it('asks the server for the first 20 tags only once opened, and leaves out the merged tag', async () => {
    const wrapper = await mountDialog()
    expect(api.searchTags).not.toHaveBeenCalled()
    await wrapper.get('.select-trigger').trigger('click')
    await flushPromises()
    expect(api.searchTags).toHaveBeenCalledTimes(1)
    expect(api.searchTags).toHaveBeenCalledWith('gallery', 7, { q: '', limit: 20 })
    expect(wrapper.findAll('[role="option"]').map(o => o.text())).toEqual(['cat Animal'])
  })

  it('searches the server for the typed text after a pause', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = await mountDialog()
      await wrapper.get('.select-trigger').trigger('click')
      await wrapper.get('input[role="combobox"]').setValue('ca')
      expect(api.searchTags).toHaveBeenCalledTimes(1)
      await vi.advanceTimersByTimeAsync(300)
      expect(api.searchTags).toHaveBeenLastCalledWith('gallery', 7, { q: 'ca', limit: 20 })
    } finally { vi.useRealTimers() }
  })

  it('says what the merge does once a tag is chosen, and merges into it', async () => {
    const wrapper = await mountDialog()
    expect(wrapper.find('[data-testid="merge-summary"]').exists()).toBe(false)
    expect(wrapper.get('[data-testid="merge-confirm"]').attributes('disabled')).toBeDefined()
    await wrapper.get('.select-trigger').trigger('click')
    await wrapper.get('[role="option"]').trigger('click')
    expect(wrapper.get('[data-testid="merge-summary"]').text())
      .toBe('40 media items move to "cat", 3 of them in other spaces. "kitty" becomes an alias of "cat".')
    await wrapper.get('[data-testid="merge-confirm"]').trigger('click')
    await flushPromises()
    expect(api.mergeTag).toHaveBeenCalledWith('gallery', 7, 11, 12)
    expect(wrapper.emitted('merged')).toHaveLength(1)
  })

  it('shows the text of a refused merge', async () => {
    const wrapper = await mountDialog()
    vi.mocked(api.mergeTag).mockRejectedValue(new Error('Only an instance admin can do this'))
    await wrapper.get('.select-trigger').trigger('click')
    await wrapper.get('[role="option"]').trigger('click')
    await wrapper.get('[data-testid="merge-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Not merged: Only an instance admin can do this')
    expect(wrapper.emitted('merged')).toBeUndefined()
  })

  it('has a translated placeholder and shows the kind of each candidate', async () => {
    const wrapper = await mountDialog()
    expect(wrapper.get('.select-trigger').text()).toContain('Choose a tag')
    await wrapper.get('.select-trigger').trigger('click')
    await flushPromises()
    expect(wrapper.get('[role="option"]').text()).toBe('cat Animal')
  })

  it('shows a loading row until the first answer arrives', async () => {
    const wrapper = await mountDialog()
    let answer!: (value: unknown) => void
    vi.mocked(api.searchTags).mockReturnValue(new Promise(resolve => { answer = resolve }) as never)
    await wrapper.get('.select-trigger').trigger('click')
    expect(wrapper.text()).toContain('Loading...')
    expect(wrapper.text()).not.toContain('No results')
    answer({ tags: [], total: 0 })
    await flushPromises()
    expect(wrapper.text()).not.toContain('Loading...')
    expect(wrapper.text()).toContain('No results')
  })

  it('names what failed when the server gives no reason', async () => {
    const wrapper = await mountDialog()
    vi.mocked(api.mergeTag).mockRejectedValue(new Error(''))
    await wrapper.get('.select-trigger').trigger('click')
    await wrapper.get('[role="option"]').trigger('click')
    await wrapper.get('[data-testid="merge-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Not merged.')
  })
})
