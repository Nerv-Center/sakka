import { testMedia } from '../../editor/visual/test-labels'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h, markRaw, ref, shallowRef } from 'vue'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import nodeConsole from 'node:console'
import WritingEditor from './WritingEditor.vue'
import writingEditor from './WritingEditor.vue?raw'
import editorHost from '../../editor/visual/editor-host.ts?raw'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { Editor } from '@tiptap/core'
import { projectionFixture } from '../../editor/visual/test-projections'
import { parseBody } from '../../editor/visual/syntax-test-parser'
import type { EditorMediaOperations, EditorPreview } from '../../editor/visual/editor-host'
import type { Projection } from '../../editor/visual/types'
import type { PreviewState } from '../../editor/visual/tiptap-presentation'
import InsertImageDialog from './InsertImageDialog.vue'
import InsertVideoDialog from './InsertVideoDialog.vue'
import ImageControls from './ImageControls.vue'
import VisualDocument from './VisualDocument.vue'
import type { SourceSession } from '../../editor/visual/document-types'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

const parsed = vi.hoisted(() => ({ projection: undefined as Projection | undefined, current: undefined as { value: Projection } | undefined }))
// The image controls read the library's alt text for their placeholder.
vi.mock('../../api/media-metadata', () => ({ getMediaMetadata: async () => ({ can_edit: true }) }))
vi.mock('../../composables/visual-post/projection', () => ({
  createDocumentProjection: () => {
    const projection = shallowRef<Projection>(parsed.projection ?? { revision: 0, byteLength: 0, mode: 'source', nodes: [], diagnostics: [] })
    parsed.current = projection
    return { projection, failed: ref(false), loading: ref(false), dispose() {} }
  },
}))

// The writing surfaces are replaced by stubs that expose the calls the editor makes on them.
const surface = (name: string) => defineComponent({ name, inheritAttrs: false, emits: ['save', 'editRejected', 'rejected', 'selection', 'pendingUploads', 'held', 'discarded'], setup(_, { expose }) {
  expose({ settled: async () => {}, current: async () => {}, flushed: async () => {}, composing: () => false, selection: () => undefined, restoreSelection: () => true, caretLine: () => '', focus() {} })
  return () => h('div', { class: `${name}-stub` })
} })
const stubs = { VisualDocument: surface('VisualDocument'), ManagedSourceEditor: surface('ManagedSourceEditor') }
const wrappers: VueWrapper[] = []
afterEach(() => { parsed.projection = undefined; parsed.current = undefined; wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })
function mountEditor(slots: Record<string, string> = {}, options: { body?: string; media?: EditorMediaOperations; visual?: boolean; preview?: EditorPreview } = {}) {
  const preview = options.preview ?? markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
  const wrapper = mount(WritingEditor, { props: { session: createSourceSession(documentFixture(options.body ?? 'a')), preview, media: options.media ?? testMedia }, slots,
    global: { stubs: options.visual ? { ManagedSourceEditor: stubs.ManagedSourceEditor } : stubs }, attachTo: document.body })
  wrappers.push(wrapper)
  return wrapper
}

it('re-emits save from the Typst view', async () => {
  const wrapper = mountEditor()
  wrapper.findComponent({ name: 'ManagedSourceEditor' }).vm.$emit('save')
  expect(wrapper.emitted('save')!.length).toBe(1)
})

it.each([
  ['refusal for a rejected edit', 'unsupported_edit', 'This change needs Typst source. Open Typst to edit it.'],
  ['limit message for an edit over the limit', 'limit', 'This edit exceeds the document limit.'],
])('shows the %s', async (_, code, message) => {
  const wrapper = mountEditor()
  wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('editRejected', { kind: 'rejected', code })
  await wrapper.vm.$nextTick()
  const status = wrapper.findAll('[role="status"]')
  expect(status).toHaveLength(1)
  expect(status[0]!.text()).toBe(message)
})

it('passes on how many files are still uploading', () => {
  const wrapper = mountEditor()
  wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('pendingUploads', 2)
  expect(wrapper.emitted('pendingUploads')).toEqual([[2]])
})

