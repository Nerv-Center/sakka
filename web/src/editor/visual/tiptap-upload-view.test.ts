import { afterEach, describe, expect, it, vi } from 'vitest'
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { MediaUploadError } from './editor-host'
import { attachVisualEditor } from './tiptap-adapter'
import { visualExtensions } from './tiptap-presentation'
import { testLabels, testMedia } from './test-labels'
import { projectionFixture } from './test-projections'
import { createSourceSession } from './source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { writingViewLabels } from '../../composables/writing-view-labels'
import { formatDateTime } from '../../utils/time-format'
import { dropBoundary, uploadDecorations } from './tiptap-upload-view'
import type { UploadSlot } from './media-uploads'
import type { Projection } from './types'
import { destroyFixtures, fixture } from './tiptap-adapter-test-support'

const cleanups: (() => void)[] = []
afterEach(() => { for (const cleanup of cleanups.splice(0)) cleanup(); vi.restoreAllMocks() })

/** The writing view of a parser fixture, `First\n\nSecond` by default. */
function view(name = 'two-paragraphs', parsed?: { body: string; projection: Projection }) {
  const { body, projection } = parsed ?? projectionFixture(name)
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels: testLabels, media: testMedia }), content: '', injectCSS: false })
  const bridge = attachVisualEditor(editor, createSourceSession(documentFixture(body)), () => projection)
  cleanups.push(() => { bridge.destroy(); editor.destroy() })
  return { editor, bridge, body }
}
/** The writing view showing the given placeholders and drop line. */
function show(slots: UploadSlot[], dropAt?: number, name?: string) {
  const { editor, bridge, body } = view(name)
  editor.view.setProps({ decorations: () => uploadDecorations({ frame: bridge.frame, body, slots, dropAt }, testLabels) })
  return editor.view.dom
}
const slot = (value: Partial<UploadSlot>): UploadSlot => ({ id: '1', file: new File(['x'], 'cat.png', { type: 'image/png' }), at: 7, status: 'uploading', loaded: 0, total: 0, ...value })
/** The top-level children of the view: a paragraph's text, a placeholder's name, or a widget's class. */
const order = (dom: Element) => [...dom.children].map(child => child.tagName === 'P' ? child.textContent
  : child.querySelector('.visual-upload-name')?.textContent ?? [...child.classList].filter(name => name !== 'ProseMirror-widget').join(' '))

