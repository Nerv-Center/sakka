import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { defineComponent, h, markRaw, ref, shallowRef } from 'vue'
import { Editor } from '@tiptap/core'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { visualExtensions, type WritingViewLabels } from '../../editor/visual/tiptap-presentation'
import { testLabels, testMedia } from '../../editor/visual/test-labels'
import { projectionFixture } from '../../editor/visual/test-projections'
import { attachVisualEditor } from '../../editor/visual/tiptap-adapter'
import { MediaUploadError, type EditorMediaOperations, type MediaItem } from '../../editor/visual/editor-host'
import ManagedWritingToolbar from './ManagedWritingToolbar.vue'
import WritingEditor from './WritingEditor.vue'
import TableImportDialog from './TableImportDialog.vue'
import ManagedSourceEditor from './ManagedSourceEditor.vue'
import InsertImageDialog from './InsertImageDialog.vue'
import InsertVideoDialog from './InsertVideoDialog.vue'
import { uploadDecorations } from '../../editor/visual/tiptap-upload-view'
import ImageControls from './ImageControls.vue'

// Pseudo-locale: every value v becomes ⟦v⟧, so a string that bypasses the locale shows up unwrapped.
// The build compiles locale JSON to message ASTs: static text, or items that mix text and named parameters.
type Body = { static?: string; items?: object[]; cases?: Body[] }
type Leaf = { body: Body }
vi.mock('@/i18n/locales/writing-editor.en.json', async importOriginal => {
  const wrapBody = (body: Body): Body => body.static !== undefined ? { ...body, static: `⟦${body.static}⟧` }
    : body.items ? { ...body, items: [{ type: 3, value: '⟦' }, ...body.items, { type: 3, value: '⟧' }] }
    : { ...body, cases: body.cases?.map(wrapBody) }
  const wrap = (value: object): object => 'body' in value
    ? { ...value, body: wrapBody((value as Leaf).body) }
    : Object.fromEntries(Object.entries(value).map(([key, child]) => [key, wrap(child as object)]))
  const original = await importOriginal<{ default: object }>()
  return { default: wrap(original.default) }
})
const projectionState = vi.hoisted(() => ({ failed: false, loading: false }))
vi.mock('../../api/client', () => ({ listLibModules: async () => [] }))
vi.mock('../../composables/visual-post/projection', () => ({
  createDocumentProjection: () => ({ projection: shallowRef({ revision: 0, byteLength: 0, mode: 'source', nodes: [], diagnostics: [] }), failed: ref(projectionState.failed), loading: ref(projectionState.loading), dispose() {} }),
}))

const surface = (name: string) => defineComponent({ name, inheritAttrs: false, emits: ['save', 'editRejected', 'rejected', 'selection', 'notice'], setup(_, { expose }) {
  expose({ settled: async () => {}, composing: () => false, selection: () => undefined, restoreSelection: () => true, focus() {} })
  return () => h('div', { class: `${name}-stub` })
} })
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { VisualDocument: surface('VisualDocument'), ManagedSourceEditor: surface('ManagedSourceEditor') } }
const wrappers: VueWrapper[] = []
afterEach(() => { Object.assign(projectionState, { failed: false, loading: false }); wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })

