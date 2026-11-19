import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Editor } from '@tiptap/core'
import { NodeSelection, TextSelection } from '@tiptap/pm/state'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import VisualDocument from '../../components/editor/VisualDocument.vue'
import { projectionFixture } from './test-projections'
import { bytes, destroyFixtures, fixture, key, prose, range, select, type } from './tiptap-adapter-test-support'
import { createUploadQueue } from './media-uploads'
import { PASTE_LIMITS } from './clipboard-content'
import { createSourceSession } from './source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import type { EditorMediaOperations, MediaItem, MediaUpload } from './editor-host'
import type { RawSelection } from './document-types'
import type { EditableNode, Projection, ProjectionNode } from './types'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const wrappers: VueWrapper[] = []
afterEach(() => { for (const wrapper of wrappers.splice(0)) wrapper.unmount(); destroyFixtures() })

describe('media insert at the caret', () => {
  /** The parse of a body of blank-line-separated blocks: the import is opaque, `#media("…")` an image block, anything else a paragraph. */
  function parsedBlocks(body: string, revision: number): Projection {
    const nodes: ProjectionNode[] = []
    let from = 0
    for (const part of body.split('\n\n')) {
      const at = range(from, from + bytes(part)), media = /^#media\("([^"]*)"\)$/.exec(part)
      if (!part) { from = at.to + 2; continue }
      if (part.startsWith('#import')) nodes.push({ kind: 'opaque', range: at, reason: 'import' })
      else if (media) nodes.push({ kind: 'editable', range: at, text: '', role: 'media', media: { call: 'media', kind: 'image', source: { value: media[1]!, valueRange: range(from + 7, at.to - 1) }, arguments: [], appendAt: at.to - 1 } })
      else nodes.push({ kind: 'editable', range: at, text: part })
      from = at.to + 2
    }
    return { revision, mode: 'visual', byteLength: bytes(body), nodes, diagnostics: [] }
  }
  const caretAt = (at: number): RawSelection => ({ anchor: at, head: at, affinity: 'after' })
  function insertCat(body: string, at: number) {
    const fixed = fixture(body)
    select(fixed.editor, at + 1)
    expect(fixed.bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(fixed.rejected).not.toHaveBeenCalled()
    const inserted = fixed.session.snapshot().document.body
    expect(fixed.parse(parsedBlocks(inserted, fixed.session.snapshot().revision))).toBe(true)
    expect(fixed.editor.view.dom.querySelector('figure.visual-media')).not.toBeNull()
    return { ...fixed, inserted }
  }
  it('puts the caret where the text after the picture starts once the parse arrives', () => {
    const { bridge, inserted } = insertCat('Text more', 5)
    expect(inserted).toContain('#import "sakka.typ": media')
    expect(inserted).toContain('#media("cat.png")')
    expect(bridge.selection()).toEqual(caretAt(bytes(inserted.slice(0, inserted.indexOf('more')))))
  })
  it('selects a picture inserted at the end of the body', () => {
    const { editor, inserted } = insertCat('Text', 4)
    expect(inserted).toBe('#import "sakka.typ": media\n\nText\n\n#media("cat.png")\n\n')
    const selected = editor.state.selection
    expect(selected).toBeInstanceOf(NodeSelection)
    expect((selected as NodeSelection).node.type.name).toBe('sourceMedia')
  })
  it('gives the same caret after undo and redo of the insert', () => {
    const { editor, session, bridge, parse, inserted } = insertCat('Text more', 5)
    const after = bridge.selection()
    expect(session.undo()).toBeTruthy()
    parse(prose('Text more', session.snapshot().revision))
    expect(session.redo()).toBeTruthy()
    expect(session.snapshot().document.body).toBe(inserted)
    parse(parsedBlocks(inserted, session.snapshot().revision))
    expect(bridge.selection()).toEqual(after)
    expect(editor.view.dom.querySelector('figure.visual-media')).not.toBeNull()
  })
  it('gives the focus back once the parse arrives', () => {
    const { editor, session, parse } = fixture('Hello')
    editor.view.focus()
    expect(editor.view.hasFocus()).toBe(true)
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
    expect(editor.isEditable).toBe(false)
    // A browser drops the focus of an element that stops being editable; jsdom does not.
    ;(editor.view.dom as HTMLElement).blur()
    expect(editor.view.hasFocus()).toBe(false)
    expect(parse(prose('Hello!', 1))).toBe(true)
    expect(editor.isEditable).toBe(true)
    expect(editor.view.hasFocus()).toBe(true)
  })
  it('leaves the focus in a field the writer moved to during the wait', () => {
    const { editor, session, parse } = fixture('Hello')
    const field = document.body.appendChild(document.createElement('input'))
    try {
      editor.view.focus()
      session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
      field.focus()
      expect(parse(prose('Hello!', 1))).toBe(true)
      expect(document.activeElement).toBe(field)
    } finally { field.remove() }
  })
  it('reports a refused insert and leaves the body unchanged', () => {
    const { body, projection } = projectionFixture('media-insert-renamed-module')
    const { session, bridge, rejected } = fixture(body, projection)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(false)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(session.snapshot().document.body).toBe(body)
  })
})

describe('caret and focus after a change that waits for the parse', () => {
  const IMPORT = '#import "sakka.typ": media\n\n'
  const caretAt = (at: number): RawSelection => ({ anchor: at, head: at, affinity: 'after' })
  const opaque = (from: number, to: number): ProjectionNode => ({ kind: 'opaque', range: range(from, to), reason: 'unsupported_syntax' })
  const paragraph = (from: number, to: number, text: string): EditableNode => ({ kind: 'editable', range: range(from, to), text })
  const picture = (from: number, to: number, name: string): ProjectionNode => ({ kind: 'editable', range: range(from, to), text: '', role: 'media', contentRange: range(to, to), capabilities: [],
    media: { call: 'media', kind: 'image', source: { value: name, valueRange: range(from + 7, to - 1) }, arguments: [], appendAt: to - 1 } })
  const heading = (shift: number): EditableNode => ({ kind: 'editable', range: range(shift, shift + 7), text: 'Title', role: 'heading', level: 1, children: [
    { kind: 'text', range: range(shift + 2, shift + 7), text: 'Title', marks: [], maps: [{ kind: 'identity', range: range(shift + 2, shift + 7), display: range(0, 5) }] }] })
  /** The parser's projection of `body`, given as its exact node list. */
  function parsed(body: string, revision: number, nodes: ProjectionNode[]): Projection {
    return { revision, mode: 'visual', byteLength: bytes(body), nodes, diagnostics: [],
      ...(body.startsWith(IMPORT) ? { sakkaImport: { range: range(0, 26), itemsEnd: 26, names: ['media'], wildcard: false } } : {}) }
  }
  /** `Text` with `cat.png` inserted at its end and the parser's projection of the result installed. */
  function catAfterText() {
    const fixed = fixture('Text')
    select(fixed.editor, 5)
    expect(fixed.bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    const body = fixed.session.snapshot().document.body
    expect(body).toBe(`${IMPORT}Text\n\n#media("cat.png")\n\n`)
    expect(fixed.parse(parsed(body, fixed.session.snapshot().revision, [opaque(0, 28), paragraph(28, 32, 'Text'), opaque(32, 34), picture(34, 51, 'cat.png'), opaque(51, 53), paragraph(53, 53, '')]))).toBe(true)
    return fixed
  }
  function blockAt(editor: Editor, type: string): number {
    let at = -1
    editor.state.doc.forEach((node, offset) => { if (node.type.name === type) at = offset })
    return at
  }

  it('keeps writing below a picture inserted at the end of the body', () => {
    const { editor, session } = catAfterText()
    const selected = editor.state.selection
    expect(selected).toBeInstanceOf(TextSelection)
    expect(selected.empty).toBe(true)
    expect(selected.$head.parent.type.name).toBe('paragraph')
    expect(selected.$head.parent.textContent).toBe('')
    type(editor, 'x')
    expect(session.snapshot().document.body).toBe(`${IMPORT}Text\n\n#media("cat.png")\n\nx`)
  })
  it('keeps the writing view editable after a picture inserted into an empty body', () => {
    const { editor, session, bridge, parse } = fixture('')
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    const body = session.snapshot().document.body
    expect(body).toBe(`${IMPORT}#media("cat.png")\n\n`)
    expect(parse(parsed(body, session.snapshot().revision, [opaque(0, 28), picture(28, 45, 'cat.png'), opaque(45, 47), paragraph(47, 47, '')]))).toBe(true)
    expect(editor.isEditable).toBe(true)
    type(editor, 'x')
    expect(session.snapshot().document.body).toBe(`${IMPORT}#media("cat.png")\n\nx`)
  })
  it('inserts after a selected picture', () => {
    const { editor, session, bridge, rejected } = catAfterText()
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, blockAt(editor, 'sourceMedia'))))
    expect(bridge.insertMedia({ call: 'media', name: 'dog.png' })).toBe(true)
    expect(rejected).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toMatch(/#media\("cat\.png"\)\s+#media\("dog\.png"\)/)
  })
  it('inserts after a selected Typst block', () => {
    const { body, projection } = projectionFixture('typst-block-between-paragraphs')
    const { editor, session, bridge, rejected } = fixture(body, projection)
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, blockAt(editor, 'sourceOpaque'))))
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(rejected).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toBe(`${IMPORT}a\n\n#custom[x]\n\n#media("cat.png")\n\nb`)
  })
  it('puts a caret inside a heading marker at the start of the heading text', () => {
    const body = 'Intro\n\n= Title\n\nHello'
    const { editor, session, parse } = fixture(body, { revision: 0, mode: 'visual', byteLength: bytes(body), nodes: [paragraph(0, 5, 'Intro'), heading(7), paragraph(16, 21, 'Hello')], diagnostics: [] })
    // An outside edit turns "Intro" into "Intro!" and leaves the caret between "=" and the space.
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(9), selectionAfter: caretAt(9), historyGroup: 'external' })
    const next = session.snapshot().document.body
    expect(parse({ revision: 1, mode: 'visual', byteLength: bytes(next), nodes: [paragraph(0, 6, 'Intro!'), heading(8), paragraph(17, 22, 'Hello')], diagnostics: [] })).toBe(true)
    const $head = editor.state.selection.$head
    expect($head.parent.textContent).toBe('Title')
    expect($head.parentOffset).toBe(0)
  })
  it('leaves the caret alone when a change does not touch the body', () => {
    const body = '= Title\n\nHello'
    const { editor, session } = fixture(body, { revision: 0, mode: 'visual', byteLength: bytes(body), nodes: [heading(0), paragraph(9, 14, 'Hello')], diagnostics: [] })
    const inHello = editor.state.doc.child(0).nodeSize + 4
    select(editor, inHello)
    expect(session.transact({ baseRevision: 0, origin: 'metadata', edits: [], envelope: { metadata: { title: 'New' } }, selection: caretAt(0), historyGroup: 'metadata:title' } as never).kind).toBe('applied')
    expect(editor.state.selection.head).toBe(inHello)
  })
  it('drops the focus record when the parse leaves editing off', () => {
    const { editor, session, parse } = fixture('Hello')
    editor.view.focus()
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
    // A browser drops the focus of an element that stops being editable; jsdom does not.
    ;(editor.view.dom as HTMLElement).blur()
    expect(parse({ revision: 1, mode: 'source', byteLength: 6, nodes: [], diagnostics: [] })).toBe(true)
    expect(editor.isEditable).toBe(false)
    expect(parse(prose('Hello!', 1))).toBe(true)
    expect(editor.isEditable).toBe(true)
    expect(editor.view.hasFocus()).toBe(false)
  })
})

