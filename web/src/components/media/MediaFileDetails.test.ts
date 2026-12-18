import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import en from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import type { MediaMetadata } from '@/api/media-metadata'
import { HttpError } from '@/api/http-error'
import { useLibraryAlt } from '@/composables/useLibraryAlt'

const api = vi.hoisted(() => ({ getMediaMetadata: vi.fn(), updateMediaMetadata: vi.fn() }))
vi.mock('@/api/media-metadata', () => api)
const tagsApi = vi.hoisted(() => ({ getMediaTags: vi.fn(), updateMediaTags: vi.fn(), searchMediaTagOptions: vi.fn() }))
vi.mock('@/api/media-tags', () => tagsApi)
vi.mock('@/api/tag-lists', () => ({ getEditorList: vi.fn(), createTag: vi.fn() }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

import MediaFileDetails from './MediaFileDetails.vue'
import { pendingSaves, resetFileSaveQueues } from './media-save-queue'
import { addTag, failedFiles, loadMediaTags, mediaTagsState, removeTag, resetMediaTagsStore, setRating } from './media-tags-store'
import FocalPointPicker from './FocalPointPicker.vue'

enableAutoUnmount(afterEach)

const photo = { filename: 'gallery/photo.jpg', url: '/media/gallery/photo.jpg', size: 2048, content_type: 'image/jpeg', is_private: false, uploaded_at: 0, uploader: 'mika' }
const other = { ...photo, filename: 'gallery/other.jpg', url: '/media/gallery/other.jpg' }

function metadata(overrides: Partial<MediaMetadata> = {}): MediaMetadata {
  return { alt_text: 'A red bicycle', caption: null, focal: { x: 5200, y: 3100 }, can_edit: true, ...overrides }
}

beforeEach(() => {
  vi.clearAllMocks()
  resetMediaTagsStore()
  resetFileSaveQueues()
  api.getMediaMetadata.mockResolvedValue(metadata())
  tagsApi.getMediaTags.mockResolvedValue({ tags: [], rating: null, rating_options: [], can_edit: true, editable_lists: [] })
})

async function render(props: { file?: typeof photo; canEdit?: boolean } = {}) {
  const w = mount(MediaFileDetails, {
    props: { file: photo, canEdit: true, ...props },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { ...en, tagLists } } })] },
    attachTo: document.body,
  })
  await flushPromises()
  return w
}

/** The open tab outlives the component, so each test picks the one it needs. */
async function openTab(w: VueWrapper, label: string) {
  await w.findAll('[role="tab"]').find(t => t.text() === label)!.trigger('click')
  await flushPromises()
}

const altText = (w: VueWrapper) => w.get('[data-testid="media-alt-text"]')
const caption = (w: VueWrapper) => w.get('[data-testid="media-caption"]')

