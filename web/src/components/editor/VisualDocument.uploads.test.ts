import { afterEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import type { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import en from '@/i18n/locales/en.json'
import VisualDocument from './VisualDocument.vue'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { projectionFixture } from '../../editor/visual/test-projections'
import type { EditorMediaOperations, MediaItem, MediaUpload } from '../../editor/visual/editor-host'
import type { Projection, TableNode } from '../../editor/visual/types'
import type { SourceSession } from '../../editor/visual/document-types'
import { destroyFixtures, fixture } from '../../editor/visual/tiptap-adapter-test-support'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const wrappers: VueWrapper[] = []
const offsetParent = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetParent')
afterEach(() => {
  for (const wrapper of wrappers.splice(0)) wrapper.unmount()
  vi.restoreAllMocks(); document.body.innerHTML = ''
  if (offsetParent) Object.defineProperty(HTMLElement.prototype, 'offsetParent', offsetParent)
  else delete (HTMLElement.prototype as { offsetParent?: unknown }).offsetParent
})

const png = (name: string) => new File(['x'], name, { type: 'image/png' })
const stored = (name: string): MediaItem => ({ name, url: `/media/${name}`, size: 1, kind: 'image' })
const nextFrame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()))

/** The writing view of a parser fixture, with an upload that waits forever unless `upload` is given. */
async function mounted(name: string | { body: string; projection: Projection } = 'two-paragraphs', upload: EditorMediaOperations['upload'] = () => new Promise(() => {})) {
  const { body, projection } = typeof name === 'string' ? projectionFixture(name) : name
  const session = createSourceSession(documentFixture(body)), sent: MediaUpload[] = [], notices: string[] = [], rejected: unknown[] = []
  const media: EditorMediaOperations = { list: async () => [], resolve: async () => undefined, upload: (request, signal) => { sent.push(request); return upload(request, signal) } }
  const wrapper = mount(VisualDocument, { props: { session, projection, preview: { status: 'idle' }, media,
    onNotice: (text: string) => notices.push(text), onEditRejected: (error: unknown) => rejected.push(error) }, attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  const dom = wrapper.get('[role="textbox"]').element as HTMLElement
  const editor = (dom as HTMLElement & { editor: Editor }).editor
  return { wrapper, dom, editor, session, sent, notices, rejected }
}
function paste(dom: HTMLElement, files: File[]) {
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: () => '', files, types: ['Files'] } })
  dom.dispatchEvent(event)
}
function drag(target: Element, type: string, options: { files?: File[]; clientY?: number; relatedTarget?: EventTarget | null } = {}): Event {
  const files = options.files ?? [png('dog.png')]
  const event = new Event(type, { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'dataTransfer', { value: { types: files.length ? ['Files'] : ['text/plain'], files, dropEffect: 'none', getData: () => '' } })
  Object.defineProperty(event, 'clientX', { value: 10 }); Object.defineProperty(event, 'clientY', { value: options.clientY ?? 1 })
  if ('relatedTarget' in options) Object.defineProperty(event, 'relatedTarget', { value: options.relatedTarget })
  target.dispatchEvent(event)
  return event
}
/**
 * Lays every block out 40px high at the top, and points the pointer at view position `pos`.
 * happy-dom lays nothing out, finds no position under a point and gives no offset parent, where the text drop cursor goes.
 */
function layout(editor: Editor, pos: number) {
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 600, 40))
  vi.spyOn(editor.view, 'posAtCoords').mockReturnValue({ pos, inside: -1 })
  Object.defineProperty(HTMLElement.prototype, 'offsetParent', { configurable: true, get() { return document.body } })
}
/** The top-level children of the view: a paragraph's text, a placeholder's name, or the drop line. */
const order = (dom: Element) => [...dom.children].map(child => child.tagName === 'P' ? child.textContent
  : child.querySelector('.visual-upload-name')?.textContent ?? (child.querySelector('.visual-drop-line') || child.classList.contains('visual-drop-line') ? 'drop line' : child.className))

