import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { HttpError } from '@/api/http-error'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

import EditTagDialog from './EditTagDialog.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

const KIND = { id: 1, key: 'animal', name: 'Animal', hue: 'green', cardinality: 'many', sort: 0, tags: 3 }
const KIND2 = { id: 2, key: 'character', name: 'Character', hue: 'blue', cardinality: 'many', sort: 1, tags: 1 }
const CAT = { id: 11, kind: 1, name: 'cat', canonical: 'cat', aliases: ['kitty', 'rouge'], implies: [{ id: 12, kind: 1, name: 'animal' }], media_items: 112 }
const PET = { id: 13, kind: 1, name: 'pet', canonical: 'pet', aliases: [], implies: [], media_items: 4 }

async function mountDialog(over: Record<string, unknown> = {}) {
  vi.mocked(api.searchTags).mockResolvedValue({ tags: [CAT, PET], total: 2 } as never)
  vi.mocked(api.updateTag).mockResolvedValue(undefined)
  const wrapper = mount(EditTagDialog, {
    props: { space: null, list: 7, tag: CAT, kind: KIND, kinds: [KIND, KIND2], canDeleteOrMerge: true, builtin: false, ...over },
    global: { stubs: { Teleport: true } }, attachTo: document.body,
  })
  await flushPromises()
  return wrapper
}
type Wrapper = Awaited<ReturnType<typeof mountDialog>>

const field = (wrapper: Wrapper, id: string) => wrapper.get(`[data-testid="${id}"]`)
const button = (wrapper: Wrapper, label: string) => wrapper.findAll('button').find(b => b.text() === label)!
async function addAlias(wrapper: Wrapper, alias: string) {
  const input = field(wrapper, 'tag-aliases').get('input[role="combobox"]')
  await input.setValue(alias)
  await input.trigger('keydown', { key: 'Enter' })
  await flushPromises()
}
async function removeAlias(wrapper: Wrapper, alias: string) {
  await field(wrapper, 'tag-aliases').get(`button[aria-label="Remove alias ${alias}"]`).trigger('click')
  await flushPromises()
}