describe('MediaFileDetails', () => {
  it('opens_on_the_tags_tab_first', async () => {
    // A fresh module, so the open tab is the default whatever other tests chose.
    vi.resetModules()
    const { default: Fresh } = await import('./MediaFileDetails.vue')
    const w = mount(Fresh, {
      props: { file: photo, canEdit: true },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { ...en, tagLists } } })] },
      attachTo: document.body,
    })
    await flushPromises()
    expect(w.findAll('[role="tab"]').map(t => t.text())).toEqual(['Tags', 'Description', 'File'])
    expect(w.find('[data-testid="media-tags-tab"]').exists()).toBe(true)
    expect(tagsApi.getMediaTags).toHaveBeenCalledWith('gallery/photo.jpg')
    expect(w.find('[data-testid="media-alt-text"]').exists()).toBe(false)
  })

  describe('failed tag saves', () => {
    const tag = { id: 11, list: 7, kind: 4, name: 'long hair', hue: 'grey', list_icon: 'tag-group' }

    /** A save of `filename` that fails, left in the store as the Tags tab would leave it. */
    async function failSave(filename: string) {
      tagsApi.updateMediaTags.mockRejectedValueOnce(new Error('boom'))
      await loadMediaTags(filename)
      await addTag(filename, tag, (e: unknown) => (e as Error).message)
    }

    it('names_each_failed_change_of_another_file', async () => {
      await failSave('gallery/other.jpg')
      tagsApi.updateMediaTags.mockRejectedValueOnce(new Error('Not allowed'))
      await removeTag('gallery/other.jpg', { ...tag, id: 1, name: 'akane' }, (e: unknown) => (e as Error).message)
      tagsApi.updateMediaTags.mockRejectedValueOnce(new Error('Rating is locked'))
      await setRating('gallery/other.jpg', 21, (e: unknown) => (e as Error).message)
      const w = await render()
      expect(w.findAll('[data-testid="media-other-tags-failure"]').map(b => b.text().replace(/Retry|Dismiss/g, '').trim())).toEqual([
        '"long hair" not added to gallery/other.jpg: boom',
        '"akane" not removed from gallery/other.jpg: Not allowed',
        'Rating not saved for gallery/other.jpg: Rating is locked',
      ])
    })

    it('retries_a_failure_of_another_file', async () => {
      await failSave('gallery/other.jpg')
      const w = await render()
      tagsApi.updateMediaTags.mockResolvedValue({ tags: [tag], rating: null, rating_options: [], can_edit: true, editable_lists: [] })
      await w.get('[data-testid="media-other-tags-failure"] button:not(.error-banner-dismiss)').trigger('click')
      await flushPromises()
      expect(tagsApi.updateMediaTags).toHaveBeenLastCalledWith('gallery/other.jpg', { add: [11], remove: [] })
      expect(w.find('[data-testid="media-other-tags-failure"]').exists()).toBe(false)
    })

    it('dismisses_a_failure_of_another_file_without_a_request', async () => {
      await failSave('gallery/other.jpg')
      const w = await render()
      tagsApi.updateMediaTags.mockClear()
      await w.get('[data-testid="media-other-tags-failure"] .error-banner-dismiss').trigger('click')
      expect(w.find('[data-testid="media-other-tags-failure"]').exists()).toBe(false)
      expect(tagsApi.updateMediaTags).not.toHaveBeenCalled()
      expect(failedFiles()).toEqual([])
    })

    it('lists_the_failure_of_this_file_while_another_tab_is_open', async () => {
      await failSave('gallery/photo.jpg')
      const w = await render()
      await openTab(w, 'Tags')
      // The Tags tab shows it under its own field.
      expect(w.find('[data-testid="media-other-tags-failure"]').exists()).toBe(false)
      await openTab(w, 'Description')
      expect(w.get('[data-testid="media-other-tags-failure"]').text()).toContain('"long hair" not added to gallery/photo.jpg: boom')
    })

    it('drops_tag_failures_and_queued_saves_on_logout', async () => {
      await failSave('gallery/other.jpg')
      const w = await render()
      expect(w.find('[data-testid="media-other-tags-failure"]').exists()).toBe(true)
      window.dispatchEvent(new Event('sakka:logout'))
      await flushPromises()
      expect(w.find('[data-testid="media-other-tags-failure"]').exists()).toBe(false)
      expect(failedFiles()).toEqual([])
      expect(mediaTagsState('gallery/other.jpg')).toBeUndefined()
      expect(pendingSaves('gallery/other.jpg')).toBe(0)
    })

    it('a_load_answered_after_logout_is_not_kept', async () => {
      let finish: (v: unknown) => void = () => {}
      tagsApi.getMediaTags.mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
      const pending = loadMediaTags('gallery/other.jpg').catch(() => undefined)
      window.dispatchEvent(new Event('sakka:logout'))
      finish({ tags: [tag], rating: null, rating_options: [], can_edit: true, editable_lists: [] })
      await pending
      expect(mediaTagsState('gallery/other.jpg')).toBeUndefined()
    })
  })

  describe('failed metadata saves of the shown file', () => {
    it('show_in_the_banner_row_while_another_tab_is_open', async () => {
      api.updateMediaMetadata.mockRejectedValueOnce(new Error('disk full'))
      const w = await render()
      await openTab(w, 'Description')
      await caption(w).setValue('A long caption')
      await caption(w).trigger('blur')
      await flushPromises()
      expect(w.find('[data-testid="media-other-failure"]').exists()).toBe(false)
      expect(w.find('[data-testid="media-caption-error"]').exists()).toBe(true)

      await openTab(w, 'Tags')
      expect(w.get('[data-testid="media-other-failure"]').text()).toContain('Caption for gallery/photo.jpg not saved: disk full')

      await openTab(w, 'Description')
      expect(w.find('[data-testid="media-other-failure"]').exists()).toBe(false)
    })
  })

  it('loads_metadata_for_the_file', async () => {
    const w = await render()
    await openTab(w, 'Description')
    expect(api.getMediaMetadata).toHaveBeenCalledWith('gallery/photo.jpg')
    expect((altText(w).element as HTMLTextAreaElement).value).toBe('A red bicycle')
    expect((caption(w).element as HTMLTextAreaElement).value).toBe('')
    expect(altText(w).attributes('rows')).toBe('5')
    expect(caption(w).attributes('rows')).toBe('3')
    expect(w.getComponent(FocalPointPicker).props('modelValue')).toEqual({ x: 5200, y: 3100 })

    api.getMediaMetadata.mockResolvedValue(metadata({ alt_text: 'Another bicycle' }))
    await w.setProps({ file: other })
    await flushPromises()
    expect(api.getMediaMetadata).toHaveBeenLastCalledWith('gallery/other.jpg')
    expect((altText(w).element as HTMLTextAreaElement).value).toBe('Another bicycle')
  })

  it('emits the loaded metadata so the parent can pass the edit right back', async () => {
    api.getMediaMetadata.mockResolvedValue(metadata({ can_edit: false }))
    const w = await render()
    expect(w.emitted('loaded')).toEqual([[metadata({ can_edit: false })]])
  })

  it('saves_only_the_changed_field', async () => {
    api.updateMediaMetadata.mockResolvedValue(metadata({ alt_text: 'A blue bicycle' }))
    const w = await render()
    await openTab(w, 'Description')

    // A blur without a change sends nothing.
    await altText(w).trigger('blur')
    await caption(w).trigger('blur')
    await flushPromises()
    expect(api.updateMediaMetadata).not.toHaveBeenCalled()

    await altText(w).setValue('A blue bicycle')
    await altText(w).trigger('blur')
    await flushPromises()
    expect(api.updateMediaMetadata).toHaveBeenCalledTimes(1)
    expect(api.updateMediaMetadata).toHaveBeenCalledWith('gallery/photo.jpg', { alt_text: 'A blue bicycle' })

    // The saved value is the new baseline: blurring again sends nothing.
    await altText(w).trigger('blur')
    await flushPromises()
    expect(api.updateMediaMetadata).toHaveBeenCalledTimes(1)
  })

  it('saves a new focal point with only that field', async () => {
    api.updateMediaMetadata.mockResolvedValue(metadata({ focal: { x: 2500, y: 7500 } }))
    const w = await render()
    w.getComponent(FocalPointPicker).vm.$emit('update:modelValue', { x: 2500, y: 7500 })
    await flushPromises()
    expect(api.updateMediaMetadata).toHaveBeenCalledWith('gallery/photo.jpg', { focal: { x: 2500, y: 7500 } })
    expect(w.getComponent(FocalPointPicker).props('modelValue')).toEqual({ x: 2500, y: 7500 })
  })

  it('failed_save_shows_reason_and_retry', async () => {
    api.updateMediaMetadata.mockRejectedValueOnce(new Error('caption is longer than 2000 characters'))
    const w = await render()
    await openTab(w, 'Description')
    await caption(w).setValue('A long caption')
    await caption(w).trigger('blur')
    await flushPromises()

    const error = w.get('[data-testid="media-caption-error"]')
    expect(error.text()).toContain('caption is longer than 2000 characters')
    // The typed text stays so it can be retried or edited.
    expect((caption(w).element as HTMLTextAreaElement).value).toBe('A long caption')
    expect(w.find('[data-testid="media-alt-text-error"]').exists()).toBe(false)

    api.updateMediaMetadata.mockResolvedValueOnce(metadata({ caption: 'A long caption' }))
    await error.findAll('button').find(b => b.text() === 'Retry')!.trigger('click')
    await flushPromises()
    expect(api.updateMediaMetadata).toHaveBeenCalledTimes(2)
    expect(api.updateMediaMetadata).toHaveBeenLastCalledWith('gallery/photo.jpg', { caption: 'A long caption' })
    expect(w.find('[data-testid="media-caption-error"]').exists()).toBe(false)
  })

  describe('failed saves', () => {
    /** Types a caption into the shown file and leaves the field, with the save held until `settle` is called. */
    async function saveCaptionAndHold(w: VueWrapper, text = 'A long caption') {
      let settle!: (outcome: 'fail' | MediaMetadata, reason?: Error) => void
      api.updateMediaMetadata.mockImplementationOnce(() => new Promise((resolve, reject) => {
        settle = (outcome, reason) => { if (outcome === 'fail') reject(reason ?? new Error('server down')); else resolve(outcome) }
      }))
      await caption(w).setValue(text)
      await caption(w).trigger('blur')
      await flushPromises()
      return (outcome: 'fail' | MediaMetadata, reason?: Error) => { settle(outcome, reason); return flushPromises() }
    }
    const banners = (w: VueWrapper) => w.findAll('[data-testid="media-other-failure"]')

    it('failed_save_after_switching_files_is_shown_with_the_file_name', async () => {
      const w = await render()
      await openTab(w, 'Description')
      const settle = await saveCaptionAndHold(w)
      await w.setProps({ file: other })
      await flushPromises()
      expect(banners(w)).toHaveLength(0)

      await settle('fail', new Error('server down'))
      expect(banners(w)).toHaveLength(1)
      expect(banners(w)[0]!.text()).toContain('Caption for gallery/photo.jpg not saved: server down')
      // The file that is shown keeps its own fields and no error line.
      expect(w.find('[data-testid="media-caption-error"]').exists()).toBe(false)
      expect((caption(w).element as HTMLTextAreaElement).value).toBe('')

      // Dismissing drops the entry.
      await banners(w)[0]!.findAll('button').find(b => b.text() === 'Dismiss')!.trigger('click')
      expect(banners(w)).toHaveLength(0)
    })

    it('retry_from_the_banner_saves_and_clears_it', async () => {
      const w = await render()
      await openTab(w, 'Description')
      const settle = await saveCaptionAndHold(w)
      await w.setProps({ file: other })
      await settle('fail')
      expect(banners(w)).toHaveLength(1)

      api.updateMediaMetadata.mockResolvedValueOnce(metadata({ caption: 'A long caption' }))
      await banners(w)[0]!.findAll('button').find(b => b.text() === 'Retry')!.trigger('click')
      await flushPromises()
      expect(api.updateMediaMetadata).toHaveBeenLastCalledWith('gallery/photo.jpg', { caption: 'A long caption' })
      expect(banners(w)).toHaveLength(0)
    })

    it('returning_to_the_file_shows_the_unsaved_value', async () => {
      const w = await render()
      await openTab(w, 'Description')
      const settle = await saveCaptionAndHold(w)
      await w.setProps({ file: other })
      await settle('fail')
      expect(banners(w)).toHaveLength(1)

      await w.setProps({ file: photo })
      await flushPromises()
      expect((caption(w).element as HTMLTextAreaElement).value).toBe('A long caption')
      expect(w.get('[data-testid="media-caption-error"]').text()).toContain('Not saved: server down')
      // The banner for the file that is shown again is gone.
      expect(banners(w)).toHaveLength(0)
      expect((altText(w).element as HTMLTextAreaElement).value).toBe('A red bicycle')

      api.updateMediaMetadata.mockResolvedValueOnce(metadata({ caption: 'A long caption' }))
      await w.get('[data-testid="media-caption-error"]').findAll('button').find(b => b.text() === 'Retry')!.trigger('click')
      await flushPromises()
      expect(w.find('[data-testid="media-caption-error"]').exists()).toBe(false)
      expect((caption(w).element as HTMLTextAreaElement).value).toBe('A long caption')
    })

    it('saves_for_one_file_run_one_at_a_time', async () => {
      const w = await render()
      await openTab(w, 'Description')
      let finishFirst!: (value: MediaMetadata) => void
      api.updateMediaMetadata
        .mockImplementationOnce(() => new Promise(resolve => { finishFirst = resolve }))
        .mockResolvedValueOnce(metadata({ alt_text: 'A blue bicycle', caption: 'Second' }))
      await altText(w).setValue('A blue bicycle')
      await altText(w).trigger('blur')
      await caption(w).setValue('Second')
      await caption(w).trigger('blur')
      await flushPromises()
      // The second save waits for the first.
      expect(api.updateMediaMetadata).toHaveBeenCalledTimes(1)
      expect(api.updateMediaMetadata).toHaveBeenLastCalledWith('gallery/photo.jpg', { alt_text: 'A blue bicycle' })

      finishFirst(metadata({ alt_text: 'A blue bicycle' }))
      await flushPromises()
      expect(api.updateMediaMetadata).toHaveBeenCalledTimes(2)
      expect(api.updateMediaMetadata).toHaveBeenLastCalledWith('gallery/photo.jpg', { caption: 'Second' })
    })

    it('saves_for_different_files_may_overlap', async () => {
      const w = await render()
      await openTab(w, 'Description')
      api.updateMediaMetadata.mockImplementation(() => new Promise(() => {}))
      await caption(w).setValue('First file')
      await caption(w).trigger('blur')
      await w.setProps({ file: other })
      await flushPromises()
      await caption(w).setValue('Second file')
      await caption(w).trigger('blur')
      await flushPromises()
      expect(api.updateMediaMetadata.mock.calls).toEqual([
        ['gallery/photo.jpg', { caption: 'First file' }],
        ['gallery/other.jpg', { caption: 'Second file' }],
      ])
      api.updateMediaMetadata.mockReset()
    })

    it('conflict_shows_try_again_reason', async () => {
      api.updateMediaMetadata.mockRejectedValueOnce(new HttpError('save in progress', 409))
      const w = await render()
      await openTab(w, 'Description')
      await caption(w).setValue('A long caption')
      await caption(w).trigger('blur')
      await flushPromises()
      const error = w.get('[data-testid="media-caption-error"]').text()
      expect(error).toContain('Not saved: Another change to this file is in progress. Try again.')
      expect(error).not.toContain('save in progress')
    })

    it('a saved alt text reaches the library alt cache', async () => {
      const cached = { ...photo, filename: 'gallery/cached.jpg', url: '/media/gallery/cached.jpg' }
      api.updateMediaMetadata.mockResolvedValueOnce(metadata({ alt_text: 'A blue bicycle' }))
      const shown = useLibraryAlt(ref('/media/gallery/cached.jpg'))
      const w = await render({ file: cached })
      await openTab(w, 'Description')
      expect(shown.value).toBe('A red bicycle')
      await altText(w).setValue('A blue bicycle')
      await altText(w).trigger('blur')
      await flushPromises()
      expect(shown.value).toBe('A blue bicycle')
    })
  })

  it('fields_have_server_length_limits', async () => {
    const w = await render()
    await openTab(w, 'Description')
    expect(altText(w).attributes('maxlength')).toBe('1000')
    expect(caption(w).attributes('maxlength')).toBe('2000')
  })

  it('read_only_without_edit_right', async () => {
    const w = await render({ canEdit: false })
    await openTab(w, 'Description')
    expect(altText(w).attributes('disabled')).toBeDefined()
    expect(caption(w).attributes('disabled')).toBeDefined()
    expect(w.getComponent(FocalPointPicker).props('disabled')).toBe(true)

    await altText(w).trigger('blur')
    await flushPromises()
    expect(api.updateMediaMetadata).not.toHaveBeenCalled()
  })

  it('tab_persists_across_files', async () => {
    const w = await render()
    await openTab(w, 'File')
    expect(w.find('[data-testid="media-alt-text"]').exists()).toBe(false)
    expect(w.text()).toContain('#media("gallery/photo.jpg")')

    await w.setProps({ file: other })
    await flushPromises()
    expect(w.text()).toContain('#media("gallery/other.jpg")')
    expect(w.find('[data-testid="media-alt-text"]').exists()).toBe(false)

    // A new details panel, as when the page is opened again, keeps it too.
    const again = await render()
    expect(again.text()).toContain('#media("gallery/photo.jpg")')
    expect(again.find('[data-testid="media-alt-text"]').exists()).toBe(false)
  })

  it('renders the actions slot under the tabs', async () => {
    const w = mount(MediaFileDetails, {
      props: { file: photo, canEdit: true },
      slots: { actions: '<button data-testid="slot-action">Encode</button>' },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { ...en, tagLists } } })] },
    })
    await flushPromises()
    expect(w.find('[data-testid="slot-action"]').exists()).toBe(true)
  })
})