it('renders the head and notices slots', () => {
  const wrapper = mountEditor({ head: '<h1 class="head-slot">Title</h1>', notices: '<p class="notice-slot">Saved</p>' })
  const head = wrapper.find('.head-slot').element, notice = wrapper.find('.notice-slot').element
  const toolbar = wrapper.find('[aria-label="Article toolbar"]').element, body = wrapper.find('.VisualDocument-stub').element
  expect(head.closest('article')).toBe(body.closest('article'))
  expect(head.compareDocumentPosition(body) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  expect(toolbar.compareDocumentPosition(notice) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  expect(notice.compareDocumentPosition(head) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
})

it('imports no blog data layer', () => {
  for (const source of [writingEditor, editorHost])
    expect(source).not.toMatch(/category|slug|schedule|cover|licen[cs]e|sticky|PostDocumentState|api\/post-documents|api\/client/)
})

const cat = { name: 'cat.png', url: '/media/cat.png', size: 2048, kind: 'image' as const }
/** Opens the writing view on the named parser fixture with `cat.png` in the library. */
async function openImageDialog(name: string, visual = true) {
  const { body, projection } = projectionFixture(name)
  parsed.projection = projection
  const media: EditorMediaOperations = { ...testMedia, list: async () => [cat] }
  const wrapper = mountEditor({}, { body, media, visual })
  await flushPromises()
  await wrapper.get('button[title="Image"]').trigger('click')
  await flushPromises()
  return { wrapper, body, session: wrapper.props('session') }
}
async function insertCat(wrapper: VueWrapper) {
  const dialog = wrapper.findComponent(InsertImageDialog)
  await dialog.get('.image-card').trigger('click')
  await dialog.findAll('button').find(button => button.text() === 'Insert')!.trigger('click')
  await flushPromises()
}

it.each([
  ['media-edit-remove', ['x.jpg']],
  ['media-video', []],
])('opens the image dialog with the images of %s', async (name, used) => {
  const { wrapper } = await openImageDialog(name, false)
  const dialog = wrapper.findComponent(InsertImageDialog)
  expect(dialog.props()).toMatchObject({ usedNames: used, title: 'Insert image', confirmLabel: 'Insert' })
  dialog.vm.$emit('close'); await flushPromises()
  expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
})

it('inserts the chosen image at the caret', async () => {
  const { wrapper, session } = await openImageDialog('media-insert-paragraph-label')
  await insertCat(wrapper)
  expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
  expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\n#media("cat.png")\n\nText\n\n<l>\n\nBody')
  expect(wrapper.find('.editor-notice').exists()).toBe(false)
})

it('shows the editor notice when the image cannot go at the caret', async () => {
  const { wrapper, body, session } = await openImageDialog('media-insert-renamed-module')
  await insertCat(wrapper)
  expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
  expect(wrapper.get('.editor-notice').text()).toBe('This change needs Typst source. Open Typst to edit it.')
  expect(session.snapshot().document.body).toBe(body)
})

it('has no Image button in the Typst view', async () => {
  const wrapper = mountEditor()
  expect(wrapper.find('button[title="Image"]').exists()).toBe(true)
  await wrapper.findAll('button').find(button => button.text() === 'Show Typst')!.trigger('click')
  await flushPromises()
  expect(wrapper.find('button[title="Image"]').exists()).toBe(false)
})

describe('image controls', () => {
  /** Opens the writing view on the named parser fixture and selects its picture with a click. */
  async function selectPicture(name: string, media: EditorMediaOperations = testMedia) {
    const { body, projection } = projectionFixture(name)
    parsed.projection = projection
    const wrapper = mountEditor({}, { body, media, visual: true })
    await flushPromises()
    // happy-dom lays nothing out; the scroll area gets a window-sized rect so a moved picture stays in view.
    vi.spyOn(wrapper.get('.editor-scroll').element, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 1024, 768))
    await wrapper.get('figure.visual-media').trigger('mousedown', { button: 0 })
    await flushPromises()
    return { wrapper, body, session: wrapper.props('session') as SourceSession }
  }
  /** Installs the parser's projection of the session's current body, as the parse would. */
  async function parse(session: SourceSession, name: string) {
    const { body, projection } = projectionFixture(name)
    expect(session.snapshot().document.body).toBe(body)
    parsed.current!.value = { ...projection, revision: session.snapshot().revision }
    await flushPromises()
  }
  async function release(wrapper: VueWrapper, value: string) {
    const slider = wrapper.get('.image-controls input[type="range"]')
    ;(slider.element as HTMLInputElement).value = value
    await slider.trigger('input'); await slider.trigger('change'); await flushPromises()
  }

  it('keeps the panel on the picture after a width change and shows the new width', async () => {
    // Text after the picture: without the block rule the parse would put the caret there and close the panel.
    const { wrapper, session } = await selectPicture('media-edit-text-after')
    expect(wrapper.findComponent(ImageControls).props('state')).toMatchObject({ name: 'x.jpg' })
    await release(wrapper, '50')
    await parse(session, 'media-edit-text-after-width')
    const controls = wrapper.findComponent(ImageControls)
    expect(controls.exists()).toBe(true)
    expect(controls.props('state').widthPercent).toBe(50)
    expect((wrapper.get('.image-controls input[type="range"]').element as HTMLInputElement).value).toBe('50')
  })

  it('Replace changes only the file name', async () => {
    const dog = { name: 'blog/dog.png', url: '/media/blog/dog.png', size: 2048, kind: 'image' as const }
    const { wrapper, body, session } = await selectPicture('media-edit-controls', { ...testMedia, list: async () => [dog] })
    await wrapper.findAll('.image-controls-actions button').find(button => button.text() === 'Replace')!.trigger('click')
    await flushPromises()
    const dialog = wrapper.findComponent(InsertImageDialog)
    expect(dialog.props()).toMatchObject({ title: 'Replace image', confirmLabel: 'Replace', usedNames: ['cat.png'] })
    await dialog.get('.image-card').trigger('click')
    await dialog.findAll('button').find(button => button.text() === 'Replace')!.trigger('click')
    await flushPromises()
    expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
    expect(session.snapshot().document.body).toBe(body.replace('"cat.png"', '"blog/dog.png"'))
    expect(wrapper.findComponent(ImageControls).exists()).toBe(true)
  })

  it('Remove deletes the image block', async () => {
    const { wrapper, session } = await selectPicture('media-edit-remove')
    await wrapper.findAll('.image-controls-actions button').find(button => button.text() === 'Remove')!.trigger('click')
    await flushPromises()
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\na\n\nb')
    expect(wrapper.findComponent(ImageControls).exists()).toBe(false)
  })

  const picture = (body: string) => /#media\([^)]*\)/.exec(body)?.[0]
  const slider = (wrapper: VueWrapper) => (wrapper.get('.image-controls input[type="range"]').element as HTMLInputElement).value
  const captionField = (wrapper: VueWrapper) => wrapper.findAll('.image-controls label').find(label => label.text().startsWith('Caption'))!.get('input')
  it('ignores a width release while the previous one waits for its parse', async () => {
    const { wrapper, body, session } = await selectPicture('media-edit-text-after')
    await release(wrapper, '50'); await release(wrapper, '75')
    expect(wrapper.get('.image-controls').attributes('aria-busy')).toBe('true')
    await parse(session, 'media-edit-text-after-width')
    expect(picture(session.snapshot().document.body)).toBe('#media("x.jpg", width: 50%)')
    expect(slider(wrapper)).toBe('50')
    expect(wrapper.get('.image-controls').attributes('aria-busy')).toBeUndefined()
    expect(wrapper.find('.editor-notice').exists()).toBe(false)
    expect(session.undo()!.document.body).toBe(body)
  })

  it('shows the undone width after an undo made before the parse, and takes the same width again', async () => {
    const { wrapper, body, session } = await selectPicture('media-edit-text-after')
    await release(wrapper, '50')
    await wrapper.get('button[title="Undo"]').trigger('click'); await flushPromises()
    expect(session.snapshot().document.body).toBe(body)
    expect(slider(wrapper)).toBe('100')
    await release(wrapper, '50')
    expect(picture(session.snapshot().document.body)).toBe('#media("x.jpg", width: 50%)')
  })

  it('shows no caption after undoing a caption that reads back differently, and takes it again', async () => {
    const { wrapper, body, session } = await selectPicture('media-edit-bare')
    await captionField(wrapper).setValue('Wait...'); await flushPromises()
    await parse(session, 'media-edit-caption-shorthand')
    await wrapper.get('button[title="Undo"]').trigger('click'); await flushPromises()
    expect(session.snapshot().document.body).toBe(body)
    expect((captionField(wrapper).element as HTMLInputElement).value).toBe('')
    await captionField(wrapper).setValue('Wait...'); await flushPromises()
    expect(session.snapshot().document.body).toBe(projectionFixture('media-edit-caption-shorthand').body)
  })

  it('shows the next picture its own caption', async () => {
    const { wrapper } = await selectPicture('media-edit-two-pictures')
    await captionField(wrapper).setValue('Wait...'); await flushPromises()
    await wrapper.findAll('figure.visual-media')[1]!.trigger('mousedown', { button: 0 }); await flushPromises()
    expect(wrapper.getComponent(ImageControls).props('state').name).toBe('y.jpg')
    expect((captionField(wrapper).element as HTMLInputElement).value).toBe('Sunset')
  })

  it('applies a change to the picture shown after a Replace undone before its parse', async () => {
    const { wrapper, body, session } = await selectPicture('media-edit-text-after', { ...testMedia, list: async () => [{ name: 'y.jpg', url: '/media/y.jpg', size: 2048, kind: 'image' }] })
    await wrapper.findAll('.image-controls-actions button').find(button => button.text() === 'Replace')!.trigger('click')
    await flushPromises()
    const dialog = wrapper.findComponent(InsertImageDialog)
    await dialog.get('.image-card').trigger('click')
    await dialog.findAll('button').find(button => button.text() === 'Replace')!.trigger('click')
    await flushPromises()
    expect(picture(session.snapshot().document.body)).toBe('#media("y.jpg")')
    await wrapper.get('button[title="Undo"]').trigger('click'); await flushPromises()
    expect(session.snapshot().document.body).toBe(body)
    await parse(session, 'media-edit-text-after')
    await release(wrapper, '50')
    expect(picture(session.snapshot().document.body)).toBe('#media("x.jpg", width: 50%)')
  })

  // An edit from outside the writing view, as the Typst view makes: paragraph `b` between the pictures becomes `c`.
  // The writing view falls behind until the parse of the new body arrives. `selected` is the selection after it.
  const twoPictures = projectionFixture('media-edit-two-pictures').body
  const secondPicture = { anchor: twoPictures.indexOf('#media("y.jpg"'), head: twoPictures.length }
  function editOutside(session: SourceSession, selected = { anchor: 0, head: 0 }) {
    const snapshot = session.snapshot(), at = snapshot.document.body.indexOf('\n\nb\n\n') + 2
    const result = session.transact({ baseRevision: snapshot.revision, origin: 'source', edits: [{ range: { from: at, to: at + 1 }, expected: 'b', insert: 'c' }],
      selection: { ...selected, affinity: 'after' }, historyGroup: 'outside' })
    expect(result.kind).toBe('applied')
  }
  /** Installs the parse of the two-picture body after `editOutside`. */
  async function parseOutside(session: SourceSession) {
    const { body, projection } = projectionFixture('media-edit-two-pictures')
    expect(session.snapshot().document.body).toBe(body.replace('\n\nb\n\n', '\n\nc\n\n'))
    parsed.current!.value = { ...projection, revision: session.snapshot().revision,
      nodes: projection.nodes.map(node => node.kind === 'editable' && node.text === 'b' ? { ...node, text: 'c' } : node) }
    await flushPromises()
  }
  const captions = (session: SourceSession) => [...session.snapshot().document.body.matchAll(/#media\([^)]*\)/g)].map(match => match[0])

  it('does not apply a caption to the picture selected when the view catches up', async () => {
    const { wrapper, session } = await selectPicture('media-edit-two-pictures')
    editOutside(session, secondPicture)
    await captionField(wrapper).setValue('Mine'); await flushPromises()
    await parseOutside(session)
    expect(captions(session)).toEqual(['#media("x.jpg")', '#media("y.jpg", caption: [Sunset])'])
    expect(wrapper.find('.editor-notice').exists()).toBe(false)
  })

  it('does not apply a caption once the writer selected another picture during the wait', async () => {
    const { wrapper, session } = await selectPicture('media-edit-two-pictures')
    editOutside(session, secondPicture)
    await captionField(wrapper).setValue('Mine'); await flushPromises()
    await wrapper.findAll('figure.visual-media')[1]!.trigger('mousedown', { button: 0 }); await flushPromises()
    await parseOutside(session)
    expect(captions(session)).toEqual(['#media("x.jpg")', '#media("y.jpg", caption: [Sunset])'])
    expect((captionField(wrapper).element as HTMLInputElement).value).toBe('Sunset')
  })

  it('drops a waiting change when Undo comes first', async () => {
    const { wrapper, body, session } = await selectPicture('media-edit-two-pictures')
    editOutside(session)
    await release(wrapper, '50')
    await wrapper.get('button[title="Undo"]').trigger('click'); await flushPromises()
    await parse(session, 'media-edit-two-pictures')
    expect(session.snapshot().document.body).toBe(body)
  })

  it('starts the next picture with its own slider value', async () => {
    const { wrapper } = await selectPicture('media-edit-two-pictures')
    const range = wrapper.get('.image-controls input[type="range"]')
    ;(range.element as HTMLInputElement).value = '60'; await range.trigger('input')
    await wrapper.findAll('figure.visual-media')[1]!.trigger('mousedown', { button: 0 }); await flushPromises()
    expect(slider(wrapper)).toBe('100')
  })

  it('does not open Replace while a change waits for its parse', async () => {
    const { wrapper } = await selectPicture('media-edit-text-after')
    await release(wrapper, '50')
    await wrapper.findAll('.image-controls-actions button').find(button => button.text() === 'Replace')!.trigger('click'); await flushPromises()
    expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
  })

  it('drops a waiting change when the writer switches to Typst, and takes changes again after coming back', async () => {
    const { wrapper, session } = await selectPicture('media-edit-two-pictures')
    editOutside(session)
    const after = session.snapshot().document.body
    await captionField(wrapper).setValue('Mine'); await flushPromises()
    const toolbar = wrapper.findComponent({ name: 'ManagedWritingToolbar' })
    toolbar.vm.$emit('mode'); await flushPromises()
    await parseOutside(session)
    expect(session.snapshot().document.body).toBe(after)
    toolbar.vm.$emit('mode'); await flushPromises()
    await wrapper.get('figure.visual-media').trigger('mousedown', { button: 0 }); await flushPromises()
    await release(wrapper, '50')
    expect(picture(session.snapshot().document.body)).toBe('#media("x.jpg", width: 50%)')
  })

  it('ignores Remove while a change waits for its parse', async () => {
    const { wrapper, session } = await selectPicture('media-edit-text-after')
    await release(wrapper, '50')
    await wrapper.findAll('.image-controls-actions button').find(button => button.text() === 'Remove')!.trigger('click'); await flushPromises()
    await parse(session, 'media-edit-text-after-width')
    expect(picture(session.snapshot().document.body)).toBe('#media("x.jpg", width: 50%)')
    expect(wrapper.findComponent(ImageControls).exists()).toBe(true)
  })

  it('drops a waiting change when the editor closes', async () => {
    const errors = vi.spyOn(console, 'error'), warnings = vi.spyOn(console, 'warn')
    const rejections: unknown[] = [], onRejection = (reason: unknown) => { rejections.push(reason) }
    process.on('unhandledRejection', onRejection)
    try {
      const { wrapper, session } = await selectPicture('media-edit-two-pictures')
      editOutside(session)
      const after = session.snapshot().document.body
      await captionField(wrapper).setValue('Mine'); await flushPromises()
      wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
      await parseOutside(session)
      await new Promise(resolve => setTimeout(resolve, 20))
      expect(session.snapshot().document.body).toBe(after)
      expect([errors.mock.calls, warnings.mock.calls, rejections]).toEqual([[], [], []])
    } finally { process.off('unhandledRejection', onRejection); errors.mockRestore(); warnings.mockRestore() }
  })

  it('shows the source caption again after a refused caption', async () => {
    const { wrapper, body, session } = await selectPicture('media-edit-text-after')
    const caption = wrapper.findAll('.image-controls label').find(label => label.text().startsWith('Caption'))!.get('input')
    await caption.setValue('a b'); await flushPromises()
    expect(session.snapshot().document.body).toBe(body)
    expect((caption.element as HTMLInputElement).value).toBe('')
  })

  it('Close hides the panel until the selection comes back to the picture', async () => {
    const { wrapper } = await selectPicture('media-edit-remove')
    await wrapper.get('.image-controls button[aria-label="Close"]').trigger('click')
    await flushPromises()
    expect(wrapper.findComponent(ImageControls).exists()).toBe(false)
    const editor = wrapper.get('[role="textbox"]').element
    expect(document.activeElement).toBe(editor)
    await wrapper.get('figure.visual-media').trigger('mousedown', { button: 0 }); await flushPromises()
    expect(wrapper.findComponent(ImageControls).exists()).toBe(false)
    // The selection leaves the picture for the caret after `a`, and comes back.
    expect(wrapper.findComponent(VisualDocument).vm.restoreSelection({ anchor: 29, head: 29, affinity: 'after' })).toBe(true)
    await flushPromises()
    await wrapper.get('figure.visual-media').trigger('mousedown', { button: 0 }); await flushPromises()
    expect(wrapper.findComponent(ImageControls).exists()).toBe(true)
  })

  it('moves the panel with the picture on scroll until it closes', async () => {
    const { wrapper } = await selectPicture('media-edit-remove')
    const figure = wrapper.get('figure.visual-media').element
    const moved = new DOMRect(40, 300, 500, 200)
    vi.spyOn(figure, 'getBoundingClientRect').mockReturnValue(moved)
    const removed = vi.spyOn(window, 'removeEventListener')
    document.dispatchEvent(new Event('scroll'))
    await new Promise(resolve => requestAnimationFrame(resolve)); await flushPromises()
    expect(wrapper.getComponent(ImageControls).props('anchor')).toBe(moved)
    await wrapper.get('.image-controls button[aria-label="Close"]').trigger('click'); await flushPromises()
    expect(removed).toHaveBeenCalledWith('scroll', expect.any(Function), true)
    expect(removed).toHaveBeenCalledWith('resize', expect.any(Function))
  })

  const frame = async () => { await new Promise(resolve => requestAnimationFrame(resolve)); await flushPromises() }
  it('moves the panel when the editor notice appears above the picture', async () => {
    const { wrapper } = await selectPicture('media-edit-remove')
    const moved = new DOMRect(40, 340, 500, 200)
    vi.spyOn(wrapper.get('figure.visual-media').element, 'getBoundingClientRect').mockReturnValue(moved)
    wrapper.findComponent(VisualDocument).vm.$emit('editRejected', { kind: 'rejected', code: 'limit' })
    await flushPromises()
    expect(wrapper.find('.editor-notice').exists()).toBe(true)
    expect(wrapper.getComponent(ImageControls).props('anchor')).toBe(moved)
  })

  it('measures the picture again when the writing view comes back from Typst', async () => {
    const { wrapper } = await selectPicture('media-edit-remove')
    const toolbar = wrapper.findComponent({ name: 'ManagedWritingToolbar' })
    toolbar.vm.$emit('mode'); await flushPromises()
    expect(wrapper.findComponent(ImageControls).exists()).toBe(false)
    const moved = new DOMRect(40, 120, 500, 200)
    vi.spyOn(wrapper.get('figure.visual-media').element, 'getBoundingClientRect').mockReturnValue(moved)
    toolbar.vm.$emit('mode'); await flushPromises()
    expect(wrapper.getComponent(ImageControls).props('anchor')).toBe(moved)
  })

  it('follows a picture or a scroll area that changes size, and stops when the panel closes', async () => {
    const observers: { callback: () => void; targets: Element[]; disconnected: boolean }[] = []
    vi.stubGlobal('ResizeObserver', class {
      entry: { callback: () => void; targets: Element[]; disconnected: boolean }
      constructor(callback: () => void) { this.entry = { callback, targets: [], disconnected: false }; observers.push(this.entry) }
      observe(target: Element) { this.entry.targets.push(target) }
      unobserve() {}
      disconnect() { this.entry.disconnected = true }
    })
    try {
      const { wrapper } = await selectPicture('media-edit-remove')
      const figure = wrapper.get('figure.visual-media').element, scroll = wrapper.get('.editor-scroll').element
      const tracker = observers.find(entry => entry.targets.includes(figure))!
      expect(tracker.targets).toContain(scroll)
      const moved = new DOMRect(40, 300, 500, 260)
      vi.spyOn(figure, 'getBoundingClientRect').mockReturnValue(moved)
      tracker.callback(); await frame()
      expect(wrapper.getComponent(ImageControls).props('anchor')).toBe(moved)
      await wrapper.get('.image-controls button[aria-label="Close"]').trigger('click'); await flushPromises()
      expect(tracker.disconnected).toBe(true)
    } finally { vi.unstubAllGlobals() }
  })

  it('hides the panel while the picture is scrolled out of the editor, and shows it when it comes back', async () => {
    const { wrapper } = await selectPicture('media-edit-remove')
    const figure = wrapper.get('figure.visual-media').element
    vi.spyOn(wrapper.get('.editor-scroll').element, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 100, 800, 500))
    const place = vi.spyOn(figure, 'getBoundingClientRect').mockReturnValue(new DOMRect(40, -300, 500, 200))
    document.dispatchEvent(new Event('scroll')); await frame()
    expect(wrapper.findComponent(ImageControls).exists()).toBe(false)
    const back = new DOMRect(40, 0, 500, 200)
    place.mockReturnValue(back)
    document.dispatchEvent(new Event('scroll')); await frame()
    expect(wrapper.getComponent(ImageControls).props('anchor')).toBe(back)
  })

  it('undoes and redoes a change from the panel with the keyboard', async () => {
    const { wrapper, body, session } = await selectPicture('media-edit-text-after')
    await release(wrapper, '50')
    await parse(session, 'media-edit-text-after-width')
    const align = wrapper.get('.image-controls button[aria-label="Right"]')
    await align.trigger('keydown', { key: 'z', ctrlKey: true }); await flushPromises()
    expect(session.snapshot().document.body).toBe(body)
    await wrapper.get('.image-controls button[aria-label="Right"]').trigger('keydown', { key: 'y', ctrlKey: true }); await flushPromises()
    expect(picture(session.snapshot().document.body)).toBe('#media("x.jpg", width: 50%)')
  })

  it('has no controls for a video', async () => {
    const { wrapper } = await selectPicture('media-video')
    expect(wrapper.find('figure.visual-media.ProseMirror-selectednode').exists()).toBe(true)
    expect(wrapper.findComponent(ImageControls).exists()).toBe(false)
  })

  it('has no controls for a YouTube block', async () => {
    const { wrapper } = await selectPicture('media-youtube-after-text')
    expect(wrapper.find('figure.visual-media.ProseMirror-selectednode').exists()).toBe(true)
    expect(wrapper.findComponent(ImageControls).exists()).toBe(false)
  })
})

it('keeps the Typst caret when an upload lands while the Typst view is open', async () => {
  const caret = (at: number) => ({ anchor: at, head: at, affinity: 'after' as const })
  const range = (from: number, to: number) => ({ from, to })
  parsed.projection = { revision: 0, mode: 'visual', byteLength: 25, diagnostics: [], nodes: [
    { kind: 'editable', range: range(0, 5), text: 'First' }, { kind: 'opaque', range: range(5, 7), reason: 'unsupported_syntax' },
    { kind: 'opaque', range: range(7, 17), reason: 'unsupported_syntax' }, { kind: 'opaque', range: range(17, 19), reason: 'unsupported_syntax' },
    { kind: 'editable', range: range(19, 25), text: 'Second' }] }
  // The Typst view's caret is inside `#let`.
  const typst = defineComponent({ name: 'ManagedSourceEditor', inheritAttrs: false, emits: ['save', 'rejected', 'selection'], setup(_, { expose }) {
    expose({ settled: async () => {}, current: async () => {}, flushed: async () => {}, composing: () => false, selection: () => caret(12), restoreSelection: () => true, caretLine: () => '', focus() {} })
    return () => h('div')
  } })
  let finish: (item: { name: string; url: string; size: number; kind: 'image' }) => void = () => {}
  const media: EditorMediaOperations = { ...testMedia, upload: () => new Promise(resolve => { finish = resolve }) }
  const preview = markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
  const session = createSourceSession(documentFixture('First\n\n#let x = 1\n\nSecond'))
  const wrapper = mount(WritingEditor, { props: { session, preview, media }, global: { stubs: { ManagedSourceEditor: typst } }, attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  // A picture pasted at the end of Second uploads while the writer opens the Typst view.
  expect(wrapper.findComponent(VisualDocument).vm.restoreSelection(caret(25))).toBe(true)
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: () => '', files: [new File(['x'], 'cat.png', { type: 'image/png' })], types: ['Files'] } })
  wrapper.get('[role="textbox"]').element.dispatchEvent(event)
  await flushPromises()
  wrapper.findComponent({ name: 'ManagedWritingToolbar' }).vm.$emit('mode')
  await flushPromises()
  const after: unknown[] = []
  session.subscribe(change => after.push(change.selectionAfter))
  finish({ name: 'cat.png', url: '/media/cat.png', size: 1, kind: 'image' })
  await flushPromises()
  expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\nFirst\n\n#let x = 1\n\nSecond\n\n#media("cat.png")\n\n')
  expect(after).toEqual([caret(40)])
})

describe('insert video', () => {
  const menuItems = (wrapper: VueWrapper) => wrapper.findAll('.insert-menu button').map(item => item.text())
  async function openInsertMenu(wrapper: VueWrapper) { await wrapper.get('button[aria-expanded]').trigger('click') }
  async function openVideoDialog(name: string, media: EditorMediaOperations = testMedia) {
    const { body, projection } = projectionFixture(name)
    parsed.projection = projection
    const wrapper = mountEditor({}, { body, media, visual: true })
    await flushPromises()
    await openInsertMenu(wrapper)
    await wrapper.findAll('.insert-menu button').find(item => item.text() === 'Video')!.trigger('click')
    await flushPromises()
    return { wrapper, session: wrapper.props('session') as SourceSession }
  }
  async function enter(wrapper: VueWrapper, link: string) {
    await wrapper.getComponent(InsertVideoDialog).get('input[type="text"]').setValue(link)
    await wrapper.getComponent(InsertVideoDialog).findAll('button').find(button => button.text() === 'Insert')!.trigger('click')
    await flushPromises(); await flushPromises()
  }

  it('lists Video between Divider and Typst block', async () => {
    const wrapper = mountEditor()
    await openInsertMenu(wrapper)
    expect(menuItems(wrapper)).toEqual(['Table', 'Quote', 'Divider', 'Video', 'Typst block', 'Line break'])
    expect(wrapper.findAll('.insert-menu button')[3]!.find('.i-carbon-video').exists()).toBe(true)
  })

  it('has no Video item in the Typst view', async () => {
    const wrapper = mountEditor()
    await wrapper.findAll('button').find(button => button.text() === 'Show Typst')!.trigger('click')
    await flushPromises()
    await openInsertMenu(wrapper)
    expect(menuItems(wrapper)).toEqual(['Table', 'Quote', 'Divider', 'Typst block', 'Line break'])
  })

  it('opens the dialog from the Video item and closes it on Cancel', async () => {
    const { wrapper } = await openVideoDialog('media-insert-paragraph-label')
    expect(wrapper.findComponent(InsertVideoDialog).exists()).toBe(true)
    wrapper.findComponent(InsertVideoDialog).vm.$emit('close'); await flushPromises()
    expect(wrapper.findComponent(InsertVideoDialog).exists()).toBe(false)
  })

  it('inserts a YouTube link at the caret and closes the dialog', async () => {
    const { wrapper, session } = await openVideoDialog('media-insert-paragraph-label')
    await enter(wrapper, 'https://www.youtube.com/watch?v=q8Hn3eWx2Lk')
    expect(wrapper.findComponent(InsertVideoDialog).exists()).toBe(false)
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": youtube\n\n#youtube("https://www.youtube.com/watch?v=q8Hn3eWx2Lk")\n\nText\n\n<l>\n\nBody')
    expect(wrapper.find('.editor-notice').exists()).toBe(false)
  })

  it('shows the editor notice when the video cannot go at the caret', async () => {
    const { wrapper, session } = await openVideoDialog('media-insert-renamed-module')
    const body = session.snapshot().document.body
    await enter(wrapper, 'https://youtu.be/q8Hn3eWx2Lk')
    expect(wrapper.findComponent(InsertVideoDialog).exists()).toBe(false)
    expect(wrapper.get('.editor-notice').text()).toBe('This change needs Typst source. Open Typst to edit it.')
    expect(session.snapshot().document.body).toBe(body)
  })

  it('adds a chosen video file to the uploads after the block holding the caret, under its own name', async () => {
    let finish: (item: { name: string; url: string; size: number; kind: 'video' }) => void = () => {}
    const sent: string[] = []
    const media: EditorMediaOperations = { ...testMedia, upload: request => { sent.push(request.name ?? ''); return new Promise(resolve => { finish = resolve }) } }
    const { wrapper, session } = await openVideoDialog('two-paragraphs', media)
    const dialog = wrapper.getComponent(InsertVideoDialog), input = dialog.get('input[type="file"]')
    Object.defineProperty(input.element, 'files', { configurable: true, value: [new File(['x'], 'clip.mp4', { type: 'video/mp4' })] })
    await input.trigger('change')
    await dialog.findAll('button').find(button => button.text() === 'Insert')!.trigger('click')
    await flushPromises()
    expect(wrapper.findComponent(InsertVideoDialog).exists()).toBe(false)
    expect(sent).toEqual(['clip.mp4'])
    expect([...wrapper.get('[role="textbox"]').element.children].map(child => child.tagName === 'P' ? child.textContent : 'placeholder')).toEqual(['First', 'placeholder', 'Second'])
    finish({ name: 'clip.mp4', url: '/media/clip.mp4', size: 1, kind: 'video' })
    await flushPromises(); await flushPromises()
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\nFirst\n\n#media("clip.mp4")\n\nSecond')
  })
})

describe('focus after Insert video', () => {
  async function open(name: string) {
    const { body, projection } = projectionFixture(name)
    parsed.projection = projection
    const wrapper = mountEditor({}, { body, media: { ...testMedia, upload: () => new Promise(() => {}) }, visual: true })
    await flushPromises()
    await wrapper.get('button[aria-expanded]').trigger('click')
    await wrapper.findAll('.insert-menu button').find(item => item.text() === 'Video')!.trigger('click')
    await flushPromises()
    return wrapper
  }
  it('focuses the editor after a link is inserted and after a file is added, and not after a refusal', async () => {
    const calls: string[] = []
    let accepted = true
    const visual = defineComponent({ name: 'VisualDocument', inheritAttrs: false, emits: ['save', 'editRejected', 'rejected', 'selection'], setup(_, { expose }) {
      expose({ settled: async () => {}, current: async () => {}, flushed: async () => {}, composing: () => false, selection: () => undefined, restoreSelection: () => true, caretLine: () => '', focus: () => { calls.push('focus') },
        insertMedia: () => { calls.push('insert'); return accepted }, uploadAfterCaret: () => { calls.push('upload'); return accepted } })
      return () => h('div')
    } })
    const preview = markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
    const wrapper = mount(WritingEditor, { props: { session: createSourceSession(documentFixture('a')), preview, media: testMedia }, global: { stubs: { VisualDocument: visual, ManagedSourceEditor: stubs.ManagedSourceEditor } }, attachTo: document.body })
    wrappers.push(wrapper)
    const emitInsert = async (value: object) => { wrapper.getComponent(InsertVideoDialog).vm.$emit('insert', value); await flushPromises() }
    const openDialog = async () => {
      await wrapper.get('button[aria-expanded]').trigger('click')
      await wrapper.findAll('.insert-menu button').find(item => item.text() === 'Video')!.trigger('click')
      await flushPromises()
    }
    await openDialog(); await emitInsert({ kind: 'youtube', videoId: 'q8Hn3eWx2Lk' })
    await openDialog(); await emitInsert({ kind: 'file', file: new File(['x'], 'clip.mp4') })
    expect(calls).toEqual(['insert', 'focus', 'upload', 'focus'])
    accepted = false
    await openDialog(); await emitInsert({ kind: 'file', file: new File(['x'], 'clip.mp4') })
    expect(calls).toEqual(['insert', 'focus', 'upload', 'focus', 'upload'])
  })
  it('leaves the caret in the editor after a file', async () => {
    const wrapper = await open('two-paragraphs')
    const dialog = wrapper.getComponent(InsertVideoDialog), input = dialog.get('input[type="file"]')
    Object.defineProperty(input.element, 'files', { configurable: true, value: [new File(['x'], 'clip.mp4', { type: 'video/mp4' })] })
    await input.trigger('change'); await flushPromises()
    await dialog.findAll('button').find(button => button.text() === 'Insert')!.trigger('click')
    await flushPromises(); await flushPromises()
    expect(wrapper.get('[role="textbox"]').element).toBe(document.activeElement)
  })
})

describe('preview dialog', () => {
  async function openPreview(status: 'loading' | 'stale' | 'current', html: string, frame?: string) {
    const state = ref<PreviewState>({ status, revision: 0, dependencyKey: 'k' })
    const preview: EditorPreview = markRaw({ state, html: ref(html), ...(frame === undefined ? {} : { frame: ref(frame) }), compile() {}, setEnabled() {} })
    const wrapper = mountEditor({}, { preview })
    await wrapper.findAll('button').find(button => button.text() === 'Preview')!.trigger('click'); await flushPromises()
    return document.querySelectorAll('iframe')
  }
  it('shows the themed page when the host gives a frame address', async () => {
    // The test DOM loads no frame pages and logs that it refused this one to the process console, not the test's.
    const logged = vi.spyOn(nodeConsole, 'error').mockImplementation(() => {})
    const frames = await openPreview('current', 'A', '/api/preview/html/t1')
    expect(logged).toHaveBeenCalledTimes(1)
    expect(String(logged.mock.calls[0]![0])).toContain('Failed to load iframe page "http://localhost:3000/api/preview/html/t1"')
    logged.mockRestore()
    expect(frames).toHaveLength(1)
    expect(frames[0]!.getAttribute('src')).toBe('/api/preview/html/t1')
    expect(frames[0]!.getAttribute('sandbox')).toBe('allow-scripts')
    expect(frames[0]!.getAttribute('referrerpolicy')).toBe('no-referrer')
    expect(frames[0]!.hasAttribute('srcdoc')).toBe(false)
  })
  it.each([['loading', 'Compiling preview'], ['stale', 'Preview is out of date']] as const)('shows only the status and an empty box while a page-rendering host waits for its page (%s)', async (status, text) => {
    const frames = await openPreview(status, 'A', '')
    expect(frames).toHaveLength(0)
    const box = document.querySelector('.article-preview')!
    expect(box.tagName).toBe('DIV'); expect(box.textContent).toBe('')
    expect(document.querySelector('.preview-status')!.textContent).toContain(text)
  })
  it('shows the compiled body when the host rendered no page', async () => {
    const frames = await openPreview('current', 'A', '')
    expect(frames).toHaveLength(1)
    expect(frames[0]!.getAttribute('srcdoc')).toBe('A')
    expect(frames[0]!.getAttribute('sandbox')).toBe('')
    expect(frames[0]!.hasAttribute('src')).toBe(false)
  })
})

describe('link dialog in the writing view', () => {
  /** Opens the writing view on the named parser fixture, selects raw bytes `from`..`to` and opens Insert link. */
  async function openLink(name: string, from: number, to = from) {
    const { body, projection } = projectionFixture(name)
    parsed.projection = projection
    const wrapper = mountEditor({}, { body, visual: true })
    await flushPromises()
    expect(wrapper.findComponent(VisualDocument).vm.restoreSelection({ anchor: from, head: to, affinity: 'after' })).toBe(true)
    await wrapper.get('button[aria-label="Insert link"]').trigger('click')
    await flushPromises()
    const fields = wrapper.findAll('form input')
    return { wrapper, body, session: wrapper.props('session') as SourceSession, text: fields[0]!, url: fields[1]! }
  }
  async function confirm(wrapper: VueWrapper) { await wrapper.get('form').trigger('submit'); await flushPromises() }
  /** Installs the parser's projection of the session's current body, as the parse would. */
  async function parse(session: SourceSession, name: string) {
    const { body, projection } = projectionFixture(name)
    expect(session.snapshot().document.body).toBe(body)
    parsed.current!.value = { ...projection, revision: session.snapshot().revision }
    await flushPromises()
  }
  const refusal = 'This change needs Typst source. Open Typst to edit it.'

  it('shows the selected text as written and links it without adding an escape', async () => {
    const { wrapper, session, text, url } = await openLink('escaped-at-address', 5, 14)
    expect((text.element as HTMLInputElement).value).toBe('me@x.com')
    await url.setValue('mailto:me@x.com')
    await confirm(wrapper)
    expect(session.snapshot().document.body).toBe('Mail #link("mailto:me@x.com")[me\\@x.com] today')
    expect(wrapper.find('form').exists()).toBe(false)
  })

  it('links the text typed in the field in place of the selection', async () => {
    const { wrapper, session, text, url } = await openLink('escaped-at-address', 5, 14)
    await text.setValue('C# guide')
    await url.setValue('https://example.test/guide')
    await confirm(wrapper)
    // The dialog closes at once; the new text is linked once its parse has arrived.
    expect(wrapper.find('form').exists()).toBe(false)
    await parse(session, 'escaped-hash-replacing-address')
    expect(session.snapshot().document.body).toBe('Mail #link("https://example.test/guide")[C\\# guide] today')
  })

  it('inserts a link with its text at the caret', async () => {
    const { wrapper, session, text, url } = await openLink('two-paragraphs', 5)
    expect((text.element as HTMLInputElement).value).toBe('')
    await text.setValue(' the notes')
    await url.setValue('https://example.test')
    await confirm(wrapper)
    await parse(session, 'text-typed-after-first')
    expect(session.snapshot().document.body).toBe('First#link("https://example.test")[ the notes]\n\nSecond')
  })

  it.each([
    ['a bold edge', 'bold-in-paragraph', (body: string) => [body.indexOf('d*'), body.indexOf(' ef') + 2]],
    ['a paragraph break', 'two-paragraphs', () => [3, 9]],
    ['a picture', 'media-edit-text-after', (body: string) => [body.indexOf('\na\n') + 1, body.lastIndexOf('b') + 1]],
  ])('refuses a selection across %s and leaves the text as it was', async (_, name, span) => {
    const { body } = projectionFixture(name)
    const [from, to] = span(body) as [number, number]
    const { wrapper, session, url } = await openLink(name, from, to)
    await url.setValue('https://example.test')
    await confirm(wrapper)
    expect(session.snapshot().document.body).toBe(body)
    expect(wrapper.findAll('[role="status"]').map(status => status.text())).toContain(refusal)
  })
})

it('offers Bold and Italic for selected text, and always in the Typst view', async () => {
  parsed.projection = projectionFixture('two-paragraphs').projection
  const wrapper = mountEditor({}, { body: projectionFixture('two-paragraphs').body, visual: true })
  await flushPromises()
  const toolbar = wrapper.findComponent({ name: 'ManagedWritingToolbar' })
  const view = (wrapper.findComponent(VisualDocument).find('.tiptap').element as HTMLElement & { editor: Editor }).editor
  expect(toolbar.props('textSelected')).toBe(false)
  view.commands.setTextSelection({ from: 1, to: 3 }); await flushPromises()
  expect(toolbar.props('textSelected')).toBe(true)
  view.commands.setTextSelection(2); await flushPromises()
  expect(toolbar.props('textSelected')).toBe(false)
  toolbar.vm.$emit('mode'); await flushPromises()
  expect(toolbar.props('textSelected')).toBe(true)
  toolbar.vm.$emit('mode'); await flushPromises()
  expect(toolbar.props('textSelected')).toBe(false)
})

it('reads the Typst caret line for the paragraph style only while the Typst view is shown', async () => {
  let line = '== Harbour', reads = 0
  const caret = (at: number) => ({ anchor: at, head: at, affinity: 'after' as const })
  const source = defineComponent({ name: 'ManagedSourceEditor', inheritAttrs: false, emits: ['save', 'rejected', 'selection'], setup(_, { expose }) {
    expose({ settled: async () => {}, current: async () => {}, flushed: async () => {}, composing: () => false, selection: () => undefined, restoreSelection: () => true, focus() {}, caretLine: () => { reads++; return line } })
    return () => h('div')
  } })
  const wrapper = mount(WritingEditor, { props: { session: createSourceSession(documentFixture('a')), preview: markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} }), media: testMedia },
    global: { stubs: { VisualDocument: stubs.VisualDocument, ManagedSourceEditor: source } }, attachTo: document.body })
  wrappers.push(wrapper)
  const toolbar = wrapper.findComponent({ name: 'ManagedWritingToolbar' })
  wrapper.findComponent({ name: 'ManagedSourceEditor' }).vm.$emit('selection', caret(0))
  expect(reads).toBe(0)
  toolbar.vm.$emit('mode'); await flushPromises()
  expect(toolbar.props('blockStyle')).toBe('h2')
  line = 'Plain text'
  wrapper.findComponent({ name: 'ManagedSourceEditor' }).vm.$emit('selection', caret(0)); await flushPromises()
  expect(toolbar.props('blockStyle')).toBe('paragraph')
})

