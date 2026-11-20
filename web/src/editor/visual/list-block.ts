/**
 * Plans Divider, Quote and Typst block with the caret in a list item, where writing the call at the
 * caret would put it inside the item and the writing view could only show it as Typst. The list
 * ends at that item instead: the block replaces an empty item, or goes after an item with text, on
 * lines of its own with a blank line on each side, so the items after it start a new list. At the
 * end of the body an empty paragraph follows a Divider, to hold the caret. Any other command, a
 * caret outside a list item, or an item that does not stand on lines of its own is left to the
 * caret planner. Nothing here applies an edit.
 */
import { TYPST_INSERTIONS } from '../typstInsertions'
import { createCoordinates } from './source-coordinates'
import { byteSize, rawBytes } from './raw-text'
import { afterBlock, breaksAfter, breaksBefore } from './block-lines'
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
  const empty = !item.text.trim()
  // An empty item gives its line to the block; an item with text keeps it and the block follows.
  const from = empty ? start : end, to = end
  const lead = empty ? eol.repeat(2 - breaksBefore(raw, from)) : eol.repeat(2)
  // Quote and Typst block take the caret inside; after Divider it goes where afterBlock puts it.
  const after = marker < 0 ? afterBlock(raw, to, eol) : undefined
  const insert = lead + block + (after ? after.tail : eol.repeat(2 - breaksAfter(raw, to)))
  const expected = decoder.decode(raw.subarray(from, to))
  const caret = after ? from + byteSize(insert) + after.skip : from + byteSize(lead + block.slice(0, marker))
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits: [{ range: { from, to }, expected, insert }], selection: { ...selection },
    selectionAfter: { anchor: caret, head: caret, affinity: 'after' }, historyGroup: `toolbar:list-block:${snapshot.revision}` }
}
