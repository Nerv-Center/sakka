import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import InsertVideoDialog from './InsertVideoDialog.vue'
import { testMedia } from '../../editor/visual/test-labels'
import type { EditorMediaOperations } from '../../editor/visual/editor-host'
import { dialogCall, fakeUseDialog } from '../../../test/fake-use-dialog'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
// Focus, Escape and focus return are mood-web's, tested there in real browsers.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))

const WATCH = 'https://www.youtube.com/watch?v=q8Hn3eWx2Lk'
const OTHER = 'https://videos.example.org/v/8812'
const UNSUPPORTED_SITE = 'This site is not supported. Use a YouTube link or upload a video file.'
const UNSUPPORTED_FILE = 'This file type is not supported. Use an MP4, WebM, MOV or Ogg video.'
const mounted: VueWrapper[] = []
beforeEach(() => { vi.useFakeTimers(); useDialog.mockReset(); useDialog.mockImplementation(fakeUseDialog(vi.fn())) })
afterEach(() => { vi.useRealTimers(); for (const wrapper of mounted.splice(0)) wrapper.unmount(); document.body.innerHTML = '' })
function fixture(media: EditorMediaOperations = testMedia) {
  const wrapper = mount(InsertVideoDialog, { props: { media }, attachTo: document.body })
  mounted.push(wrapper)
  return wrapper
}
const link = (wrapper: VueWrapper) => wrapper.get<HTMLInputElement>('input[type="text"]')
const insertButton = (wrapper: VueWrapper) => wrapper.findAll('button').find(button => button.text() === 'Insert')!
const button = (wrapper: VueWrapper, name: string) => wrapper.findAll('button').find(candidate => candidate.text() === name)
const alerts = (wrapper: VueWrapper) => wrapper.findAll('[role="alert"]').map(alert => alert.text())
async function pick(wrapper: VueWrapper, file: File) {
  const input = wrapper.get('input[type="file"]')
  Object.defineProperty(input.element, 'files', { configurable: true, value: [file] })
  await input.trigger('change')
}
const mp4 = (name = 'karens-prison-tour.mp4', size = 48_200_000) => { const file = new File(['x'], name, { type: 'video/mp4' }); Object.defineProperty(file, 'size', { value: size }); return file }

