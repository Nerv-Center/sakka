import type { AppliedTransaction, DocumentDraft, DocumentEnvelope, EditRejected,
  PostEditableMetadata, RawSelection, SourceSession } from './document-types'
import type { LocalRevision, RawEdit } from './types'
import { createCoordinates } from './source-coordinates'
import { SourceHistory, type HistoryGroup, type HistoryStep } from './source-history'

export const MAX_BODY_BYTES = 4 * 1024 * 1024
const MAX_CSV_BYTES = 1024 * 1024
const MAX_BINDINGS = 32
/** Invalid initial documents fail before a session or history is created. */
export class SourceSessionError extends Error {
  constructor(readonly code: EditRejected['code']) { super(`Invalid source document: ${code}`) }
}

/** Sole exact-source owner; validation precedes every body, envelope and history mutation. */
export function createSourceSession(initial: DocumentDraft, initialRevision: LocalRevision = 0): SourceSession {
  if (!Number.isSafeInteger(initialRevision) || initialRevision < 0) throw new SourceSessionError('stale_revision')
  const checked = initialBodyBytes(initial)
  if (typeof checked !== 'number') throw new SourceSessionError(checked)
  let bodyBytes = checked
  let document = structuredClone(initial), revision = initialRevision
  let selection: RawSelection = { anchor: 0, head: 0, affinity: 'after' }
  const history = new SourceHistory()
  const listeners = new Set<(change: AppliedTransaction) => void>()
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision, code })
  function publish(step: HistoryStep, beforeRevision: number, origin: AppliedTransaction['origin'], historyGroup: string): AppliedTransaction {
    const change: AppliedTransaction = { kind: 'applied', beforeRevision, revision, document: structuredClone(document),
      origin, historyGroup, ...structuredClone(step) }
    for (const listener of listeners) {
      try { listener(structuredClone(change)) } catch (error) { console.error('Source change listener failed', error) }
    }
    return change
  }
  function traverse(group: HistoryGroup, backwards: boolean): AppliedTransaction {
    const before = document.body, beforeRevision = revision
    const steps = backwards ? [...group.steps].reverse() : group.steps
    const envelopeBefore: DocumentEnvelope = {}, envelopeAfter: DocumentEnvelope = {}
    const selectionBefore = structuredClone(selection)
    for (const step of steps) {
      const patch = backwards ? step.envelope.before : step.envelope.after
      captureEnvelope(envelopeBefore, document, patch)
      document = withEnvelope({ ...document, body: applyEdits(document.body, backwards ? step.inverseEdits : step.edits) }, patch)
      mergeEnvelope(envelopeAfter, patch)
      selection = structuredClone(backwards ? step.selectionBefore : step.selectionAfter)
    }
    bodyBytes = checkedBytes(document.body)!
    revision++
    const edits = difference(before, document.body)
    const step: HistoryStep = { edits, inverseEdits: inverse(edits), envelope: { before: envelopeBefore, after: envelopeAfter },
      selectionBefore, selectionAfter: structuredClone(selection) }
    return publish(step, beforeRevision, backwards ? 'undo' : 'redo', group.key)
  }
  return {
    snapshot: () => ({ revision, document: structuredClone(document) }),
    transact(tx) {
      if (!Number.isSafeInteger(tx.baseRevision) || tx.baseRevision !== revision) return reject('stale_revision')
      if (!['source', 'visual', 'toolbar', 'paste', 'metadata', 'refresh'].includes(tx.origin)
        || typeof tx.historyGroup !== 'string' || !Array.isArray(tx.edits)) return reject('unsupported_edit')
      const coordinates = createCoordinates(document.body)
      if (!validSelection(tx.selection, coordinates)) return reject('invalid_boundary')
      let end = -1, priorInsertion = -1, resultBytes = bodyBytes
      for (const edit of tx.edits) {
        if (!edit?.range || typeof edit.expected !== 'string' || typeof edit.insert !== 'string') return reject('unsupported_edit')
        const { from, to } = edit.range
        const start16 = coordinates.rawByteToUtf16(from), end16 = coordinates.rawByteToUtf16(to)
        if (typeof start16 !== 'number' || typeof end16 !== 'number' || from > to || from < end) return reject('invalid_boundary')
        // Equal insertion positions are ambiguous: require callers to combine them first.
        if (from === to && from === priorInsertion) return reject('invalid_boundary')
        priorInsertion = from === to ? from : -1
        end = to
        const insertedBytes = checkedBytes(edit.insert)
        if (insertedBytes === undefined) return reject('invalid_boundary')
        resultBytes += insertedBytes - (to - from)
        if (document.body.slice(start16, end16) !== edit.expected) return reject('source_mismatch')
      }
      if (resultBytes > MAX_BODY_BYTES) return reject('limit')
      if (!validEnvelope(tx.envelope)) return reject('unsupported_edit')
      const bindingError = tx.envelope?.tableSources === undefined ? undefined : bindingsError(tx.envelope.tableSources)
      if (bindingError) return reject(bindingError)
      let edits = structuredClone(tx.edits.filter(edit => edit.expected !== edit.insert))
      const envelope = changedEnvelope(document, tx.envelope ?? {})
      const body = applyEdits(document.body, edits)
      const selectionAfter = tx.selectionAfter === undefined ? mapSelection(tx.selection, edits) : structuredClone(tx.selectionAfter)
      const afterCoordinates = createCoordinates(body)
      if (!validSelection(selectionAfter, afterCoordinates)) return reject('invalid_boundary')
      // Removing intervening text may join CR + LF. Widen that reversible patch
      // to valid boundaries in both documents, rather than splitting a separator.
      let inverseEdits = inverse(edits)
      if (inverseEdits.some(edit => typeof afterCoordinates.rawByteToUtf16(edit.range.from) !== 'number'
        || typeof afterCoordinates.rawByteToUtf16(edit.range.to) !== 'number')) {
        edits = difference(document.body, body)
        inverseEdits = inverse(edits)
      }
      const step: HistoryStep = { edits, inverseEdits, envelope,
        selectionBefore: structuredClone(tx.selection), selectionAfter }
      if (edits.length === 0 && Object.keys(envelope.after).length === 0) {
        if (!sameSelection(selection, selectionAfter)) history.close()
        selection = structuredClone(selectionAfter)
        return { kind: 'applied', beforeRevision: revision, revision, document: structuredClone(document),
          origin: tx.origin, historyGroup: tx.historyGroup, ...step }
      }
      if (!Number.isSafeInteger(revision + 1) || !history.fits(step)) return reject('limit')
      const beforeRevision = revision
      history.record(structuredClone(step), tx)
      document = withEnvelope({ ...document, body }, envelope.after)
      bodyBytes = resultBytes
      selection = structuredClone(selectionAfter)
      revision++
      return publish(step, beforeRevision, tx.origin, tx.historyGroup)
    },
    undo() {
      if (!Number.isSafeInteger(revision + 1)) return undefined
      const group = history.undo()
      return group ? traverse(group, true) : undefined
    },
    redo() {
      if (!Number.isSafeInteger(revision + 1)) return undefined
      const group = history.redo()
      return group ? traverse(group, false) : undefined
    },
    subscribe(listener) { listeners.add(listener); return () => { listeners.delete(listener) } },
    closeHistoryGroup: () => history.close(),
    rebaseFrontmatter(expectedRaw, next) {
      if (document.frontmatter.raw !== expectedRaw || typeof next.raw !== 'string' || typeof next.bodySeparator !== 'string') return false
      document = { ...document, frontmatter: { raw: next.raw, bodySeparator: next.bodySeparator } }
      return true
    },
  }
}
function applyEdits(body: string, edits: RawEdit[]): string {
  const coordinates = createCoordinates(body)
  let result = body
  for (let i = edits.length - 1; i >= 0; i--) {
    const edit = edits[i]!
    result = result.slice(0, coordinates.rawByteToUtf16(edit.range.from) as number) + edit.insert
      + result.slice(coordinates.rawByteToUtf16(edit.range.to) as number)
  }
  return result
}
function inverse(edits: RawEdit[]): RawEdit[] {
  let shift = 0
  return edits.map(edit => {
    const from = edit.range.from + shift, size = byteLength(edit.insert)
    shift += size - (edit.range.to - edit.range.from)
    return { range: { from, to: from + size }, expected: edit.insert, insert: edit.expected }
  })
}
function mapSelection(selection: RawSelection, edits: RawEdit[]): RawSelection {
  const map = (point: number): number => {
    let shift = 0
    for (const edit of edits) {
      if (point < edit.range.from) break
      if (point <= edit.range.to) return edit.range.from + shift + (selection.affinity === 'after' ? byteLength(edit.insert) : 0)
      shift += byteLength(edit.insert) - (edit.range.to - edit.range.from)
    }
    return point + shift
  }
  return { anchor: map(selection.anchor), head: map(selection.head), affinity: selection.affinity }
}
function validSelection(selection: RawSelection, coordinates: ReturnType<typeof createCoordinates>): boolean {
  return !!selection && ['before', 'after'].includes(selection.affinity)
    && typeof coordinates.rawByteToUtf16(selection.anchor) === 'number'
    && typeof coordinates.rawByteToUtf16(selection.head) === 'number'
}
function sameSelection(a: RawSelection, b: RawSelection): boolean { return a.anchor === b.anchor && a.head === b.head && a.affinity === b.affinity }
function byteLength(text: string): number { return new TextEncoder().encode(text).length }
const stringFields = ['title', 'summary', 'byline', 'date', 'visibility']
const nullableFields = ['publishAt', 'parentCategory', 'parentSlug', 'license', 'cover']
function validEnvelope(envelope: DocumentEnvelope | undefined): boolean {
  if (envelope === undefined) return true
  if (!envelope || Object.keys(envelope).some(key => !['metadata', 'tableSources'].includes(key))) return false
  if (envelope.tableSources !== undefined && !Array.isArray(envelope.tableSources)) return false
  if (envelope.metadata !== undefined) {
    if (!envelope.metadata || typeof envelope.metadata !== 'object') return false
    for (const [key, value] of Object.entries(envelope.metadata)) {
      if (stringFields.includes(key)) { if (typeof value !== 'string') return false }
      else if (nullableFields.includes(key)) { if (value !== null && typeof value !== 'string') return false }
      else if (['draft', 'sticky'].includes(key)) { if (typeof value !== 'boolean') return false }
      else if (key === 'tags') { if (!Array.isArray(value) || !value.every(tag => typeof tag === 'string')) return false }
      else return false
    }
  }
  return true
}
function changedEnvelope(document: DocumentDraft, patch: DocumentEnvelope): HistoryStep['envelope'] {
  const before: DocumentEnvelope = {}, after: DocumentEnvelope = {}
  for (const key of Object.keys(patch.metadata ?? {}) as (keyof PostEditableMetadata)[]) {
    if (JSON.stringify(document.metadata[key]) === JSON.stringify(patch.metadata![key])) continue
    Object.assign(before.metadata ??= {}, { [key]: structuredClone(document.metadata[key]) })
    Object.assign(after.metadata ??= {}, { [key]: structuredClone(patch.metadata![key]) })
  }
  if (patch.tableSources !== undefined && JSON.stringify(document.tableSources) !== JSON.stringify(patch.tableSources)) {
    before.tableSources = structuredClone(document.tableSources); after.tableSources = structuredClone(patch.tableSources)
  }
  return { before, after }
}
function withEnvelope(document: DocumentDraft, patch: DocumentEnvelope): DocumentDraft {
  return { ...document, metadata: { ...document.metadata, ...structuredClone(patch.metadata ?? {}) },
    tableSources: patch.tableSources === undefined ? document.tableSources : structuredClone(patch.tableSources) }
}
function captureEnvelope(target: DocumentEnvelope, document: DocumentDraft, patch: DocumentEnvelope): void {
  for (const key of Object.keys(patch.metadata ?? {}) as (keyof PostEditableMetadata)[]) {
    if (!Object.hasOwn(target.metadata ?? {}, key)) Object.assign(target.metadata ??= {}, { [key]: structuredClone(document.metadata[key]) })
  }
  if (patch.tableSources !== undefined && target.tableSources === undefined) target.tableSources = structuredClone(document.tableSources)
}
function mergeEnvelope(target: DocumentEnvelope, patch: DocumentEnvelope): void {
  if (patch.metadata) target.metadata = { ...target.metadata, ...structuredClone(patch.metadata) }
  if (patch.tableSources !== undefined) target.tableSources = structuredClone(patch.tableSources)
}
/** Collapse a history group's intermediate coordinate spaces into one base-relative patch. */
function difference(before: string, after: string): RawEdit[] {
  if (before === after) return []
  const a = createCoordinates(before), b = createCoordinates(after)
  let start = 0, oldEnd = before.length, newEnd = after.length
  while (start < oldEnd && start < newEnd && before[start] === after[start]) start++
  while (start > 0 && (typeof a.rawUtf16ToByte(start) !== 'number' || typeof b.rawUtf16ToByte(start) !== 'number')) start--
  while (oldEnd > start && newEnd > start && before[oldEnd - 1] === after[newEnd - 1]) { oldEnd--; newEnd-- }
  while (typeof a.rawUtf16ToByte(oldEnd) !== 'number' || typeof b.rawUtf16ToByte(newEnd) !== 'number') { oldEnd++; newEnd++ }
  return [{ range: { from: a.rawUtf16ToByte(start) as number, to: a.rawUtf16ToByte(oldEnd) as number },
    expected: before.slice(start, oldEnd), insert: after.slice(start, newEnd) }]
}