describe('selected media blocks', () => {
  function selectMedia(editor: Editor) {
    let at = -1
    editor.state.doc.forEach((node, offset) => { if (node.type.name === 'sourceMedia') at = offset })
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)))
    return at
  }
  const mediaBlock = (projection: Projection) => projection.nodes.findIndex(node => node.kind === 'editable' && node.role === 'media')
  it('restores a raw block range as a selected media block', () => {
    const { body, projection } = projectionFixture('media-edit-bare')
    const node = projection.nodes[mediaBlock(projection)]!
    for (const [anchor, head] of [[node.range.from, node.range.to], [node.range.to, node.range.from]]) {
      const { editor, bridge } = fixture(body, projection)
      expect(bridge.restoreSelection({ anchor: anchor!, head: head!, affinity: 'after' })).toBe(true)
      expect(editor.state.selection).toBeInstanceOf(NodeSelection)
      expect((editor.state.selection as NodeSelection).node.type.name).toBe('sourceMedia')
    }
  })
  it('keeps the picture selected after a width change once the parse arrives', () => {
    // Text after the picture: without the block rule the caret would fall into it.
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { editor, session, bridge, parse, rejected } = fixture(body, projection)
    const at = selectMedia(editor)
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(true)
    expect(rejected).not.toHaveBeenCalled()
    const changed = projectionFixture('media-edit-text-after-width')
    expect(session.snapshot().document.body).toBe(changed.body)
    expect(parse({ ...changed.projection, revision: session.snapshot().revision })).toBe(true)
    const selected = editor.state.selection
    expect(selected).toBeInstanceOf(NodeSelection)
    expect(selected.from).toBe(at)
    expect((selected as NodeSelection).node.attrs.widthPercent).toBe(50)
    expect(session.undo()?.document.body).toBe(body)
  })
  it('is current at once, and again only when the parse of a change arrives', async () => {
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { session, bridge, parse } = fixture(body, projection)
    let caughtUp = false
    await bridge.current()
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(true)
    void bridge.current().then(() => { caughtUp = true })
    await Promise.resolve()
    expect(caughtUp).toBe(false)
    expect(parse({ ...projectionFixture('media-edit-text-after-width').projection, revision: session.snapshot().revision })).toBe(true)
    await Promise.resolve()
    expect(caughtUp).toBe(true)
  })
  it('releases a wait for the view when it is destroyed', async () => {
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { bridge } = fixture(body, projection)
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(true)
    const waiting = bridge.current()
    bridge.destroy()
    await expect(waiting).resolves.toBeUndefined()
  })
  it('reads the controls of a picture from the installed view', () => {
    const { body, projection } = projectionFixture('media-edit-controls')
    const { bridge } = fixture(body, projection)
    expect(bridge.mediaState(mediaBlock(projection))).toEqual({ name: 'cat.png', align: 'center', fit: 'contain', widthPercent: 34, scaling: 'pixelated', alt: 'A cat', caption: 'On the mat' })
    expect(bridge.mediaState(0)).toBeUndefined()
    const youtube = projectionFixture('media-youtube')
    expect(fixture(youtube.body, youtube.projection).bridge.mediaState(mediaBlock(youtube.projection))).toBeUndefined()
  })
  it('reports a refused change and leaves the body unchanged', () => {
    const { body, projection } = projectionFixture('media-youtube')
    const { session, bridge, rejected } = fixture(body, projection)
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(false)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(session.snapshot().document.body).toBe(body)
  })
  it('removes a picture as one undo step', () => {
    const { body, projection } = projectionFixture('media-edit-remove')
    const { session, bridge } = fixture(body, projection)
    expect(bridge.removeMedia(mediaBlock(projection))).toBe(true)
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\na\n\nb')
    expect(session.undo()?.document.body).toBe(body)
  })
  it('Backspace on a selected YouTube block removes it', () => {
    const { body, projection } = projectionFixture('media-youtube-after-text')
    const { editor, session } = fixture(body, projection)
    selectMedia(editor)
    const event = new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true, cancelable: true })
    editor.view.dom.dispatchEvent(event)
    expect(event.defaultPrevented).toBe(true)
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": youtube\n\nText')
  })
  it('Delete on a selected picture removes it', () => {
    const { body, projection } = projectionFixture('media-edit-remove')
    const { editor, session } = fixture(body, projection)
    selectMedia(editor); key(editor, 'Delete')
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\na\n\nb')
  })
  it('Backspace on a picture between a list item and an indented line leaves both as written', () => {
    const { body, projection } = projectionFixture('media-edit-remove-indent')
    const { editor, session, rejected } = fixture(body, projection)
    selectMedia(editor); key(editor, 'Backspace')
    expect(session.snapshot().document.body).toBe(body)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
  })
})

