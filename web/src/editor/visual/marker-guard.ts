/**
 * Refuses raw edits that would turn a kept bold or emphasis marker into text. Typst reads a `*`
 * or `_` between two word characters as text, so an edit next to a marker it keeps must not leave
 * a word character on both sides of it. Every transaction the writing view applies passes this
 * check. Markers an edit writes itself are the planner's to check; this looks only at the opener
 * kept at an edit's end and the closer kept at its start.
 */
import { inlineNodes, inWord } from './projection'
import { mapRawOffset } from './media-uploads'
import { flattenTables } from './table-projection'
import type { InlineMark, Projection, RawEdit } from './types'

const encoder = new TextEncoder()
const isMarker = (byte: number | undefined) => byte === 42 || byte === 95

/**
 * Whether applying `edits` to `body`, which `projection` describes, leaves a strong or emphasis
 * marker outside every edit with a word character on both sides: an opener starting at an edit's
 * `to` or a closer ending at its `from`. Its neighbours are read in the result, so inserted text,
 * the kept text across a deletion and a touching edit's text all count.
 */
export function gluesMarker(projection: Projection, body: string, edits: readonly RawEdit[]): boolean {
  const raw = encoder.encode(body)
  if (!edits.length || raw.length !== projection.byteLength) return false
  const sorted = [...edits].sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to)
  const kept = (at: number) => isMarker(raw[at]) && !sorted.some(edit => edit.range.from <= at && at < edit.range.to)
  const marks = new Map<number, InlineMark>(), ends = new Map<number, InlineMark>()
  for (const node of flattenTables(projection).projection.nodes) {
    if (node.kind !== 'editable') continue
    for (const child of inlineNodes(node)) {
      if (child.kind !== 'text') continue
      for (const mark of child.marks) {
        if (mark.kind !== 'strong' && mark.kind !== 'emphasis') continue
        marks.set(mark.range.from, mark); ends.set(mark.range.to, mark)
      }
    }
  }
  // Each kept marker byte next to an edit: the opener at its end, the closer before its start.
  const markers = new Set<number>()
  for (const { range } of sorted) {
    if (marks.has(range.to) && kept(range.to)) markers.add(range.to)
    if (ends.has(range.from) && kept(range.from - 1)) markers.add(range.from - 1)
  }
  if (!markers.size) return false
  const result = apply(raw, sorted)
  return [...markers].some(at => {
    const moved = mapRawOffset(at, sorted, 'after')
    return inWord(result, moved, moved + 1)
  })
}

/** The bytes after `edits`, which are ascending and do not overlap. */
function apply(raw: Uint8Array, edits: readonly RawEdit[]): Uint8Array {
  const parts: Uint8Array[] = []
  let at = 0
  for (const edit of edits) {
    parts.push(raw.subarray(at, edit.range.from), encoder.encode(edit.insert))
    at = edit.range.to
  }
  parts.push(raw.subarray(at))
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let offset = 0
  for (const part of parts) { out.set(part, offset); offset += part.length }
  return out
}
