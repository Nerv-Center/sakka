import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { listSpaces } from '@/api/client'
import { fakeUseDialog } from '../../../test/fake-use-dialog'
import { fakeUsePopover, popoverCall } from '../../../test/fake-use-popover'
import TagListEditor from './TagListEditor.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
vi.mock('@/api/client', () => ({ listSpaces: vi.fn() }))
const mood = vi.hoisted(() => ({ useDialog: vi.fn(), usePopover: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)

const KINDS = [{ id: 1, key: 'general', name: 'General', hue: 'grey', cardinality: 'many', sort: 0, tags: 2 }]
const TAGS = [
  { id: 11, kind: 1, name: 'cat', canonical: 'cat', aliases: ['kitty'], implies: [], media_items: 12 },
  { id: 12, kind: 1, name: 'dog', canonical: 'dog', aliases: [], implies: [], media_items: 3 },
]

function editorList(over: Record<string, unknown> = {}) {
  return {
    id: 7, name: 'Subjects', icon: 'catalog', builtin: null, owner: 'instance', offered_to_all: false,
    tags: 2, kinds: KINDS, other_spaces_using: 0, can_delete_or_merge: true, ...over,
  }
}

async function mountEditor(list: Record<string, unknown> = {}, props: Record<string, unknown> = {}) {
  vi.mocked(api.getEditorList).mockResolvedValue(editorList(list) as never)
  vi.mocked(api.searchTags).mockResolvedValue({ tags: TAGS, total: 2 } as never)
  const wrapper = mount(TagListEditor, {
    props: { space: null, list: 7, backLabel: 'Tag lists', ...props },
    global: { stubs: { Teleport: true } },
    attachTo: document.body,
  })
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
  mood.usePopover.mockImplementation(fakeUsePopover())
})

describe('TagListEditor', () => {
  it('rating_has_no_rename_or_delete', async () => {
    const wrapper = await mountEditor({
      id: 1, name: 'Rating', icon: 'star', builtin: 'rating', can_delete_or_merge: false,
      kinds: [{ ...KINDS[0], key: 'rating', name: 'Rating', cardinality: 'one' }],
    })
    const buttons = wrapper.findAll('button').map(b => b.text())
    expect(buttons).not.toContain('Rename list')
    expect(buttons).not.toContain('Delete list')
    expect(wrapper.find('button[aria-label="List icon"]').attributes('disabled')).toBeDefined()
    expect(buttons).not.toContain('New tag')
    expect(wrapper.find('[role="tab"][data-value="spaces"]').exists()).toBe(false)
    expect(wrapper.text()).not.toContain('Only an instance admin')
  })

  it('delete_and_merge_disabled_when_another_space_uses_list', async () => {
    const wrapper = await mountEditor({ can_delete_or_merge: false, other_spaces_using: 2, owner: 'space' }, { space: 'gallery' })
    expect(wrapper.text()).toContain('Used in 2 other spaces. Only an instance admin can delete this list or delete and merge its tags.')
    const del = wrapper.findAll('button').find(b => b.text() === 'Delete list')!
    expect(del.attributes('disabled')).toBeDefined()
    expect(wrapper.get('button[aria-label="Merge cat"]').attributes('disabled')).toBeDefined()
    expect(wrapper.get('button[aria-label="Delete cat"]').attributes('disabled')).toBeDefined()
    // Renaming stays available to the space's admin.
    expect(wrapper.findAll('button').find(b => b.text() === 'Rename list')!.attributes('disabled')).toBeUndefined()
    // Edit tag keeps Delete tag in view, disabled, with the same reason.
    await wrapper.get('button[aria-label="Edit tag cat"]').trigger('click')
    const deleteTag = wrapper.findAll('dialog button').find(b => b.text() === 'Delete tag')!
    expect(deleteTag.attributes('disabled')).toBeDefined()
    expect(deleteTag.element.parentElement!.getAttribute('title')).toBe('Only an instance admin can do this')
  })

  it('reloads the list after the Spaces tab changes something', async () => {
    vi.mocked(api.getListSpaces).mockResolvedValue({
      offered_to_all: false, hidden_added: 0,
      spaces: [{ slug: 'recipes', name: 'Recipes', offered: true, added: false }],
    })
    vi.mocked(api.withdrawList).mockResolvedValue(undefined)
    vi.mocked(listSpaces).mockResolvedValue([{ slug: 'recipes', name: 'Recipes' }] as never)
    const wrapper = await mountEditor()
    expect(api.getEditorList).toHaveBeenCalledTimes(1)
    await wrapper.get('[role="tab"][data-value="spaces"]').trigger('click')
    await flushPromises()
    await wrapper.get('button[aria-label="Withdraw from Recipes"]').trigger('click')
    await flushPromises()
    expect(api.withdrawList).toHaveBeenCalledWith(null, 7, 'recipes')
    expect(api.getEditorList).toHaveBeenCalledTimes(2)
  })

  it('icon_picker_sets_icon', async () => {
    vi.mocked(api.updateList).mockResolvedValue(undefined)
    const wrapper = await mountEditor()
    expect(wrapper.find('button[aria-label="Star"]').exists()).toBe(false)
    popoverCall(mood.usePopover).controller().open()
    await flushPromises()
    const choices = wrapper.findAll('[role="dialog"] button')
    expect(choices).toHaveLength(24)
    await wrapper.get('button[aria-label="Star"]').trigger('click')
    await flushPromises()
    expect(api.updateList).toHaveBeenCalledWith(null, 7, { icon: 'star' })
    expect(wrapper.get('button[aria-label="List icon"] span').classes()).toContain('i-carbon-star')
  })
})
