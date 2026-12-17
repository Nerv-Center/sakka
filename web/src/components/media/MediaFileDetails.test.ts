import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import en from '@/i18n/locales/en.json'
import type { MediaMetadata } from '@/api/media-metadata'
import { HttpError } from '@/api/http-error'
import { useLibraryAlt } from '@/composables/useLibraryAlt'

const api = vi.hoisted(() => ({ getMediaMetadata: vi.fn(), updateMediaMetadata: vi.fn() }))
vi.mock('@/api/media-metadata', () => api)
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

import MediaFileDetails from './MediaFileDetails.vue'
import FocalPointPicker from './FocalPointPicker.vue'

enableAutoUnmount(afterEach)

const photo = { filename: 'gallery/photo.jpg', url: '/media/gallery/photo.jpg', size: 2048, content_type: 'image/jpeg', is_private: false, uploaded_at: 0, uploader: 'mika' }
const other = { ...photo, filename: 'gallery/other.jpg', url: '/media/gallery/other.jpg' }

function metadata(overrides: Partial<MediaMetadata> = {}): MediaMetadata {
  return { alt_text: 'A red bicycle', caption: null, focal: { x: 5200, y: 3100 }, can_edit: true, ...overrides }
}

beforeEach(() => {
  vi.clearAllMocks()
  api.getMediaMetadata.mockResolvedValue(metadata())
})

async function render(props: { file?: typeof photo; canEdit?: boolean } = {}) {
  const w = mount(MediaFileDetails, {
    props: { file: photo, canEdit: true, ...props },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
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
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
    })
    await flushPromises()
    expect(w.find('[data-testid="slot-action"]').exists()).toBe(true)
  })
})