/** Text nodes and the attributes a reader sees or hears; icons and glyphs marked aria-hidden are skipped. */
function visibleStrings(root: Element): string[] {
  const found: string[] = []
  const walk = (node: Node) => {
    if (node instanceof Element) {
      if (node.getAttribute('aria-hidden') === 'true') return
      for (const name of ['aria-label', 'title', 'placeholder']) found.push(node.getAttribute(name) ?? '')
    } else if (node.nodeType === Node.TEXT_NODE) found.push(node.textContent ?? '')
    node.childNodes.forEach(walk)
  }
  walk(root)
  return found.map(value => value.trim()).filter(Boolean)
}
function keep<T extends VueWrapper>(wrapper: T) { wrappers.push(wrapper); return wrapper }
async function pasteInto(wrapper: VueWrapper, text: string) {
  await wrapper.get('button[data-tab="paste"]').trigger('click')
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: (type: string) => type === 'text/plain' ? text : '' } })
  wrapper.get('textarea').element.dispatchEvent(event)
  await wrapper.vm.$nextTick()
}
// File names and sizes in the image dialog are data, not locale strings.
const images: MediaItem[] = [{ name: 'blog/cat.png', url: '/media/blog/cat.png', size: 2048, kind: 'image' }]
// So are the image controls' file name, the width slider's marks and its unit.
const imageData = ['blog/cat.png', 'cat.png', '2 kB', 'new.png', '25', '50', '75', '100', '%', '40%']
// And the video dialog's link, file name and file size.
const videoLink = 'https://www.youtube.com/watch?v=q8Hn3eWx2Lk'
const videoData = [videoLink, 'clip.mp4', '48.2 MB']
async function mountImageControls() {
  return keep(mount(ImageControls, { props: { state: { name: 'blog/cat.png', align: 'center', fit: 'cover', widthPercent: 50, scaling: 'smooth', alt: 'A cat', caption: 'On the mat' },
    anchor: new DOMRect(0, 0, 400, 300), bounds: new DOMRect(0, 0, 1280, 800) }, global, attachTo: document.body }))
}
/** The video dialog after `act` has typed a link or chosen a file in it. */
async function mountVideoDialog(act?: (wrapper: VueWrapper) => Promise<void>) {
  const wrapper = keep(mount(InsertVideoDialog, { props: { media: testMedia }, global, attachTo: document.body }))
  await act?.(wrapper)
  return wrapper.element
}
async function chooseVideo(wrapper: VueWrapper, file: File) {
  const input = wrapper.get('input[type="file"]')
  Object.defineProperty(input.element, 'files', { configurable: true, value: [file] })
  await input.trigger('change')
}
async function mountImageDialog(list: () => Promise<MediaItem[]>, after?: (wrapper: VueWrapper) => Promise<void>, upload: EditorMediaOperations['upload'] = async () => { throw new MediaUploadError('too_large') }) {
  const media: EditorMediaOperations = { list, resolve: async () => undefined, upload }
  const wrapper = keep(mount(InsertImageDialog, { props: { media, usedNames: ['blog/cat.png'], title: '⟦Insert image⟧', confirmLabel: '⟦Insert⟧' }, global, attachTo: document.body }))
  await flushPromises()
  await after?.(wrapper)
  return wrapper.element
}
function mountWritingEditor() {
  const preview = markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
  return keep(mount(WritingEditor, { props: { session: createSourceSession(documentFixture('a')), preview, media: testMedia }, global, attachTo: document.body }))
}
/** The writing view with the drop line, an upload under way and a failed one. */
async function mountUploads() {
  const { body, projection } = projectionFixture('two-paragraphs')
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels: testLabels, media: testMedia }), content: '', injectCSS: false })
  const bridge = attachVisualEditor(editor, createSourceSession(documentFixture(body)), () => projection)
  const file = new File(['x'], 'cat.png', { type: 'image/png' })
  editor.view.setProps({ decorations: () => uploadDecorations({ frame: bridge.frame, body, dropAt: 0, slots: [{ id: '1', file, at: 7, status: 'uploading', loaded: 40, total: 100 },
    { id: '2', file, at: 13, status: 'failed', loaded: 0, total: 1, error: new MediaUploadError('too_large') }] }, testLabels) })
  const root = document.createElement('div')
  root.append(...editor.view.dom.querySelectorAll('.visual-drop-line, .visual-upload'))
  bridge.destroy(); editor.destroy()
  expect(root.querySelectorAll('.visual-drop-line, [role="status"], [role="alert"]')).toHaveLength(3)
  return root
}
const components: [string, () => Promise<Element>][] = [
  ['the drop line and upload placeholders', mountUploads],
  ['WritingEditor with a file that was not added', async () => {
    const wrapper = mountWritingEditor()
    expect(testLabels.notAdded('notes.txt')).toBe('⟦notes.txt was not added. Only images and videos can be added here.⟧')
    wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('notice', testLabels.notAdded('notes.txt'))
    await wrapper.vm.$nextTick()
    expect(wrapper.find('.editor-notice').exists()).toBe(true)
    return wrapper.element
  }],
  ['WritingEditor with a file that was uploaded but not added to the post', async () => {
    const wrapper = mountWritingEditor()
    expect(testLabels.notInserted('cat.png')).toBe('⟦cat.png was uploaded but not added to the post.⟧')
    wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('notice', testLabels.notInserted('cat.png'))
    await wrapper.vm.$nextTick()
    expect(wrapper.find('.editor-notice').exists()).toBe(true)
    return wrapper.element
  }],
  ['WritingEditor while the writing view opens', async () => {
    projectionState.loading = true
    const wrapper = mountWritingEditor()
    expect(wrapper.find('.projection-status').exists()).toBe(true)
    return wrapper.element
  }],
  ['WritingEditor when the writing view is unavailable', async () => {
    projectionState.failed = true
    const wrapper = mountWritingEditor()
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedSourceEditor', async () => {
    const wrapper = keep(mount(ManagedSourceEditor, { props: { session: createSourceSession(documentFixture('')), active: true }, global, attachTo: document.body }))
    await new Promise(resolve => setTimeout(resolve, 50))
    return wrapper.element
  }],
  ['TableImportDialog error', async () => {
    const wrapper = keep(mount(TableImportDialog, { global, attachTo: document.body }))
    await pasteInto(wrapper, '"unterminated,b')
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedWritingToolbar', async () => {
    const wrapper = keep(mount(ManagedWritingToolbar, { props: { mode: 'visual' }, global, attachTo: document.body }))
    await wrapper.get('.text-button[aria-expanded]').trigger('click')
    return wrapper.element
  }],
  ['WritingEditor', async () => {
    const preview = markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
    const wrapper = keep(mount(WritingEditor, { props: { session: createSourceSession(documentFixture('a')), preview, media: testMedia }, global, attachTo: document.body }))
    wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('editRejected', { kind: 'rejected', code: 'limit' })
    await wrapper.vm.$nextTick()
    return wrapper.element
  }],
  ['TableImportDialog', async () => keep(mount(TableImportDialog, { props: { insertionError: '⟦x⟧' }, global, attachTo: document.body })).element],
  ['InsertImageDialog with images and a failed upload', () => mountImageDialog(async () => images, async wrapper => {
    const input = wrapper.get('input[type="file"]')
    Object.defineProperty(input.element, 'files', { configurable: true, value: [new File(['x'], 'new.png', { type: 'image/png' })] })
    await input.trigger('change'); await flushPromises()
    expect(wrapper.text()).toContain('⟦the file is too large⟧')
  })],
  ['InsertImageDialog while an upload runs', () => mountImageDialog(async () => images, async wrapper => {
    const input = wrapper.get('input[type="file"]')
    Object.defineProperty(input.element, 'files', { configurable: true, value: [new File(['x'], 'new.png', { type: 'image/png' })] })
    await input.trigger('change')
    expect(wrapper.find('progress').exists()).toBe(true)
  }, () => new Promise(() => {}))],
  ['InsertImageDialog with no matches', () => mountImageDialog(async () => images, async wrapper => { await wrapper.get('input[type="search"]').setValue('dog') })],
  ['InsertImageDialog while loading', () => mountImageDialog(() => new Promise(() => {}))],
  ['InsertImageDialog when loading failed', () => mountImageDialog(async () => { throw new Error('offline') })],
  ['InsertImageDialog empty', () => mountImageDialog(async () => [])],
  ['InsertVideoDialog', () => mountVideoDialog()],
  ['InsertVideoDialog with a YouTube link', () => mountVideoDialog(async wrapper => {
    await wrapper.get('input[type="text"]').setValue(videoLink)
    expect(wrapper.find('.video-preview').exists()).toBe(true)
  })],
  ['InsertVideoDialog with another site', () => mountVideoDialog(async wrapper => {
    await wrapper.get('input[type="text"]').setValue('https://videos.example.org/v/8812')
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
  })],
  ['InsertVideoDialog with a chosen file', () => mountVideoDialog(async wrapper => {
    const file = new File(['x'], 'clip.mp4', { type: 'video/mp4' })
    Object.defineProperty(file, 'size', { value: 48_200_000 })
    await chooseVideo(wrapper, file)
    expect(wrapper.find('.file-row').exists()).toBe(true)
  })],
  ['InsertVideoDialog with a file that is not a video', () => mountVideoDialog(async wrapper => {
    await chooseVideo(wrapper, new File(['x'], 'notes.txt'))
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
  })],
  ['ImageControls', async () => (await mountImageControls()).element],
  ['ImageControls with a Width error', async () => {
    const wrapper = await mountImageControls()
    await wrapper.get('input[type="number"]').setValue('0')
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    return wrapper.element
  }],
]