describe('uploadDecorations', () => {
  it('shows name, progress bar and percentage', () => {
    const dom = show([slot({ loaded: 40, total: 100 })])
    const placeholder = dom.querySelector('[role="status"]')!
    expect(placeholder.querySelector('.visual-upload-name')!.textContent).toBe('cat.png')
    const progress = placeholder.querySelector('progress')!
    expect(progress.value).toBe(40)
    expect(progress.max).toBe(100)
    expect(progress.getAttribute('aria-label')).toBe('cat.png')
    expect(placeholder.textContent).toContain('40%')
    expect(placeholder.getAttribute('contenteditable')).toBe('false')
    expect(placeholder.querySelector('.i-carbon-image')).not.toBeNull()
    expect(order(dom)).toEqual(['First', 'cat.png', 'Second'])
  })
  it('shows 0% before the size is known, and the name the upload asked for', () => {
    const dom = show([slot({ name: 'sunset view.jpg', file: new File(['x'], 'image.png') })])
    expect(dom.querySelector('progress')!.value).toBe(0)
    expect(dom.querySelector('[role="status"]')!.textContent).toContain('0%')
    expect(dom.querySelector('.visual-upload-name')!.textContent).toBe('sunset view.jpg')
  })
  it('shows a video icon for a video', () => {
    const dom = show([slot({ file: new File(['x'], 'clip.MP4', { type: '' }) })])
    expect(dom.querySelector('[role="status"] .i-carbon-video')).not.toBeNull()
    expect(dom.querySelector('[role="status"] .i-carbon-image')).toBeNull()
  })
  it('writes the percentage as the locale does', () => {
    const labels = writingViewLabels(key => key, () => 'fr')
    // French puts a no-break space before the sign; which one depends on the ICU data.
    expect([0xa0, 0x202f].map(code => `40${String.fromCharCode(code)}%`)).toContain(labels.percent(0.4))
    expect(writingViewLabels(key => key, () => 'en').percent(0.405)).toBe('41%')
  })
  it('writes the source update time in the editor locale', () => {
    const fetchedAt = '2026-10-21T14:05:09Z'
    expect(writingViewLabels(key => key, () => 'en').dateTime(fetchedAt)).toBe(formatDateTime(fetchedAt, 'en'))
    expect(writingViewLabels(key => key, () => 'de').dateTime(fetchedAt)).toBe(formatDateTime(fetchedAt, 'de'))
  })
  it('shows the failure with Retry and Remove', () => {
    const dom = show([slot({ status: 'failed', error: new MediaUploadError('too_large') }), slot({ id: '2', at: 13, status: 'failed', error: new MediaUploadError('server', 'Quota reached') })])
    const [first, second] = [...dom.querySelectorAll('[role="alert"]')]
    expect(first!.querySelector('.visual-upload-message')!.textContent).toBe('Upload failed: the file is too large.')
    expect([...first!.querySelectorAll('button')].map(button => [button.textContent, button.dataset.uploadAction, button.dataset.uploadId])).toEqual([['Retry', 'retry', '1'], ['Remove', 'remove', '1']])
    expect(first!.querySelector('progress')).toBeNull()
    expect(second!.querySelector('.visual-upload-message')!.textContent).toBe('Upload failed: Quota reached.')
    expect(order(dom)).toEqual(['First', 'cat.png', 'Second', 'cat.png'])
  })
  it('ends a server refusal that is its own sentence with one full stop', () => {
    const refusal = 'Could not upload a.mp4: your upload limit is reached, 1.9 GB of 2.0 GB used.'
    const dom = show([slot({ status: 'failed', error: new MediaUploadError('server', refusal) })])
    expect(dom.querySelector('.visual-upload-message')!.textContent).toBe(`Upload failed: ${refusal}`)
  })
  it('shows an over_limit refusal as the server wrote it, with Retry and Remove', () => {
    const refusal = 'Could not upload cat.png: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 38.6 MB.'
    const dom = show([slot({ status: 'failed', error: new MediaUploadError('over_limit', refusal) }), slot({ id: '2', at: 13, status: 'failed', error: new MediaUploadError('over_limit') })])
    const [first, second] = [...dom.querySelectorAll('[role="alert"]')]
    expect(first!.querySelector('.visual-upload-message')!.textContent).toBe(refusal)
    expect([...first!.querySelectorAll('button')].map(button => button.textContent)).toEqual(['Retry', 'Remove'])
    expect(second!.querySelector('.visual-upload-message')!.textContent).toBe('Upload failed: the upload limit is reached.')
  })
  it('shows the drop line between blocks', () => {
    const dom = show([slot({})], 7)
    const line = dom.querySelector('.visual-drop-line')!
    expect(line.textContent).toBe('Drop to upload')
    expect(order(dom)).toEqual(['First', 'visual-drop-line', 'cat.png', 'Second'])
    expect(order(show([], 0))).toEqual(['visual-drop-line', 'First', 'Second'])
  })
  it('draws two slots at one boundary in queue order', () => {
    const dom = show([slot({ id: '1' }), slot({ id: '2', file: new File(['x'], 'dog.png', { type: 'image/png' }) })])
    expect(order(dom)).toEqual(['First', 'cat.png', 'dog.png', 'Second'])
  })
  it('draws a slot at the top of the post after the import, where the picture goes', () => {
    const dom = show([slot({ at: 0 })], undefined, 'media-upload-one')
    const names = order(dom)
    expect(names.indexOf('cat.png')).toBe(names.indexOf('First') - 1)
  })
})

describe('drags that start in a placeholder', () => {
  it("carries nothing of the writer's selection when text in a placeholder is dragged", () => {
    const { editor, bridge, body } = view()
    const failed = slot({ status: 'failed', error: new MediaUploadError('too_large') })
    editor.view.setProps({ decorations: () => uploadDecorations({ frame: bridge.frame, body, slots: [failed], dropAt: undefined }, testLabels) })
    // The writer has selected `Fir`.
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 1, 4)))
    vi.spyOn(editor.view, 'posAtCoords').mockReturnValue({ pos: 7, inside: -1 })
    const data: Record<string, string> = {}
    const event = new Event('dragstart', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'dataTransfer', { value: { files: [], types: [], clearData() {}, setData(kind: string, value: string) { data[kind] = value }, effectAllowed: '' } })
    Object.defineProperty(event, 'clientX', { value: 10 }); Object.defineProperty(event, 'clientY', { value: 10 })
    editor.view.dom.querySelector('.visual-upload-message')!.dispatchEvent(event)
    expect(data).toEqual({})
    expect((editor.view as unknown as { dragging: unknown }).dragging).toBeNull()
  })
})

