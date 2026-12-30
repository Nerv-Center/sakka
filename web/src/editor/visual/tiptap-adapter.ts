import { prepareTableImport } from './table-import'
import { planMediaInsert, type InsertPoint, type MediaInsert } from './media-insert'
import { mediaControls, planMediaChange, planMediaRemove, type MediaChange } from './media-edit'
import { CellSelection } from '@tiptap/pm/tables'
import { parseClipboardTable, TABLE_LIMITS, type ParsedTable } from './clipboard'
import { prepareTableEdit, type TableOperation } from './table-preview'
import { isTable } from './table-projection'
import type { Editor } from '@tiptap/core'
import { modKey } from './shortcut-keys'
import { Fragment, type Node as PMNode } from '@tiptap/pm/model'
import { NodeSelection, Selection, TextSelection, type EditorState, type Transaction } from '@tiptap/pm/state'
import { GapCursor } from '@tiptap/pm/gapcursor'
import { AddMarkStep, RemoveMarkStep } from '@tiptap/pm/transform'
import { advanceLiteralProjection, displayToRaw, planVisualEdit, rawToDisplay } from './projection'
import { present, presentMarks, samePresentation, type VisualBlock, type VisualFrame } from './tiptap-presentation'
import { advanceCommandProjection, applyPlannedEdits } from './tiptap-projection'
import { planRangeEdit, type RangeEdit, type RangePlan } from './range-edit'
import { boundaryEdit, findRun, holdsText, mappedRaw, matchingMarks, pointToRaw, runText, selectionEdit, startOf, target } from './tiptap-range'
import { planUnstyle } from './block-unstyle'
import { planMarkEdit, type MarkEdit } from './mark-edit'
import { overPasteLimit, parseClipboardContent } from './clipboard-content'
import { cleanPaste, planPaste } from './paste-edit'
import { gluesMarker } from './marker-guard'
import { breaksSakkaImport } from './import-guard'
import { closeTransaction, emptyBlockAt, openBlock, selectionIntoOpened } from './paragraph-opening'
import { planSourceCommand, type SourceCommand } from './source-commands'
import { planListBlock } from './list-block'
import { insertionBlock, mapRawOffset, type InsertResult } from './media-uploads'
import { rawBytes } from './raw-text'
import { createHeldInput, type HeldStep, type Placed } from './held-input'
import { heldKey, inputEventStep, plainStroke, replayKey, strokeOf } from './key-replay'
import type { MediaItem } from './editor-host'
import type { AppliedTransaction, DocumentTransaction, EditRejected, RawSelection, SourceSession } from './document-types'
import type { ByteRange, EditableNode, ImportProvenance, MediaNode, Projection, RawEdit, TableSelection, VisualIntent } from './types'
import type { VisualCommand, VisualEditorAdapter, VisualEditorOptions } from './tiptap-adapter-types'

export type { VisualCommand, VisualEditorAdapter, VisualEditorOptions } from './tiptap-adapter-types'

// `held`: the composition started while input was held.
type Composition = { state: EditorState; frame: VisualFrame; revision: number; held: boolean }
type Clip = { text: string; html: string; files: File[] }
type Cached = { body: string; projection: Projection }
type SelectionHint = { raw: RawSelection; anchor: number; head: number; revision: number }