describe('insert video dialog', () => {
  it('accepts a YouTube link and shows its preview row', async () => {
    const wrapper = fixture()
    expect(wrapper.get('.field-label').text()).toBe('Video link')
    expect(link(wrapper).attributes('placeholder')).toBeUndefined()
    await link(wrapper).setValue(WATCH)
    const thumbnail = wrapper.get('.video-preview img')
    expect(thumbnail.attributes('src')).toBe('https://i.ytimg.com/vi/q8Hn3eWx2Lk/mqdefault.jpg')
    expect(thumbnail.attributes('referrerpolicy')).toBe('no-referrer')
    expect(thumbnail.attributes('alt')).toBe('')
    expect(wrapper.get('.video-preview').text()).toBe(`YouTube${WATCH}`)
    expect(alerts(wrapper)).toEqual([])
    expect(link(wrapper).attributes('aria-invalid')).toBeUndefined()
    expect(insertButton(wrapper).attributes('disabled')).toBeUndefined()
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toEqual([[{ kind: 'youtube', videoId: 'q8Hn3eWx2Lk' }]])
  })

  it('shows nothing and disables Insert for an empty field', async () => {
    const wrapper = fixture()
    expect(wrapper.find('.video-preview').exists()).toBe(false)
    expect(alerts(wrapper)).toEqual([])
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
    await link(wrapper).setValue('   ')
    expect(alerts(wrapper)).toEqual([])
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
  })

  it('refuses other sites and disables Insert', async () => {
    const wrapper = fixture()
    await link(wrapper).setValue(OTHER)
    expect(link(wrapper).attributes('aria-invalid')).toBe('true')
    expect(alerts(wrapper)).toEqual([UNSUPPORTED_SITE])
    expect(wrapper.find('.video-preview').exists()).toBe(false)
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toBeUndefined()
    await link(wrapper).setValue(WATCH)
    expect(alerts(wrapper)).toEqual([])
    expect(link(wrapper).attributes('aria-invalid')).toBeUndefined()
  })

  it('asks for the title 300 ms after the last input, once for the final link, and aborts the earlier request', async () => {
    const signals: AbortSignal[] = [], ids: string[] = []
    const media: EditorMediaOperations = { ...testMedia, videoTitle: (id, signal) => { ids.push(id); signals.push(signal!); return new Promise(() => {}) } }
    const wrapper = fixture(media)
    await link(wrapper).setValue('https://youtu.be/AAAAAAAAAAA')
    await vi.advanceTimersByTimeAsync(299)
    expect(ids).toEqual([])
    await link(wrapper).setValue('https://youtu.be/BBBBBBBBBBB')
    await vi.advanceTimersByTimeAsync(299)
    expect(ids).toEqual([])
    await vi.advanceTimersByTimeAsync(1)
    expect(ids).toEqual(['BBBBBBBBBBB'])
    await link(wrapper).setValue('https://youtu.be/CCCCCCCCCCC')
    expect(signals[0]!.aborted).toBe(true)
    await vi.advanceTimersByTimeAsync(300)
    expect(ids).toEqual(['BBBBBBBBBBB', 'CCCCCCCCCCC'])
    expect(signals.map(signal => signal.aborted)).toEqual([true, false])
  })

  it('shows the title once it arrives, and not that of an earlier link', async () => {
    const answers = new Map<string, (title: string) => void>()
    const media: EditorMediaOperations = { ...testMedia, videoTitle: id => new Promise(resolve => { answers.set(id, resolve) }) }
    const wrapper = fixture(media)
    await link(wrapper).setValue(WATCH)
    expect(insertButton(wrapper).attributes('disabled')).toBeUndefined()
    await vi.advanceTimersByTimeAsync(300)
    expect(wrapper.get('.video-preview').text()).toBe(`YouTube${WATCH}`)
    answers.get('q8Hn3eWx2Lk')!('Fortress Notes: walking the east wing'); await flushPromises()
    expect(wrapper.get('.video-preview').text()).toBe('YouTubeFortress Notes: walking the east wing')
    await link(wrapper).setValue('https://youtu.be/AAAAAAAAAAA')
    expect(wrapper.get('.video-preview').text()).toBe('YouTubehttps://youtu.be/AAAAAAAAAAA')
  })

  it('keeps the link in the row and Insert enabled when the title cannot be found', async () => {
    const media: EditorMediaOperations = { ...testMedia, videoTitle: async () => { throw new Error('offline') } }
    const wrapper = fixture(media)
    await link(wrapper).setValue(WATCH)
    await vi.advanceTimersByTimeAsync(300); await flushPromises()
    expect(wrapper.get('.video-preview').text()).toBe(`YouTube${WATCH}`)
    expect(insertButton(wrapper).attributes('disabled')).toBeUndefined()
    expect(alerts(wrapper)).toEqual([])
  })

  it('replaces the link field with the chosen file and restores it on Remove', async () => {
    const wrapper = fixture()
    expect(wrapper.get('input[type="file"]').attributes('accept')).toBe('video/mp4,video/webm,video/quicktime,video/ogg,.mp4,.webm,.mov,.ogv,.ogg')
    await link(wrapper).setValue(OTHER)
    await button(wrapper, 'Upload file')!.trigger('click')
    const file = mp4()
    await pick(wrapper, file)
    expect(wrapper.find('input[type="text"]').exists()).toBe(false)
    expect(wrapper.get('.field-label').text()).toBe('Video file')
    const row = wrapper.get('.file-row')
    expect(row.text()).toBe('karens-prison-tour.mp448.2 MBRemove')
    expect(row.find('.i-carbon-video').exists()).toBe(true)
    expect(alerts(wrapper)).toEqual([])
    expect(insertButton(wrapper).attributes('disabled')).toBeUndefined()
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toEqual([[{ kind: 'file', file }]])
    await button(wrapper, 'Remove')!.trigger('click')
    expect(wrapper.get('.field-label').text()).toBe('Video link')
    expect(link(wrapper).element.value).toBe(OTHER)
    expect(alerts(wrapper)).toEqual([UNSUPPORTED_SITE])
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
  })

  it('accepts a file by its extension in any case', async () => {
    const wrapper = fixture()
    await pick(wrapper, new File(['x'], 'CLIP.MOV'))
    expect(wrapper.find('.file-row').exists()).toBe(true)
  })

  it('refuses a file that is not a supported video and keeps the field', async () => {
    const wrapper = fixture()
    await link(wrapper).setValue(WATCH)
    await pick(wrapper, new File(['x'], 'notes.txt', { type: 'text/plain' }))
    expect(wrapper.find('.file-row').exists()).toBe(false)
    expect(link(wrapper).element.value).toBe(WATCH)
    expect(alerts(wrapper)).toEqual([UNSUPPORTED_FILE])
    // The link still inserts; the refused file is not kept.
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toEqual([[{ kind: 'youtube', videoId: 'q8Hn3eWx2Lk' }]])
    await pick(wrapper, mp4('clip.mp4', 900))
    expect(alerts(wrapper)).toEqual([])
    expect(wrapper.get('.file-row').text()).toBe('clip.mp4900 byteRemove')
  })

  it('ignores the link while a file is chosen', async () => {
    const wrapper = fixture()
    await link(wrapper).setValue(WATCH)
    const file = mp4()
    await pick(wrapper, file)
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toEqual([[{ kind: 'file', file }]])
  })

  it('shows as a modal dialog, closes on Cancel, the close button and Escape, and does not close itself on Insert', async () => {
    const wrapper = fixture()
    const dialog = wrapper.get('dialog')
    expect(dialog.attributes('aria-labelledby')).toBe(wrapper.get('h2').attributes('id'))
    expect(wrapper.get('h2').text()).toBe('Insert video')
    await button(wrapper, 'Cancel')!.trigger('click')
    await wrapper.get('button[aria-label="Close"]').trigger('click')
    dialogCall(useDialog).options().onRequestClose?.('escape')
    expect(wrapper.emitted('close')).toHaveLength(3)
    await link(wrapper).setValue(WATCH)
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('close')).toHaveLength(3)
  })

  it('attaches mood-web to its <dialog>, closed by Escape but not the backdrop, focus on the link field', () => {
    const wrapper = fixture()
    const { target, options } = dialogCall(useDialog)
    expect(target.value).toBe(wrapper.get('dialog').element)
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: false, initialFocus: link(wrapper).element })
  })

  it('reports a close the browser made on its own, but not the close of unmounting', () => {
    const onClose = vi.fn()
    const wrapper = mount(InsertVideoDialog, { props: { media: testMedia, onClose }, attachTo: document.body })
    dialogCall(useDialog).options().onClose?.('escape')
    expect(onClose).toHaveBeenCalledTimes(1)
    wrapper.unmount()
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})