function record(value: unknown): value is Record<string, unknown> { return typeof value === 'object' && value !== null && !Array.isArray(value) }
const NON_ASCII = /[\u0080-\uffff]/
/** Byte accounting also rejects lone surrogates, without building coordinate maps or encoded buffers. */
function checkedBytes(value: string): number | undefined {
  if (!NON_ASCII.test(value)) return value.length
  let bytes = 0
  for (let at = 0; at < value.length; at++) {
    const code = value.charCodeAt(at)
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = value.charCodeAt(++at)
      if (!(next >= 0xdc00 && next <= 0xdfff)) return undefined
      bytes += 4
    } else if (code >= 0xdc00 && code <= 0xdfff) return undefined
    else bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : 3
  }
  return bytes
}
function bindingsError(bindings: unknown): EditRejected['code'] | undefined {
  if (!Array.isArray(bindings)) return 'unsupported_edit'
  if (bindings.length > MAX_BINDINGS) return 'limit'
  let bytes = 0
  for (const binding of bindings) {
    if (!record(binding) || binding.version !== 1 || !['linked', 'unresolved'].includes(binding.resolution as string)
      || !record(binding.snapshot)) return 'unsupported_edit'
    const fields = [binding.id, binding.connectionId, binding.connectionRevision,
      binding.snapshot.id, binding.snapshot.csvUtf8, binding.snapshot.sha256, binding.snapshot.fetchedAt]
    if (fields.some(value => typeof value !== 'string')) return 'unsupported_edit'
    if (fields.some(value => checkedBytes(value as string) === undefined)) return 'invalid_boundary'
    bytes += checkedBytes(binding.snapshot.csvUtf8 as string)!
    if (bytes > MAX_CSV_BYTES) return 'limit'
  }
  return undefined
}
/** The body's UTF-8 length when the document is valid, read once; otherwise why it is not. */
function initialBodyBytes(value: unknown): number | EditRejected['code'] {
  if (!record(value) || typeof value.body !== 'string' || !record(value.frontmatter)
    || typeof value.frontmatter.raw !== 'string' || typeof value.frontmatter.bodySeparator !== 'string'
    || !record(value.metadata) || !validEnvelope({ metadata: value.metadata })) return 'unsupported_edit'
  const required = [...stringFields, ...nullableFields, 'draft', 'sticky', 'tags']
  if (required.some(key => !Object.hasOwn(value.metadata as object, key))) return 'unsupported_edit'
  const strings = [value.frontmatter.raw, value.frontmatter.bodySeparator,
    ...Object.values(value.metadata).flatMap(field => typeof field === 'string' ? [field] : Array.isArray(field) ? field : [])]
  const bodyBytes = checkedBytes(value.body)
  if (bodyBytes === undefined || strings.some(text => checkedBytes(text) === undefined)) return 'invalid_boundary'
  if (bodyBytes > MAX_BODY_BYTES) return 'limit'
  return bindingsError(value.tableSources) ?? bodyBytes
}