/** Own source first, then dispatch through ProseMirror's public view hook. */
export function attachVisualEditor(editor: Editor, session: SourceSession, getProjection: () => Projection, options: VisualEditorOptions = {}): VisualEditorAdapter {
  const view = editor.view, originalDispatch = view.props.dispatchTransaction!.bind(view)
  const originalEvents = view.props.handleDOMEvents, originalKeydown = view.props.handleKeyDown, originalKeypress = view.props.handleKeyPress
  let frame = present(getProjection(), editor.schema, session.snapshot().document.body, session.snapshot().document.tableSources)
  let destroyed = false, committing = false, sequence = 0, composition: Composition | undefined
  let endTimer: ReturnType<typeof setTimeout> | undefined, pendingSelection: RawSelection | undefined, deferredChange: AppliedTransaction | undefined
  let selectionHint: SelectionHint | undefined
  // Set while editing is off before the first parse and the view was asked for the focus.
  let refocus = false
  // Set by the plain-paste shortcut for the paste the browser fires next.
  let plainPaste = false
  const waiters: (() => void)[] = [], cache: Cached[] = []
  // Waiting for the installed view to reach the session's revision; waiting for held input to be applied.
  const behind: (() => void)[] = [], flushers: (() => void)[] = []
  // The session's revision, read from its changes, and the revision of the last parse installed: a parse is to come while they differ.
  let revision = session.snapshot().revision, parsedRevision = frame.projection.revision
  // The caret the session's last change left.
  let lastSelection: RawSelection | undefined
  // Input that waits for a parse; the step that runs now; whether that step was held again; whether held steps run;
  // whether the host was last told that input is held.
  const held = createHeldInput()
  let running: HeldStep | undefined, deferred = false, replaying = false, heldReported = false
  // Projections with an empty paragraph shown at a gap caret, which the body does not hold; they are never cached.
  const openings = new WeakSet<Projection>()
  // The edits of the session's changes after the installed frame's revision, in order.
  let unshown: { revision: number; edits: readonly RawEdit[] }[] = []
  const holding = () => held.size > 0 || frame.projection.revision !== revision
  const isCurrent = () => !composition && frame.projection.revision === revision && !held.size
  function release() {
    if (isCurrent()) for (const resolve of behind.splice(0)) resolve()
    if (!composition && !held.size) for (const resolve of flushers.splice(0)) resolve()
    reportHeld()
  }
  function reportHeld() { if (heldReported !== held.size > 0) options.onHeldChange?.(heldReported = held.size > 0) }
  const report = (code: EditRejected['code']) => options.onRejected?.({ kind: 'rejected', revision, code })
  /**
   * A refusal of an edit. Refused as stale while a parse is still to come, the step that made it is held until that
   * parse arrives instead. Any other refusal is reported, unless `silent` and stale: the next key retries then.
   */
  function refuse(error: EditRejected, silent = false): void {
    if (error.code === 'stale_revision' && running && parsedRevision !== revision) {
      // A step that runs again stays first in the queue.
      if (!deferred && !replaying) { held.push(running); reportHeld() }
      deferred = true
      return
    }
    if (!silent || error.code !== 'stale_revision') options.onRejected?.(error)
  }
  /** Holds `step` until the view can take it; past the queue's limits it is refused and reported. */
  function hold(step: HeldStep): boolean {
    if (held.push(step)) { reportHeld(); return true }
    report('limit')
    return false
  }
  /** Runs `action` as `step`: its result, or `'held'` when it was refused as stale and `step` waits for the parse. */
  function perform(step: HeldStep, action: () => boolean): boolean | 'held' {
    const outer = running, outerDeferred = deferred
    running = step; deferred = false
    try { const applied = action(); return deferred ? 'held' : applied } finally { running = outer; deferred = outerDeferred }
  }
  /**
   * A command from the host: run now when the view can take it, otherwise held behind the input before it.
   * `planned` is false for Undo and Redo, which change the source and not the view: they wait for held
   * input, not for a parse.
   */
  function input(action: () => boolean, planned = true): boolean {
    if (destroyed) return false
    if (replaying) return action()
    const step: HeldStep = { kind: 'call', run: action }
    return composition || (planned ? holding() : held.size > 0) ? hold(step) : perform(step, action) !== false
  }
  /**
   * Every transaction planned from the view goes to the session here, with the projection it was
   * planned against. One that would leave a kept bold or emphasis marker between two word
   * characters, or break the hidden `sakka.typ` import, is refused, whichever planner made it.
   */
  function transact(transaction: DocumentTransaction, projection: Projection): AppliedTransaction | EditRejected {
    const snapshot = session.snapshot()
    if (gluesMarker(projection, snapshot.document.body, transaction.edits) || breaksSakkaImport(projection, snapshot.document.body, transaction.edits)) return { kind: 'rejected', revision: snapshot.revision, code: 'unsupported_edit' }
    return session.transact(transaction)
  }
  function remember(body: string, projection: Projection) {
    if (openings.has(projection)) return
    const existing = cache.findIndex(entry => entry.body === body)
    if (existing >= 0) cache.splice(existing, 1)
    cache.push({ body, projection })
    while (cache.length > 8 || cache.reduce((sum, entry) => sum + entry.projection.byteLength, 0) > 2 * 1024 * 1024) cache.shift()
  }
  function mappedPosition(raw: number): number | undefined {
    for (const item of frame.runs) { const display = rawToDisplay(item.run, raw); if (display !== undefined) return item.from + display }
    return undefined
  }
  function selection(): RawSelection | undefined {
    const current = editor.state.selection
    if (selectionHint && selectionHint.revision === frame.projection.revision && selectionHint.anchor === current.anchor && selectionHint.head === current.head) return { ...selectionHint.raw }
    const anchor = mappedRaw(frame, current.anchor, current.$anchor.marks()), head = mappedRaw(frame, current.head, current.$head.marks())
    return anchor === undefined || head === undefined ? undefined : { anchor, head, affinity: 'after' }
  }
  function install(next: VisualFrame, selected?: RawSelection): void {
    frame = next
    if (next.projection.revision === revision) unshown = []
    const anchor = selected ? mappedPosition(selected.anchor) : undefined, head = selected ? mappedPosition(selected.head) : undefined
    let transaction = editor.state.tr
    if (!editor.state.doc.eq(next.doc)) transaction = transaction.replaceWith(0, editor.state.doc.content.size, next.doc.content)
    // A range over a whole atom block, such as the one a media change leaves, selects that block.
    const blockSelected = !!selected && selectBlock(transaction, next, selected)
    if (!blockSelected && selected && anchor !== undefined && head !== undefined) transaction = selectRaw(transaction, selected, anchor, head)
    else if (!blockSelected && transaction.docChanged) {
      // A collapsed caret that maps to no run, such as the end of a media call, goes beside the nearest block.
      let placed = false
      if (selected && selected.anchor === selected.head) placed = caretBeside(transaction, next, selected.anchor)
      if (!placed) transaction = transaction.setSelection(TextSelection.near(transaction.doc.resolve(Math.min(editor.state.selection.head, transaction.doc.content.size))))
    }
    // The view shows exactly the frame: Tiptap would otherwise turn a whole-body replacement that leaves one
    // empty heading or quote into a paragraph, which the source does not hold.
    if (transaction.docChanged || transaction.selectionSet) originalDispatch(transaction.setMeta('addToHistory', false).setMeta('preventClearDocument', true))
    // A body holding only pictures or Typst boxes stays editable: a writer selects and deletes them, or types beside them.
    const editable = next.projection.mode === 'visual'
    const turnedOn = editable && !editor.isEditable, wanted = refocus
    if (editor.isEditable !== editable) editor.setEditable(editable, false)
    // The record is for this install only: a later one must not pull focus into the editor.
    refocus = false
    if (turnedOn && wanted) {
      // A writer who moved to another field while the parse was pending keeps that focus.
      const active = view.dom.ownerDocument.activeElement
      if (!active || active === view.dom.ownerDocument.body || view.dom.contains(active)) view.focus()
    }
    // Held input cannot run on a body this view cannot edit, and would surprise the writer once it could.
    if (!editable && held.size) options.onDiscarded?.(held.discard())
    release()
  }
  /**
   * Selects an atom block whole when a raw selection spans exactly its source, in either direction,
   * such as the range a media change leaves. Returns false, leaving the selection alone, otherwise.
   */
  function selectBlock(transaction: Transaction, next: VisualFrame, raw: RawSelection): boolean {
    if (raw.anchor === raw.head) return false
    const from = Math.min(raw.anchor, raw.head), to = Math.max(raw.anchor, raw.head)
    const entry = next.blocks.find(block => block.source.from === from && block.source.to === to)
    if (!entry || !transaction.doc.nodeAt(entry.from)?.isAtom) return false
    transaction.setSelection(NodeSelection.create(transaction.doc, entry.from))
    selectionHint = undefined
    return true
  }
  /**
   * Places a raw caret that maps to no run:
   * - inside a block's source: the block selected whole when it is an atom, else the start of its first run;
   * - otherwise the start of the first run in the first block that starts at or after the caret;
   * - otherwise the block that ends at or before it: selected whole when it is an atom, else the end of its last run.
   * Returns false, leaving the selection alone, when none of these applies: no block holds the caret
   * (or the one that does is not an atom and has no run), no later block has a run, and no block ends
   * at or before the caret, or the last one that does is not an atom and has no run.
   */
  function caretBeside(transaction: Transaction, next: VisualFrame, raw: number): boolean {
    const runIn = (block: VisualBlock) => next.runs.find(item => item.from >= block.from && item.to <= block.to)
    const containing = next.blocks.find(block => block.source.from <= raw && raw < block.source.to)
    if (containing) {
      if (transaction.doc.nodeAt(containing.from)?.isAtom) { transaction.setSelection(NodeSelection.create(transaction.doc, containing.from)); selectionHint = undefined; return true }
      const first = runIn(containing)
      if (first) { transaction.setSelection(TextSelection.create(transaction.doc, first.from)); selectionHint = undefined; return true }
    }
    const following = next.blocks.find(block => block.source.from >= raw)
    const run = following && runIn(following)
    if (run) transaction.setSelection(TextSelection.create(transaction.doc, run.from))
    else {
      const previous = [...next.blocks].reverse().find(block => block.source.to <= raw)
      if (!previous) return false
      if (transaction.doc.nodeAt(previous.from)?.isAtom) transaction.setSelection(NodeSelection.create(transaction.doc, previous.from))
      else {
        const last = [...next.runs].reverse().find(item => item.from >= previous.from && item.to <= previous.to)
        if (!last) return false
        transaction.setSelection(TextSelection.create(transaction.doc, last.to))
      }
    }
    selectionHint = undefined
    return true
  }
  function selectRaw(transaction: Transaction, raw: RawSelection, anchor: number, head: number): Transaction {
    transaction.setSelection(TextSelection.create(transaction.doc, anchor, head))
    // A link's inner and outer carets share a PM position; retain raw provenance.
    selectionHint = { raw: { ...raw }, anchor, head, revision: frame.projection.revision }
    if (anchor === head) {
      const item = frame.runs.find(item => rawToDisplay(item.run, raw.anchor) !== undefined)
      if (item) transaction.setStoredMarks(presentMarks(item.run.marks, editor.schema))
    }
    return transaction
  }
  function updateProjection(): boolean {
    if (destroyed || composition) return false
    const snapshot = session.snapshot(), projection = getProjection()
    if (projection.revision !== snapshot.revision || projection.revision < frame.projection.revision) return false
    const selected = pendingSelection ?? selection(); pendingSelection = undefined
    parsedRevision = projection.revision
    install(present(projection, editor.schema, snapshot.document.body, snapshot.document.tableSources), selected)
    remember(snapshot.document.body, frame.projection)
    drain()
    return true
  }
  /** A change the view did not make: drawn from the parse, or from the cache when it returns to a body seen before. Until then input is held. */
  function synchronize(change: AppliedTransaction): void {
    pendingSelection = change.selectionAfter
    if (composition) { deferredChange = change; return }
    if (updateProjection()) return
    const cached = cache.find(entry => entry.body === change.document.body)
    if (!cached) return
    install(present({ ...cached.projection, revision: change.revision }, editor.schema, change.document.body, change.document.tableSources), pendingSelection)
    pendingSelection = undefined
    drain()
  }
  const unsubscribe = session.subscribe(change => {
    if (destroyed) return
    revision = change.revision; lastSelection = change.selectionAfter
    unshown.push({ revision: change.revision, edits: change.edits })
    held.changed(change.revision, change.edits)
    if (!committing) synchronize(change)
  })
  /** Runs held steps in order while the view can take them: its frame is at the session's revision and no composition runs. */
  function drain(): void {
    if (replaying) return
    replaying = true
    try {
      while (held.size && !destroyed && !composition && frame.projection.revision === revision) {
        const step = held.peek()!
        running = step; deferred = false
        try { replay(step) } catch (error) { held.shift(); throw error }
        // Refused as stale again: it stays first until the next parse.
        if (deferred) break
        held.shift()
      }
    } finally { replaying = false; running = undefined; deferred = false }
    release()
  }
  function replay(step: HeldStep): void {
    if (step.kind === 'text') view.dispatch(editor.state.tr.insertText(step.text))
    else if (step.kind === 'key') replayKey(view, step.stroke)
    else if (step.kind === 'paste') pasteClip(step, step.plain)
    else if (step.kind === 'select') restoreRaw(held.place(step.at))
    else step.run()
  }
  /** Selects raw `selected` of the installed frame: an atom block whole when it spans exactly its source, else its text, else the caret beside the nearest block. */
  function restoreRaw(selected: RawSelection): boolean {
    const transaction = editor.state.tr
    if (selectBlock(transaction, frame, selected)) { originalDispatch(transaction); return true }
    const anchor = mappedPosition(selected.anchor), head = mappedPosition(selected.head)
    if (anchor !== undefined && head !== undefined) { originalDispatch(selectRaw(transaction, selected, anchor, head)); return true }
    if (selected.anchor !== selected.head || !caretBeside(transaction, frame, selected.head)) return false
    originalDispatch(transaction)
    return true
  }
  /** The view's selection as offsets in the session's body: a top-level block selected whole is its source. */
  function placedSelection(): Placed | undefined {
    const selected = editor.state.selection
    let raw: RawSelection | undefined
    if (selected instanceof NodeSelection && selected.$from.depth === 0) {
      const block = frame.blocks.find(entry => entry.from === selected.from)
      raw = block && { anchor: block.source.from, head: block.source.to, affinity: 'after' }
    } else raw = selection()
    return raw && { anchor: rawFromFrame(raw.anchor), head: rawFromFrame(raw.head), revision }
  }
  /**
   * A transaction the view makes while input is held. A selection, such as a click, is shown and held; a cut is
   * held as the selection and a Delete, after the browser has copied what the view shows. Any other change to the
   * text is not applied: the view leaves only typing, keys and pastes to the browser then, and holds those.
   */
  function holdTransaction(transaction: Transaction): void {
    if (transaction.getMeta('uiEvent') === 'cut') {
      const at = placedSelection()
      if (at) hold({ kind: 'select', at })
      hold({ kind: 'key', stroke: plainStroke('Delete'), edits: true })
      return
    }
    if (transaction.docChanged) { report('unsupported_edit'); view.updateState(view.state); return }
    selectionHint = undefined
    originalDispatch(transaction.setMeta('addToHistory', false))
    const at = placedSelection()
    if (at) hold({ kind: 'select', at })
  }
  function rawFromFrame(offset: number): number {
    const revision = frame.projection.revision
    unshown = unshown.filter(change => change.revision > revision)
    return unshown.reduce((at, change) => mapRawOffset(at, change.edits, 'before'), offset)
  }

  function commit(intent: VisualIntent, transaction: Transaction | undefined, before = frame): boolean {
    const snapshot = session.snapshot()
    const planned = planVisualEdit(before.projection, intent, snapshot)
    if ('kind' in planned) { refuse(planned); return false }
    const commandProjection = intent.kind === 'replace' ? undefined : advanceCommandProjection(before.projection, intent, planned.edits, snapshot.revision + 1, snapshot.document.body)
    if (intent.kind !== 'replace' && !commandProjection) { report('unsupported_edit'); return false }
    const commandFrame = commandProjection ? present(commandProjection, editor.schema, applyPlannedEdits(snapshot.document.body, planned.edits), snapshot.document.tableSources) : undefined
    if (commandFrame && transaction && !samePresentation(commandFrame.doc, transaction.doc)) { report('unsupported_edit'); return false }
    remember(snapshot.document.body, before.projection)
    committing = true
    let change: AppliedTransaction
    try {
      const result = transact(planned, before.projection)
      if (result.kind === 'rejected') { refuse(result); return false }
      change = result
    } finally { committing = false }
    const advanced = commandProjection ? { ...commandProjection, revision: change.revision } : advanceLiteralProjection(before.projection, change)
    if (!('kind' in advanced)) {
      frame = commandFrame ? { ...commandFrame, projection: { ...commandFrame.projection, revision: change.revision } } : present(advanced, editor.schema, change.document.body, change.document.tableSources)
      release()
      remember(change.document.body, frame.projection)
      if (transaction) {
        if (!transaction.doc.eq(frame.doc)) {
          const { anchor, head } = transaction.selection
          transaction.replaceWith(0, transaction.doc.content.size, frame.doc.content)
          transaction.setSelection(TextSelection.create(transaction.doc, anchor, head))
        }
        originalDispatch(transaction.setMeta('addToHistory', false))
      } else install(frame, change.selectionAfter)
    } else {
      // The parse draws this edit; the view keeps the frame until then and holds the input that follows.
      pendingSelection = change.selectionAfter
      if (transaction) view.updateState(view.state)
    }
    return true
  }
  function literalTransaction(base: EditorState, next: PMNode, selectedFrame: VisualFrame, historyGroup?: string): VisualIntent | undefined {
    let from = base.doc.content.findDiffStart(next.content)
    if (from === null) return undefined
    const ends = base.doc.content.findDiffEnd(next.content)
    if (!ends) return undefined
    let to = ends.a, newTo = ends.b
    const overlap = from - Math.min(to, newTo)
    if (overlap > 0) { to += overlap; newTo += overlap }
    const marks = base.selection.empty && base.selection.head === from && base.storedMarks ? base.storedMarks : base.doc.resolve(from).marks()
    let item = findRun(selectedFrame, from, to, marks)
    if (!item) return undefined
    // A shared high surrogate can be the diff prefix; include the whole scalar.
    if (displayToRaw(item.run, from-item.from) === undefined && from > item.from) from--
    if (displayToRaw(item.run, to-item.from) === undefined && to < item.to) { to++; newTo++ }
    item = findRun(selectedFrame, from, to, marks)
    if (!item) return undefined
    const content = next.slice(from, newTo).content
    let text = '', valid = true
    content.forEach(node => { if (!node.isText) valid = false; else text += node.text })
    if (!valid) return undefined
    if (text && !matchingMarks(item, marks)) return undefined
    const expected = base.tr.replaceWith(from, to, text ? editor.schema.text(text, marks) : Fragment.empty).doc
    if (!expected.eq(next)) return undefined
    return { kind: 'replace', text, ...target(item, from, to), historyGroup: historyGroup ?? `visual-block:${item.block.range.from}` }
  }
  /** Apply a planned source edit and show its local projection until the parser catches up. */
  function commitPlan(plan: RangePlan): boolean {
    const snapshot = session.snapshot()
    session.closeHistoryGroup(); remember(snapshot.document.body, frame.projection)
    committing = true
    let change: AppliedTransaction
    try {
      const result = transact(plan.transaction, frame.projection)
      if (result.kind === 'rejected') { refuse(result); return false }
      change = result
    } finally { committing = false; session.closeHistoryGroup() }
    install(present({ ...plan.projection, revision: change.revision }, editor.schema, change.document.body, change.document.tableSources), change.selectionAfter)
    remember(change.document.body, frame.projection)
    return true
  }
  /** A block built locally is stale until its parse arrives: the step is held until then, or the next key retries. */
  function commitRange(edit: RangeEdit): boolean {
    const plan = planRangeEdit(frame.projection, edit, session.snapshot())
    if ('kind' in plan) { refuse(plan, true); return false }
    return commitPlan(plan)
  }
  /** Bold or italic over PM positions [from, to), which may cross runs and blocks; a stale refusal is handled as for range edits. */
  function format(mark: MarkEdit['mark'], action: MarkEdit['action'], from: number, to: number): boolean {
    // Without selected text there is nothing to format: no edit and no message.
    if (!holdsText(editor.state.doc, from, to)) return false
    const rawFrom = pointToRaw(frame, from, 'start'), rawTo = pointToRaw(frame, to, 'end')
    if (rawFrom === undefined || rawTo === undefined || rawFrom >= rawTo) { report('unsupported_edit'); return false }
    const forward = editor.state.selection.anchor <= editor.state.selection.head
    const plan = planMarkEdit(frame.projection, { from: rawFrom, to: rawTo, mark, action, historyGroup: `visual-command:${++sequence}`,
      selection: { anchor: forward ? rawFrom : rawTo, head: forward ? rawTo : rawFrom, affinity: 'after' } }, session.snapshot())
    if ('kind' in plan) { refuse(plan, true); return false }
    return commitPlan(plan)
  }
  /** Pastes into a table cell as table content when the selection is in a table, otherwise as text. */
  function pasteClip(clip: Clip, plain: boolean): void {
    if (!tableSelection()) { paste(clip, plain); return }
    const parsed = parseClipboardTable({ text: clip.text, html: clip.html }, TABLE_LIMITS)
    if ('kind' in parsed) report(parsed.code === 'limit' ? 'limit' : 'unsupported_edit')
    else applyTable({ kind: 'paste', input: parsed })
  }
  /**
   * Paste clipboard text or HTML over the selection as one undo step; a stale refusal is handled as for range edits.
   * Files go to `onPasteFiles` instead, unless the paste is plain or they come with text: with no text, or with a
   * copied image whose HTML holds no text, such as the address a browser adds. Word and Excel put a picture of the
   * copied selection next to its text and HTML, which may hold pictures of its own; that pastes as text. At a gap
   * caret the text goes into a paragraph of its own there, as typed text does.
   */
  function paste({ files, text, html }: Clip, plain: boolean): void {
    if (!plain && files.length && (!text.trim() || copiedImage(html))) {
      pasteFiles(files, html)
      return
    }
    const parsed = parseClipboardContent({ text, html }, plain || options.pasteMode?.() === 'plain' ? 'plain' : 'formatted')
    // Blank text pastes nothing.
    if ('kind' in parsed) { if (parsed.code === 'limit') report('limit'); return }
    // Control characters alone leave nothing to paste.
    if (cleanPaste(parsed)?.length === 0) return
    synchronizeDOMSelection()
    const selected = editor.state.selection
    let target = frame.projection, from: number | undefined, to: number | undefined
    if (selected instanceof GapCursor) {
      const opened = gapOpening(selected.from)
      if (opened) { target = opened.frame.projection; from = to = opened.at }
    } else {
      // A caret maps as typing there would, so a link or mark edge keeps the side the editor shows.
      const caret = selected.empty ? selection() : undefined
      from = caret ? caret.head : pointToRaw(frame, selected.from, 'start'); to = caret ? caret.head : pointToRaw(frame, selected.to, 'end')
    }
    if (from === undefined || to === undefined || from > to) { report('unsupported_edit'); return }
    const forward = selected.anchor <= selected.head
    const plan = planPaste(target, { from, to }, parsed, session.snapshot(), { anchor: forward ? from : to, head: forward ? to : from, affinity: 'after' }, `visual-paste:${++sequence}`)
    if ('kind' in plan) { refuse(plan, true); return }
    commitPlan(plan)
  }
  /** Whether clipboard HTML is an image and nothing else: it holds an `<img>` and its body has no text. */
  function copiedImage(html: string): boolean {
    if (!html || overPasteLimit(html)) return false
    const parsed = new DOMParser().parseFromString(html, 'text/html')
    return !!parsed.querySelector('img') && !parsed.body.textContent?.trim()
  }
  /**
   * The offset in the session's body after the top-level block holding the caret, where files added at the
   * caret go; the end of an empty document; undefined, reported as an edit that needs Typst, when no block holds
   * the caret. The block is found in the installed frame, and its end is mapped through the changes the frame
   * does not show yet. It reads the view's own selection and does not synchronize the DOM selection: a paste
   * does that first, but a caller that has just given focus back to the editor must not, because the browser can
   * put the DOM caret at the start of the editor then, and a synchronization would move the caret to the first block.
   */
  function afterCaret(): number | undefined {
    const projection = frame.projection, selected = editor.state.selection
    let at: number | undefined
    if (projection.byteLength === 0) at = 0
    else if (selected instanceof NodeSelection && selected.$from.depth === 0) {
      const block = frame.blocks.find(entry => entry.from === selected.from)
      at = block && projection.nodes[block.node]?.range.to
    } else {
      const head = selection()?.head
      const holds = (node: { range: ByteRange }) => head !== undefined && node.range.from <= head && head <= node.range.to
      at = (projection.nodes.find(node => node.kind === 'editable' && holds(node)) ?? projection.nodes.find(holds))?.range.to
    }
    if (at === undefined) { report('unsupported_edit'); return undefined }
    return rawFromFrame(at)
  }
  /** Hands pasted files to the host with the raw offset after the top-level block holding the caret. */
  function pasteFiles(files: File[], html: string): void {
    if (!options.onPasteFiles) return
    synchronizeDOMSelection()
    const at = afterCaret()
    if (at !== undefined) options.onPasteFiles(files, at, html)
  }
  function dispatch(transaction: Transaction): void {
    if (destroyed) return
    if (!transaction.before.eq(editor.state.doc)) { report('stale_revision'); return }
    if (!replaying && !composition && holding() && (transaction.docChanged || transaction.selectionSet)) { holdTransaction(transaction); return }
    if (transaction.selectionSet) selectionHint = undefined
    if (!composition && transaction.docChanged && editor.state.selection instanceof GapCursor && typeAtGap(editor.state.selection.from, transaction)) return
    // Deleting a selection can set stored marks; a selection across runs or blocks goes to the range planner first.
    const range =!composition && transaction.docChanged ? selectionEdit(frame, editor.state, transaction, `visual-range:${sequence + 1}`) : undefined
    if (range) {
      sequence++
      // Text typed over the selection is held as that text when it must wait; a key's edit is held as the key.
      const typed = replaying ? '' : runText(range.content)
      if ((typed ? perform({ kind: 'text', text: typed }, () => commitRange(range)) : commitRange(range)) !== true) view.updateState(view.state)
      return
    }
    // The editor's own shortcuts set stored marks at a caret, which formats no text.
    if (!composition && transaction.storedMarksSet && transaction.storedMarks?.length) { if (transaction.docChanged) report('unsupported_edit'); return }
    if (composition || !transaction.docChanged) { originalDispatch(transaction.setMeta('addToHistory', false)); return }
    const steps = transaction.steps, adding = steps.every(step => step instanceof AddMarkStep)
    if (adding || steps.every(step => step instanceof RemoveMarkStep)) {
      const name = (steps[0] as AddMarkStep | RemoveMarkStep).mark.type.name
      if ((name === 'bold' || name === 'italic') && steps.every(step => (step as AddMarkStep | RemoveMarkStep).mark.type.name === name)) {
        const ranges = steps as (AddMarkStep | RemoveMarkStep)[]
        format(name === 'bold' ? 'strong' : 'emphasis', adding ? 'add' : 'remove', Math.min(...ranges.map(step => step.from)), Math.max(...ranges.map(step => step.to)))
        return
      }
    }
    const step = transaction.steps.length === 1 ? transaction.steps[0] : undefined
    if (step instanceof AddMarkStep || step instanceof RemoveMarkStep) {
      const item = findRun(frame, step.from, step.to)
      const name = step.mark.type.name
      if (item && name === 'code') {
        commit({ kind: 'inlineMark', mark: 'code', action: step instanceof AddMarkStep ? 'add' : 'remove', ...target(item, step.from, step.to) }, transaction)
        return
      }
    }
    const intent = literalTransaction(editor.state, transaction.doc, frame)
    if (!intent) { report('unsupported_edit'); view.updateState(view.state); return }
    if (!commit(intent, transaction)) view.updateState(view.state)
  }
  /**
   * The frame with an empty paragraph at the gap caret at `position` beside a picture, Typst block or rule, and
   * the raw offset it stands at: before the next block's line, or at the body's end. The planners write the
   * paragraph breaks around it once text goes into it; until then the body does not hold it.
   */
  function gapOpening(position: number): { frame: VisualFrame; at: number } | undefined {
    const projection = frame.projection
    if (projection.mode !== 'visual' || projection.revision !== revision) return undefined
    const snapshot = session.snapshot(), raw = rawBytes(snapshot.document.body), next = frame.blocks.find(block => block.from === position)
    let at: number, index: number
    if (next) {
      at = next.source.from
      while (at > 0 && (raw[at - 1] === 32 || raw[at - 1] === 9)) at--
      if (at > 0 && raw[at - 1] !== 10 && raw[at - 1] !== 13) at = next.source.from
      index = next.node
    } else if (position === editor.state.doc.content.size) { at = raw.length; index = projection.nodes.length }
    else return undefined
    const empty: EditableNode = { kind: 'editable', range: { from: at, to: at }, text: '' }
    const opened = present({ ...projection, nodes: [...projection.nodes.slice(0, index), empty, ...projection.nodes.slice(index)] },
      editor.schema, snapshot.document.body, snapshot.document.tableSources)
    // The frame holds its own copy of the projection, which is the one the cache would be given.
    openings.add(opened.projection)
    return { frame: opened, at }
  }
  /** Text typed at a gap caret starts a paragraph of its own there. False when the transaction is not plain text typed there, which leaves it to the other paths. */
  function typeAtGap(position: number, transaction: Transaction): boolean {
    const opened = gapOpening(position)
    if (!opened) return false
    const inserted = editor.state.tr.insert(position, editor.schema.nodes.paragraph!.create())
    const base = editor.state.apply(inserted.setSelection(TextSelection.create(inserted.doc, position + 1)))
    const intent = literalTransaction(base, transaction.doc, opened.frame)
    if (intent?.kind !== 'replace' || !intent.text) return false
    if (!commit(intent, transaction, opened.frame)) view.updateState(view.state)
    return true
  }
  /** Enter at a gap caret shows the empty paragraph typing there writes into, with the caret in it. */
  function openGap(position: number): void {
    const opened = gapOpening(position)
    if (!opened) { report('unsupported_edit'); return }
    install(opened.frame)
    originalDispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, position + 1)).setMeta('addToHistory', false))
  }
  function synchronizeDOMSelection(): void {
    // A held step runs at the editor's selection, which the steps before it set.
    if (replaying) return
    // Native navigation can precede the browser's deferred selectionchange event.
    const selected = view.dom.ownerDocument.getSelection()
    if (!view.hasFocus() || !selected?.anchorNode || !selected.focusNode
      || !view.dom.contains(selected.anchorNode) || !view.dom.contains(selected.focusNode)) return
    const anchor = view.posAtDOM(selected.anchorNode, selected.anchorOffset), head = view.posAtDOM(selected.focusNode, selected.focusOffset)
    if (anchor === editor.state.selection.anchor && head === editor.state.selection.head) return
    const $anchor = editor.state.doc.resolve(anchor), $head = editor.state.doc.resolve(head)
    if (!$anchor.parent.inlineContent || !$head.parent.inlineContent) return
    selectionHint = undefined
    originalDispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, anchor, head)).setMeta('addToHistory', false))
  }
  function run(command: VisualCommand): boolean {
    if (destroyed || composition) return false
    const selected = editor.state.selection
    if (command.kind === 'inlineMark' && command.mark !== 'code') return format(command.mark, command.action, selected.from, selected.to)
    if (command.kind === 'heading' && command.level === 0) {
      const block = frame.blocks.find(entry => entry.from < selected.from && selected.to < entry.to), node = block && frame.projection.nodes[block.node]
      if (node?.kind === 'editable' && node.role === 'heading') return unstyle(block!.node, selection())
    }
    const item = findRun(frame, selected.from, selected.to)
    if (!item) { report('unsupported_edit'); return false }
    if (item.table && command.kind === 'paragraph') command = { kind: 'break' }
    let transaction: Transaction | undefined = editor.state.tr
    // Paragraph structure and its caret come from the proved source transformation.
    if (command.kind === 'paragraph') transaction = undefined
    else if (command.kind === 'break') {
      transaction = transaction.replaceWith(selected.from, selected.to, editor.schema.nodes.hardBreak!.create(null, null, presentMarks(item.run.marks, editor.schema)))
      transaction.setSelection(TextSelection.create(transaction.doc, selected.from+1))
    } else if (command.kind === 'heading') transaction = transaction.setBlockType(selected.from, selected.to, editor.schema.nodes[command.level ? 'heading' : 'paragraph']!, command.level ? { level: command.level } : null)
    else if (command.kind === 'inlineMark') {
      const mark = editor.schema.marks.code!.create()
      transaction = command.action === 'add' ? transaction.addMark(selected.from, selected.to, mark) : transaction.removeMark(selected.from, selected.to, mark)
    } else if (command.kind === 'link') transaction = transaction.addMark(selected.from, selected.to, editor.schema.marks.link!.create({ href: command.href }))
    session.closeHistoryGroup()
    const accepted = commit({ ...command, ...target(item, selected.anchor, selected.head), historyGroup: `visual-command:${++sequence}` }, transaction)
    session.closeHistoryGroup()
    return accepted
  }
  function selectedText(): string {
    const selected = editor.state.selection
    return editor.state.doc.textBetween(selected.from, selected.to, '\n')
  }
  /**
   * Replaces the selection with `text` when that differs from the selected text, then links it. The link is
   * planned against the parse of the new text, so it is held right after this step and runs once that parse arrives.
   */
  function link(href: string, text: string): boolean {
    if (text === selectedText()) return run({ kind: 'link', href })
    const selected = selection(), changed = revision
    if (!selected) { report('unsupported_edit'); return false }
    view.dispatch(editor.state.tr.insertText(text))
    if (revision === changed || !lastSelection) return false
    const at: Placed = { anchor: Math.min(selected.anchor, selected.head), head: lastSelection.head, revision }
    const linkText = () => {
      if (!restoreRaw(held.place(at))) { report('unsupported_edit'); return false }
      return run({ kind: 'link', href })
    }
    held.insert(replaying ? 1 : 0, { kind: 'call', run: linkText }); reportHeld()
    return true
  }
  function tableSelection(block?: number): TableSelection | undefined {
    const selected = editor.state.selection
    const position = selected instanceof CellSelection ? selected.$headCell.pos+2 : selected.head
    const item = findRun(frame, position, position), locator = item?.table
    const index = block ?? locator?.block
    if (index === undefined) return undefined
    const node = frame.projection.nodes[index]
    if (!node || !isTable(node)) return undefined
    const cell = locator?.block === index ? locator.cell : 0
    return { revision: frame.projection.revision, node, row: Math.floor(cell/node.table.columns), column: cell % node.table.columns }
  }
  function applyTable(operation: TableOperation, block?: number): boolean {
    if (destroyed || composition) return false
    const selected = tableSelection(block)
    if (!selected) { report('unsupported_edit'); return false }
    const snapshot = session.snapshot(), prepared = prepareTableEdit(frame.projection, selected, operation, snapshot)
    if ('kind' in prepared) { refuse(prepared); return false }
    const priorSelection = selection()
    if (priorSelection) prepared.transaction.selection = priorSelection
    if (operation.kind === 'command' && ['style', 'header'].includes(operation.command.kind)) delete prepared.transaction.selectionAfter
    session.closeHistoryGroup(); remember(snapshot.document.body, frame.projection)
    committing = true
    let change: AppliedTransaction
    try {
      const result = transact(prepared.transaction, frame.projection)
      if (result.kind === 'rejected') { refuse(result); return false }
      change = result
    } finally { committing = false; session.closeHistoryGroup() }
    const projection = { ...prepared.projection, revision: change.revision }
    install(present(projection, editor.schema, change.document.body, change.document.tableSources), change.selectionAfter)
    remember(change.document.body, frame.projection)
    return true
  }
  function importTable(input: ParsedTable, provenance?: ImportProvenance): boolean {
    if (destroyed || composition) return false
    const priorSelection = selection()
    if (!priorSelection) { report('unsupported_edit'); return false }
    const snapshot = session.snapshot(), prepared = prepareTableImport(frame.projection, input, provenance, snapshot, priorSelection)
    if ('kind' in prepared) { refuse(prepared); return false }
    session.closeHistoryGroup(); remember(snapshot.document.body, frame.projection)
    committing = true
    let change: AppliedTransaction
    try {
      const result = transact(prepared.transaction, frame.projection)
      if (result.kind === 'rejected') { refuse(result); return false }
      change = result
    } finally { committing = false; session.closeHistoryGroup() }
    install(present({ ...prepared.projection, revision: change.revision }, editor.schema, change.document.body, change.document.tableSources), change.selectionAfter)
    remember(change.document.body, frame.projection)
    return true
  }
  /**
   * Insert a media call as its own block at the caret. No local projection is built for it: the session's
   * subscription keeps the planned caret pending and installs the parsed projection when it arrives.
   */
  function insertMedia(insert: MediaInsert): boolean {
    if (destroyed || composition) return false
    // A selected top-level block, such as a picture or a Typst block, takes the insert right after it.
    const selected = editor.state.selection
    let point: InsertPoint
    if (selected instanceof NodeSelection && selected.$from.depth === 0) {
      const block = frame.blocks.find(entry => entry.from === selected.from)
      if (!block) { report('unsupported_edit'); return false }
      point = { kind: 'before', block: block.node + 1 }
    } else {
      const priorSelection = selection()
      if (!priorSelection) { report('unsupported_edit'); return false }
      point = { kind: 'caret', selection: priorSelection }
    }
    return transactOutside(planMediaInsert(frame.projection, insert, point, session.snapshot()))
  }
  function insertMediaBefore(item: MediaItem, at: number, given?: RawSelection): InsertResult {
    if (destroyed) return 'refused'
    if (composition || holding()) return 'retry'
    const snapshot = session.snapshot(), block = insertionBlock(frame.projection, rawBytes(snapshot.document.body), at)
    const plan = planMediaInsert(frame.projection, { call: 'media', name: item.name }, { kind: 'before', block }, snapshot)
    if ('kind' in plan) { if (plan.code === 'stale_revision') return 'retry'; options.onRejected?.(plan); return 'refused' }
    // An upload finishing in the background leaves the writer's selection where it was.
    const writer = given ?? selection()
    if (writer) plan.selectionAfter = { anchor: mapRawOffset(writer.anchor, plan.edits, 'after'), head: mapRawOffset(writer.head, plan.edits, 'after'), affinity: writer.affinity }
    return transactOutside(plan) ? 'inserted' : 'refused'
  }
  function changeMedia(block: number, change: MediaChange): boolean {
    if (destroyed || composition) return false
    return transactOutside(planMediaChange(frame.projection, block, change, session.snapshot()))
  }
  function removeMedia(block: number): boolean {
    if (destroyed || composition) return false
    return transactOutside(planMediaRemove(frame.projection, block, session.snapshot()))
  }
  /**
   * Applies a planned media edit as its own undo step. It is not `committing`: the session's
   * subscription keeps the planned selection pending and installs the parsed projection when it arrives.
   */
  function sourceCommand(command: SourceCommand, selected: RawSelection): boolean {
    if (destroyed || composition) return false
    const snapshot = session.snapshot(), projection = frame.projection
    if (projection.revision !== snapshot.revision) { refuse({ kind: 'rejected', revision, code: 'stale_revision' }); return false }
    // Divider, Quote and Typst block in a list item end the list there rather than write the call into the item.
    const listed = planListBlock(projection, command, selected, snapshot)
    if (listed) return transactOutside(listed)
    const block = selected.anchor === selected.head ? emptyBlockAt(projection, selected.head) : undefined
    const opened = block && openBlock(projection, snapshot, block)
    if (!opened) return transactOutside(planSourceCommand(command, selected, snapshot))
    const planned = planSourceCommand(command, selectionIntoOpened(opened, selected), opened.snapshot)
    if ('kind' in planned) return transactOutside({ ...planned, revision: snapshot.revision })
    return transactOutside(closeTransaction(opened, planned) ?? { kind: 'rejected', revision: snapshot.revision, code: 'unsupported_edit' })
  }
  /**
   * Makes heading or quote `block` a plain paragraph, for Backspace at the start of the document and
   * the Paragraph style. The writer's selection, when given, stays on the same text. A stale refusal
   * is handled as for range edits.
   */
  function unstyle(block: number, writer?: RawSelection): boolean {
    if (destroyed || composition) return false
    const plan = planUnstyle(frame.projection, block, session.snapshot(), `visual-command:${++sequence}`)
    if ('kind' in plan && plan.code === 'stale_revision') { refuse(plan, true); return false }
    if (!('kind' in plan) && writer) plan.selectionAfter = { anchor: mapRawOffset(writer.anchor, plan.edits, 'after'), head: mapRawOffset(writer.head, plan.edits, 'after'), affinity: writer.affinity }
    return transactOutside(plan)
  }
  function transactOutside(plan: DocumentTransaction | EditRejected): boolean {
    if ('kind' in plan) { refuse(plan); return false }
    session.closeHistoryGroup(); remember(session.snapshot().document.body, frame.projection)
    try {
      const result = transact(plan, frame.projection)
      if (result.kind === 'rejected') { refuse(result); return false }
    } finally { session.closeHistoryGroup() }
    return true
  }
  function tabCell(backward: boolean): boolean {
    const target = tableSelection()
    if (!target || target.node.table.kind !== 'literal') return false
    const columns = target.node.table.columns, cells = target.node.table.cells
    const index = target.row * columns + target.column + (backward ? -1 : 1)
    if (index < 0) return false
    let next = cells[index]
    if (!next) {
      if (!applyTable({ kind: 'command', command: { kind: 'row', action: 'insert', index: cells.length/columns } })) return true
      const current = tableSelection()
      if (current?.node.table.kind === 'literal') next = current.node.table.cells[index]
    }
    if (next) {
      const at = mappedPosition(next.contentRange.from)
      if (at !== undefined) originalDispatch(selectRaw(editor.state.tr, { anchor: next.contentRange.from, head: next.contentRange.from, affinity: 'after' }, at, at))
    }
    return true
  }
  /** Select the block next to the caret's top-level block, so a second key removes it whole. */
  function selectNeighbour(backward: boolean): void {
    const $head = editor.state.selection.$head
    const at = backward ? $head.before(1) - (editor.state.doc.resolve($head.before(1)).nodeBefore?.nodeSize ?? 0) : $head.after(1)
    selectionHint = undefined
    originalDispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)).setMeta('addToHistory', false))
  }
  function finishComposition(): void {
    const pending = composition
    if (!pending || destroyed) return
    composition = undefined; endTimer = undefined
    if (pending.held || pending.revision !== revision) {
      keepComposition(pending)
      if (deferredChange) synchronize(deferredChange)
    }
    else if (!pending.state.doc.eq(editor.state.doc)) {
      const intent = literalTransaction(pending.state, editor.state.doc, pending.frame, `visual-composition:${++sequence}`)
      if (!intent || !commit(intent, undefined, pending.frame)) {
        if (!intent) report('unsupported_edit')
        install(pending.frame)
      }
    }
    deferredChange = undefined
    session.closeHistoryGroup(); options.onCompositionChange?.(false)
    updateProjection()
    for (const resolve of waiters.splice(0)) resolve()
    drain()
  }
  /**
   * Holds what a composition typed when it cannot be applied as it ends: it started while input was held, or the
   * session changed during it. Text that replaced the selection a held composition started on is typed at the
   * caret when it runs, as held typing is; otherwise the replaced range is held as offsets in the body first.
   * The view goes back to the frame and the selection the composition started on.
   */
  function keepComposition(pending: Composition): void {
    const before = pending.state.doc, after = editor.state.doc, from = before.content.findDiffStart(after.content)
    install(pending.frame)
    if (editor.state.doc.eq(before)) originalDispatch(editor.state.tr.setSelection(Selection.fromJSON(editor.state.doc, pending.state.selection.toJSON())))
    if (from === null) return
    const ends = before.content.findDiffEnd(after.content)!
    let to = ends.a, newTo = ends.b
    const overlap = from - Math.min(to, newTo)
    if (overlap > 0) { to += overlap; newTo += overlap }
    const text = after.textBetween(from, newTo, '\n'), selected = pending.state.selection
    if (!pending.held || from !== selected.from || to !== selected.to) {
      const start = pointToRaw(pending.frame, from, 'start'), end = pointToRaw(pending.frame, to, 'end')
      if (start === undefined || end === undefined) { report('unsupported_edit'); return }
      hold({ kind: 'select', at: { anchor: rawFromFrame(start), head: rawFromFrame(Math.max(start, end)), revision } })
    }
    if (text) hold({ kind: 'text', text })
    else hold({ kind: 'key', stroke: plainStroke('Delete'), edits: true })
  }
  function startComposition(): void {
    if (endTimer) { clearTimeout(endTimer); endTimer = undefined }
    if (composition || destroyed) return
    const waiting = holding()
    // Composition text replaces one run only, so a selection across runs or blocks goes first.
    const range = waiting ? undefined : selectionEdit(frame, editor.state, editor.state.tr.deleteSelection(), `visual-range:${sequence + 1}`)
    if (range) { sequence++; commitRange(range) }
    session.closeHistoryGroup()
    composition = { state: editor.state, frame, revision, held: waiting }
    options.onCompositionChange?.(true)
  }
  const undo = () => !composition && !!session.undo(), redo = () => !composition && !!session.redo()
  view.setProps({ dispatchTransaction: dispatch,
    handleKeyDown(view, event) {
      // Mod+Shift+V marks the paste the browser fires next as plain; any other key clears that.
      plainPaste = modKey(event) && event.shiftKey && !event.altKey && event.key.toLowerCase() === 'v'
      if (plainPaste) return false
      if (event.isComposing || composition) return false
      if (!replaying) {
        const kind = heldKey(event, () => !!tableSelection())
        if (kind) {
          const step: HeldStep = { kind: 'key', stroke: strokeOf(event), edits: kind.edits }
          if (kind.history ? held.size > 0 : holding()) { hold(step); event.preventDefault(); return true }
          // The editor's keymaps run after this handler, within this keydown; a stale refusal in them holds the key.
          running = step; deferred = false
          queueMicrotask(() => { if (running === step) { running = undefined; deferred = false } })
        }
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') { if (event.shiftKey) redo(); else undo(); event.preventDefault(); return true }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'y') { redo(); event.preventDefault(); return true }
      if (event.key === 'Tab' && tabCell(event.shiftKey)) { event.preventDefault(); return true }
      // Ctrl+Shift+B stays with the editor's own shortcuts.
      if (modKey(event) && !event.shiftKey && !event.altKey && (event.key.toLowerCase() === 'b' || event.key.toLowerCase() === 'i')) {
        synchronizeDOMSelection()
        run({ kind: 'inlineMark', mark: event.key.toLowerCase() === 'b' ? 'strong' : 'emphasis', action: 'toggle' })
        event.preventDefault(); return true
      }
      if (event.key === 'Backspace' || event.key === 'Delete') {
        synchronizeDOMSelection()
        // A selected picture, video or YouTube block goes with its whole call.
        const selected = editor.state.selection
        if (selected instanceof NodeSelection && selected.node.type.name === 'sourceMedia') {
          event.preventDefault(); removeMedia(Number(selected.node.attrs.block)); return true
        }
        const backward = event.key === 'Backspace'
        const edit = boundaryEdit(frame, editor.state, backward ? 'backward' : 'forward', `visual-range:${sequence + 1}`)
        if (edit === undefined) return originalKeydown?.(view, event) ?? false
        event.preventDefault()
        if (edit === 'select') selectNeighbour(backward)
        else if (edit === 'none') return true
        else if ('kind' in edit) unstyle(edit.block)
        else { sequence++; commitRange(edit) }
        return true
      }
      if (event.key === 'Enter') {
        synchronizeDOMSelection()
        if (editor.state.selection instanceof GapCursor) openGap(editor.state.selection.from)
        else run({ kind: event.shiftKey ? 'break' : 'paragraph' })
        event.preventDefault(); return true
      }
      return originalKeydown?.(view, event) ?? false
    },
    // Text typed over a selection across blocks is inserted from the editor's selection, which must be current.
    handleKeyPress(view, event) {
      if (!replaying && !composition && holding()) {
        // ProseMirror cancels the key's own input when this returns true.
        const text = String.fromCodePoint(event.charCode)
        if (text !== '\r' && text !== '\n') hold({ kind: 'text', text })
        return true
      }
      if (!composition) synchronizeDOMSelection(); return originalKeypress?.(view, event) ?? false
    },
    handleDOMEvents: { ...originalEvents,
      // Input with no keypress, such as an emoji picker, dictation or a phone keyboard, while input is held.
      beforeinput(view, event) {
        if (replaying || composition || !holding() || !event.cancelable) return originalEvents?.beforeinput?.(view, event) ?? false
        const step = inputEventStep(event as InputEvent, undo, redo)
        if (!step) return originalEvents?.beforeinput?.(view, event) ?? false
        event.preventDefault()
        if (step === 'refused') report('unsupported_edit')
        // Undo and Redo wait only for held input.
        else if (step.kind === 'call' && !held.size) step.run()
        else hold(step)
        return true
      },
      paste(view, event) {
        const plain = plainPaste
        plainPaste = false
        event.preventDefault()
        if (composition) { report('unsupported_edit'); return true }
        const data = event.clipboardData
        if (!data) { report('unsupported_edit'); return true }
        const step: HeldStep = { kind: 'paste', text: data.getData('text/plain'), html: data.getData('text/html'), files: Array.from(data.files ?? []), plain }
        if (!replaying && holding()) hold(step)
        else perform(step, () => { pasteClip(step, plain); return true })
        return true
      },
      // Ctrl+Shift+V that fired no paste must not make a later mouse or menu paste plain.
      mousedown(view, event) { plainPaste = false; return originalEvents?.mousedown?.(view, event) ?? false },
      blur(view, event) { plainPaste = false; return originalEvents?.blur?.(view, event) ?? false },
      compositionstart(view, event) { startComposition(); return originalEvents?.compositionstart?.(view, event) ?? false },
      compositionend(view, event) { if (endTimer) clearTimeout(endTimer); endTimer = setTimeout(finishComposition, 50); return originalEvents?.compositionend?.(view, event) ?? false },
    },
  })
  install(frame); remember(session.snapshot().document.body, frame.projection)
  return { get composing() { return !!composition }, get frame() { return frame }, rawFromFrame, updateProjection, selectedText, selection, tableSelection, insertMediaBefore, afterCaret,
    run: command => input(() => run(command)), undo: () => input(undo, false), redo: () => input(redo, false), link: (href, text) => Promise.resolve(!!text && input(() => link(href, text))),
    importTable: (table, provenance) => input(() => importTable(table, provenance)), insertMedia: insert => input(() => insertMedia(insert)),
    changeMedia: (block, change) => input(() => changeMedia(block, change)), removeMedia: block => input(() => removeMedia(block)),
    sourceCommand: (command, selected) => input(() => sourceCommand(command, replaying ? selection() ?? selected : selected)),
    mediaState(block) {
      const node = frame.projection.nodes[block]
      return node?.kind === 'editable' && node.role === 'media' && node.media?.call === 'media' && node.media.kind === 'image' ? mediaControls(node as MediaNode) : undefined
    },
    current: () => destroyed || isCurrent() ? Promise.resolve() : new Promise(resolve => behind.push(resolve)),
    flushed: () => destroyed || (!composition && !held.size) ? Promise.resolve() : new Promise(resolve => flushers.push(resolve)),
    table: (command, block) => input(() => applyTable({ kind: 'command', command }, block)), pasteTable: table => input(() => applyTable({ kind: 'paste', input: table })),
    settled: () => composition ? new Promise(resolve => waiters.push(resolve)) : Promise.resolve(),
    focus(at) {
      const start = at === 'start' && !composition ? startOf(editor.state.doc) : undefined
      if (start) originalDispatch(editor.state.tr.setSelection(start).scrollIntoView())
      if (editor.isEditable) view.focus(); else refocus = true
    },
    restoreSelection(selected) {
      if (composition) return false
      if (holding()) return hold({ kind: 'select', at: { anchor: selected.anchor, head: selected.head, revision } })
      const transaction = editor.state.tr
      if (selectBlock(transaction, frame, selected)) { originalDispatch(transaction); return true }
      const anchor = mappedPosition(selected.anchor), head = mappedPosition(selected.head)
      if (anchor === undefined || head === undefined) return false
      originalDispatch(selectRaw(editor.state.tr, selected, anchor, head)); return true
    },
    requestSource(block, inline) {
      const node = frame.projection.nodes[block]
      if (!node) return undefined
      if (inline === undefined) return { ...node.range }
      if (node.kind !== 'editable') return undefined
      const child = node.children?.[inline]
      return child?.kind === 'opaque' ? { ...child.range } : undefined
    },
    destroy() {
      if (destroyed) return
      destroyed = true; if (endTimer) clearTimeout(endTimer)
      composition = undefined; unsubscribe(); cache.length = 0
      view.setProps({ dispatchTransaction: originalDispatch, handleDOMEvents: originalEvents, handleKeyDown: originalKeydown, handleKeyPress: originalKeypress })
      held.discard(); reportHeld()
      for (const resolve of [...waiters.splice(0), ...behind.splice(0), ...flushers.splice(0)]) resolve()
      session.closeHistoryGroup()
    },
  }
}