describe('upload inserts', () => {
  const IMPORT = '#import "sakka.typ": media\n\n', CAT = '#media("cat.png")\n\n'
  const cat: MediaItem = { name: 'cat.png', url: '/media/cat.png', size: 1, kind: 'image' }
  const caretAt = (at: number): RawSelection => ({ anchor: at, head: at, affinity: 'after' })
  function twoParagraphs() {
    const { body, projection } = projectionFixture('two-paragraphs')
    return fixture(body, projection)
  }
  /** Installs the parse of `First`, the picture and `Second`, after checking the body is that. */
  function parsedOne(fixed: ReturnType<typeof fixture>) {
    const { body, projection } = projectionFixture('media-upload-one')
    expect(fixed.session.snapshot().document.body).toBe(body)
    expect(fixed.parse({ ...projection, revision: fixed.session.snapshot().revision })).toBe(true)
  }

  it('inserts a picture before the block at the drop point as one undo step', () => {
    const fixed = twoParagraphs()
    expect(fixed.bridge.insertMediaBefore(cat, 7)).toBe('inserted')
    expect(fixed.session.snapshot().document.body).toBe(`${IMPORT}First\n\n${CAT}Second`)
    expect(fixed.rejected).not.toHaveBeenCalled()
    parsedOne(fixed)
    expect(fixed.editor.view.dom.querySelector('figure.visual-media')).not.toBeNull()
    expect(fixed.session.undo()?.document.body).toBe('First\n\nSecond')
  })
  it('keeps the writer\'s caret in a paragraph after the drop point', () => {
    const fixed = twoParagraphs()
    select(fixed.editor, 11)
    expect(fixed.bridge.selection()).toEqual(caretAt(10))
    expect(fixed.bridge.insertMediaBefore(cat, 7)).toBe('inserted')
    parsedOne(fixed)
    expect(fixed.bridge.selection()).toEqual(caretAt(10 + bytes(IMPORT + CAT)))
  })
  it('keeps a caret at the start of the block the picture goes before in front of its text', () => {
    const fixed = twoParagraphs()
    select(fixed.editor, 8)
    expect(fixed.bridge.selection()).toEqual(caretAt(7))
    expect(fixed.bridge.insertMediaBefore(cat, 7)).toBe('inserted')
    parsedOne(fixed)
    expect(fixed.bridge.selection()).toEqual(caretAt(7 + bytes(IMPORT + CAT)))
    const $head = fixed.editor.state.selection.$head
    expect($head.parent.textContent).toBe('Second')
    expect($head.parentOffset).toBe(0)
  })
  it('keeps the focus across the parse', () => {
    const fixed = twoParagraphs()
    fixed.editor.view.focus()
    expect(fixed.bridge.insertMediaBefore(cat, 7)).toBe('inserted')
    expect(fixed.editor.isEditable).toBe(false)
    // A browser drops the focus of an element that stops being editable; jsdom does not.
    ;(fixed.editor.view.dom as HTMLElement).blur()
    parsedOne(fixed)
    expect(fixed.editor.view.hasFocus()).toBe(true)
  })
  it('asks to try again while the view waits for a parse or a composition runs', () => {
    const waiting = twoParagraphs()
    waiting.session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
    expect(waiting.bridge.insertMediaBefore(cat, 8)).toBe('retry')
    const composing = twoParagraphs()
    select(composing.editor, 3)
    composing.editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    expect(composing.bridge.insertMediaBefore(cat, 7)).toBe('retry')
    for (const fixed of [waiting, composing]) {
      expect(fixed.rejected).not.toHaveBeenCalled()
      expect(fixed.session.snapshot().document.body).not.toContain('#media')
    }
  })
  it('refuses an insert the source does not allow and reports it', () => {
    const { body, projection } = projectionFixture('media-insert-renamed-module')
    const { bridge, session, rejected } = fixture(body, projection)
    expect(bridge.insertMediaBefore(cat, projection.byteLength)).toBe('refused')
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(session.snapshot().document.body).toBe(body)
  })
  it('inserts a slot whose upload finished while the view waited for a parse once current() resolves, with no notice', async () => {
    const fixed = twoParagraphs()
    let finish: (item: MediaItem) => void = () => {}
    const results: string[] = []
    const queue = createUploadQueue({ session: fixed.session, current: () => fixed.bridge.current(), onChange() {},
      media: { list: async () => [], resolve: async () => undefined, upload: () => new Promise(resolve => { finish = resolve }) },
      insert: (item, at) => { const result = fixed.bridge.insertMediaBefore(item, at); results.push(result); return result } })
    queue.add([new File(['x'], 'cat.png', { type: 'image/png' })], 7, ['cat.png'])
    fixed.session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
    finish(cat)
    await flushPromises()
    expect(results).toEqual([])
    expect(fixed.parse({ revision: 1, mode: 'visual', byteLength: 14, diagnostics: [], nodes: [{ kind: 'editable', range: range(0, 6), text: 'First!' },
      { kind: 'opaque', range: range(6, 8), reason: 'unsupported_syntax' }, { kind: 'editable', range: range(8, 14), text: 'Second' }] })).toBe(true)
    await flushPromises()
    expect(results).toEqual(['inserted'])
    expect(fixed.session.snapshot().document.body).toBe(`${IMPORT}First!\n\n${CAT}Second`)
    expect(fixed.rejected).not.toHaveBeenCalled()
    queue.dispose()
  })
  it('saves two files dropped at one point in drop order', async () => {
    const fixed = twoParagraphs()
    const finish: ((item: MediaItem) => void)[] = []
    const queue = createUploadQueue({ session: fixed.session, current: () => fixed.bridge.current(), onChange() {}, insert: (item, at) => fixed.bridge.insertMediaBefore(item, at),
      media: { list: async () => [], resolve: async () => undefined, upload: () => new Promise(resolve => { finish.push(resolve) }) } })
    queue.add([new File(['x'], 'cat.png', { type: 'image/png' }), new File(['x'], 'dog.png', { type: 'image/png' })], 7, ['cat.png', 'dog.png'])
    finish[0]!(cat)
    await flushPromises()
    parsedOne(fixed)
    await flushPromises()
    finish[1]!({ ...cat, name: 'dog.png' })
    await flushPromises()
    const { body } = projectionFixture('media-upload-two')
    expect(fixed.session.snapshot().document.body).toBe(body)
    expect(body).toBe(`${IMPORT}First\n\n${CAT}#media("dog.png")\n\nSecond`)
    queue.dispose()
  })
  it('maps a drop point read from the shown document to the body while the view waits for the parse', async () => {
    const fixed = twoParagraphs()
    expect(fixed.bridge.rawFromFrame(13)).toBe(13)
    expect(fixed.bridge.insertMediaBefore(cat, 7)).toBe('inserted')
    // The view still shows First and Second, where below Second is 13.
    expect(fixed.bridge.frame.projection.byteLength).toBe(13)
    const at = fixed.bridge.rawFromFrame(13)
    expect(at).toBe(fixed.session.snapshot().document.body.length)
    const queue = createUploadQueue({ session: fixed.session, current: () => fixed.bridge.current(), onChange() {}, insert: (item, offset) => fixed.bridge.insertMediaBefore(item, offset),
      media: { list: async () => [], resolve: async () => undefined, upload: async () => ({ ...cat, name: 'dog.png' }) } })
    queue.add([new File(['x'], 'dog.png', { type: 'image/png' })], at, ['dog.png'])
    await flushPromises()
    parsedOne(fixed)
    await flushPromises()
    expect(fixed.session.snapshot().document.body).toBe(`${IMPORT}First\n\n${CAT}Second\n\n#media("dog.png")\n\n`)
    expect(fixed.bridge.rawFromFrame(5)).toBe(5)
    queue.dispose()
  })
  it('puts a picture dropped above the import right after it, with one import', () => {
    const { body, projection } = projectionFixture('media-upload-one')
    const fixed = fixture(body, projection)
    expect(fixed.bridge.insertMediaBefore({ ...cat, name: 'dog.png' }, 0)).toBe('inserted')
    expect(fixed.session.snapshot().document.body).toBe(`${IMPORT}#media("dog.png")\n\nFirst\n\n${CAT}Second`)
  })
  it('puts a picture dropped above text that comes before the import above that text, moving the import above it', () => {
    const { body, projection } = projectionFixture('media-insert-import-after')
    const fixed = fixture(body, projection)
    expect(fixed.bridge.insertMediaBefore({ ...cat, name: 'dog.png' }, 0)).toBe('inserted')
    const saved = fixed.session.snapshot().document.body
    expect(saved).toBe(`${IMPORT}#media("dog.png")\n\n${body.replace(IMPORT, '')}`)
    expect(saved.indexOf('#import')).toBeLessThan(saved.indexOf('#media'))
  })
  it('maps a point at the own insert of the queue before the new picture', () => {
    const fixed = twoParagraphs()
    expect(fixed.bridge.insertMediaBefore(cat, 7)).toBe('inserted')
    // Before Second in the shown document stays before the picture just added there.
    expect(fixed.bridge.rawFromFrame(7)).toBe(bytes(IMPORT) + 7)
  })
  it('maps a point through two changes the view does not show yet, in order', () => {
    const fixed = twoParagraphs()
    fixed.session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(0, 0), expected: '', insert: 'ab' }], selection: caretAt(0), historyGroup: 'one' })
    fixed.session.closeHistoryGroup()
    // `abFirst\n\nSecond` loses `Second`.
    fixed.session.transact({ baseRevision: 1, origin: 'source', edits: [{ range: range(9, 15), expected: 'Second', insert: '' }], selection: caretAt(9), historyGroup: 'two' })
    expect(fixed.bridge.frame.projection.revision).toBe(0)
    expect(fixed.bridge.rawFromFrame(13)).toBe(9)
  })
  it('keeps a caret the Typst view gives, mapped through the insert', () => {
    const projection: Projection = { revision: 0, mode: 'visual', byteLength: 25, diagnostics: [], nodes: [
      { kind: 'editable', range: range(0, 5), text: 'First' }, { kind: 'opaque', range: range(5, 7), reason: 'unsupported_syntax' },
      { kind: 'opaque', range: range(7, 17), reason: 'unsupported_syntax' }, { kind: 'opaque', range: range(17, 19), reason: 'unsupported_syntax' },
      { kind: 'editable', range: range(19, 25), text: 'Second' }] }
    const fixed = fixture('First\n\n#let x = 1\n\nSecond', projection)
    const seen: RawSelection[] = []
    fixed.session.subscribe(change => seen.push(change.selectionAfter))
    // The Typst caret is inside `#let`; the import adds 28 bytes before it.
    expect(fixed.bridge.insertMediaBefore(cat, 19, caretAt(12))).toBe('inserted')
    expect(seen).toEqual([caretAt(12 + bytes('#import "sakka.typ": media\n\n'))])
    expect(seen[0]).toEqual(caretAt(40))
  })
})

