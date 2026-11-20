import { paragraphEdit } from './paragraph-edit'
import { flattenTables, isTable } from './table-projection'
import { displayToRaw, inlineNodes } from './projection'
import { moveMedia, moveProjectionOffsets } from './projection-offsets'
import { escapeAt } from './range-edit'
import type { ByteRange, EditableNode, InlineMark, InlineNode, LiteralMap, LiteralRun, Projection, ProjectionNode, RawEdit, VisualIntent } from './types'

const bytes = (text: string) => new TextEncoder().encode(text).length
const same = (a: ByteRange, b: ByteRange) => a.from === b.from && a.to === b.to

/** Advance only a command already proved by planVisualEdit; no source is parsed here. */
export function advanceCommandProjection(projection: Projection, intent: VisualIntent, edits: RawEdit[], revision: number, body?: string): Projection | undefined {
  if (!['paragraph', 'break', 'heading', 'inlineMark', 'link'].includes(intent.kind)) return undefined
  if (projection.nodes.some(isTable)) {
    const flat = flattenTables(projection), next = advanceCommandProjection(flat.projection, intent, edits, revision, body)
    return next ? flat.restore(next, edits) : undefined
  }
  const active = projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && same(node.range, intent.nodeRange))
  if (!active) return undefined
  const children = inlineNodes(active)
  const selected = children.find((node): node is LiteralRun => node.kind === 'text' && same(node.range, intent.selection.runRange))
  if (!selected) return undefined
  // An edit that writes one escaped scalar of the run as itself, such as a typed space the planner
  // writes plainly beside the command's own edit, is applied first; the command then advances as usual.
  const plain = edits.length > 1 ? edits.findIndex(edit => selected.maps.some(map => map.kind === 'escape' && same(map.range, edit.range)
    && selected.text.slice(map.display.from, map.display.to) === edit.insert)) : -1
  if (plain >= 0) {
    const respelled = edits[plain]!, width = bytes(respelled.insert), shift = width - (respelled.range.to - respelled.range.from)
    const nodes = escapeAt(projection.nodes, respelled.range.from, respelled.range.to - respelled.range.from, width, 'identity')
    if (!nodes) return undefined
    const move = (value: number) => value >= respelled.range.to ? value + shift : value
    const moved = (value: ByteRange): ByteRange => ({ from: move(value.from), to: move(value.to) })
    const encoded = new TextEncoder().encode(body ?? ''), decoder = new TextDecoder()
    const nextBody = body === undefined ? undefined : decoder.decode(encoded.subarray(0, respelled.range.from)) + respelled.insert + decoder.decode(encoded.subarray(respelled.range.to))
    return advanceCommandProjection({ ...projection, nodes, byteLength: projection.byteLength + shift, ...moveProjectionOffsets(projection, move),
      diagnostics: projection.diagnostics.map(diagnostic => ({ ...diagnostic, range: moved(diagnostic.range) })) },
    { ...intent, nodeRange: moved(intent.nodeRange), selection: { ...intent.selection, runRange: moved(intent.selection.runRange) } },
    edits.filter((_, index) => index !== plain).map(edit => ({ ...edit, range: moved(edit.range) })), revision, nextBody)
  }
  const start = Math.min(intent.selection.anchor, intent.selection.head), end = Math.max(intent.selection.anchor, intent.selection.head)
  const from = displayToRaw(selected, start), to = displayToRaw(selected, end)
  if (from === undefined || to === undefined) return undefined
  // The table-insertion caller reuses a plain split; wrapped blocks require source proof.
  if (intent.kind === 'paragraph' && body === undefined && (active.role !== undefined || selected.marks.length)) return undefined
  function point(position: number, association: -1 | 1): number {
    let delta = 0
    for (const edit of edits) {
      if (position < edit.range.from || position === edit.range.from && association < 0) break
      if (position < edit.range.to || position === edit.range.to && association < 0) return edit.range.from + delta + (association < 0 ? 0 : bytes(edit.insert))
      delta += bytes(edit.insert) - edit.range.to + edit.range.from
    }
    return position + delta
  }
  const range = (value: ByteRange, contains = false): ByteRange => ({ from: point(value.from, contains ? -1 : 1), to: point(value.to, contains ? 1 : -1) })
  function mark(value: InlineMark): InlineMark {
    const contains = selected!.marks.some(own => own.kind === value.kind && same(own.range, value.range))
    return { ...value, range: range(value.range, contains), contentRange: range(value.contentRange, contains) }
  }
  function child(value: InlineNode): InlineNode {
    if (value.kind !== 'text') return { ...value, range: range(value.range) }
    return { ...value, range: range(value.range), marks: value.marks.map(mark), maps: value.maps.map(map => ({ ...map, range: range(map.range) })) }
  }
  function slice(begin: number, finish: number): LiteralRun {
    const raw = { from: displayToRaw(selected!, begin)!, to: displayToRaw(selected!, finish)! }
    const maps: LiteralMap[] = selected!.maps.flatMap(map => {
      const left = Math.max(begin, map.display.from), right = Math.min(finish, map.display.to)
      if (left >= right) return []
      return [{ kind: map.kind, range: range({ from: displayToRaw(selected!, left)!, to: displayToRaw(selected!, right)! }), display: { from: left-begin, to: right-begin } }]
    })
    const shifted = range(raw)
    if (!maps.length) maps.push({ kind: 'identity', range: { from: point(raw.from, begin === 0 ? -1 : 1), to: point(raw.to, begin === 0 ? -1 : 1) }, display: { from: 0, to: 0 } })
    return { ...selected!, text: selected!.text.slice(begin, finish), range: maps.length === 1 && begin === finish ? maps[0]!.range : shifted, maps, marks: selected!.marks.map(mark) }
  }
  function node(value: EditableNode): EditableNode {
    const contains = value === active
    const result = { ...value, range: range(value.range, contains), children: inlineNodes(value).map(child) }
    if (value.contentRange) result.contentRange = range(value.contentRange, contains)
    if (value.prefixRange) result.prefixRange = range(value.prefixRange)
    if (value.trivia) result.trivia = value.trivia.map(value => range(value))
    if (value.media) result.media = moveMedia(value.media, point(value.range.from, 1) - value.range.from)
    if (contains) result.structuralRevision = projection.revision
    return result
  }
  let replacement: ProjectionNode[]
  const index = children.indexOf(selected)
  const before = children.slice(0, index).map(child), after = children.slice(index + 1).map(child)
  if (intent.kind === 'heading') {
    // A heading made a paragraph may also gain an escape and a line break; its blocks come from the parse.
    if (edits.length !== 1) return undefined
    const result = node(active), prefix = edits[0]!
    result.contentRange = { from: point((active.contentRange ?? active.range).from, 1), to: point((active.contentRange ?? active.range).to, 1) }
    if (intent.level) {
      result.role = 'heading'; result.level = intent.level
      result.prefixRange = { from: point(prefix.range.from, -1), to: point(prefix.range.from, -1) + bytes(prefix.insert) }
    } else { delete result.role; delete result.level; delete result.prefixRange }
    replacement = [result]
  } else if (intent.kind === 'paragraph' && body !== undefined) {
    const split = paragraphEdit(active, intent, body)
    if (!split || edits.length !== 1 || JSON.stringify(split.edit) !== JSON.stringify(edits[0])) return undefined
    replacement = split.nodes.map(value => value.kind === 'editable' ? { ...value, structuralRevision: revision } : value)
  } else if (intent.kind === 'paragraph' || intent.kind === 'break') {
    const left = slice(0, start), right = slice(end, selected.text.length)
    // Both empty halves retain their own side of the newly inserted separator.
    if (!left.text) left.range = left.maps[0]!.range = { from: point(from, -1), to: point(from, -1) }
    if (!right.text) right.range = right.maps[0]!.range = { from: point(to, 1), to: point(to, 1) }
    const separator = { from: point(from, -1), to: point(to, 1) }
    if (intent.kind === 'break') {
      const result = node(active)
      result.children = [...before, left, { kind: 'break', range: separator }, right, ...after]
      result.text = displayText(result.children)
      replacement = [result]
    } else {
      const first = node(active), second = node(active)
      first.range = { from: point(active.range.from, -1), to: separator.from }
      second.range = { from: separator.to, to: point(active.range.to, 1) }
      first.children = [...before, left]; second.children = [right, ...after]
      first.text = displayText(first.children); second.text = displayText(second.children)
      delete first.contentRange; delete second.contentRange
      if (first.trivia) first.trivia = first.trivia.filter(item => item.to <= separator.from)
      if (second.trivia) second.trivia = second.trivia.filter(item => item.from >= separator.to)
      replacement = [first, { kind: 'opaque', range: separator, reason: 'paragraph_separator' }, second]
    }
  } else if (intent.kind === 'inlineMark' && intent.action === 'remove') {
    const existing = selected.marks.find(value => value.kind === intent.mark)
    if (!existing || body === undefined) return undefined
    const runs = removedMarkRuns(children, existing, edits, new TextEncoder().encode(body), point)
    if (!runs) return undefined
    const result = node(active)
    result.children = runs.map(value => value.kind !== 'text' ? child(value) : { ...value, marks: value.marks.filter(own => !(own.kind === existing.kind && same(own.range, existing.range))).map(mark) })
    result.text = displayText(result.children)
    replacement = [result]
  } else if (intent.kind === 'inlineMark' || intent.kind === 'link') {
    const result = node(active), middle = slice(start, end)
    const kind = intent.kind === 'link' ? 'link' : intent.mark
    const whole = { from: point(from, -1), to: point(to, 1) }
    const content = { from: point(from, 1), to: point(to, -1) }
    if (kind === 'code' && edits.length === 1) {
      content.from = whole.from + 1; content.to = whole.to - 1
      middle.range = content
      middle.maps = [{ kind: 'identity', range: content, display: { from: 0, to: middle.text.length } }]
    }
    middle.marks.push({ kind, range: whole, contentRange: content, ...(intent.kind === 'link' ? { href: intent.href } : {}) })
    result.children = [...before, ...(start ? [slice(0, start)] : []), middle, ...(end < selected.text.length ? [slice(end, selected.text.length)] : []), ...after]
    result.text = displayText(result.children)
    replacement = [result]
  } else return undefined
  return { ...projection, revision, byteLength: projection.byteLength + edits.reduce((sum, edit) => sum + bytes(edit.insert) - edit.range.to + edit.range.from, 0),
    ...moveProjectionOffsets(projection, point),
    nodes: projection.nodes.flatMap(value => value === active ? replacement : value.kind === 'editable' ? [node(value)] : [{ ...value, range: range(value.range) }]),
    diagnostics: projection.diagnostics.map(value => ({ ...value, range: range(value.range) })) }
}
function displayText(nodes: InlineNode[]): string {
  return nodes.map(node => node.kind === 'text' ? node.text : node.kind === 'break' ? '\n' : '\ufffc').join('')
}
/**
 * The node's runs after a mark removal planned by planVisualEdit. The edits may only delete
 * the mark's delimiters and spell each retained scalar inside them as itself or as one
 * escape (a joint escape, or code text re-encoded); escaped scalars get escape maps and every
 * other map moves with the edits. Anything else returns undefined.
 */
