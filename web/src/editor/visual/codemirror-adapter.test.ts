import { afterEach, describe, expect, it } from 'vitest'
import { EditorSelection, EditorState, StateEffect, Transaction, type Extension } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { history, insertNewline, undoDepth } from '@codemirror/commands'
import { createSourceSession } from './source-session'
import { createSourceEditorBridge } from './codemirror-adapter'
import type { DocumentDraft, EditRejected } from './document-types'

const cleanup: (() => void)[] = []
afterEach(() => { cleanup.splice(0).reverse().forEach(destroy => destroy()) })
function draft(body: string): DocumentDraft {
  return { body, frontmatter: { raw: '[post]\r\nunknown = "preserve"', bodySeparator: '\r\n\r\n' },
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
}
function setup(body: string, extra: Extension = []) {
  const session = createSourceSession(draft(body)), rejected: EditRejected[] = []
  const bridge = createSourceEditorBridge(session, error => rejected.push(error))
  const view = new EditorView({ state: EditorState.create({ doc: bridge.doc, extensions: [bridge.extensions, extra] }),
    dispatchTransactions: bridge.dispatchTransactions, parent: document.body })
  bridge.attach(view)
  cleanup.push(() => { bridge.destroy(); view.destroy() })
  return { session, bridge, view, rejected }
}
function composition(view: EditorView, type: 'compositionstart' | 'compositionend', data = '') {
  view.contentDOM.dispatchEvent(new CompositionEvent(type, { bubbles: true, data }))
}
const settled = () => new Promise(resolve => setTimeout(resolve, 70))
function external(session: ReturnType<typeof createSourceSession>, insert: string) {
  const snapshot = session.snapshot()
  return session.transact({ baseRevision: snapshot.revision, origin: 'visual', historyGroup: 'external',
    edits: [{ range: { from: 0, to: 0 }, expected: '', insert }], selection: { anchor: 0, head: 0, affinity: 'after' } })
}

describe('CodeMirror source session bridge', () => {
  it('attaches a derived normalized view without changing mixed-EOL source, header or history', () => {
    const body = 'a\r\n😀é\rb\n'
    const { session, bridge, view } = setup(body)
    bridge.attach(view)
    expect(view.state.doc.toString()).toBe('a\n😀é\nb\n')
    expect(session.snapshot()).toEqual({ revision: 0, document: draft(body) })
    expect(session.undo()).toBeUndefined()
  })

  it('prevalidates and commits source before update listeners can observe a changed editor', () => {
    const { session, view } = setup('a\r\n😀b')
    const observed: string[] = []
    view.dispatch({ effects: StateEffect.appendConfig.of(EditorView.updateListener.of(update => {
      if (update.docChanged) observed.push(session.snapshot().document.body)
    })) })
    view.dispatch({ changes: { from: 4, to: 5, insert: '中' }, selection: { anchor: 5 }, userEvent: 'input.type' })
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: 'a\r\n😀中' } })
    expect(observed).toEqual(['a\r\n😀中'])
    expect(view.state.selection.main.head).toBe(5)
    expect(session.undo()).toMatchObject({ document: { body: 'a\r\n😀b' } })
    expect(view.state.doc.toString()).toBe('a\n😀b')
  })

  it('keeps source Enter as a literal newline and disables independent CodeMirror history', () => {
    const { session, view } = setup('ab', history())
    view.dispatch({ selection: { anchor: 1 } })
    expect(insertNewline(view)).toBe(true)
    expect(session.snapshot().document.body).toBe('a\nb')
    expect(undoDepth(view.state)).toBe(0)
    view.contentDOM.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true, cancelable: true }))
    expect(session.snapshot().document.body).toBe('ab')
    expect(view.state.doc.toString()).toBe('ab')
    const redo = new KeyboardEvent('keydown', { key: 'Z', code: 'KeyZ', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true })
    Object.defineProperty(redo, 'keyCode', { value: 90 })
    view.contentDOM.dispatchEvent(redo)
    expect(session.snapshot().document.body).toBe('a\nb')
  })

  it('retains exact clipboard separators and surrounding raw source in one paste transaction', () => {
    const { session, view } = setup('a\r\nb')
    view.dispatch({ selection: { anchor: 2 } })
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', { value: { getData: () => 'X\r\nY\rZ\n' } })
    view.contentDOM.dispatchEvent(event)
    expect(event.defaultPrevented).toBe(true)
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: 'a\r\nX\r\nY\rZ\nb' } })
    expect(view.state.doc.toString()).toBe('a\nX\nY\nZ\nb')
    expect(session.undo()).toMatchObject({ document: { body: 'a\r\nb' } })
  })

  it('commits multiple selections and replace-all changes against one immutable raw base', () => {
    const { session, view } = setup('a\r\n😀b\rc', EditorState.allowMultipleSelections.of(true))
    view.dispatch({ selection: EditorSelection.create([EditorSelection.range(0, 1), EditorSelection.range(4, 5)], 1) })
    view.dispatch({ ...view.state.replaceSelection('中'), userEvent: 'input.replace.all' })
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: '中\r\n😀中\rc' } })
    expect(view.state.selection.ranges).toHaveLength(2)
    expect(view.state.selection.main.head).toBe(5)
    expect(session.undo()).toMatchObject({ revision: 2, document: { body: 'a\r\n😀b\rc' } })
    expect(session.undo()).toBeUndefined()
  })

  it('commits a constructor dispatch batch atomically as one source transaction', () => {
    const { session, view, bridge } = setup('ab')
    const first = view.state.update({ changes: { from: 0, insert: 'x' } })
    const second = first.state.update({ changes: { from: 3, insert: 'y' }, selection: { anchor: 4 } })
    bridge.dispatchTransactions([first, second], view)
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: 'xaby' } })
    expect(view.state.doc.toString()).toBe('xaby')
    expect(session.undo()).toMatchObject({ document: { body: 'ab' } })
  })

  it('reflects external source and metadata changes and shared undo/redo without a feedback transaction', () => {
    const { session, view } = setup('a\r\nb')
    const patches: [number, number, string][] = []
    view.dispatch({ effects: StateEffect.appendConfig.of(EditorView.updateListener.of(update => {
      update.changes.iterChanges((from, to, _newFrom, _newTo, inserted) => patches.push([from, to, inserted.toString()]))
    })) })
    expect(external(session, '😀')).toMatchObject({ revision: 1 })
    expect(view.state.doc.toString()).toBe('😀a\nb')
    expect(patches).toEqual([[0, 0, '😀']])
    session.transact({ baseRevision: 1, origin: 'metadata', edits: [], envelope: { metadata: { title: 'Changed' } },
      selection: { anchor: 4, head: 4, affinity: 'after' }, historyGroup: 'metadata' })
    expect(session.snapshot().revision).toBe(2)
    expect(patches).toHaveLength(1)
    session.undo(); session.undo()
    expect(view.state.doc.toString()).toBe('a\nb')
    session.redo()
    expect(view.state.doc.toString()).toBe('😀a\nb')
    expect(session.snapshot().revision).toBe(5)
  })

  it('rejects a half-surrogate edit before updating the view or source', () => {
    const { session, view, rejected } = setup('😀')
    const before = session.snapshot()
    view.dispatch({ changes: { from: 1, to: 2, insert: 'a' } })
    expect(rejected).toEqual([{ kind: 'rejected', code: 'invalid_boundary', revision: 0 }])
    expect(view.state.doc.toString()).toBe('😀')
    expect(session.snapshot()).toEqual(before)
    expect(session.undo()).toBeUndefined()
  })

  it('rejects stale prebuilt transactions after an external edit instead of applying them to newer source', () => {
    const { session, bridge, view, rejected } = setup('a')
    const old = view.state.update({ changes: { from: 1, insert: 'x' } })
    external(session, 'b')
    bridge.dispatchTransactions([old], view)
    expect(rejected).toEqual([{ kind: 'rejected', code: 'stale_revision', revision: 1 }])
    expect(session.snapshot().document.body).toBe('ba')
    expect(view.state.doc.toString()).toBe('ba')
  })

  it('retains the native composition buffer and commits composed text as one owned history unit', async () => {
    const { session, view } = setup('a\r\n')
    view.dispatch({ selection: { anchor: 2 } })
    composition(view, 'compositionstart')
    view.dispatch({ changes: { from: 2, insert: 'に' }, selection: { anchor: 3 }, userEvent: 'input.type.compose' })
    view.dispatch({ changes: { from: 2, to: 3, insert: '日本' }, selection: { anchor: 4 }, userEvent: 'input.type.compose' })
    expect(view.state.doc.toString()).toBe('a\n日本')
    expect(session.snapshot()).toMatchObject({ revision: 0, document: { body: 'a\r\n' } })
    composition(view, 'compositionend', '日本')
    await settled()
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: 'a\r\n日本' } })
    expect(session.undo()).toMatchObject({ revision: 2, document: { body: 'a\r\n' } })
    expect(session.undo()).toBeUndefined()
  })

  it('cancels native composition without introducing source changes or history', async () => {
    const { session, view, rejected } = setup('a')
    composition(view, 'compositionstart')
    view.dispatch({ changes: { from: 0, insert: 'に' }, userEvent: 'input.type.compose' })
    view.dispatch({ changes: { from: 0, to: 1, insert: '' }, userEvent: 'input.type.compose' })
    composition(view, 'compositionend')
    await settled()
    expect(session.snapshot()).toEqual({ revision: 0, document: draft('a') })
    expect(session.undo()).toBeUndefined()
    expect(rejected).toEqual([])
  })

  it('defers external projection during composition and rejects its stale commit atomically', async () => {
    const { session, view, rejected } = setup('a')
    composition(view, 'compositionstart')
    view.dispatch({ changes: { from: 0, insert: 'に' }, selection: { anchor: 1 }, userEvent: 'input.type.compose' })
    external(session, 'b')
    expect(view.state.doc.toString()).toBe('にa')
    expect(session.snapshot().document.body).toBe('ba')
    composition(view, 'compositionend', 'に')
    await settled()
    expect(view.state.doc.toString()).toBe('ba')
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: 'ba' } })
    expect(rejected).toEqual([{ kind: 'rejected', code: 'stale_revision', revision: 1 }])
    expect(session.undo()).toMatchObject({ revision: 2, document: { body: 'a' } })
  })

  it('stops reflecting source changes after destroy', () => {
    const { session, view, bridge } = setup('a')
    bridge.destroy(); bridge.destroy()
    external(session, 'b')
    expect(view.state.doc.toString()).toBe('a')
  })

  it('rejects an invalid second range or result cursor without applying a valid first edit', () => {
    const { session, view, rejected } = setup('a😀b')
    view.dispatch({ changes: [{ from: 0, to: 1, insert: 'A' }, { from: 2, to: 3, insert: 'x' }] })
    expect(view.state.doc.toString()).toBe('a😀b')
    expect(session.snapshot()).toEqual({ revision: 0, document: draft('a😀b') })
    view.dispatch({ changes: { from: 0, insert: 'x' }, selection: { anchor: 3 } })
    expect(view.state.doc.toString()).toBe('a😀b')
    expect(session.snapshot().revision).toBe(0)
    expect(rejected.map(error => error.code)).toEqual(['invalid_boundary', 'invalid_boundary'])
  })

  it('keeps explicit history annotations inert when the integration omits CodeMirror history', () => {
    const { session, view } = setup('a')
    view.dispatch({ changes: { from: 1, insert: 'x' }, annotations: Transaction.addToHistory.of(true), filter: false })
    expect(undoDepth(view.state)).toBe(0)
    expect(session.undo()).toMatchObject({ document: { body: 'a' } })
  })

  it('keeps late native composition changes in the single composition commit', async () => {
    const { session, view } = setup('a')
    composition(view, 'compositionstart')
    view.dispatch({ changes: { from: 0, insert: 'に' }, userEvent: 'input.type.compose' })
    composition(view, 'compositionend', '日本')
    view.dispatch({ changes: { from: 0, to: 1, insert: '日本' }, selection: { anchor: 2 }, userEvent: 'input.type.compose' })
    expect(session.snapshot().revision).toBe(0)
    await settled()
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: '日本a' } })
    expect(session.undo()).toMatchObject({ document: { body: 'a' } })
    expect(session.undo()).toBeUndefined()
  })


  it('defers exact source paste until the native composition buffer has committed', async () => {
    const { session, view } = setup('a')
    composition(view, 'compositionstart')
    view.dispatch({ changes: { from: 0, insert: 'に' }, selection: { anchor: 1 }, userEvent: 'input.type.compose' })
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', { value: { files: [], types: ['text/plain'], getData: () => 'X\r\nY\r' } })
    view.contentDOM.dispatchEvent(event)
    expect(view.state.doc.toString()).toBe('にa')
    expect(session.snapshot().revision).toBe(0)
    composition(view, 'compositionend', 'に')
    await settled()
    expect(session.snapshot()).toMatchObject({ revision: 2, document: { body: 'にX\r\nY\ra' } })
    expect(session.undo()).toMatchObject({ document: { body: 'にa' } })
    expect(session.undo()).toMatchObject({ document: { body: 'a' } })
  })


  it('preserves external raw selection affinity through the next source edit and undo', () => {
    const { session, view } = setup('ab')
    session.transact({ baseRevision: 0, origin: 'visual', historyGroup: 'visual',
      edits: [{ range: { from: 1, to: 1 }, expected: '', insert: 'X' }],
      selection: { anchor: 1, head: 1, affinity: 'before' }, selectionAfter: { anchor: 1, head: 1, affinity: 'before' } })
    expect(view.state.selection.main.assoc).toBe(-1)
    view.dispatch({ changes: { from: 1, insert: 'y' }, selection: { anchor: 2 }, userEvent: 'input.type' })
    expect(session.undo()).toMatchObject({ document: { body: 'aXb' }, selectionAfter: { anchor: 1, head: 1, affinity: 'before' } })
    expect(view.state.selection.main.assoc).toBe(-1)
  })

})
