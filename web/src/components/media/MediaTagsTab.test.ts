import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import { HttpError } from '@/api/http-error'
import type { MediaTagOption, MediaTags } from '@/api/media-tags'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import KindChip from '@/components/tag-lists/KindChip.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

const api = vi.hoisted(() => ({ getMediaTags: vi.fn(), updateMediaTags: vi.fn(), searchMediaTagOptions: vi.fn() }))
vi.mock('@/api/media-tags', () => api)
vi.mock('@/api/tag-lists', () => ({ getEditorList: vi.fn(), createTag: vi.fn() }))

import MediaTagsTab from './MediaTagsTab.vue'
import { mediaTagsState, resetMediaTagsStore } from './media-tags-store'
import { enqueueFileSave, resetFileSaveQueues } from './media-save-queue'

enableAutoUnmount(afterEach)

const FILE = 'gallery/photo.jpg'
const akane = { id: 1, list: 7, kind: 3, name: 'akane', hue: 'violet', list_icon: 'user' }
const hair = { id: 11, list: 7, kind: 4, name: 'long hair', hue: 'grey', list_icon: 'tag-group' }
const hairImplied = { id: 12, list: 7, kind: 4, name: 'hair', hue: 'grey', list_icon: 'tag-group' }
const smile = { id: 13, list: 7, kind: 4, name: 'smile', hue: 'teal', list_icon: 'tag-group' }
const ratings = [{ id: 21, name: 'General' }, { id: 22, name: 'Sensitive' }, { id: 23, name: 'Questionable' }, { id: 24, name: 'Explicit' }]
const subjects = { id: 7, name: 'Subjects', icon: 'tag-group', space: null }

function state(overrides: Partial<MediaTags> = {}): MediaTags {
  return { tags: [akane], rating: null, rating_options: ratings, can_edit: true, editable_lists: [subjects], ...overrides }
}
const optionOf = (tag: typeof hair): MediaTagOption => ({ tag: tag.id, list: tag.list, list_name: 'Subjects', list_icon: tag.list_icon, kind: tag.kind, hue: tag.hue, name: tag.name, alias: null })

beforeEach(() => {
  vi.clearAllMocks()
  resetMediaTagsStore()
  resetFileSaveQueues()
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  api.getMediaTags.mockResolvedValue(state())
  api.searchMediaTagOptions.mockImplementation(async (_file: string, q: string) => [hair, smile].filter(t => t.name.includes(q)).map(optionOf))
})
afterEach(() => vi.useRealTimers())

async function render(filename = FILE) {
  const w = mount(MediaTagsTab, {
    props: { filename },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { ...en, tagLists } } })] },
    attachTo: document.body,
  })
  await flushPromises()
  return w
}
type Wrapper = Awaited<ReturnType<typeof render>>

const chips = (w: Wrapper) => w.findAll('[data-testid="media-tag-chip"]').map(c => c.text().replace(/\s+/g, ' ').trim())

/** Finds a tag in Add tag and picks its row. */
async function addByMenu(w: Wrapper, name: string) {
  await w.get('[data-testid="add-tag-input"]').setValue(name)
  await vi.advanceTimersByTimeAsync(250)
  await flushPromises()
  await w.get('[data-testid="tag-option"]').trigger('click')
  await flushPromises()
}