function removedMarkRuns(children: InlineNode[], removed: InlineMark, edits: RawEdit[], raw: Uint8Array, point: (position: number, association: -1 | 1) => number): InlineNode[] | undefined {
  const touched = (from: number, to: number) => edits.some(edit => edit.range.from < to && from < edit.range.to)
  const delimiter = (at: number) => at >= removed.range.from && at < removed.range.to && !(at >= removed.contentRange.from && at < removed.contentRange.to)
  // Each retained scalar inside an edit, by its old raw start; it must be spelled as itself in the old source.
  const scalars = new Map<number, { to: number; text: string }>()
  for (const child of children) {
    if (child.kind !== 'text') continue
    for (const map of child.maps) {
      if (!touched(map.range.from, map.range.to)) continue
      if (map.kind !== 'identity') return undefined
      let at = map.range.from
      for (const text of child.text.slice(map.display.from, map.display.to)) {
        const to = at + bytes(text)
        if (touched(at, to)) scalars.set(at, { to, text })
        at = to
      }
    }
  }
  const placed = new Map<number, { from: number; to: number; escaped: boolean }>()
  let delta = 0, previous = 0
  for (const edit of edits) {
    if (edit.range.from < previous || edit.range.to > raw.length) return undefined
    const base = edit.range.from + delta
    let cursor = 0, at = edit.range.from
    while (at < edit.range.to) {
      if (delimiter(at)) { at++; continue }
      const scalar = scalars.get(at)
      const spelled = scalar && scalar.to <= edit.range.to ? spelling(edit.insert, cursor, scalar.text) : undefined
      if (!scalar || !spelled) return undefined
      placed.set(at, { from: base + bytes(edit.insert.slice(0, cursor)), to: base + bytes(edit.insert.slice(0, cursor + spelled.length)), escaped: spelled.escaped })
      cursor += spelled.length; at = scalar.to
    }
    if (cursor !== edit.insert.length) return undefined
    delta += bytes(edit.insert) - edit.range.to + edit.range.from; previous = edit.range.to
  }
  return children.map(child => {
    if (child.kind !== 'text') return child
    const maps: LiteralMap[] = []
    const push = (map: LiteralMap) => {
      const prior = maps.at(-1)
      if (prior?.kind === 'identity' && map.kind === 'identity' && prior.range.to === map.range.from && prior.display.to === map.display.from) { prior.range.to = map.range.to; prior.display.to = map.display.to }
      else maps.push(map)
    }
    for (const map of child.maps) {
      if (!touched(map.range.from, map.range.to)) { push({ ...map, range: { from: point(map.range.from, 1), to: point(map.range.to, -1) }, display: { ...map.display } }); continue }
      let at = map.range.from, display = map.display.from
      for (const text of child.text.slice(map.display.from, map.display.to)) {
        const to = at + bytes(text), moved = placed.get(at)
        const range = moved ? { from: moved.from, to: moved.to } : { from: point(at, 1), to: point(to, -1) }
        push({ kind: moved?.escaped ? 'escape' : 'identity', range, display: { from: display, to: display + text.length } })
        at = to; display += text.length
      }
    }
    return { ...child, range: { from: maps[0]!.range.from, to: maps.at(-1)!.range.to }, maps }
  })
}
/** How `insert` spells display scalar `text` at `at`: as itself, a backslash and itself, or `\u{...}`. */
function spelling(insert: string, at: number, text: string): { length: number; escaped: boolean } | undefined {
  if (insert[at] !== '\\') return insert.startsWith(text, at) ? { length: text.length, escaped: false } : undefined
  if (insert.startsWith('\\u{', at)) {
    const close = insert.indexOf('}', at), digits = insert.slice(at + 3, close)
    return close > 0 && /^[0-9a-fA-F]{1,6}$/.test(digits) && Number.parseInt(digits, 16) <= 0x10ffff && String.fromCodePoint(Number.parseInt(digits, 16)) === text ? { length: close + 1 - at, escaped: true } : undefined
  }
  return insert.startsWith(text, at + 1) ? { length: 1 + text.length, escaped: true } : undefined
}

/** Rebuild only the proposed source patch for structural preview, never from PM content. */
export function applyPlannedEdits(body: string, edits: RawEdit[]): string {
  const raw = new TextEncoder().encode(body), decoder = new TextDecoder('utf-8', { fatal: true })
  const parts: string[] = []
  let from = 0
  for (const edit of edits) { parts.push(decoder.decode(raw.subarray(from, edit.range.from)), edit.insert); from = edit.range.to }
  parts.push(decoder.decode(raw.subarray(from)))
  return parts.join('')
}
