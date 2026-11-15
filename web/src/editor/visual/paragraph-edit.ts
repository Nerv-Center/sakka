import { displayToRaw, inlineNodes } from './projection'
import { createCoordinates } from './source-coordinates'
import { editMapper } from './table-projection'
import type { ByteRange, EditableNode, InlineMark, InlineNode, LiteralRun, ProjectionNode, RawEdit, VisualIntent } from './types'

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const bytes = (text: string) => encoder.encode(text).length
const same = (a: ByteRange, b: ByteRange) => a.from === b.from && a.to === b.to
const point = (at: number): ByteRange => ({ from: at, to: at })
/** Markers that start a heading, list, enum or term at a line start. */
const lineStartMarker = /^(?:=+|[-+/]|[0-9]+\.)(?:[ \t\r\n]|$)/
type Split = { edit: RawEdit; caret: number; nodes: ProjectionNode[] }
type Wrapper = { range: ByteRange; contentRange: ByteRange; open: string; close: string; mark?: InlineMark }

/** Split only proved content and wrapper boundaries, retaining every other source byte. */
export function paragraphEdit(node: EditableNode, intent: VisualIntent, body: string): Split | undefined {
  if (node.role && !['heading', 'listItem', 'quote'].includes(node.role) || node.trivia?.length) return undefined
  const children = inlineNodes(node)
  if (children.some(child => child.kind === 'opaque')) return undefined
  const selected = children.find((child): child is LiteralRun => child.kind === 'text' && same(child.range, intent.selection.runRange))
  if (!selected) return undefined
  const start = Math.min(intent.selection.anchor, intent.selection.head), end = Math.max(intent.selection.anchor, intent.selection.head)
  const from = displayToRaw(selected, start), to = displayToRaw(selected, end)
  if (from === undefined || to === undefined) return undefined
  const raw = encoder.encode(body), source = (range: ByteRange) => decoder.decode(raw.subarray(range.from, range.to))
  const content = node.contentRange ?? node.range
  const eol = createCoordinates(body).paragraphSeparator(from)
  if (typeof eol !== 'string') return undefined
  const prefix = source({ from: node.range.from, to: content.from }), suffix = source({ from: content.to, to: node.range.to })
  if (node.role === 'heading' && (!node.prefixRange || !same(node.prefixRange, { from: node.range.from, to: content.from }) || suffix)) return undefined
  if (node.role === 'listItem' && (!node.prefixRange || !same(node.prefixRange, { from: node.range.from, to: content.from }) || suffix)) return undefined
  // Empty list/quote content exits its wrapper; a preceding list newline needs a second EOL.
  if ((node.role === 'listItem' || node.role === 'quote') && content.from === content.to) {
    const insert = node.range.from && (raw[node.range.from-1] === 10 || raw[node.range.from-1] === 13) ? eol : ''
    const caret = node.range.from + bytes(insert)
    return { edit: { range: node.range, expected: source(node.range), insert }, caret,
      nodes: [...(insert ? [{ kind: 'opaque' as const, range: { from: node.range.from, to: caret }, reason: 'paragraph_separator' }] : []),
        { kind: 'editable', range: point(caret), text: '' }] }
  }
  const wrappers: Wrapper[] = []
  if (node.role === 'quote') wrappers.push({ range: node.range, contentRange: content, open: prefix, close: suffix })
  for (const mark of selected.marks) {
    const open = source({ from: mark.range.from, to: mark.contentRange.from }), close = source({ from: mark.contentRange.to, to: mark.range.to })
    const delimiter = { strong: '*', emphasis: '_', code: '`', link: undefined }[mark.kind]
    if (delimiter ? open !== delimiter || close !== delimiter : !open || !close) return undefined
    wrappers.push({ ...mark, open, close, mark })
  }
  let editFrom = from, editTo = to
  const left = wrappers.filter(wrapper => from > wrapper.contentRange.from), right = wrappers.filter(wrapper => to < wrapper.contentRange.to)
  for (const wrapper of wrappers) {
    if (from === wrapper.contentRange.from) editFrom = Math.min(editFrom, wrapper.range.from)
    if (to === wrapper.contentRange.to) editTo = Math.max(editTo, wrapper.range.to)
  }
  // The second half starts a line: a heading, list, enum or term marker there would change its structure.
  if (lineStartMarker.test(source({ from: editTo, to: Math.max(editTo, content.to) }).replace(/^[ \t]+/, ''))) return undefined
  const leftClose = [...left].reverse().map(wrapper => wrapper.close).join('')
  const rightOpen = right.map(wrapper => wrapper.open).join('')
  let continuation = ''
  if (node.role === 'listItem') {
    continuation = prefix
    if (node.number !== undefined) {
      if (!Number.isSafeInteger(node.number) || node.number >= Number.MAX_SAFE_INTEGER) return undefined
      const dot = prefix.indexOf('.'), digits = prefix.slice(0, dot)
      if (dot < 1 || !/^[0-9]+$/.test(digits) || Number(digits) !== node.number) return undefined
      continuation = String(node.number + 1).padStart(digits.length, '0') + prefix.slice(dot)
    }
  }
  const separator = node.role === 'listItem' ? eol : eol + eol
  const edit: RawEdit = { range: { from: editFrom, to: editTo }, expected: source({ from: editFrom, to: editTo }), insert: leftClose + separator + continuation + rightOpen }
  const map = editMapper([edit]), firstEnd = editFrom + bytes(leftClose), secondStart = firstEnd + bytes(separator)
  const caret = secondStart + bytes(continuation + rightOpen)
  const leftMarks = new Map<InlineMark, InlineMark>(), rightMarks = new Map<InlineMark, InlineMark>()
  let closeAt = editFrom
  for (const wrapper of [...left].reverse()) {
    if (wrapper.mark) leftMarks.set(wrapper.mark, { ...wrapper.mark, range: { from: wrapper.range.from, to: closeAt + bytes(wrapper.close) }, contentRange: { from: wrapper.contentRange.from, to: closeAt } })
    closeAt += bytes(wrapper.close)
  }
  let openAt = secondStart + bytes(continuation)
  for (const wrapper of right) {
    if (wrapper.mark) rightMarks.set(wrapper.mark, { ...wrapper.mark, range: { from: openAt, to: map.point(wrapper.range.to, 1) }, contentRange: { from: openAt + bytes(wrapper.open), to: map.point(wrapper.contentRange.to, 1) } })
    openAt += bytes(wrapper.open)
  }
  function shiftedMark(mark: InlineMark, side: 'left' | 'right'): InlineMark | undefined {
    const affected = selected!.marks.find(value => value.kind === mark.kind && same(value.range, mark.range))
    if (affected) return (side === 'left' ? leftMarks : rightMarks).get(affected)
    return { ...mark, range: map.range(mark.range), contentRange: map.range(mark.contentRange) }
  }
  function shiftedChild(child: InlineNode, side: 'left' | 'right'): InlineNode {
    if (child.kind !== 'text') return { ...child, range: map.range(child.range) }
    return { ...child, range: map.range(child.range), maps: child.maps.map(value => ({ ...value, range: map.range(value.range) })),
      marks: child.marks.flatMap(mark => { const next = shiftedMark(mark, side); return next ? [next] : [] }) }
  }
  function slice(begin: number, finish: number, side: 'left' | 'right'): LiteralRun | undefined {
    if (begin === finish) return undefined
    const maps = selected!.maps.flatMap(value => {
      const lo = Math.max(begin, value.display.from), hi = Math.min(finish, value.display.to)
      if (lo >= hi) return []
      // Retained content stays strictly on its own side of the inserted wrappers.
      const range = { from: displayToRaw(selected!, lo)!, to: displayToRaw(selected!, hi)! }
      const moved = side === 'left' ? range : { from: range.from + bytes(edit.insert) - editTo + editFrom, to: range.to + bytes(edit.insert) - editTo + editFrom }
      return [{ ...value, range: moved, display: { from: lo-begin, to: hi-begin } }]
    })
    return { ...selected!, range: { from: maps[0]!.range.from, to: maps.at(-1)!.range.to }, text: selected!.text.slice(begin, finish), maps,
      marks: selected!.marks.flatMap(mark => { const value = shiftedMark(mark, side); return value ? [value] : [] }) }
  }
  const index = children.indexOf(selected)
  const leftRun = slice(0, start, 'left'), rightRun = slice(end, selected.text.length, 'right')
  const leftChildren = [...children.slice(0, index).filter(value => value.kind !== 'text' || value.text).map(value => shiftedChild(value, 'left')), ...(leftRun ? [leftRun] : [])]
  const rightChildren = [...(rightRun ? [rightRun] : []), ...children.slice(index+1).filter(value => value.kind !== 'text' || value.text).map(value => shiftedChild(value, 'right'))]
  const firstQuote = node.role === 'quote' && left.some(value => !value.mark), secondQuote = node.role === 'quote' && right.some(value => !value.mark)
  function block(side: 'left' | 'right'): EditableNode {
    const first = side === 'left', children = first ? leftChildren : rightChildren
    const range = first ? { from: node.range.from, to: firstEnd } : { from: secondStart, to: map.point(node.range.to, 1) }
    const role = node.role === 'heading' && first ? 'heading' : node.role === 'listItem' ? 'listItem' : (first ? firstQuote : secondQuote) ? 'quote' : undefined
    const contentRange = { from: range.from + bytes(role === 'heading' || role === 'listItem' ? first ? prefix : continuation : role === 'quote' ? prefix : ''),
      to: range.to - bytes(role === 'quote' ? suffix : '') }
    const result: EditableNode = { kind: 'editable', range, text: children.map(value => value.kind === 'text' ? value.text : '\n').join(''), children }
    if (role) {
      result.role = role; result.contentRange = contentRange
      if (role === 'heading') result.level = node.level
      if (role === 'heading' || role === 'listItem') result.prefixRange = { from: range.from, to: contentRange.from }
      if (role === 'listItem') { result.ordered = node.ordered; if (node.number !== undefined) result.number = node.number + (first ? 0 : 1) }
      if (role !== 'heading') result.capabilities = ['replace', 'paragraph', 'break', 'inlineMark', 'link']
    }
    if (!children.length) result.children = [{ kind: 'text', range: point(contentRange.from), text: '', marks: [], maps: [{ kind: 'identity', range: point(contentRange.from), display: point(0) }] }]
    return result
  }
  return { edit, caret, nodes: [block('left'), { kind: 'opaque', range: { from: firstEnd, to: secondStart }, reason: 'paragraph_separator' }, block('right')] }
}