describe('insert video dialog, further behaviour', () => {
  it('ignores a late answer for an earlier id when the host ignores the abort', async () => {
    const answers = new Map<string, (title: string) => void>()
    const wrapper = fixture({ ...testMedia, videoTitle: id => new Promise(resolve => { answers.set(id, resolve) }) })
    await link(wrapper).setValue('https://youtu.be/AAAAAAAAAAA')
    await vi.advanceTimersByTimeAsync(300)
    await link(wrapper).setValue('https://youtu.be/BBBBBBBBBBB')
    answers.get('AAAAAAAAAAA')!('Old title'); await flushPromises()
    expect(wrapper.get('.video-title').text()).toBe('https://youtu.be/BBBBBBBBBBB')
    await vi.advanceTimersByTimeAsync(300)
    answers.get('BBBBBBBBBBB')!('New title'); await flushPromises()
    expect(wrapper.get('.video-title').text()).toBe('New title')
  })

  it('starts no new request for the same id with different link text, and keeps the title', async () => {
    const ids: string[] = []
    const wrapper = fixture({ ...testMedia, videoTitle: async id => { ids.push(id); return 'A title' } })
    await link(wrapper).setValue('https://youtu.be/AAAAAAAAAAA')
    await vi.advanceTimersByTimeAsync(300); await flushPromises()
    await link(wrapper).setValue('https://www.youtube.com/watch?v=AAAAAAAAAAA&t=4')
    await vi.advanceTimersByTimeAsync(300); await flushPromises()
    expect(ids).toEqual(['AAAAAAAAAAA'])
    expect(wrapper.get('.video-title').text()).toBe('A title')
  })

  it('aborts the running request and clears the pending timer on close', async () => {
    const signals: AbortSignal[] = []
    let calls = 0
    const media: EditorMediaOperations = { ...testMedia, videoTitle: (_id, signal) => { calls++; signals.push(signal!); return new Promise(() => {}) } }
    const running = fixture(media)
    await link(running).setValue('https://youtu.be/AAAAAAAAAAA')
    await vi.advanceTimersByTimeAsync(300)
    running.unmount(); mounted.pop()
    expect(signals[0]!.aborted).toBe(true)
    const waiting = fixture(media)
    await link(waiting).setValue('https://youtu.be/BBBBBBBBBBB')
    await vi.advanceTimersByTimeAsync(100)
    waiting.unmount(); mounted.pop()
    await vi.advanceTimersByTimeAsync(500)
    expect(calls).toBe(1)
  })

  it('moves focus to Insert when a file is accepted, so Enter inserts the file instead of removing it', async () => {
    const wrapper = fixture()
    const file = mp4()
    await pick(wrapper, file)
    await flushPromises()
    expect(document.activeElement).toBe(button(wrapper, 'Insert')!.element)
    ;(document.activeElement as HTMLButtonElement).click()
    await flushPromises()
    expect(wrapper.emitted('insert')).toEqual([[{ kind: 'file', file }]])
  })

  it('clears the refused-file alert when the link changes', async () => {
    const wrapper = fixture()
    await pick(wrapper, new File(['x'], 'notes.txt'))
    expect(alerts(wrapper)).toEqual([UNSUPPORTED_FILE])
    await link(wrapper).setValue(WATCH)
    expect(alerts(wrapper)).toEqual([])
    await link(wrapper).setValue(OTHER)
    expect(alerts(wrapper)).toEqual([UNSUPPORTED_SITE])
  })

  it('clears the refused-file alert when Upload file is pressed again', async () => {
    const wrapper = fixture()
    await pick(wrapper, new File(['x'], 'notes.txt'))
    await button(wrapper, 'Upload file')!.trigger('click')
    expect(alerts(wrapper)).toEqual([])
  })

  it.each(['youtu.be/q8Hn3eWx2Lk', 'www.youtube.com/watch?v=q8Hn3eWx2Lk'])('accepts %s without a scheme', async text => {
    const wrapper = fixture()
    await link(wrapper).setValue(text)
    expect(wrapper.find('.video-preview').exists()).toBe(true)
    expect(alerts(wrapper)).toEqual([])
    await insertButton(wrapper).trigger('click')
    expect(wrapper.emitted('insert')).toEqual([[{ kind: 'youtube', videoId: 'q8Hn3eWx2Lk' }]])
  })

  it('still refuses another site written without a scheme', async () => {
    const wrapper = fixture()
    await link(wrapper).setValue('videos.example.org/x')
    expect(alerts(wrapper)).toEqual([UNSUPPORTED_SITE])
    expect(insertButton(wrapper).attributes('disabled')).toBeDefined()
  })

  it('gives the preview text its full text as a title, for the line that is cut short', async () => {
    const wrapper = fixture()
    const long = `${WATCH}&x=${'a'.repeat(500)}`
    await link(wrapper).setValue(long)
    expect(wrapper.get('.video-title').attributes('title')).toBe(long)
  })
})
