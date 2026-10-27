import { Annotation, ChangeSet, EditorSelection, EditorState, Prec, Text, Transaction,
  type ChangeSpec, type Extension } from '@codemirror/state'
import { EditorView, ViewPlugin, keymap } from '@codemirror/view'
import { createCoordinates } from './source-coordinates'
import type { AppliedTransaction, EditRejected, RawSelection, SourceSession } from './document-types'
import type { RawEdit } from './types'

export interface SourceEditorBridge {
  /** Derived, normalized CodeMirror text; exact source remains in the session. */
  doc: Text
  extensions: Extension
  /** Supply as EditorView's public constructor option. Commits the owner before view.update. */
  dispatchTransactions(transactions: readonly Transaction[], view: EditorView): void
  readonly composing: boolean
  /** Resolves after the final native buffer has committed, or the bridge is destroyed. */
  settled(): Promise<void>
  /** Shared history commands remain inert until native composition has settled. */
  undo(): boolean
  redo(): boolean
  attach(view: EditorView): void
  destroy(): void
}
const clipboardEdits = Annotation.define<{ revision: number; edits: RawEdit[] }>()
type Composition = { base: EditorState; revision: number; changes: ChangeSet }

/** Constructor bridge for the blog source view; never installs an independent history or raw document.
 * The integration must omit CodeMirror's history extension. Explicit addToHistory:true
 * annotations take precedence over extenders when that independent history is installed.
 */
