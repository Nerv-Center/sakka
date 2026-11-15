import { afterEach, describe, expect, it } from 'vitest'
import type { Editor } from '@tiptap/core'
import { NodeSelection, TextSelection } from '@tiptap/pm/state'
import { projectionFixture } from './test-projections'
import { bytes, destroyFixtures, fixture, key, prose, range, select, type } from './tiptap-adapter-test-support'
import type { RawSelection } from './document-types'
import type { EditableNode, Projection, ProjectionNode } from './types'

afterEach(destroyFixtures)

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
