import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { EditableList, MediaTagOption } from '@/api/media-tags'

const tagsApi = vi.hoisted(() => ({ searchMediaTagOptions: vi.fn() }))
const listsApi = vi.hoisted(() => ({ getEditorList: vi.fn(), createTag: vi.fn() }))
vi.mock('@/api/media-tags', () => tagsApi)
vi.mock('@/api/tag-lists', () => listsApi)

import AddTagMenu from './AddTagMenu.vue'

enableAutoUnmount(afterEach)

const subjects: EditableList = { id: 7, name: 'Subjects', icon: 'tag-group', space: null }
const places: EditableList = { id: 8, name: 'Places', icon: 'location', space: 'gallery' }

function option(overrides: Partial<MediaTagOption> = {}): MediaTagOption {
  return { tag: 11, list: 7, list_name: 'Subjects', list_icon: 'tag-group', kind: 3, hue: 'grey', name: 'long hair', alias: null, ...overrides }
}

const onAdd = vi.fn()

beforeEach(() => {
  vi.clearAllMocks()
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  tagsApi.searchMediaTagOptions.mockResolvedValue([option(), option({ tag: 12, name: 'long hairstyle', alias: 'long hair study', hue: 'violet', list_icon: 'location', list_name: 'Places' })])
})
afterEach(() => vi.useRealTimers())

type Wrapper = ReturnType<typeof render>
function render(lists: EditableList[] = [], extra: Record<string, unknown> = {}) {
  return mount(AddTagMenu, {
    props: { filename: 'gallery/photo.jpg', lists, onAdd, ...extra },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
    attachTo: document.body,
  })
}

/** Types into the field and waits out the search delay. */
async function type(w: Wrapper, text: string) {
  await w.get('[data-testid="add-tag-input"]').setValue(text)
  await vi.advanceTimersByTimeAsync(250)
  await flushPromises()
}
const keydown = (w: Wrapper, key: string, init: KeyboardEventInit = {}) => w.get('[data-testid="add-tag-input"]').trigger('keydown', { key, ...init })

const kinds = (n: number) => ({
  id: 7, kinds: Array.from({ length: n }, (_, i) => ({ id: 30 + i, name: i ? 'Eyes' : 'Hair', hue: i ? 'teal' : 'grey', cardinality: 'many', key: `k${i}`, sort: i, tags: 0 })),
})