export function createSourceEditorBridge(session: SourceSession, onRejected?: (error: EditRejected) => void): SourceEditorBridge {
  let renderedRevision = session.snapshot().revision
  const doc = viewText(session.snapshot().document.body)
  let activeView: EditorView | undefined, destroyed = false, committing = false, operation = 0
  let composition: Composition | undefined, endTimer: ReturnType<typeof setTimeout> | undefined
  let deferredSelection: RawSelection | undefined
  const pendingPastes: string[] = []
  const settlementWaiters = new Set<() => void>()
  function releaseWaiters() { for (const resolve of settlementWaiters) resolve(); settlementWaiters.clear() }
  const report = (code: EditRejected['code']) => onRejected?.({ kind: 'rejected', revision: session.snapshot().revision, code })

  function synchronize(change?: AppliedTransaction): void {
    if (!activeView || destroyed || composition) return
    const snapshot = session.snapshot(), target = viewText(snapshot.document.body)
    const view = activeView
    let changes: ChangeSpec = minimalViewChange(view.state.doc, target)
    if (change && change.beforeRevision === renderedRevision && change.revision === snapshot.revision) {
      const oldBody = applyRaw(change.document.body, change.inverseEdits)
      const coordinates = createCoordinates(oldBody)
      changes = change.edits.flatMap(edit => {
        const from = boundary(coordinates.rawByteToView(edit.range.from)), to = boundary(coordinates.rawByteToView(edit.range.to))
        const insert = viewText(edit.insert)
        return view.state.doc.sliceString(from, to) === insert.toString() ? [] : [{ from, to, insert }]
      })
    }
    const selected = change?.selectionAfter ?? deferredSelection
    let selection: EditorSelection | undefined
    if (selected) {
      const coordinates = createCoordinates(snapshot.document.body)
      selection = EditorSelection.create([EditorSelection.range(boundary(coordinates.rawByteToView(selected.anchor)),
        boundary(coordinates.rawByteToView(selected.head)), undefined, undefined, selected.affinity === 'before' ? -1 : 1)])
    }
    renderedRevision = snapshot.revision
    deferredSelection = undefined
    const transaction = view.state.update({ changes, selection, filter: false,
      annotations: [Transaction.remote.of(true), Transaction.addToHistory.of(false)] })
    if (transaction.docChanged || transaction.selection) view.update([transaction])
  }
  const unsubscribe = session.subscribe(change => {
    if (destroyed || committing) return
    if (composition) { deferredSelection = { ...change.selectionAfter }; return }
    synchronize(change)
  })

  function commit(base: EditorState, final: EditorState, changes: ChangeSet, origin: 'source' | 'paste',
    historyGroup: string, paste?: { revision: number; edits: RawEdit[] }): AppliedTransaction | undefined {
    const snapshot = session.snapshot()
    if (snapshot.revision !== renderedRevision || (paste && paste.revision !== snapshot.revision)) { report('stale_revision'); return }
    const body = snapshot.document.body
    if (!base.doc.eq(viewText(body))) { report('source_mismatch'); return }
    try {
      const coordinates = createCoordinates(body)
      const edits: RawEdit[] = paste ? structuredClone(paste.edits) : []
      if (!paste) changes.iterChanges((from, to, _newFrom, _newTo, insert) => {
        const start = boundary(coordinates.viewToRawByte(from)), end = boundary(coordinates.viewToRawByte(to))
        const start16 = boundary(coordinates.rawByteToUtf16(start)), end16 = boundary(coordinates.rawByteToUtf16(end))
        edits.push({ range: { from: start, to: end }, expected: body.slice(start16, end16), insert: insert.toString() })
      })
      const bytes = edits.reduce((size, edit) => size + new TextEncoder().encode(edit.insert).length - edit.range.to + edit.range.from,
        new TextEncoder().encode(body).length)
      if (bytes > 4 * 1024 * 1024) { report('limit'); return }
      const resultBody = applyRaw(body, edits), resultCoordinates = createCoordinates(resultBody)
      if (!final.doc.eq(viewText(resultBody))) { report('invalid_boundary'); return }
      const before = base.selection.main, after = final.selection.main
      const selection: RawSelection = { anchor: boundary(coordinates.viewToRawByte(before.anchor)),
        head: boundary(coordinates.viewToRawByte(before.head)), affinity: before.assoc < 0 ? 'before' : 'after' }
      const selectionAfter: RawSelection = { anchor: boundary(resultCoordinates.viewToRawByte(after.anchor)),
        head: boundary(resultCoordinates.viewToRawByte(after.head)), affinity: after.assoc < 0 ? 'before' : 'after' }
      committing = true
      const result = session.transact({ baseRevision: snapshot.revision, origin, edits, selection, selectionAfter, historyGroup })
      if (result.kind === 'rejected') { onRejected?.(result); return }
      renderedRevision = result.revision
      return result
    } catch { report('invalid_boundary'); return }
    finally { committing = false }
  }
  function finishComposition(): void {
    if (endTimer !== undefined) clearTimeout(endTimer)
    endTimer = undefined
    const pending = composition
    composition = undefined
    if (!pending || !activeView || destroyed) { releaseWaiters(); return }
    const changed = !pending.base.doc.eq(activeView.state.doc)
    let accepted = true
    if (pending.revision !== session.snapshot().revision && (changed || pendingPastes.length > 0)) {
      report('stale_revision'); accepted = false
    } else if (changed) accepted = !!commit(pending.base, activeView.state, pending.changes, 'source', `composition:${++operation}`)
    session.closeHistoryGroup()
    synchronize()
    const clipboard = pendingPastes.splice(0)
    if (accepted) for (const text of clipboard) pasteText(activeView, text)
    releaseWaiters()
  }
  function destroy(): void {
    if (destroyed) return
    destroyed = true
    if (endTimer !== undefined) clearTimeout(endTimer)
    composition = undefined
    pendingPastes.length = 0
    activeView = undefined
    unsubscribe()
    session.closeHistoryGroup()
    releaseWaiters()
  }
  function dispatchTransactions(transactions: readonly Transaction[], view: EditorView): void {
    if (destroyed || transactions.length === 0) return
    activeView = view
    let state = view.state, changes = ChangeSet.empty(state.doc.length)
    for (const transaction of transactions) {
      if (transaction.startState !== state) { report('stale_revision'); return }
      changes = changes.compose(transaction.changes)
      state = transaction.state
    }
    if (composition) {
      composition.changes = composition.changes.compose(changes)
      view.update(transactions)
      return
    }
    const last = transactions[transactions.length - 1]!
    const paste = transactions.find(transaction => transaction.annotation(clipboardEdits))?.annotation(clipboardEdits)
    if (paste && transactions.length !== 1) { report('unsupported_edit'); return }
    const origin = paste || last.isUserEvent('input.paste') ? 'paste' : 'source'
    const group = last.isUserEvent('input.type') ? `source-line:${view.state.doc.lineAt(view.state.selection.main.head).from}` : `source-command:${++operation}`
    if (commit(view.state, state, changes, origin, group, paste)) view.update(transactions)
  }
  function pasteText(view: EditorView, text: string): void {
    const snapshot = session.snapshot(), coordinates = createCoordinates(snapshot.document.body)
    try {
      const edits = view.state.selection.ranges.map(range => {
        const from = boundary(coordinates.viewToRawByte(range.from)), to = boundary(coordinates.viewToRawByte(range.to))
        return { range: { from, to }, expected: snapshot.document.body.slice(boundary(coordinates.rawByteToUtf16(from)),
          boundary(coordinates.rawByteToUtf16(to))), insert: text }
      })
      view.dispatch({ ...view.state.replaceSelection(viewText(text)), userEvent: 'input.paste',
        annotations: clipboardEdits.of({ revision: snapshot.revision, edits }) })
    } catch { report('invalid_boundary') }
  }
  const undo = () => !composition && !!session.undo()
  const redo = () => !composition && !!session.redo()
  const extensions: Extension = [
    // Mark ordinary edits as owned, including transactions with filters disabled.
    EditorState.transactionExtender.of(() => ({ annotations: Transaction.addToHistory.of(false) })),
    Prec.highest(keymap.of([
      { key: 'Mod-z', run: () => { undo(); return true } },
      { key: 'Mod-Shift-z', run: () => { redo(); return true } },
      { key: 'Mod-y', run: () => { redo(); return true } },
    ])),
    ViewPlugin.define(view => { activeView = view; return { destroy } }),
    EditorView.domEventObservers({
      compositionstart(_event, view) {
        if (destroyed || composition) return
        session.closeHistoryGroup()
        composition = { base: view.state, revision: renderedRevision, changes: ChangeSet.empty(view.state.doc.length) }
      },
      compositionend() {
        if (destroyed || !composition) return
        if (endTimer !== undefined) clearTimeout(endTimer)
        // CodeMirror flushes desktop mutations in a microtask, and Android's
        // composition observer may flush later. Retain the native buffer through that turn.
        endTimer = setTimeout(finishComposition, 50)
      },
    }),
    Prec.highest(EditorView.domEventHandlers({
      paste(event, view) {
        if (destroyed || !event.clipboardData) return false
        const text = event.clipboardData.getData('text/plain')
        if (composition && endTimer !== undefined) finishComposition()
        // Keep clipboard bytes outside the normalized native composition buffer.
        if (composition) pendingPastes.push(text)
        else pasteText(view, text)
        event.preventDefault()
        return true
      },
    })),
  ]
  return { doc, extensions, dispatchTransactions, undo, redo, get composing() { return !!composition },
    settled: () => composition && !destroyed ? new Promise<void>(resolve => settlementWaiters.add(resolve)) : Promise.resolve(),
    attach(view) { if (destroyed) return; activeView = view; synchronize() }, destroy }
}