describe('toolbar commands next to the hidden sakka.typ import', () => {
  const IMPORT = '#import "sakka.typ": media'
  const importOnly = (): Projection => ({ revision: 0, mode: 'visual', byteLength: IMPORT.length, diagnostics: [],
    nodes: [{ kind: 'opaque', range: { from: 0, to: IMPORT.length }, reason: 'unsupported_syntax' }],
    sakkaImport: { range: { from: 0, to: IMPORT.length }, itemsEnd: IMPORT.length, names: ['media'], wildcard: false } })
  it.each([
    ['ul', `${IMPORT}\n\n- `],
    ['hr', `${IMPORT}\n\n#line(length: 100%)\n\n`],
    ['quote', `${IMPORT}\n\n#quote[]`],
  ])('%s in a body holding only the import writes on a line of its own', async (id, expected) => {
    parsed.projection = importOnly()
    const wrapper = mountEditor({}, { body: IMPORT, visual: true })
    await flushPromises()
    const toolbar = wrapper.findComponent({ name: 'ManagedWritingToolbar' })
    toolbar.vm.$emit('remember'); toolbar.vm.$emit('command', id); await flushPromises()
    expect((wrapper.props('session') as SourceSession).snapshot().document.body).toBe(expected)
  })
})

describe('a toolbar command sent while the writing view waits for a parse', () => {
  it('runs before the text typed after it', async () => {
    const body = 'First\n\nSecond'
    parsed.projection = parseBody(body)
    const wrapper = mountEditor({}, { body, visual: true })
    await flushPromises()
    const session = wrapper.props('session') as SourceSession
    expect(wrapper.findComponent(VisualDocument).vm.restoreSelection({ anchor: 7, head: 7, affinity: 'after' })).toBe(true)
    // A change from the Typst view, which the writing view waits for the parse of.
    expect(session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: { from: 13, to: 13 }, expected: '', insert: '!' }],
      selection: { anchor: 7, head: 7, affinity: 'after' }, historyGroup: 'outside' }).kind).toBe('applied')
    const toolbar = wrapper.findComponent({ name: 'ManagedWritingToolbar' })
    toolbar.vm.$emit('remember'); toolbar.vm.$emit('command', 'hr'); await flushPromises()
    wrapper.get('[contenteditable]').element.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data: 'x', bubbles: true, cancelable: true }))
    for (let round = 0; round < 8; round++) {
      const snapshot = session.snapshot()
      parsed.current!.value = parseBody(snapshot.document.body, snapshot.revision)
      await flushPromises()
    }
    expect(session.snapshot().document.body).toBe('First\n\n#line(length: 100%)\n\nxSecond!')
  })
})