describe('dragging files over the writing view', () => {
  it('takes a file dragged over a placeholder and shows the drop line', async () => {
    const { dom, editor } = await mounted()
    paste(dom, [png('cat.png')]); await flushPromises()
    layout(editor, 7)
    const placeholder = dom.querySelector('.visual-upload')!
    expect(drag(placeholder, 'dragover').defaultPrevented).toBe(true)
    await nextFrame(); await flushPromises()
    expect(order(dom)).toEqual(['First', 'drop line', 'cat.png', 'Second'])
  })
  it('adds a file dropped on a placeholder at its boundary, after its slot', async () => {
    const { dom, editor, sent } = await mounted()
    paste(dom, [png('cat.png')]); await flushPromises()
    layout(editor, 7)
    expect(drag(dom.querySelector('.visual-upload')!, 'drop').defaultPrevented).toBe(true)
    await flushPromises()
    expect(order(dom)).toEqual(['First', 'cat.png', 'dog.png', 'Second'])
    expect(sent.map(request => request.file.name)).toEqual(['cat.png'])
  })
  it('shows no text drop cursor while files are dragged, and keeps it for other drags', async () => {
    const { dom, editor } = await mounted()
    layout(editor, 2)
    const cursor = () => document.querySelector('.prosemirror-dropcursor-block, .prosemirror-dropcursor-inline')
    drag(dom.querySelector('p')!, 'dragover')
    expect(cursor()).toBeNull()
    drag(dom.querySelector('p')!, 'dragover', { files: [] })
    expect(cursor()).not.toBeNull()
  })
  it('clears the drop line when the drag leaves the view', async () => {
    const { dom, editor } = await mounted()
    layout(editor, 7)
    drag(dom.querySelector('p')!, 'dragover')
    await nextFrame(); await flushPromises()
    expect(dom.querySelector('.visual-drop-line')).not.toBeNull()
    // Into a child of the view keeps it; out of the window, with no related target, clears it.
    drag(dom.querySelector('p')!, 'dragleave', { relatedTarget: dom.querySelector('p:last-of-type') })
    await flushPromises()
    expect(dom.querySelector('.visual-drop-line')).not.toBeNull()
    drag(dom.querySelector('p')!, 'dragleave', { relatedTarget: null })
    await flushPromises()
    expect(dom.querySelector('.visual-drop-line')).toBeNull()
  })
  it('adds a file dropped below the last block while the view waits for a parse after it', async () => {
    const { dom, editor, session, wrapper } = await mounted('two-paragraphs', async request => stored(request.file.name))
    paste(dom, [png('cat.png')]); await flushPromises()
    const one = projectionFixture('media-upload-one')
    // The picture is in the body; the view still shows First and Second.
    expect(session.snapshot().document.body).toBe(one.body)
    expect(order(dom)).toEqual(['First', 'Second'])
    // The lower half of Second, the last block the view shows.
    layout(editor, 8)
    drag(dom.querySelector('p:last-of-type')!, 'drop', { clientY: 30 })
    await flushPromises()
    await wrapper.setProps({ projection: { ...one.projection, revision: session.snapshot().revision } })
    await flushPromises()
    expect(session.snapshot().document.body).toBe(`${one.body}\n\n#media("dog.png")\n\n`)
  })
})

describe('upload placeholders', () => {
  it('updates the progress of a placeholder in place', async () => {
    const { dom, sent } = await mounted()
    paste(dom, [png('cat.png')]); await flushPromises()
    sent[0]!.onProgress?.(1, 4); await flushPromises()
    const status = dom.querySelector('[role="status"]')!
    expect(status.querySelector('progress')!.value).toBe(25)
    sent[0]!.onProgress?.(3, 4); await flushPromises()
    expect(dom.querySelector('[role="status"]')).toBe(status)
    expect(status.querySelector('progress')!.value).toBe(75)
    expect(status.textContent).toContain('75%')
  })
  it('removes the placeholder of an insert the source refuses and reports it', async () => {
    const { dom, session, rejected } = await mounted('media-insert-renamed-module', async request => stored(request.file.name))
    const body = session.snapshot().document.body
    paste(dom, [png('cat.png')]); await flushPromises(); await flushPromises()
    expect(dom.querySelectorAll('.visual-upload')).toHaveLength(0)
    expect(rejected).toEqual([expect.objectContaining({ code: 'unsupported_edit' })])
    expect(session.snapshot().document.body).toBe(body)
  })
})

