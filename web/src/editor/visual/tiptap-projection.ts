import { paragraphEdit } from './paragraph-edit'
import { flattenTables, isTable } from './table-projection'
import { displayToRaw, encodeLiteral, inlineNodes, literalContext } from './projection'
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
    if (contains) result.structuralRevision = projection.revision
    return result
  }
  let replacement: ProjectionNode[]
  const index = children.indexOf(selected)
  const before = children.slice(0, index).map(child), after = children.slice(index + 1).map(child)
  if (intent.kind === 'heading') {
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
  } else if (intent.kind === 'inlineMark' || intent.kind === 'link') {
    const result = node(active), middle = slice(start, end)
    if (intent.kind === 'inlineMark' && intent.action === 'remove') {
      middle.marks = middle.marks.filter(value => value.kind !== intent.mark)
      // Delimiter deletions alone, or one rewrite of a code span; any further escape needs a parse.
      const replaced = intent.mark === 'code' && edits.length === 1
      if (!replaced && !(edits.length === 2 && edits.every(value => value.insert === ''))) return undefined
      if (replaced) {
        if (body === undefined) return undefined
        const context = literalContext(new TextEncoder().encode(body), edits[0]!.range.from, edits[0]!.range.to, active)
        const encoded = encodeLiteral(middle.text, context, false, true)
        if (!encoded || encoded.raw !== edits[0]!.insert) return undefined
        const offset = point(edits[0]!.range.from, -1)
        middle.range = { from: offset, to: offset + bytes(encoded.raw) }
        middle.maps = encoded.maps.map(value => ({ ...value, range: { from: value.range.from + offset, to: value.range.to + offset } }))
      }
    } else {
      const kind = intent.kind === 'link' ? 'link' : intent.mark
      const whole = { from: point(from, -1), to: point(to, 1) }
      const content = { from: point(from, 1), to: point(to, -1) }
      if (kind === 'code' && edits.length === 1) {
        content.from = whole.from + 1; content.to = whole.to - 1
        middle.range = content
        middle.maps = [{ kind: 'identity', range: content, display: { from: 0, to: middle.text.length } }]
      }
      middle.marks.push({ kind, range: whole, contentRange: content, ...(intent.kind === 'link' ? { href: intent.href } : {}) })
    }
    result.children = [...before, ...(start ? [slice(0, start)] : []), middle, ...(end < selected.text.length ? [slice(end, selected.text.length)] : []), ...after]
    result.text = displayText(result.children)
    replacement = [result]
  } else return undefined
  return { ...projection, revision, byteLength: projection.byteLength + edits.reduce((sum, edit) => sum + bytes(edit.insert) - edit.range.to + edit.range.from, 0),
    tableInsertionEnd: projection.tableInsertionEnd === undefined ? undefined : point(projection.tableInsertionEnd, 1),
    nodes: projection.nodes.flatMap(value => value === active ? replacement : value.kind === 'editable' ? [node(value)] : [{ ...value, range: range(value.range) }]),
    diagnostics: projection.diagnostics.map(value => ({ ...value, range: range(value.range) })) }
}
function displayText(nodes: InlineNode[]): string {
  return nodes.map(node => node.kind === 'text' ? node.text : node.kind === 'break' ? '\n' : '\ufffc').join('')
}