describe('paste with files', () => {
  const picture = () => new File(['x'], 'image.png', { type: 'image/png' })
  function pasteFiles(editor: Editor, files: File[], text = '', html = ''): Event {
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', { value: { getData: (kind: string) => kind === 'text/html' ? html : kind === 'text/plain' ? text : '', files, types: ['Files', 'text/plain', 'text/html'] } })
    editor.view.dom.dispatchEvent(event)
    return event
  }
  function withHandler(body = 'First\n\nSecond') {
    const onPasteFiles = vi.fn(), { projection } = projectionFixture('two-paragraphs')
    return { ...fixture(body, body === 'First\n\nSecond' ? projection : prose(body), { onPasteFiles }), onPasteFiles }
  }

  it('adds files alone after the block holding the caret', () => {
    const { editor, session, onPasteFiles } = withHandler()
    select(editor, 3)
    const files = [picture()]
    expect(pasteFiles(editor, files).defaultPrevented).toBe(true)
    expect(onPasteFiles).toHaveBeenCalledWith(files, 5, '')
    expect(session.snapshot().document.body).toBe('First\n\nSecond')
  })
  it('adds files with a copied image and no text, and ignores the text with them', () => {
    const { editor, session, onPasteFiles } = withHandler()
    select(editor, 10)
    const html = '<meta charset="utf-8"><img src="https://x.org/a.png">', files = [picture()]
    pasteFiles(editor, files, '', html)
    expect(onPasteFiles).toHaveBeenCalledWith(files, 13, html)
    pasteFiles(editor, files, 'caption', html)
    expect(onPasteFiles).toHaveBeenCalledTimes(2)
    expect(session.snapshot().document.body).toBe('First\n\nSecond')
  })
  it('refuses copied HTML over the paste limit with text, without reading it for a picture', () => {
    const { editor, session, onPasteFiles } = withHandler()
    select(editor, 10)
    const parse = vi.spyOn(DOMParser.prototype, 'parseFromString')
    try {
      pasteFiles(editor, [picture()], 'caption', `<img src="https://x.org/a.png"><!--${'x'.repeat(PASTE_LIMITS.maxInputBytes)}-->`)
      expect(parse).not.toHaveBeenCalled()
    } finally { parse.mockRestore() }
    expect(onPasteFiles).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toBe('First\n\nSecond')
  })
  it('pastes a table from a spreadsheet as text, without its picture', () => {
    const { editor, session, onPasteFiles } = withHandler('AB')
    select(editor, 2)
    pasteFiles(editor, [picture()], 'Quarter 1', '<table><tr><td>Quarter 1</td></tr></table>')
    expect(onPasteFiles).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toContain('Quarter 1')
  })
  it('pastes Word text with a picture in it as text, without the picture of the selection', () => {
    const { editor, session, onPasteFiles } = withHandler('AB')
    select(editor, 2)
    pasteFiles(editor, [picture()], 'Hello', '<p>Hello <img src="file:///C:/x/clip_image001.png"></p>')
    expect(onPasteFiles).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toBe('AHelloB')
  })
  it('adds an image copied from a page that gives its address as text', () => {
    const { editor, session, onPasteFiles } = withHandler()
    select(editor, 3)
    const files = [picture()], html = '<img src="https://x.org/a.png">'
    pasteFiles(editor, files, 'https://x.org/a.png', html)
    expect(onPasteFiles).toHaveBeenCalledWith(files, 5, html)
    expect(session.snapshot().document.body).toBe('First\n\nSecond')
  })
  it('adds files alone with the As plain text setting', () => {
    const onPasteFiles = vi.fn(), { body, projection } = projectionFixture('two-paragraphs')
    const { editor } = fixture(body, projection, { onPasteFiles, pasteMode: () => 'plain' })
    select(editor, 3)
    const files = [picture()]
    pasteFiles(editor, files)
    expect(onPasteFiles).toHaveBeenCalledWith(files, 5, '')
  })
  it('a plain paste of files alone adds nothing', () => {
    const { editor, session, onPasteFiles, rejected } = withHandler()
    select(editor, 3)
    editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'v', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }))
    pasteFiles(editor, [picture()])
    expect(onPasteFiles).not.toHaveBeenCalled()
    expect(rejected).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toBe('First\n\nSecond')
  })
  it('adds files pasted into an empty body at its end', () => {
    const { editor, onPasteFiles } = withHandler('')
    const files = [picture()]
    pasteFiles(editor, files)
    expect(onPasteFiles).toHaveBeenCalledWith(files, 0, '')
  })
  it('uploads the pictures and reports the files that are not', async () => {
    const { body, projection } = projectionFixture('two-paragraphs')
    const sent: MediaUpload[] = []
    const media: EditorMediaOperations = { list: async () => [], resolve: async () => undefined, upload: request => { sent.push(request); return new Promise(() => {}) } }
    const notices: string[] = []
    const wrapper = mount(VisualDocument, { props: { session: createSourceSession(documentFixture(body)), projection, preview: { status: 'idle' }, media, onNotice: (text: string) => notices.push(text) }, attachTo: document.body })
    wrappers.push(wrapper)
    await flushPromises()
    const editor = wrapper.get('[role="textbox"]').element as HTMLElement
    const event = new Event('paste', { bubbles: true, cancelable: true })
    const notes = new File(['x'], 'notes.txt', { type: 'text/plain' }), sheet = new File(['x'], 'sheet.xlsx'), shot = picture()
    Object.defineProperty(event, 'clipboardData', { value: { getData: (kind: string) => kind === 'text/html' ? '<img src="https://x.org/a/sunset.jpg">' : '', files: [notes, shot, sheet], types: ['Files'] } })
    editor.dispatchEvent(event)
    await flushPromises()
    expect(notices).toEqual(['notes.txt, sheet.xlsx was not added. Only images and videos can be added here.'])
    expect(sent.map(request => [request.file, request.name])).toEqual([[shot, 'sunset.jpg']])
    expect(wrapper.find('[role="status"] .visual-upload-name').text()).toBe('sunset.jpg')
  })
  it('keeps a placeholder in its place while the view waits for the parse of a change above it', async () => {
    const { body, projection } = projectionFixture('two-paragraphs')
    const session = createSourceSession(documentFixture(body))
    const media: EditorMediaOperations = { list: async () => [], resolve: async () => undefined, upload: () => new Promise(() => {}) }
    const wrapper = mount(VisualDocument, { props: { session, projection, preview: { status: 'idle' }, media }, attachTo: document.body })
    wrappers.push(wrapper)
    await flushPromises()
    const editor = wrapper.get('[role="textbox"]').element as HTMLElement
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', { value: { getData: () => '', files: [picture()], types: ['Files'] } })
    editor.dispatchEvent(event)
    await flushPromises()
    const order = () => [...editor.children].map(child => child.tagName === 'P' ? child.textContent : 'placeholder')
    expect(order()).toEqual(['First', 'placeholder', 'Second'])
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(0, 0), expected: '', insert: 'Intro ' }], selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'external' })
    await flushPromises()
    expect(order()).toEqual(['First', 'placeholder', 'Second'])
    await wrapper.setProps({ projection: { revision: 1, mode: 'visual', byteLength: 19, diagnostics: [], nodes: [{ kind: 'editable', range: range(0, 11), text: 'Intro First' },
      { kind: 'opaque', range: range(11, 13), reason: 'unsupported_syntax' }, { kind: 'editable', range: range(13, 19), text: 'Second' }] } })
    expect(order()).toEqual(['Intro First', 'placeholder', 'Second'])
  })
})