describe('file drags over node views', () => {
  /** The top-level element of the view that holds `element`. */
  const topLevel = (dom: Element, element: Element) => [...dom.children].find(child => child === element || child.contains(element))!
  /** The view position of the first top-level node named `name`. */
  function positionOf(editor: Editor, name: string): number {
    let found = -1
    editor.state.doc.forEach((node, offset) => { if (found < 0 && node.type.name === name) found = offset })
    return found
  }
  it('takes a file dragged over a picture and shows the drop line next to it', async () => {
    const { dom, editor } = await mounted('media-upload-one')
    layout(editor, positionOf(editor, 'sourceMedia'))
    const figure = dom.querySelector('figure.visual-media')!
    expect(drag(figure, 'dragover').defaultPrevented).toBe(true)
    await nextFrame(); await flushPromises()
    expect(topLevel(dom, figure).previousElementSibling?.classList.contains('visual-drop-line')).toBe(true)
  })
  it('adds a file dropped on a picture at the boundary under the pointer', async () => {
    const { dom, editor, sent } = await mounted('media-upload-one')
    layout(editor, positionOf(editor, 'sourceMedia'))
    const figure = dom.querySelector('figure.visual-media')!
    // The lower half of the picture: after it, before Second.
    expect(drag(figure, 'drop', { clientY: 30 }).defaultPrevented).toBe(true)
    await flushPromises()
    const placeholder = topLevel(dom, figure).nextElementSibling!
    expect(placeholder.querySelector('.visual-upload-name')?.textContent).toBe('dog.png')
    expect(placeholder.nextElementSibling?.textContent).toBe('Second')
    expect(sent.map(request => request.file.name)).toEqual(['dog.png'])
  })
  it('takes a file dragged over a synced table, and leaves a text drag to it', async () => {
    const bindingId = '00000000-0000-0000-0000-000000000001', table = `#table(columns: 2, ..csv("/sakka-data/${bindingId}.csv").flatten())`
    const body = `Intro\n\n${table}`, at = 7, end = at + table.length
    const node: TableNode = { kind: 'editable', role: 'table', range: { from: at, to: end }, text: '', capabilities: ['tableStyle'], table: { kind: 'synced', columns: 2,
      columnsRange: { from: at + table.indexOf('2'), to: at + table.indexOf('2') + 1 }, argsRange: { from: at + table.indexOf('(') + 1, to: end - 1 }, trailingComma: false,
      presentation: [], trivia: [], bindingId, header: false, dataRange: { from: at + table.indexOf('..'), to: end - 1 } } }
    const projection: Projection = { revision: 0, mode: 'visual', byteLength: end, diagnostics: [], nodes: [{ kind: 'editable', range: { from: 0, to: 5 }, text: 'Intro' },
      { kind: 'opaque', range: { from: 5, to: 7 }, reason: 'paragraph_separator' }, node] }
    const { dom, editor } = await mounted({ body, projection })
    layout(editor, positionOf(editor, 'sourceTable'))
    const section = dom.querySelector('.visual-table')!
    expect(drag(section, 'dragover').defaultPrevented).toBe(true)
    expect(drag(section, 'dragover', { files: [] }).defaultPrevented).toBe(false)
  })
})

describe('adding a file after the caret', () => {
  const clip = () => new File(['x'], 'clip.mp4', { type: 'video/mp4' })
  const caretIn = (editor: Editor, pos: number) => editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos)))
  it('draws the placeholder after the block holding the caret and saves the media block there once uploaded', async () => {
    let finish: (item: MediaItem) => void = () => {}
    const { wrapper, dom, editor, session, sent } = await mounted('two-paragraphs', () => new Promise<MediaItem>(resolve => { finish = resolve }))
    caretIn(editor, 3)
    expect((wrapper.vm as unknown as { uploadAfterCaret(file: File): boolean }).uploadAfterCaret(clip())).toBe(true)
    await flushPromises()
    expect(order(dom)).toEqual(['First', 'clip.mp4', 'Second'])
    expect(sent.map(request => [request.file.name, request.name])).toEqual([['clip.mp4', 'clip.mp4']])
    finish({ name: 'clip.mp4', url: '/media/clip.mp4', size: 1, kind: 'video' }); await flushPromises(); await flushPromises()
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\nFirst\n\n#media("clip.mp4")\n\nSecond')
  })
  it('reports a change that needs Typst when no block holds the caret, and adds nothing', async () => {
    const { wrapper, sent, rejected } = await mounted({ body: 'x', projection: { revision: 0, mode: 'visual', byteLength: 1, diagnostics: [], nodes: [] } })
    expect((wrapper.vm as unknown as { uploadAfterCaret(file: File): boolean }).uploadAfterCaret(clip())).toBe(false)
    expect(rejected).toEqual([expect.objectContaining({ code: 'unsupported_edit' })])
    expect(sent).toEqual([])
  })
})