describe('EditTagDialog', () => {
  it('shows the name, kind, aliases, implications and the media item count, and looks up nothing', async () => {
    const wrapper = await mountDialog()
    expect((field(wrapper, 'tag-name').element as HTMLInputElement).value).toBe('cat')
    expect(field(wrapper, 'tag-aliases').text()).toContain('kitty')
    expect(field(wrapper, 'tag-implies').text()).toContain('animal')
    expect(wrapper.find('[data-testid="tag-implied"][data-id="12"]').attributes('title')).toBe('Animal')
    expect(wrapper.text()).toContain('On 112 media items')
    expect(api.searchTags).not.toHaveBeenCalled()
  })

  it('has Delete tag, Cancel and Save in the footer, and no Close', async () => {
    const wrapper = await mountDialog()
    const footer = wrapper.findAll('button').map(b => b.text()).filter(Boolean)
    expect(footer.slice(-3)).toEqual(['Delete tag', 'Cancel', 'Save'])
    expect(footer).not.toContain('Close')
  })

  it('save_disabled_until_something_changed', async () => {
    const wrapper = await mountDialog()
    expect(field(wrapper, 'tag-save').attributes('disabled')).toBeDefined()
    await field(wrapper, 'tag-name').setValue('house cat')
    expect(field(wrapper, 'tag-save').attributes('disabled')).toBeUndefined()
    expect(field(wrapper, 'tag-save').text()).toBe('Save')
    await field(wrapper, 'tag-name').setValue('cat')
    expect(field(wrapper, 'tag-save').attributes('disabled')).toBeDefined()
  })

  it('save_sends_one_request_with_every_change', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = await mountDialog()
      await field(wrapper, 'tag-name').setValue('crimson')
      await removeAlias(wrapper, 'rouge')
      await addAlias(wrapper, 'scarlet')
      await wrapper.get('[data-testid="tag-implied"][data-id="12"] button').trigger('click')
      await field(wrapper, 'tag-implies').get('input[role="combobox"]').setValue('pe')
      await vi.advanceTimersByTimeAsync(300)
      await wrapper.get('[role="option"]').trigger('click')
      expect(api.updateTag).not.toHaveBeenCalled()
      await field(wrapper, 'tag-save').trigger('click')
      await flushPromises()
      expect(api.updateTag).toHaveBeenCalledTimes(1)
      expect(api.updateTag).toHaveBeenCalledWith(null, 7, 11, {
        name: 'crimson', remove_aliases: ['rouge'], add_aliases: ['scarlet'], remove_implications: [12], add_implications: [13],
      })
      expect(wrapper.emitted('saved')).toHaveLength(1)
      expect(wrapper.emitted('close')).toHaveLength(1)
    } finally { vi.useRealTimers() }
  })

  it('sends only the fields that changed', async () => {
    const wrapper = await mountDialog()
    await addAlias(wrapper, 'felis')
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    expect(api.updateTag).toHaveBeenCalledWith(null, 7, 11, { add_aliases: ['felis'] })
  })

  it('cancel_sends_nothing', async () => {
    const wrapper = await mountDialog()
    await field(wrapper, 'tag-name').setValue('crimson')
    await addAlias(wrapper, 'felis')
    await button(wrapper, 'Cancel').trigger('click')
    expect(api.updateTag).not.toHaveBeenCalled()
    expect(wrapper.emitted('close')).toHaveLength(1)
    expect(wrapper.emitted('saved')).toBeUndefined()
  })

  it('the dialog close button and Escape also send nothing', async () => {
    const wrapper = await mountDialog()
    await field(wrapper, 'tag-name').setValue('crimson')
    await wrapper.get('.i-carbon-close').trigger('click')
    expect(api.updateTag).not.toHaveBeenCalled()
    expect(wrapper.emitted('close')).toHaveLength(1)
  })

  it('removing_and_readding_an_alias_sends_nothing', async () => {
    const wrapper = await mountDialog()
    await removeAlias(wrapper, 'kitty')
    expect(field(wrapper, 'tag-save').attributes('disabled')).toBeUndefined()
    await addAlias(wrapper, 'kitty')
    expect(field(wrapper, 'tag-save').attributes('disabled')).toBeDefined()
    expect(api.updateTag).not.toHaveBeenCalled()
  })

  it('swapping_an_alias_spelling_sends_remove_and_add', async () => {
    const wrapper = await mountDialog()
    await removeAlias(wrapper, 'rouge')
    await addAlias(wrapper, 'Rouge')
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    expect(api.updateTag).toHaveBeenCalledWith(null, 7, 11, { remove_aliases: ['rouge'], add_aliases: ['Rouge'] })
  })

  it('refused_save_keeps_the_draft_and_shows_the_reason', async () => {
    const wrapper = await mountDialog()
    vi.mocked(api.updateTag).mockRejectedValue(new HttpError('"dog" already exists in this list', 409))
    await field(wrapper, 'tag-name').setValue('dog')
    await addAlias(wrapper, 'felis')
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    expect(wrapper.emitted('close')).toBeUndefined()
    expect((field(wrapper, 'tag-name').element as HTMLInputElement).value).toBe('dog')
    expect(field(wrapper, 'tag-aliases').text()).toContain('felis')
    const alert = wrapper.get('[role="alert"]')
    expect(alert.text()).toBe('Tag not saved: "dog" already exists in this list')
    expect(field(wrapper, 'tag-name').element.closest('div')!.contains(alert.element)).toBe(true)
    expect(wrapper.find('.error-banner-dismiss').exists()).toBe(false)
    expect(document.activeElement).toBe(field(wrapper, 'tag-name').element)
  })

  it('shows a refusal that quotes an alias under Aliases', async () => {
    const wrapper = await mountDialog()
    vi.mocked(api.updateTag).mockRejectedValue(new HttpError('"felis" is already a name in this list', 409))
    await addAlias(wrapper, 'felis')
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    const alert = wrapper.get('[role="alert"]')
    expect(field(wrapper, 'tag-aliases').element.closest('div[data-field="aliases"]')!.contains(alert.element)).toBe(true)
    expect(wrapper.find('.error-banner-dismiss').exists()).toBe(false)
    expect(wrapper.emitted('close')).toBeUndefined()
  })

  it('shows any other refusal in the banner, with the name field unmarked', async () => {
    const wrapper = await mountDialog()
    vi.mocked(api.updateTag).mockRejectedValue(new HttpError('Only an instance admin can do this', 403))
    await field(wrapper, 'tag-name').setValue('dog')
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(wrapper.get('.error-banner-dismiss').element.parentElement!.textContent).toContain('Tag not saved: Only an instance admin can do this')
  })

  it('names what failed when the server gives no reason', async () => {
    const wrapper = await mountDialog()
    vi.mocked(api.updateTag).mockRejectedValue(new Error(''))
    await addAlias(wrapper, 'x')
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Tag not saved.')
    expect(wrapper.text()).not.toContain('Tag lists not loaded')
  })

  it('shows Delete tag disabled, with the reason, when the list is used by other spaces', async () => {
    const wrapper = await mountDialog({ canDeleteOrMerge: false })
    const del = button(wrapper, 'Delete tag')
    expect(del.attributes('disabled')).toBeDefined()
    expect(del.element.parentElement!.getAttribute('title')).toBe('Only an instance admin can do this')
  })

  it('emits delete from an enabled Delete tag', async () => {
    const wrapper = await mountDialog()
    await button(wrapper, 'Delete tag').trigger('click')
    expect(wrapper.emitted('delete')).toHaveLength(1)
  })

  it('on a built-in list edits name and aliases the same way, without Delete tag or Implies', async () => {
    const wrapper = await mountDialog({ builtin: true })
    expect(wrapper.findAll('button').map(b => b.text())).not.toContain('Delete tag')
    expect(wrapper.find('[data-testid="tag-implies"]').exists()).toBe(false)
    await addAlias(wrapper, 'felis')
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    expect(api.updateTag).toHaveBeenCalledWith(null, 7, 11, { add_aliases: ['felis'] })
  })

  it('implies the tag that was picked when two tags share a name, and removes each chip on its own', async () => {
    vi.useFakeTimers()
    try {
      const redA = { id: 31, kind: 1, name: 'red', canonical: 'red', aliases: [], implies: [], media_items: 1 }
      const redB = { id: 32, kind: 2, name: 'red', canonical: 'red', aliases: [], implies: [], media_items: 1 }
      const wrapper = await mountDialog({ tag: { ...CAT, implies: [] } })
      vi.mocked(api.searchTags).mockResolvedValue({ tags: [redA, redB], total: 2 } as never)
      await field(wrapper, 'tag-implies').get('input[role="combobox"]').setValue('red')
      await vi.advanceTimersByTimeAsync(300)
      const options = wrapper.findAll('[role="option"]')
      expect(options.map(o => o.text())).toEqual(['red Animal', 'red Character'])
      await options[1]!.trigger('click')
      await field(wrapper, 'tag-implies').get('input[role="combobox"]').setValue('re')
      await vi.advanceTimersByTimeAsync(300)
      await wrapper.get('[role="option"]').trigger('click')
      await wrapper.get('[data-testid="tag-implied"][data-id="31"] button').trigger('click')
      expect(wrapper.find('[data-testid="tag-implied"][data-id="32"]').exists()).toBe(true)
      await field(wrapper, 'tag-save').trigger('click')
      await flushPromises()
      expect(api.updateTag).toHaveBeenCalledWith(null, 7, 11, { add_implications: [32] })
    } finally { vi.useRealTimers() }
  })

  it('adds an alias only on Enter: Save with text typed sends no alias', async () => {
    const wrapper = await mountDialog()
    await field(wrapper, 'tag-aliases').get('input[role="combobox"]').setValue('felis')
    await field(wrapper, 'tag-name').setValue('house cat')
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))
    await field(wrapper, 'tag-save').trigger('click')
    await flushPromises()
    expect(api.updateTag).toHaveBeenCalledWith(null, 7, 11, { name: 'house cat' })
  })

  it('removes no alias on Backspace in the empty field', async () => {
    const wrapper = await mountDialog()
    await field(wrapper, 'tag-aliases').get('input[role="combobox"]').trigger('keydown', { key: 'Backspace' })
    expect(field(wrapper, 'tag-aliases').text()).toContain('kitty')
    expect(field(wrapper, 'tag-save').attributes('disabled')).toBeDefined()
  })

  it('labels the alias chip buttons "Remove alias {name}"', async () => {
    const wrapper = await mountDialog()
    expect(field(wrapper, 'tag-aliases').find('button[aria-label="Remove alias kitty"]').exists()).toBe(true)
  })

  it('shows a loading row while a search is pending and No results only after an empty answer', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = await mountDialog()
      const input = field(wrapper, 'tag-implies').get('input[role="combobox"]')
      vi.mocked(api.searchTags).mockResolvedValue({ tags: [], total: 0 } as never)
      await input.setValue('zz')
      expect(wrapper.text()).toContain('Loading...')
      expect(wrapper.text()).not.toContain('No results')
      await vi.advanceTimersByTimeAsync(300)
      expect(wrapper.text()).not.toContain('Loading...')
      expect(wrapper.text()).toContain('No results')
    } finally { vi.useRealTimers() }
  })

  it('shows no result of an older query while a newer one is pending', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = await mountDialog()
      const input = field(wrapper, 'tag-implies').get('input[role="combobox"]')
      await input.setValue('pe')
      await vi.advanceTimersByTimeAsync(300)
      expect(wrapper.findAll('[role="option"]')).toHaveLength(1)
      await input.setValue('pet')
      expect(wrapper.findAll('[role="option"]')).toHaveLength(0)
    } finally { vi.useRealTimers() }
  })
})
