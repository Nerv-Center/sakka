/**
 * Plans Divider, Quote and Typst block with the caret in a list item, where writing the call at the
 * caret would put it inside the item and the writing view could only show it as Typst. The list
 * ends at that item instead: the block replaces an empty item, or goes after an item with text, on
 * lines of its own with a blank line on each side, so the items after it start a new list. Any other
 * command, a caret outside a list item, or an item that does not stand on lines of its own is left
 * to the caret planner. Nothing here applies an edit.
 */
import { TYPST_INSERTIONS } from '../typstInsertions'
import { createCoordinates } from './source-coordinates'
import { byteSize, rawBytes } from './raw-text'
import type { DocumentTransaction, EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { SourceCommand } from './source-commands'
import type { EditableNode, Projection } from './types'

const BLOCKS = new Set(['hr', 'quote', 'codeblock'])
const decoder = new TextDecoder()

/** The plan, a refusal, or undefined when the command is not a block command in a list item. */
export function planListBlock(projection: Projection, command: SourceCommand, selection: RawSelection, snapshot: SourceSnapshot): DocumentTransaction | EditRejected | undefined {
  if (command.kind !== 'snippet' || !BLOCKS.has(command.id) || projection.mode !== 'visual') return undefined
  const snippet = TYPST_INSERTIONS.find(item => item.id === command.id)?.snippet
  if (!snippet) return undefined
  const holds = (node: EditableNode, at: number) => node.range.from <= at && at <= node.range.to
  const item = projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && node.role === 'listItem'
    && holds(node, selection.anchor) && holds(node, selection.head))
  if (!item) return undefined
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision) return reject('stale_revision')
  const body = snapshot.document.body, raw = rawBytes(body)
  let start = item.range.from, end = item.range.to
  while (start > 0 && (raw[start - 1] === 32 || raw[start - 1] === 9)) start--
  while (end < raw.length && (raw[end] === 32 || raw[end] === 9)) end++
  const lineBreak = (byte: number | undefined) => byte === 10 || byte === 13
  if (start > 0 && !lineBreak(raw[start - 1]) || end < raw.length && !lineBreak(raw[end])) return undefined
  const eol = createCoordinates(body).paragraphSeparator(start)
  if (typeof eol !== 'string') return reject('invalid_boundary')
  const marker = snippet.indexOf('$0'), block = snippet.replace('$0', '').replace(/(?:\r\n|\n|\r)+$/, '')
  const caretIn = marker < 0 ? block.length : marker
  // The breaks already on each side of [from, to), counting spaces and tabs between them as blank.
  const breaksBefore = (from: number) => {
    let index = from, breaks = 0
    while (index > 0 && breaks < 2) {
      const byte = raw[index - 1]
      if (byte === 32 || byte === 9) index--
      else if (byte === 10) { index--; if (raw[index - 1] === 13) index--; breaks++ }
      else if (byte === 13) { index--; breaks++ }
      else break
    }
    return index === 0 ? 2 : breaks
  }
  const breaksAfter = (to: number) => {
    let index = to, breaks = 0
    while (index < raw.length && breaks < 2) {
      const byte = raw[index]
      if (byte === 32 || byte === 9) index++
      else if (byte === 13) { index++; if (raw[index] === 10) index++; breaks++ }
      else if (byte === 10) { index++; breaks++ }
      else break
    }
    return index === raw.length ? 2 : breaks
  }
  const empty = !item.text.trim()
  // An empty item gives its line to the block; an item with text keeps it and the block follows.
  const from = empty ? start : end, to = end
  const lead = empty ? eol.repeat(2 - breaksBefore(from)) : eol.repeat(2)
  const insert = lead + block + eol.repeat(2 - breaksAfter(to))
  const expected = decoder.decode(raw.subarray(from, to))
  const caret = from + byteSize(lead + block.slice(0, caretIn))
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits: [{ range: { from, to }, expected, insert }], selection: { ...selection },
    selectionAfter: { anchor: caret, head: caret, affinity: 'after' }, historyGroup: `toolbar:list-block:${snapshot.revision}` }
}