describe('dropBoundary', () => {
  /** Blocks 40px high at the top; the pointer is over view position `pos`, or over nothing. */
  function point(editor: Editor, pos: number | undefined, top = 0) {
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, top, 600, 40))
    vi.spyOn(editor.view, 'posAtCoords').mockReturnValue(pos === undefined ? null : { pos, inside: -1 })
  }
  it('goes before the block in its upper half and after it in its lower half', () => {
    const { editor, bridge } = view()
    point(editor, 1)
    expect(dropBoundary(editor.view, bridge.frame, { left: 10, top: 10 })).toBe(0)
    expect(dropBoundary(editor.view, bridge.frame, { left: 10, top: 30 })).toBe(7)
    point(editor, 8)
    expect(dropBoundary(editor.view, bridge.frame, { left: 10, top: 30 })).toBe(13)
  })
  it('goes before the first block above them all, and at the end below them', () => {
    const { editor, bridge } = view()
    point(editor, undefined, 100)
    expect(dropBoundary(editor.view, bridge.frame, { left: 10, top: 50 })).toBe(0)
    expect(dropBoundary(editor.view, bridge.frame, { left: 10, top: 500 })).toBe(13)
  })
  it('goes at the start of an empty body', () => {
    const { editor, bridge } = view(undefined, { body: '', projection: { revision: 0, mode: 'visual', byteLength: 0, nodes: [], diagnostics: [] } })
    point(editor, 1)
    expect(dropBoundary(editor.view, bridge.frame, { left: 10, top: 10 })).toBe(0)
  })
})

describe('where a placeholder is drawn', () => {
  // The parser's nodes for `First\n\nSecond\n\n`, and for the same body once a picture is added at its end.
  const trail: Projection = { revision: 0, mode: 'visual', byteLength: 15, diagnostics: [], canAppendTable: true, tableInsertionEnd: 15, nodes: [
    { kind: 'editable', range: { from: 0, to: 5 }, text: 'First' }, { kind: 'opaque', range: { from: 5, to: 7 }, reason: 'unsupported_syntax' },
    { kind: 'editable', range: { from: 7, to: 13 }, text: 'Second' }, { kind: 'opaque', range: { from: 13, to: 15 }, reason: 'unsupported_syntax' },
    { kind: 'editable', range: { from: 15, to: 15 }, text: '' }] }
  const trailAfterCat: Projection = { revision: 0, mode: 'visual', byteLength: 62, diagnostics: [], canAppendTable: true, tableInsertionEnd: 62,
    sakkaImport: { range: { from: 0, to: 26 }, itemsEnd: 26, names: ['media'], wildcard: false }, nodes: [
      { kind: 'opaque', range: { from: 0, to: 28 }, reason: 'unsupported_syntax' }, { kind: 'editable', range: { from: 28, to: 33 }, text: 'First' },
      { kind: 'opaque', range: { from: 33, to: 35 }, reason: 'unsupported_syntax' }, { kind: 'editable', range: { from: 35, to: 41 }, text: 'Second' },
      { kind: 'opaque', range: { from: 41, to: 43 }, reason: 'unsupported_syntax' },
      { kind: 'editable', range: { from: 43, to: 60 }, text: '', role: 'media', contentRange: { from: 60, to: 60 }, capabilities: [],
        media: { call: 'media', kind: 'image', source: { value: 'cat.png', valueRange: { from: 50, to: 59 } }, arguments: [], appendAt: 59 } },
      { kind: 'opaque', range: { from: 60, to: 62 }, reason: 'unsupported_syntax' }, { kind: 'editable', range: { from: 62, to: 62 }, text: '' }] } as Projection
  const cat = { name: 'cat.png', url: '/media/cat.png', size: 1, kind: 'image' as const }

  it('draws a slot at the end of the body before the empty paragraph, where the picture lands', () => {
    const body = 'First\n\nSecond\n\n', fixed = fixture(body, trail)
    cleanups.push(destroyFixtures)
    const draw = (slots: UploadSlot[], dropAt?: number) => {
      fixed.editor.view.setProps({ decorations: () => uploadDecorations({ frame: fixed.bridge.frame, body, slots, dropAt }, testLabels) })
      return order(fixed.editor.view.dom)
    }
    // A paste in Second, and a drop below it.
    expect(draw([slot({ at: 13 })])).toEqual(['First', 'Second', 'cat.png', ''])
    expect(draw([slot({ at: 15 })])).toEqual(['First', 'Second', 'cat.png', ''])
    expect(draw([], 15)).toEqual(['First', 'Second', 'visual-drop-line', ''])
    fixed.editor.view.setProps({ decorations: undefined })
    expect(fixed.bridge.insertMediaBefore(cat, 13)).toBe('inserted')
    expect(fixed.session.snapshot().document.body).toBe('#import "sakka.typ": media\n\nFirst\n\nSecond\n\n#media("cat.png")\n\n')
    expect(fixed.parse({ ...trailAfterCat, revision: fixed.session.snapshot().revision })).toBe(true)
    const after = order(fixed.editor.view.dom)
    expect(after.slice(-2)[1]).toBe('')
    expect(after.slice(-3)[0]).toBe('Second')
    expect(fixed.editor.view.dom.lastElementChild!.previousElementSibling!.querySelector('img, .visual-media-frame')).not.toBeNull()
  })
  it('draws a slot dropped above text that comes before the import above that text', () => {
    const dom = show([slot({ at: 0 })], 0, 'media-insert-import-after')
    expect(order(dom).slice(0, 3)).toEqual(['visual-drop-line', 'cat.png', 'Text'])
  })
})
