import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

import TagListSpacesTab from './TagListSpacesTab.vue'
import { listSpaces } from '@/api/client'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

vi.mock('@/api/client', () => ({ listSpaces: vi.fn() }))

const SPACES = [
  { slug: 'notes', name: 'Field notes' }, { slug: 'gallery', name: 'Gallery' },
  { slug: 'recipes', name: 'Recipes' }, { slug: 'garden', name: 'Garden' },
]

async function mountTab(space: string | null = null) {
  vi.mocked(listSpaces).mockResolvedValue(SPACES as never)
  vi.mocked(api.getListSpaces).mockResolvedValue({
    offered_to_all: false, hidden_added: 2,
    spaces: [
      { slug: 'notes', name: 'Field notes', offered: true, added: true },
      { slug: 'recipes', name: 'Recipes', offered: true, added: false },
    ],
  })
  const wrapper = mount(TagListSpacesTab, { props: { space, list: 7 }, attachTo: document.body })
  await flushPromises()
  return wrapper
}

describe('TagListSpacesTab', () => {
  it('shows each space with its state and counts the spaces it cannot name', async () => {
    const wrapper = await mountTab()
    const rows = wrapper.findAll('tbody tr').map(r => r.text())
    expect(rows[0]).toContain('Field notes')
    expect(rows[0]).toContain('Added')
    expect(rows[1]).toContain('Recipes')
    expect(rows[1]).toContain('Offered')
    expect(wrapper.text()).toContain('2 other spaces added this list.')
  })

  it('withdraws from a space and reloads', async () => {
    vi.mocked(api.withdrawList).mockResolvedValue(undefined)
    const wrapper = await mountTab()
    await wrapper.get('button[aria-label="Withdraw from Recipes"]').trigger('click')
    await flushPromises()
    expect(api.withdrawList).toHaveBeenCalledWith(null, 7, 'recipes')
    expect(api.getListSpaces).toHaveBeenCalledTimes(2)
    expect(wrapper.emitted('changed')).toHaveLength(1)
  })

  it('turns offering to all spaces on and off for an instance list', async () => {
    vi.mocked(api.setOfferedToAll).mockResolvedValue(undefined)
    const wrapper = await mountTab()
    await wrapper.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(api.setOfferedToAll).toHaveBeenCalledWith(7, true)
  })

  it('has no switch for all spaces on a list a space owns, and offers only spaces not yet listed or owning it', async () => {
    const wrapper = await mountTab('gallery')
    expect(wrapper.find('[role="switch"]').exists()).toBe(false)
    await wrapper.get('.select-trigger').trigger('click')
    expect(wrapper.findAll('[role="option"]').map(o => o.text())).toEqual(['Garden'])
    vi.mocked(api.offerList).mockResolvedValue(undefined)
    await wrapper.get('[role="option"]').trigger('click')
    await flushPromises()
    expect(api.offerList).toHaveBeenCalledWith('gallery', 7, 'garden')
  })

  it('shows the text of a refused action', async () => {
    const wrapper = await mountTab()
    vi.mocked(api.withdrawList).mockRejectedValue(new Error('Space not found'))
    await wrapper.get('button[aria-label="Withdraw from Recipes"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Not saved: Space not found')
  })
})
