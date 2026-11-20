import { TYPST_INSERTIONS } from '../typstInsertions'
import { createCoordinates } from './source-coordinates'
import { afterBlock, breaksBefore } from './block-lines'
import { rawBytes } from './raw-text'
import type { AppliedTransaction, DocumentTransaction, EditRejected, RawSelection, SourceSession, SourceSnapshot } from './document-types'
import type { RawEdit } from './types'

export type SourceCommand = { kind: 'snippet'; id: string } | { kind: 'linebreak' } | { kind: 'newline' } | { kind: 'table'; rows: number; columns: number }
const size = (value: string) => new TextEncoder().encode(value).length
/** Existing toolbar syntax goes through the same guarded source/history owner. */
export function runSourceCommand(command: SourceCommand, selection: RawSelection, session: SourceSession): AppliedTransaction | EditRejected {
  const planned = planSourceCommand(command, selection, session.snapshot())
  if ('kind' in planned) return planned
  session.closeHistoryGroup()
  const result = session.transact(planned)
  session.closeHistoryGroup()
  return result
}
/** The source edit a toolbar command makes at `selection`, as its own undo step; nothing is applied. */
export function planSourceCommand(command: SourceCommand, selection: RawSelection, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const body = snapshot.document.body
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  const coordinates = createCoordinates(body)
  const anchor = coordinates.rawByteToUtf16(selection.anchor), head = coordinates.rawByteToUtf16(selection.head)
  if (typeof anchor !== 'number' || typeof head !== 'number') return reject('invalid_boundary')
  const from = Math.min(selection.anchor, selection.head), to = Math.max(selection.anchor, selection.head)
  const from16 = Math.min(anchor, head), to16 = Math.max(anchor, head)
  let edits: RawEdit[], after: number
  const replace = (insert: string) => [{ range: { from, to }, expected: body.slice(from16, to16), insert }]
  if (command.kind === 'linebreak' || command.kind === 'newline') {
    const separator = coordinates.paragraphSeparator(from)
    if (typeof separator !== 'string') return reject('invalid_boundary')
    const insert = command.kind === 'linebreak' ? '#linebreak()' : separator
    edits = replace(insert); after = from + size(insert)
  } else if (command.kind === 'table') {
    if (!Number.isSafeInteger(command.rows) || !Number.isSafeInteger(command.columns) || command.rows < 1 || command.columns < 1
      || command.rows > 1000 || command.columns > 64 || command.rows * command.columns > 20_000) return reject('limit')
    const separator = coordinates.paragraphSeparator(from)
    if (typeof separator !== 'string') return reject('invalid_boundary')
    const insert = `#table(columns: ${command.columns},${separator}` + Array.from({ length: command.rows }, () => '  ' + Array.from({ length: command.columns }, () => '[]').join(', ') + ',').join(separator) + `${separator})`
    edits = [{ range: { from, to: from }, expected: '', insert }]; after = from + size(insert.slice(0, insert.indexOf('[]')+1))
  } else {
    const insertion = TYPST_INSERTIONS.find(item => item.id === command.id)
    if (!insertion) return reject('unsupported_edit')
    if (insertion.wrapper) {
      if (from === to) edits = [{ range: { from, to }, expected: '', insert: insertion.wrapper + insertion.wrapper }]
      else edits = [{ range: { from, to: from }, expected: '', insert: insertion.wrapper }, { range: { from: to, to }, expected: '', insert: insertion.wrapper }]
      after = to + size(insertion.wrapper)
    } else if (insertion.prefix) {
      let lineStart = from16
      while (lineStart > 0 && body[lineStart-1] !== '\n' && body[lineStart-1] !== '\r') lineStart--
      const at = coordinates.rawUtf16ToByte(lineStart)
      if (typeof at !== 'number') return reject('invalid_boundary')
      edits = [{ range: { from: at, to: at }, expected: '', insert: insertion.prefix }]; after = at + size(insertion.prefix)
    } else if (insertion.snippet && insertion.atLineStart) {
      // A block call such as a divider goes on lines of its own with a blank line on each side: text before the
      // caret on its line keeps its paragraph, and text after it becomes the paragraph after the block.
      const eol = coordinates.paragraphSeparator(from)
      if (typeof eol !== 'string') return reject('invalid_boundary')
      const raw = rawBytes(body), marker = insertion.snippet.indexOf('$0')
      const block = insertion.snippet.replace('$0', '').replace(/(?:\r\n|\n|\r)+$/, '')
      const lead = eol.repeat(2 - breaksBefore(raw, from)), { tail, skip } = afterBlock(raw, from, eol)
      const insert = lead + block + tail
      edits = [{ range: { from, to: from }, expected: '', insert }]
      after = marker < 0 ? from + size(insert) + skip : from + size(lead + block.slice(0, marker))
    } else if (insertion.snippet) {
      const marker = insertion.snippet.indexOf('$0'), insert = insertion.snippet.replace('$0', '')
      edits = [{ range: { from, to: from }, expected: '', insert }]
      after = from + size(marker < 0 ? insert : insertion.snippet.slice(0, marker))
    } else return reject('unsupported_edit')
  }
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits, selection,
    selectionAfter: { anchor: after, head: after, affinity: 'after' }, historyGroup: `toolbar:${command.kind}:${snapshot.revision}` }
}
