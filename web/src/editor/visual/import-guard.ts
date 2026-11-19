/**
 * Refuses raw edits that would break the `sakka.typ` import the writing view hides, or remove it
 * while a media call still uses it. The writing view's adapter runs it on every edit it applies:
 * typing and its planners' range, paste, table and media edits, and the toolbar's list, quote, rule
 * and snippet commands. Edits made in the Typst view do not pass it.
 * The import stays intact when no edit overlaps its text and the text keeps its own line: only
 * blank space before it on its line, and a line break, the body's end or the item list the media
 * planner extends right after it. Removing the whole import is allowed once no call needs it.
 */
import { mapRawOffset } from './media-uploads'
import { rawBytes } from './raw-text'
import type { Projection, RawEdit } from './types'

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
  if (removed) return projection.nodes.some(node => node.kind === 'editable' && node.media && (imported.wildcard || imported.names.includes(node.media.call))
    && !sorted.some(edit => edit.range.from <= node.range.from && node.range.to <= edit.range.to))
  if (!touched) return false
  const source = rawBytes(body), parts: Uint8Array[] = []
  let at = 0
  for (const edit of sorted) { parts.push(source.subarray(at, edit.range.from), rawBytes(edit.insert)); at = edit.range.to }
  parts.push(source.subarray(at))
  const raw = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  parts.reduce((offset, part) => { raw.set(part, offset); return offset + part.length }, 0)
  const start = mapRawOffset(from, sorted, 'after'), end = mapRawOffset(to, sorted.filter(edit => !extendsList(edit)), 'before')
  let before = start
  while (before > 0 && (raw[before - 1] === 32 || raw[before - 1] === 9)) before--
  if (before > 0 && raw[before - 1] !== 10 && raw[before - 1] !== 13) return true
  let after = end + sorted.filter(extendsList).reduce((sum, edit) => sum + rawBytes(edit.insert).length, 0)
  while (after < raw.length && (raw[after] === 32 || raw[after] === 9)) after++
  return after < raw.length && raw[after] !== 10 && raw[after] !== 13
}