describe('cost of the placeholders while none is shown', () => {
  /** Snapshots the session takes while ten characters are typed at the end of First. */
  function snapshotsWhileTyping(editor: Editor, session: SourceSession): number {
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 6)))
    const snapshot = vi.spyOn(session, 'snapshot')
    for (const character of 'abcdefghij') editor.view.dispatch(editor.state.tr.insertText(character))
    const count = snapshot.mock.calls.length
    snapshot.mockRestore()
    return count
  }
  it('reads the session no more often than the writing view alone', async () => {
    const { editor, session } = await mounted()
    const withPlaceholders = snapshotsWhileTyping(editor, session)
    expect(session.snapshot().document.body).toBe('Firstabcdefghij\n\nSecond')
    const { body, projection } = projectionFixture('two-paragraphs')
    const alone = fixture(body, projection)
    try {
      expect(withPlaceholders).toBe(snapshotsWhileTyping(alone.editor, alone.session))
      expect(alone.session.snapshot().document.body).toBe('Firstabcdefghij\n\nSecond')
    } finally { destroyFixtures() }
  })
})

describe('adding a file while the view waits for a parse', () => {
  const clip = () => new File(['x'], 'clip.mp4', { type: 'video/mp4' })
  const caretIn = (editor: Editor, pos: number) => editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos)))
  it.each([['dialog', 3, 'First'], ['dialog', 10, 'Second'], ['paste', 3, 'First'], ['paste', 10, 'Second']] as const)('puts a file from the %s with the caret at %i after %s', async (how, pos, block) => {
    const { wrapper, dom, editor, session } = await mounted('two-paragraphs', async request => stored(request.file.name))
    caretIn(editor, 3)
    paste(dom, [png('cat.png')]); await flushPromises()
    const one = projectionFixture('media-upload-one')
    // The picture is in the body; the view still shows First and Second.
    expect(session.snapshot().document.body).toBe(one.body)
    caretIn(editor, pos)
    if (how === 'dialog') (wrapper.vm as unknown as { uploadAfterCaret(file: File): boolean }).uploadAfterCaret(clip())
    else paste(dom, [clip()])
    await flushPromises()
    await wrapper.setProps({ projection: { ...one.projection, revision: session.snapshot().revision } })
    await flushPromises(); await flushPromises()
    const body = session.snapshot().document.body, at = body.indexOf('#media("clip.mp4")')
    expect(at).toBeGreaterThan(-1)
    expect(body.indexOf(block)).toBeLessThan(at)
    if (block === 'First') expect(at).toBeLessThan(body.indexOf('Second'))
    else expect(body.indexOf('Second')).toBeLessThan(at)
  })
  it('returns false for a file that is neither an image nor a video, and says so', async () => {
    const { wrapper, sent, notices } = await mounted()
    expect((wrapper.vm as unknown as { uploadAfterCaret(file: File): boolean }).uploadAfterCaret(new File(['x'], 'notes.txt', { type: 'text/plain' }))).toBe(false)
    expect(notices).toEqual(['notes.txt was not added. Only images and videos can be added here.'])
    expect(sent).toEqual([])
  })
})

describe('pending uploads', () => {
  it('reports how many files are still uploading, and none once they end', async () => {
    let finish!: (item: MediaItem) => void
    const { wrapper, dom } = await mounted('two-paragraphs', () => new Promise(resolve => { finish = resolve }))
    paste(dom, [png('dog.png')])
    await flushPromises()
    expect(wrapper.emitted('pendingUploads')?.at(-1)).toEqual([1])
    finish(stored('dog.png'))
    await flushPromises()
    expect(wrapper.emitted('pendingUploads')?.at(-1)).toEqual([0])
  })
})