describe('the offset after the caret', () => {
  const twoParagraphs = (body = 'First\n\nSecond') => { const { projection } = projectionFixture('two-paragraphs'); return body === 'First\n\nSecond' ? fixture(body, projection) : fixture(body, prose(body)) }
  it('is the end of the block holding the caret, wherever the caret is in it', () => {
    const { editor, bridge } = twoParagraphs()
    select(editor, 3)
    expect(bridge.afterCaret()).toBe(5)
    select(editor, 10)
    expect(bridge.afterCaret()).toBe(13)
  })
  it('is the end of the body when the body is empty', () => {
    expect(twoParagraphs('').bridge.afterCaret()).toBe(0)
  })
  it('is the end of a selected top-level block', () => {
    const { body, projection } = projectionFixture('media-upload-one')
    const { editor, bridge } = fixture(body, projection)
    let at = -1
    editor.state.doc.forEach((node, offset) => { if (at < 0 && node.type.name === 'sourceMedia') at = offset })
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)))
    expect(bridge.afterCaret()).toBe(projection.nodes.find(node => node.kind === 'editable' && node.role === 'media')!.range.to)
  })
  it('reports nothing refused: asking changes neither the body nor the rejections', () => {
    const { editor, bridge, session, rejected } = twoParagraphs()
    select(editor, 3)
    bridge.afterCaret()
    expect(session.snapshot().document.body).toBe('First\n\nSecond')
    expect(rejected).not.toHaveBeenCalled()
  })
})