describe('AddTagMenu', () => {
  it('create_only_for_list_editors', async () => {
    const readOnly = render([])
    await type(readOnly, 'long h')
    expect(tagsApi.searchMediaTagOptions).toHaveBeenCalledWith('gallery/photo.jpg', 'long h')
    expect(readOnly.findAll('[data-testid="tag-option"]')).toHaveLength(2)
    expect(readOnly.find('[data-testid="create-tag"]').exists()).toBe(false)

    const one = render([subjects])
    await type(one, 'long h')
    expect(one.get('[data-testid="create-tag"]').text()).toBe('Create "long h" in Subjects')

    const several = render([subjects, places])
    await type(several, 'long h')
    expect(several.get('[data-testid="create-tag"]').text()).toBe('Create "long h" in... 2 lists')
  })

  it('rows_show_kind_dot_list_icon_name_and_alias', async () => {
    const w = render()
    await type(w, 'long h')
    const rows = w.findAll('[data-testid="tag-option"]')
    expect(rows[0]!.get('.kind-dot').attributes('style')).toContain('--kind-grey-line')
    expect(rows[1]!.get('.kind-dot').attributes('style')).toContain('--kind-violet-line')
    expect(rows[1]!.find('.i-carbon-location').exists()).toBe(true)
    expect(rows[1]!.text()).toContain('Places')
    expect(rows[1]!.text()).toContain('long hairstyle (long hair study)')
  })

  it('enter_adds_the_highlighted_tag', async () => {
    const w = render()
    await type(w, 'long h')
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBe(w.findAll('[role="option"]')[0]!.attributes('id'))
    await keydown(w, 'ArrowDown')
    await keydown(w, 'Enter')
    expect(onAdd).toHaveBeenCalledWith({ id: 12, list: 7, kind: 3, name: 'long hairstyle', hue: 'violet', list_icon: 'location' }, 'gallery/photo.jpg')
    expect((w.get('[data-testid="add-tag-input"]').element as HTMLInputElement).value).toBe('')
  })

  const hairTag = { id: 11, list: 7, kind: 3, name: 'long hair', hue: 'grey', list_icon: 'tag-group' }

  it('shows_what_the_server_returns', async () => {
    // The server leaves the file's own tags out before its limit; the menu adds no filter or cut of its own.
    tagsApi.searchMediaTagOptions.mockResolvedValue(Array.from({ length: 25 }, (_, i) => option({ tag: i === 0 ? 11 : 100 + i, name: `tag ${i}` })))
    const w = render([], { have: [hairTag] })
    await type(w, 'tag')
    expect(w.findAll('[data-testid="tag-option"]')).toHaveLength(25)
  })

  it('shows_a_tag_the_file_has_as_added_when_its_name_is_typed_in_full', async () => {
    // The server's answer does not contain the file's tag.
    tagsApi.searchMediaTagOptions.mockResolvedValue([])
    const w = render([subjects], { have: [hairTag] })
    await type(w, '  Long   Hair ')
    const row = w.get('[data-testid="tag-have"]')
    expect(row.text()).toContain('long hair')
    expect(row.text()).toContain('Added')
    expect(row.attributes('aria-disabled')).toBe('true')
    await row.trigger('click')
    expect(onAdd).not.toHaveBeenCalled()
    // Creating it again would only fail.
    expect(w.find('[data-testid="create-tag"]').exists()).toBe(false)

    await type(w, 'long')
    expect(w.find('[data-testid="tag-have"]').exists()).toBe(false)
  })

  it('searches_once_after_the_typing_pauses', async () => {
    const w = render()
    const input = w.get('[data-testid="add-tag-input"]')
    await input.setValue('l')
    await input.setValue('lo')
    await vi.advanceTimersByTimeAsync(100)
    await input.setValue('lon')
    await vi.advanceTimersByTimeAsync(249)
    expect(tagsApi.searchMediaTagOptions).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    expect(tagsApi.searchMediaTagOptions).toHaveBeenCalledTimes(1)
    expect(tagsApi.searchMediaTagOptions).toHaveBeenCalledWith('gallery/photo.jpg', 'lon')
  })

  it('drops_the_answer_of_an_older_query', async () => {
    let resolveFirst: (v: MediaTagOption[]) => void = () => {}
    tagsApi.searchMediaTagOptions
      .mockImplementationOnce(() => new Promise(resolve => { resolveFirst = resolve }))
      .mockResolvedValueOnce([option({ tag: 20, name: 'long hand' })])
    const w = render()
    await type(w, 'long h')
    await type(w, 'long ha')
    resolveFirst([option({ tag: 21, name: 'stale' })])
    await flushPromises()
    expect(w.findAll('[data-testid="tag-option"]').map(r => r.text())).toEqual([expect.stringContaining('long hand')])
  })

  it('enter_ignores_results_of_an_older_query', async () => {
    const w = render()
    await type(w, 'long h')
    await w.get('[data-testid="add-tag-input"]').setValue('long hx')
    await keydown(w, 'Enter')
    expect(onAdd).not.toHaveBeenCalled()
  })

  it('keys_belong_to_the_input_method_while_it_composes', async () => {
    const w = render()
    await type(w, 'long h')
    await keydown(w, 'ArrowDown', { isComposing: true })
    await keydown(w, 'Enter', { isComposing: true })
    expect(onAdd).not.toHaveBeenCalled()
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBe(w.findAll('[role="option"]')[0]!.attributes('id'))
  })

  it('escape_closes_only_the_menu', async () => {
    const seen = vi.fn()
    document.addEventListener('keydown', seen)
    const w = render()
    await type(w, 'long h')
    expect(w.find('.tag-menu').exists()).toBe(true)
    await keydown(w, 'Escape')
    expect(w.find('.tag-menu').exists()).toBe(false)
    expect(seen).not.toHaveBeenCalled()
    expect((w.get('[data-testid="add-tag-input"]').element as HTMLInputElement).value).toBe('long h')
    // With the menu closed, Escape goes on to the page.
    await keydown(w, 'Escape')
    expect(seen).toHaveBeenCalledTimes(1)
    document.removeEventListener('keydown', seen)
  })

  it('enter_and_arrows_stop_at_the_menu', async () => {
    const seen = vi.fn()
    document.addEventListener('keydown', seen)
    const w = render()
    await type(w, 'long h')
    await keydown(w, 'ArrowDown')
    await keydown(w, 'Enter')
    expect(seen).not.toHaveBeenCalled()
    document.removeEventListener('keydown', seen)
  })

  it('closes_when_focus_leaves_and_opens_again_on_focus', async () => {
    const w = render()
    await type(w, 'long h')
    await w.get('[data-testid="add-tag-input"]').trigger('focusout', { relatedTarget: document.body })
    expect(w.find('.tag-menu').exists()).toBe(false)
    await w.get('[data-testid="add-tag-input"]').trigger('focus')
    await flushPromises()
    expect(w.find('.tag-menu').exists()).toBe(true)
  })

  it('arrow_down_without_results_highlights_nothing', async () => {
    tagsApi.searchMediaTagOptions.mockResolvedValue([])
    const w = render()
    await type(w, 'zzz')
    expect(w.get('.tag-menu').text()).toContain('No matching tags')
    await keydown(w, 'ArrowDown')
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBeUndefined()
    expect(w.findAll('[aria-selected="true"]')).toHaveLength(0)
  })

  it('nothing_is_highlighted_without_matches_until_an_arrow_key_reaches_create', async () => {
    tagsApi.searchMediaTagOptions.mockResolvedValue([])
    listsApi.getEditorList.mockResolvedValue(kinds(1))
    listsApi.createTag.mockResolvedValue({ id: 99 })
    const w = render([subjects])
    await type(w, 'long h')
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBeUndefined()
    await keydown(w, 'Enter')
    await flushPromises()
    expect(listsApi.createTag).not.toHaveBeenCalled()

    await keydown(w, 'ArrowDown')
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBe(w.get('[data-testid="create-tag"]').attributes('id'))
    await keydown(w, 'Enter')
    await flushPromises()
    expect(listsApi.createTag).toHaveBeenCalledWith(null, 7, { name: 'long h', kind: 30 })
  })

  it('create_is_still_offered_and_reachable_after_a_failed_search', async () => {
    tagsApi.searchMediaTagOptions.mockRejectedValue(new Error('offline'))
    listsApi.getEditorList.mockResolvedValue(kinds(1))
    listsApi.createTag.mockResolvedValue({ id: 99 })
    const w = render([subjects])
    await type(w, 'long h')
    expect(w.get('[data-testid="add-tag-error"]').text()).toContain('Search failed: offline')
    expect(w.find('[data-testid="create-tag"]').exists()).toBe(true)
    await keydown(w, 'ArrowDown')
    await keydown(w, 'Enter')
    await flushPromises()
    expect(listsApi.createTag).toHaveBeenCalledWith(null, 7, { name: 'long h', kind: 30 })
  })

  it('the_highlight_stays_on_its_row_when_the_files_tags_change', async () => {
    const w = render([subjects], { have: [] })
    await type(w, 'long h')
    await keydown(w, 'ArrowDown')
    await keydown(w, 'ArrowDown')
    const create = w.get('[data-testid="create-tag"]')
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBe(create.attributes('id'))

    // A save returned: a new list of the file's tags that changes no row.
    await w.setProps({ have: [{ ...hairTag, id: 99, name: 'other' }] })
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBe(w.get('[data-testid="create-tag"]').attributes('id'))

    // The typed name is now a tag of the file: Create is gone, and so is the highlight.
    await w.setProps({ have: [{ ...hairTag, id: 98, name: 'long h' }] })
    expect(w.find('[data-testid="create-tag"]').exists()).toBe(false)
    expect(w.get('[role="combobox"]').attributes('aria-activedescendant')).toBeUndefined()
  })

  it('escape_from_a_step_button_closes_only_the_menu_and_focus_returns_to_the_field', async () => {
    const seen = vi.fn()
    document.addEventListener('keydown', seen)
    const w = render([subjects, places])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    await flushPromises()
    const first = w.get('[data-testid="create-list-7"]').element
    expect(document.activeElement).toBe(first)
    await w.get('[data-testid="create-list-7"]').trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(seen).not.toHaveBeenCalled()
    expect(w.find('.tag-menu').exists()).toBe(false)
    expect(document.activeElement).toBe(w.get('[data-testid="add-tag-input"]').element)
    document.removeEventListener('keydown', seen)
  })

  it('escape_with_nothing_shown_goes_on_to_the_page', async () => {
    const seen = vi.fn()
    document.addEventListener('keydown', seen)
    const w = render()
    await type(w, 'long h')
    await w.get('[data-testid="add-tag-input"]').setValue('')
    expect(w.find('.tag-menu').exists()).toBe(false)
    await keydown(w, 'Escape')
    expect(seen).toHaveBeenCalledTimes(1)
    document.removeEventListener('keydown', seen)
  })

  it('moves_focus_to_the_first_choice_of_each_step', async () => {
    listsApi.getEditorList.mockResolvedValue(kinds(2))
    const w = render([subjects, places])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(w.get('[data-testid="create-list-7"]').element)
    await w.get('[data-testid="create-list-7"]').trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(w.get('[data-testid="create-kind-30"]').element)
  })

  it('follows_the_field_when_it_moves', async () => {
    const frames: FrameRequestCallback[] = []
    const raf = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(cb => { frames.push(cb); return frames.length })
    const w = render()
    const input = w.get('[data-testid="add-tag-input"]').element
    let top = 100
    input.getBoundingClientRect = () => ({ top, bottom: top + 30, left: 10, right: 210, width: 200, height: 30, x: 10, y: top, toJSON: () => ({}) })
    await type(w, 'long h')
    expect(w.get('.tag-menu').attributes('style')).toContain('top: 134px')
    top = 140
    frames.splice(0).forEach(cb => cb(0))
    await flushPromises()
    expect(w.get('.tag-menu').attributes('style')).toContain('top: 174px')
    raf.mockRestore()
  })

  it('one_create_runs_at_a_time', async () => {
    let loadKinds: (v: ReturnType<typeof kinds>) => void = () => {}
    listsApi.getEditorList.mockImplementation(() => new Promise(resolve => { loadKinds = resolve }))
    listsApi.createTag.mockResolvedValue({ id: 99 })
    const w = render([subjects])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    await w.get('[data-testid="add-tag-input"]').setValue('other words')
    await w.get('[data-testid="create-tag"]').trigger('click')
    expect(listsApi.getEditorList).toHaveBeenCalledTimes(1)
    loadKinds(kinds(1))
    await flushPromises()
    expect(listsApi.createTag).toHaveBeenCalledTimes(1)
    expect(listsApi.createTag).toHaveBeenCalledWith(null, 7, { name: 'long h', kind: 30 })
  })

  it('creates_in_the_only_list_and_only_kind_without_asking', async () => {
    listsApi.getEditorList.mockResolvedValue(kinds(1))
    listsApi.createTag.mockResolvedValue({ id: 99 })
    const w = render([subjects])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    await flushPromises()
    expect(listsApi.getEditorList).toHaveBeenCalledWith(null, 7)
    expect(listsApi.createTag).toHaveBeenCalledWith(null, 7, { name: 'long h', kind: 30 })
    expect(onAdd).toHaveBeenCalledWith({ id: 99, list: 7, kind: 30, name: 'long h', hue: 'grey', list_icon: 'tag-group' }, 'gallery/photo.jpg')
  })

  it('asks_for_the_list_and_for_the_kind_when_there_are_several', async () => {
    listsApi.getEditorList.mockResolvedValue(kinds(2))
    listsApi.createTag.mockResolvedValue({ id: 98 })
    const w = render([subjects, places])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    expect(listsApi.createTag).not.toHaveBeenCalled()
    expect(w.get('[data-testid="create-step-prompt"]').text()).toBe('Create in')
    await w.get('[data-testid="create-list-8"]').trigger('click')
    await flushPromises()
    expect(listsApi.getEditorList).toHaveBeenCalledWith('gallery', 8)
    expect(listsApi.createTag).not.toHaveBeenCalled()
    expect(w.get('[data-testid="create-step-prompt"]').text()).toBe('Kind')
    await w.get('[data-testid="create-kind-31"]').trigger('click')
    await flushPromises()
    expect(listsApi.createTag).toHaveBeenCalledWith('gallery', 8, { name: 'long h', kind: 31 })
    expect(onAdd.mock.calls[0]![0]).toMatchObject({ id: 98, list: 8, kind: 31, hue: 'teal', list_icon: 'location' })
  })

  it('a_double_click_on_a_kind_creates_one_tag', async () => {
    listsApi.getEditorList.mockResolvedValue(kinds(2))
    let finish: (v: { id: number }) => void = () => {}
    listsApi.createTag.mockImplementation(() => new Promise(resolve => { finish = resolve }))
    const w = render([subjects])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    await flushPromises()
    await w.get('[data-testid="create-kind-31"]').trigger('click')
    await w.get('[data-testid="create-kind-31"]').trigger('click')
    expect(listsApi.createTag).toHaveBeenCalledTimes(1)
    expect(w.get('[data-testid="create-kind-31"]').attributes('disabled')).toBeDefined()
    finish({ id: 5 })
    await flushPromises()
    expect(onAdd).toHaveBeenCalledTimes(1)
  })

  it('create_uses_the_name_and_file_of_the_moment_it_was_chosen', async () => {
    let loadKinds: (v: ReturnType<typeof kinds>) => void = () => {}
    listsApi.getEditorList.mockImplementation(() => new Promise(resolve => { loadKinds = resolve }))
    listsApi.createTag.mockResolvedValue({ id: 99 })
    const w = render([subjects])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    await w.get('[data-testid="add-tag-input"]').setValue('other words')
    await w.setProps({ filename: 'gallery/other.jpg' })
    loadKinds(kinds(1))
    await flushPromises()
    expect(listsApi.createTag).toHaveBeenCalledWith(null, 7, { name: 'long h', kind: 30 })
    expect(onAdd).toHaveBeenCalledWith(expect.objectContaining({ id: 99, name: 'long h' }), 'gallery/photo.jpg')
  })

  it('shows_the_reason_when_create_fails', async () => {
    listsApi.getEditorList.mockResolvedValue(kinds(1))
    listsApi.createTag.mockRejectedValue(new Error('"long h" already exists'))
    const w = render([subjects])
    await type(w, 'long h')
    await w.get('[data-testid="create-tag"]').trigger('click')
    await flushPromises()
    expect(w.get('[data-testid="add-tag-error"]').text()).toContain('Not created: "long h" already exists')
    expect(onAdd).not.toHaveBeenCalled()
  })
})