it.each(components)('%s takes every visible string from the locale', async (_, mountIt) => {
  const strings = visibleStrings(await mountIt())
  expect(strings.length).toBeGreaterThan(0)
  expect(strings.filter(value => !/^⟦.*⟧$/.test(value) && !imageData.includes(value) && !videoData.includes(value))).toEqual([])
})

it('passes translated labels to the node views', () => {
  const labels = Object.fromEntries(Object.keys(testLabels).map(key => [key, `⟦${key}⟧`])) as unknown as WritingViewLabels
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels, media: testMedia }), content: '<div data-source-opaque></div>', injectCSS: false })
  try {
    const block = editor.view.dom.querySelector('.visual-opaque-block')!
    expect(block.querySelector('span')!.textContent).toBe('⟦source⟧')
    expect(block.querySelector('button')!.textContent).toBe('⟦editSource⟧')
  } finally { editor.destroy() }
})

it('passes translated media labels to the media node views', async () => {
  expect(testLabels.imageNotFound('old-cat.jpg')).toBe('⟦Image not found: old-cat.jpg⟧')
  expect(testLabels.videoNotFound('clip.mp4')).toBe('⟦Video not found: clip.mp4⟧')
  expect(testLabels.couldNotLoadImage('a.jpg')).toBe('⟦Could not load image: a.jpg⟧')
  expect(testLabels.couldNotLoadVideo('clip.mp4')).toBe('⟦Could not load video: clip.mp4⟧')
  expect(testLabels.youtube).toBe('⟦YouTube⟧')
  expect(testLabels.youtubeVideo('A walk')).toBe('⟦YouTube video: A walk⟧')

  const pseudo = Object.fromEntries(Object.entries(testLabels).map(([key, value]) =>
    [key, typeof value === 'function' ? (...args: unknown[]) => `⟦${key}:${args.join(',')}⟧` : `⟦${key}⟧`])) as unknown as WritingViewLabels
  const media: EditorMediaOperations = { list: async () => [], resolve: async name => { if (name === 'cat.jpg') throw new Error('offline'); return undefined }, upload: async () => { throw new MediaUploadError('server') } }
  const view = (name: string) => {
    const { body, projection } = projectionFixture(name)
    const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels: pseudo, media }), content: '', injectCSS: false })
    const bridge = attachVisualEditor(editor, createSourceSession(documentFixture(body)), () => projection)
    return { block: editor.view.dom.querySelector('.visual-media')!, destroy() { bridge.destroy(); editor.destroy() } }
  }
  const shown = ['media-image', 'media-caption-content', 'media-video', 'media-youtube'].map(view)
  try {
    await new Promise(resolve => setTimeout(resolve, 0))
    const [missing, failed, video, youtube] = shown.map(item => item.block)
    expect(missing!.querySelector('.visual-media-missing')!.textContent).toBe('⟦imageNotFound:a.jpg⟧')
    expect(failed!.querySelector('.visual-media-missing')!.textContent).toBe('⟦couldNotLoadImage:cat.jpg⟧')
    expect(video!.querySelector('.visual-media-missing')!.textContent).toBe('⟦videoNotFound:clip.mp4⟧')
    expect(youtube!.querySelector('.visual-youtube-name')!.textContent).toBe('⟦youtube⟧')
    expect(youtube!.querySelector('[role="img"]')!.getAttribute('aria-label')).toBe('⟦youtubeVideo:https://youtu.be/x⟧')
  } finally { shown.forEach(item => item.destroy()) }
})