function boundary(value: number | { code: string }): number {
  if (typeof value !== 'number') throw new RangeError('Invalid raw source boundary')
  return value
}
function viewText(raw: string): Text { return Text.of(raw.split(/\r\n|\r|\n/)) }
function applyRaw(body: string, edits: RawEdit[]): string {
  const coordinates = createCoordinates(body)
  let result = body
  for (let index = edits.length - 1; index >= 0; index--) {
    const edit = edits[index]!
    const from = boundary(coordinates.rawByteToUtf16(edit.range.from)), to = boundary(coordinates.rawByteToUtf16(edit.range.to))
    result = result.slice(0, from) + edit.insert + result.slice(to)
  }
  return result
}
function minimalViewChange(before: Text, after: Text): ChangeSpec {
  if (before.eq(after)) return []
  const a = Array.from(before.toString()), b = Array.from(after.toString())
  let prefix = 0, suffix = 0
  while (prefix < a.length && prefix < b.length && a[prefix] === b[prefix]) prefix++
  while (suffix < a.length - prefix && suffix < b.length - prefix && a[a.length - suffix - 1] === b[b.length - suffix - 1]) suffix++
  return { from: a.slice(0, prefix).join('').length, to: a.slice(0, a.length - suffix).join('').length,
    insert: b.slice(prefix, b.length - suffix).join('') }
}
