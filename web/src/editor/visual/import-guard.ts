/**
 * Refuses raw edits that would break the `sakka.typ` import the writing view hides, or remove it
 * while anything left in the body can still need it. The writing view's adapter runs it on every
 * edit it applies: typing and its planners' range, paste, table and media edits, and the toolbar's
 * list, quote, rule and snippet commands. Edits made in the Typst view do not pass it.
 * The import stays intact when no edit overlaps its text and the text keeps its own line: only
 * blank space before it on its line, and a line break, the body's end or the item list the media
 * planner extends right after it. Removing the whole import is allowed only once nothing needs it:
 * no `#name` call of a name it imports is left in the body, and no Typst block, Typst inside a
 * paragraph or media block is left after it, since code there can use a name without a `#` call
 * (`#show: spoiler`, `#let pic = media(...)`).
 */
import { mapRawOffset } from './media-uploads'
import { isBlankByte, rawBytes } from './raw-text'
import type { Projection, ProjectionNode, RawEdit } from './types'

/** Whether applying `edits` to `body`, which `projection` describes, breaks or wrongly removes its `sakka.typ` import. */
export function breaksSakkaImport(projection: Projection, body: string, edits: readonly RawEdit[]): boolean {
  const imported = projection.sakkaImport
  if (!imported) return false
  const { from, to } = imported.range
  const sorted = [...edits].sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to)
  // The media planner adds a name to the item list at its end.
  const extendsList = (edit: RawEdit) => edit.range.from === imported.itemsEnd && edit.range.to === imported.itemsEnd && edit.insert.startsWith(',')
  let removed = false, touched = false
  for (const edit of sorted) {
    const { from: start, to: end } = edit.range
    if (extendsList(edit)) { touched = true; continue }
    if (start <= from && end >= to && end > start) { removed = true; continue }
    if (start < to && end > from || start > from && start < to) return true
    if (end === from || start === to) touched = true
  }
  if (removed) {
    const source = rawBytes(body)
    // A move to the top, as a picture inserted above the import makes it, writes it again first with every name it had.
    if (sorted.some(edit => edit.range.from === 0 && reimports(edit.insert, imported))) return false
    const kept = (node: ProjectionNode) => !sorted.some(edit => edit.range.from <= node.range.from && node.range.to <= edit.range.to)
    if (projection.nodes.some(node => node.range.from >= to && kept(node) && holdsTypst(node, source))) return true
    const text = new TextDecoder().decode(applied(source, sorted))
    return imported.names.some(name => new RegExp(`#${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\p{L}\\p{N}_-])`, 'u').test(text))
  }
  if (!touched) return false
  const raw = applied(rawBytes(body), sorted)
  const start = mapRawOffset(from, sorted, 'after'), end = mapRawOffset(to, sorted.filter(edit => !extendsList(edit)), 'before')
  let before = start
  while (before > 0 && (raw[before - 1] === 32 || raw[before - 1] === 9)) before--
  if (before > 0 && raw[before - 1] !== 10 && raw[before - 1] !== 13) return true
  let after = end + sorted.filter(extendsList).reduce((sum, edit) => sum + rawBytes(edit.insert).length, 0)
  while (after < raw.length && (raw[after] === 32 || raw[after] === 9)) after++
  return after < raw.length && raw[after] !== 10 && raw[after] !== 13
}

/** Whether a node is or holds Typst the import can bind: a Typst block that is not blank, a media block, or Typst inside a paragraph. */
function holdsTypst(node: ProjectionNode, source: Uint8Array): boolean {
  if (node.kind === 'opaque') return !source.subarray(node.range.from, node.range.to).every(isBlankByte)
  return !!node.media || !!node.children?.some(child => child.kind === 'opaque')
}

/** Whether `text` starts with a `sakka.typ` import of every name `imported` lists, and `*` when it has it. */
function reimports(text: string, imported: NonNullable<Projection['sakkaImport']>): boolean {
  const items = /^#import "sakka\.typ": ([^\r\n]*)/.exec(text)?.[1]
  if (items === undefined) return false
  const names = items.split(',').map(name => name.trim())
  return (!imported.wildcard || names.includes('*')) && imported.names.every(name => names.includes(name))
}

/** `source` with sorted, non-overlapping `edits` applied. */
function applied(source: Uint8Array, edits: readonly RawEdit[]): Uint8Array {
  const parts: Uint8Array[] = []
  let at = 0
  for (const edit of edits) { parts.push(source.subarray(at, edit.range.from), rawBytes(edit.insert)); at = edit.range.to }
  parts.push(source.subarray(at))
  const raw = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  parts.reduce((offset, part) => { raw.set(part, offset); return offset + part.length }, 0)
  return raw
}
