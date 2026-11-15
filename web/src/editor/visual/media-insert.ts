// Plans a new `#media` or `#youtube` block at the caret or a drop point, with the `sakka.typ` import it needs.
import { typstString } from '../typst-string'
import { inlineNodes, planVisualEdit, rawToDisplay } from './projection'
import { tableInsertionPadding } from './table-authoring'
import type { DocumentTransaction, EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { EditableNode, LiteralRun, Projection, RawEdit } from './types'

export type MediaInsert = { call: 'media'; name: string } | { call: 'youtube'; videoId: string }
/** `before` names a top-level node; `block === nodes.length` means the end of the body. */
export type InsertPoint = { kind: 'caret'; selection: RawSelection } | { kind: 'before'; block: number }

const size = (text: string) => new TextEncoder().encode(text).length
const videoId = /^[A-Za-z0-9_-]{11}$/

/**
 * Inserts the call as its own block:
 * - a collapsed caret in an unmarked run of a plain paragraph splits the paragraph there, or goes
 *   before or after it at its edges;
 * - a caret anywhere else goes after the top-level block holding it;
 * - a drop point goes at the start of the named block, or at the end of the body.
 * Missing paragraph breaks around the block are added. When no earlier `sakka.typ` import binds the
 * call, its import list is extended, or a new import is written at the start of the body.
 * Insertion after a point where `media` or `youtube` is rebound is refused.
 */
export function planMediaInsert(projection: Projection, insert: MediaInsert, point: InsertPoint, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const reject = (code: EditRejected['code'] = 'unsupported_edit'): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision || projection.mode !== 'visual') return reject('stale_revision')
  const call = callText(insert)
  if (call === undefined) return reject()
  const body = snapshot.document.body
  const at = point.kind === 'caret' ? caretPoint(projection, point.selection, snapshot) : dropPoint(projection, point.block)
  if (typeof at !== 'number') return at ?? reject()
  if (projection.mediaInsertionEnd !== undefined && at > projection.mediaInsertionEnd) return reject()
  const padding = tableInsertionPadding(body, at)
  if (!padding) return reject('invalid_boundary')
  const block = padding.prefix + call + padding.suffix
  const imported = projection.sakkaImport && projection.sakkaImport.range.to <= at ? projection.sakkaImport : undefined
  const item: { at: number; text: string } | undefined = !imported
    ? { at: 0, text: `#import "sakka.typ": ${insert.call}` + padding.eol + padding.eol }
    : imported.wildcard || imported.names.includes(insert.call) ? undefined : { at: imported.itemsEnd, text: `, ${insert.call}` }
  const edit = (offset: number, text: string): RawEdit => ({ range: { from: offset, to: offset }, expected: '', insert: text })
  const edits = !item ? [edit(at, block)] : item.at === at ? [edit(at, item.text + block)] : [edit(item.at, item.text), edit(at, block)]
  const end = at + (item ? size(item.text) : 0) + size(padding.prefix + call)
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits,
    selection: point.kind === 'caret' ? { ...point.selection } : { anchor: at, head: at, affinity: 'after' },
    selectionAfter: { anchor: end, head: end, affinity: 'after' },
    historyGroup: `media:insert:${snapshot.revision}` }
}

function callText(insert: MediaInsert): string | undefined {
  if (insert.call === 'media') return typeof insert.name === 'string' && insert.name ? `#media(${typstString(insert.name)})` : undefined
  if (insert.call === 'youtube') return typeof insert.videoId === 'string' && videoId.test(insert.videoId) ? `#youtube("https://www.youtube.com/watch?v=${insert.videoId}")` : undefined
  return undefined
}

/** The byte offset for a caret point; undefined refuses it, a rejection from the split proof is returned as it is. */
function caretPoint(projection: Projection, selection: RawSelection, snapshot: SourceSnapshot): number | EditRejected | undefined {
  if (!snapshot.document.body) return 0
  const head = selection.head
  const holds = (node: { range: { from: number; to: number } }) => node.range.from <= head && head <= node.range.to
  if (selection.anchor === head) {
    const paragraph = projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && node.role === undefined && holds(node))
    const run = paragraph && inlineNodes(paragraph).find((run): run is LiteralRun => run.kind === 'text' && !run.marks.length && rawToDisplay(run, head) !== undefined)
    if (paragraph && run) {
      if (head === paragraph.range.from) return head
      if (head === paragraph.range.to) return head
      const display = rawToDisplay(run, head)!
      const proved = planVisualEdit(projection, { kind: 'paragraph', nodeRange: paragraph.range,
        selection: { runRange: run.range, anchor: display, head: display, affinity: selection.affinity } }, snapshot)
      return 'kind' in proved ? proved : head
    }
  }
  const node = projection.nodes.find(node => node.kind === 'editable' && holds(node)) ?? projection.nodes.find(holds)
  return node?.range.to
}

function dropPoint(projection: Projection, block: number): number | undefined {
  if (!Number.isInteger(block) || block < 0 || block > projection.nodes.length) return undefined
  if (block === projection.nodes.length) return projection.byteLength
  const node = projection.nodes[block]!
  return node.kind === 'opaque' && node.reason === 'paragraph_separator' ? undefined : node.range.from
}