it('passes on whether input sent while the writing view waits for a parse is held', () => {
  const wrapper = mountEditor()
  wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('held', true)
  expect(wrapper.emitted('held')).toEqual([[true]])
})

describe('input dropped while the writing view waited for a parse', () => {
  const drop = async (wrapper: VueWrapper, text: string, other: number) => {
    wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('discarded', { text, other }); await flushPromises()
  }
  const button = (wrapper: VueWrapper, name: string) => wrapper.findAll('button').find(found => found.text() === name)
  it('says so in one line and shows the text in a dialog', async () => {
    const wrapper = mountEditor()
    await drop(wrapper, 'one two', 2)
    const alert = wrapper.get('[role="alert"]')
    expect(alert.text()).toBe('Last edits not applied.Show textDismiss')
    await button(wrapper, 'Show text')!.trigger('click')
    const dialog = wrapper.get('dialog')
    expect(dialog.get('h2').text()).toBe('Edits not applied')
    const text = dialog.get('textarea').element
    expect(text.value).toBe('one two')
    expect(text.readOnly).toBe(true)
    expect(dialog.text()).toContain('Also not applied: 2 other edits, such as Enter or a toolbar command.')
  })
  it('copies the text and says it was copied', async () => {
    const writeText = vi.fn(async () => {})
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
    try {
      const wrapper = mountEditor()
      await drop(wrapper, 'one two', 0)
      await button(wrapper, 'Show text')!.trigger('click')
      expect(wrapper.get('dialog').text()).not.toContain('Also not applied')
      await button(wrapper, 'Copy text')!.trigger('click'); await flushPromises()
      expect(writeText).toHaveBeenCalledWith('one two')
      expect(button(wrapper, 'Copied')).toBeDefined()
    } finally { vi.unstubAllGlobals() }
  })
  it('says the copy failed when the browser refuses it', async () => {
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText: async () => { throw new Error('denied') } } })
    try {
      const wrapper = mountEditor()
      await drop(wrapper, 'one two', 0)
      await button(wrapper, 'Show text')!.trigger('click')
      await button(wrapper, 'Copy text')!.trigger('click'); await flushPromises()
      expect(wrapper.get('dialog [role="alert"]').text()).toBe('Copy failed. Select the text to copy it.')
      expect(button(wrapper, 'Copied')).toBeUndefined()
    } finally { vi.unstubAllGlobals() }
  })
  it('offers no text to show when only keys or commands were dropped', async () => {
    const wrapper = mountEditor()
    await drop(wrapper, '', 3)
    expect(wrapper.get('[role="alert"]').text()).toBe('Last edits not applied.Dismiss')
  })
  it('removes the notice and its text on Dismiss', async () => {
    const wrapper = mountEditor()
    await drop(wrapper, 'one two', 0)
    await button(wrapper, 'Dismiss')!.trigger('click')
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  })
  it('gives way to a later notice', async () => {
    const wrapper = mountEditor()
    await drop(wrapper, 'one two', 0)
    wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('editRejected', { kind: 'rejected', code: 'unsupported_edit' }); await flushPromises()
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(wrapper.get('[role="status"]').text()).toBe('This change needs Typst source. Open Typst to edit it.')
  })
  it('shows the text the writing view dropped when its parse cannot be edited there', async () => {
    const body = 'First\n\nSecond'
    parsed.projection = parseBody(body)
    const wrapper = mountEditor({}, { body, visual: true })
    await flushPromises()
    const session = wrapper.props('session') as SourceSession
    expect(wrapper.findComponent(VisualDocument).vm.restoreSelection({ anchor: 7, head: 7, affinity: 'after' })).toBe(true)
    const toolbar = wrapper.findComponent({ name: 'ManagedWritingToolbar' })
    toolbar.vm.$emit('remember'); toolbar.vm.$emit('command', 'ul'); await flushPromises()
    for (const data of 'one') wrapper.get('[contenteditable]').element.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data, bubbles: true, cancelable: true }))
    expect(wrapper.emitted('held')).toEqual([[true]])
    const revision = session.snapshot().revision
    parsed.current!.value = { revision, mode: 'source', byteLength: 16, nodes: [], diagnostics: [] }; await flushPromises()
    expect(wrapper.emitted('held')).toEqual([[true], [false]])
    expect(wrapper.get('[role="alert"]').text()).toBe('Last edits not applied.Show textDismiss')
    await wrapper.findAll('button').find(found => found.text() === 'Show text')!.trigger('click')
    expect(wrapper.get('dialog').get('textarea').element.value).toBe('one')
    expect(session.snapshot().document.body).toBe('First\n\n- Second')
  })
})