describe('MediaTagsTab', () => {
  it('adds_tag_and_shows_implied_tags', async () => {
    let finish: (v: MediaTags) => void = () => {}
    api.updateMediaTags.mockImplementation(() => new Promise(resolve => { finish = resolve }))
    const w = await render()
    expect(api.getMediaTags).toHaveBeenCalledWith(FILE)
    expect(chips(w)).toEqual(['akane'])

    await addByMenu(w, 'long hair')
    expect(api.updateMediaTags).toHaveBeenCalledWith(FILE, { add: [11], remove: [] })
    // The chip shows while the save runs; the implied tag only after it returns.
    expect(chips(w)).toEqual(['akane', 'long hair'])
    finish(state({ tags: [akane, hair, hairImplied] }))
    await flushPromises()
    expect(chips(w)).toEqual(['akane', 'long hair', 'hair'])

    const colours = w.findAllComponents(KindChip).map(c => [c.props('name'), c.props('hue')])
    expect(colours).toEqual([['akane', 'violet'], ['long hair', 'grey'], ['hair', 'grey']])
  })

  it('removes_a_tag_with_the_button_inside_its_chip', async () => {
    api.updateMediaTags.mockResolvedValue(state({ tags: [] }))
    const w = await render()
    // The button belongs to the coloured chip, not to a wrapper next to it.
    expect(w.findComponent(KindChip).find('button').exists()).toBe(true)
    expect(w.get('.kind-chip button').attributes('aria-label')).toBe('Remove akane')
    await w.get('.kind-chip button').trigger('click')
    await flushPromises()
    expect(api.updateMediaTags).toHaveBeenCalledWith(FILE, { add: [], remove: [1] })
    expect(w.text()).toContain('No tags')
  })

  it('rating_select_replaces_rating', async () => {
    api.getMediaTags.mockResolvedValue(state({ rating: 22 }))
    api.updateMediaTags.mockResolvedValue(state({ rating: 24 }))
    const w = await render()
    const select = w.getComponent(OptionSelect)
    expect(select.props('modelValue')).toBe('22')
    expect(select.props('options').map((o: { label: string }) => o.label)).toEqual(['Not rated', 'General', 'Sensitive', 'Questionable', 'Explicit'])

    select.vm.$emit('update:modelValue', '24')
    await flushPromises()
    expect(api.updateMediaTags).toHaveBeenLastCalledWith(FILE, { add: [24], remove: [] })
    expect(w.getComponent(OptionSelect).props('modelValue')).toBe('24')

    api.updateMediaTags.mockResolvedValue(state({ rating: null }))
    w.getComponent(OptionSelect).vm.$emit('update:modelValue', '')
    await flushPromises()
    expect(api.updateMediaTags).toHaveBeenLastCalledWith(FILE, { add: [], remove: [24] })
    expect(w.getComponent(OptionSelect).props('modelValue')).toBe('')
  })

  it('not_rated_removes_the_stored_rating_after_a_failed_change', async () => {
    api.getMediaTags.mockResolvedValue(state({ rating: 22 }))
    api.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
    const w = await render()
    w.getComponent(OptionSelect).vm.$emit('update:modelValue', '24')
    await flushPromises()
    expect(w.getComponent(OptionSelect).props('modelValue')).toBe('24')

    api.updateMediaTags.mockResolvedValue(state({ rating: null }))
    w.getComponent(OptionSelect).vm.$emit('update:modelValue', '')
    await flushPromises()
    expect(api.updateMediaTags).toHaveBeenLastCalledWith(FILE, { add: [], remove: [22] })
    expect(w.find('[data-testid="media-rating-error"]').exists()).toBe(false)
  })

  it('a_failed_rating_save_shows_under_rating_with_retry', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new Error('Rating is locked'))
    const w = await render()
    w.getComponent(OptionSelect).vm.$emit('update:modelValue', '21')
    await flushPromises()
    expect(w.find('[data-testid="media-tags-error"]').exists()).toBe(false)
    expect(w.get('[data-testid="media-rating-error"]').text()).toContain('Not saved: Rating is locked')
    expect(w.getComponent(OptionSelect).props('modelValue')).toBe('21')

    api.updateMediaTags.mockResolvedValue(state({ rating: 21 }))
    await w.get('[data-testid="media-rating-retry"]').trigger('click')
    await flushPromises()
    expect(api.updateMediaTags).toHaveBeenLastCalledWith(FILE, { add: [21], remove: [] })
    expect(w.find('[data-testid="media-rating-error"]').exists()).toBe(false)
  })

  it('failed_save_keeps_chip_with_retry', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new Error('"long hair" was deleted from Subjects'))
    const w = await render()
    await addByMenu(w, 'long hair')
    expect(chips(w)).toEqual(['akane', 'long hair'])
    expect(w.get('[data-testid="media-tags-error"]').text()).toContain('Not saved: "long hair" was deleted from Subjects')

    api.updateMediaTags.mockResolvedValue(state({ tags: [akane, hair] }))
    await w.get('[data-testid="media-tags-retry"]').trigger('click')
    await flushPromises()
    expect(api.updateMediaTags).toHaveBeenLastCalledWith(FILE, { add: [11], remove: [] })
    expect(w.find('[data-testid="media-tags-error"]').exists()).toBe(false)
    expect(chips(w)).toEqual(['akane', 'long hair'])
  })

  it('a_failed_add_survives_a_later_successful_save', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
    const w = await render()
    await addByMenu(w, 'long hair')
    api.updateMediaTags.mockResolvedValue(state({ tags: [akane, smile] }))
    await addByMenu(w, 'smile')
    expect(chips(w)).toEqual(['akane', 'smile', 'long hair'])
    expect(w.findAll('[data-testid="media-tags-error"]')).toHaveLength(1)

    // Two failures are kept side by side.
    api.updateMediaTags.mockRejectedValue(new Error('Still not allowed'))
    w.getComponent(OptionSelect).vm.$emit('update:modelValue', '21')
    await flushPromises()
    expect(w.findAll('[data-testid="media-tags-error"]')).toHaveLength(1)
    expect(w.findAll('[data-testid="media-rating-error"]')).toHaveLength(1)
  })

  it('removing_the_chip_of_a_failed_add_clears_its_failure_without_a_request', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
    const w = await render()
    await addByMenu(w, 'long hair')
    api.updateMediaTags.mockClear()
    await w.findAll('[data-testid="media-tag-chip"]')[1]!.get('button').trigger('click')
    await flushPromises()
    expect(api.updateMediaTags).not.toHaveBeenCalled()
    expect(chips(w)).toEqual(['akane'])
    expect(w.find('[data-testid="media-tags-error"]').exists()).toBe(false)
  })

  it('a_failed_save_survives_leaving_the_tab_and_the_file', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
    const w = await render()
    await addByMenu(w, 'long hair')

    // Another file, then back.
    api.getMediaTags.mockResolvedValue(state({ tags: [] }))
    await w.setProps({ filename: 'gallery/other.jpg' })
    await flushPromises()
    expect(chips(w)).toEqual([])
    expect(w.find('[data-testid="media-tags-error"]').exists()).toBe(false)
    api.getMediaTags.mockResolvedValue(state())
    await w.setProps({ filename: FILE })
    await flushPromises()
    expect(chips(w)).toEqual(['akane', 'long hair'])
    expect(w.find('[data-testid="media-tags-error"]').exists()).toBe(true)

    // The tab unmounted and mounted again.
    w.unmount()
    const again = await render()
    expect(chips(again)).toEqual(['akane', 'long hair'])
    expect(again.find('[data-testid="media-tags-retry"]').exists()).toBe(true)
  })

  it('a_conflict_reads_as_another_change_in_progress', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new HttpError('file has an active operation or another owner', 409))
    const w = await render()
    await addByMenu(w, 'long hair')
    expect(w.get('[data-testid="media-tags-error"]').text()).toBe('Not saved: Another change to this file is in progress. Try again.Retry')
  })

  it('tag_saves_wait_for_the_saves_already_queued_for_the_file', async () => {
    const w = await render()
    let release: () => void = () => {}
    void enqueueFileSave(FILE, () => new Promise<void>(resolve => { release = resolve }))
    api.updateMediaTags.mockResolvedValue(state({ tags: [akane, hair] }))
    await addByMenu(w, 'long hair')
    // The chip shows, the request waits for the blocked metadata save of the same file.
    expect(chips(w)).toEqual(['akane', 'long hair'])
    expect(api.updateMediaTags).not.toHaveBeenCalled()
    release()
    await flushPromises()
    expect(api.updateMediaTags).toHaveBeenCalledWith(FILE, { add: [11], remove: [] })
  })

  it('a_tag_load_does_not_wait_in_the_queue_and_runs_again_after_a_pending_save', async () => {
    let release: () => void = () => {}
    void enqueueFileSave(FILE, () => new Promise<void>(resolve => { release = resolve }))
    const w = mount(MediaTagsTab, {
      props: { filename: FILE },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { ...en, tagLists } } })] },
    })
    await flushPromises()
    // The request goes out at once, but its answer is not shown while a save of the file is pending.
    expect(api.getMediaTags).toHaveBeenCalledTimes(1)
    expect(w.findComponent(LoadingPlaceholder).exists()).toBe(true)
    expect(chips(w)).toEqual([])
    release()
    await flushPromises()
    expect(api.getMediaTags).toHaveBeenCalledTimes(2)
    expect(w.findComponent(LoadingPlaceholder).exists()).toBe(false)
    expect(chips(w)).toEqual(['akane'])
  })

  it('shows_a_loading_placeholder_while_the_load_runs', async () => {
    let finish: (v: MediaTags) => void = () => {}
    api.getMediaTags.mockImplementation(() => new Promise(resolve => { finish = resolve }))
    const w = mount(MediaTagsTab, {
      props: { filename: FILE },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { ...en, tagLists } } })] },
    })
    await flushPromises()
    expect(w.findComponent(LoadingPlaceholder).exists()).toBe(true)
    finish(state())
    await flushPromises()
    expect(w.findComponent(LoadingPlaceholder).exists()).toBe(false)
  })

  it('keeps_tag_state_only_for_the_shown_file_and_files_with_changes', async () => {
    const w = await render()
    expect(mediaTagsState(FILE)).toBeDefined()
    api.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
    await addByMenu(w, 'long hair')

    api.getMediaTags.mockResolvedValue(state({ tags: [] }))
    await w.setProps({ filename: 'gallery/other.jpg' })
    await flushPromises()
    // The first file has a failed change, so its state stays; the second is shown.
    expect(mediaTagsState(FILE)).toBeDefined()
    expect(mediaTagsState('gallery/other.jpg')).toBeDefined()

    await w.setProps({ filename: 'gallery/third.jpg' })
    await flushPromises()
    expect(mediaTagsState('gallery/other.jpg')).toBeUndefined()
    expect(mediaTagsState(FILE)).toBeDefined()
  })

  it('a_retry_answered_with_not_found_removes_the_failure', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
    const w = await render()
    await addByMenu(w, 'long hair')
    api.updateMediaTags.mockRejectedValueOnce(new HttpError('gone', 404))
    await w.get('[data-testid="media-tags-retry"]').trigger('click')
    await flushPromises()
    expect(w.find('[data-testid="media-tags-error"]').exists()).toBe(false)
    expect(chips(w)).toEqual(['akane'])
  })

  it('a_load_failure_still_shows_the_files_failed_changes', async () => {
    api.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
    const w = await render()
    await addByMenu(w, 'long hair')
    api.updateMediaTags.mockRejectedValueOnce(new Error('Rating is locked'))
    w.getComponent(OptionSelect).vm.$emit('update:modelValue', '21')
    await flushPromises()

    await w.setProps({ filename: 'gallery/other.jpg' })
    await flushPromises()
    api.getMediaTags.mockRejectedValue(new Error('Offline'))
    await w.setProps({ filename: FILE })
    await flushPromises()
    expect(w.get('[data-testid="media-tags-load-error"]').text()).toContain('Tags not loaded: Offline')
    expect(w.get('[data-testid="media-tags-error"]').text()).toContain('Not saved: Not allowed')
    expect(w.get('[data-testid="media-rating-error"]').text()).toContain('Not saved: Rating is locked')
  })

  it('create_only_for_list_editors', async () => {
    api.getMediaTags.mockResolvedValue(state({ editable_lists: [] }))
    const readOnlyLists = await render()
    await readOnlyLists.get('[data-testid="add-tag-input"]').setValue('long h')
    await vi.advanceTimersByTimeAsync(250)
    await flushPromises()
    expect(readOnlyLists.findAll('[data-testid="tag-option"]')).toHaveLength(1)
    expect(readOnlyLists.find('[data-testid="create-tag"]').exists()).toBe(false)

    api.getMediaTags.mockResolvedValue(state())
    const editor = await render()
    await editor.get('[data-testid="add-tag-input"]').setValue('long h')
    await vi.advanceTimersByTimeAsync(250)
    await flushPromises()
    expect(editor.get('[data-testid="create-tag"]').text()).toBe('Create "long h" in Subjects')
  })

  it('read_only_without_edit_right', async () => {
    api.getMediaTags.mockResolvedValue(state({ can_edit: false, editable_lists: [], rating: 21 }))
    const w = await render()
    expect(chips(w)).toEqual(['akane'])
    expect(w.find('[data-testid="media-tag-chip"] button').exists()).toBe(false)
    expect(w.find('[data-testid="add-tag-input"]').exists()).toBe(false)
    expect(w.getComponent(OptionSelect).props('disabled')).toBe(true)
  })

  it('shows_why_tags_did_not_load_and_no_rating', async () => {
    api.getMediaTags.mockRejectedValue(new Error('Not found'))
    const w = await render()
    expect(w.findAll('[data-testid="media-tags-load-error"]')).toHaveLength(1)
    expect(w.get('[data-testid="media-tags-load-error"]').text()).toContain('Tags not loaded: Not found')
    expect(w.findComponent(OptionSelect).exists()).toBe(false)
  })

  it('shows_no_rating_while_loading', async () => {
    let finish: (v: MediaTags) => void = () => {}
    api.getMediaTags.mockImplementation(() => new Promise(resolve => { finish = resolve }))
    const w = mount(MediaTagsTab, {
      props: { filename: FILE },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { ...en, tagLists } } })] },
    })
    await flushPromises()
    expect(w.findComponent(OptionSelect).exists()).toBe(false)
    finish(state())
    await flushPromises()
    expect(w.findComponent(OptionSelect).exists()).toBe(true)
  })
})
