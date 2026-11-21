/** Reduces clipboard text or HTML to the blocks and marks the writing view holds. Reads only; writes no source. */
import { isSafeLink, type InlineRun } from './clipboard'
import type { PasteMode } from './editor-host'

export type PastedBlock =
  | { kind: 'paragraph'; content: InlineRun[] }
  | { kind: 'heading'; level: 1 | 2 | 3; content: InlineRun[] }
  | { kind: 'listItem'; ordered: boolean; content: InlineRun[] }

export type PasteContentError = { kind: 'error'; code: 'empty' | 'limit' }

/** Bytes mean UTF-8 bytes of the string that gets parsed. */
export const PASTE_LIMITS: Readonly<{ maxInputBytes: 1048576; maxBlocks: 5000 }> = Object.freeze({
  maxInputBytes: 1048576, maxBlocks: 5000,
} as const)

/** The same element depth the table parser allows. */
const MAX_DEPTH = 64

type Head = PastedBlock extends infer Block ? (Block extends PastedBlock ? Omit<Block, 'content'> : never) : never
type Mark = { kind: 'strong' } | { kind: 'emphasis' } | { kind: 'link'; href: string }
type Segment =
  | { kind: 'text'; text: string; marks: readonly Mark[] }
  | { kind: 'break'; soft: boolean; marks: readonly Mark[] }

const LIMIT = Symbol('limit')
const encoder = new TextEncoder()
const PARAGRAPH: Head = { kind: 'paragraph' }

/** Dropped with everything inside them. `o:p` is the empty paragraph marker Word adds. */
const DROPPED = new Set([
  'SCRIPT', 'STYLE', 'HEAD', 'META', 'LINK', 'TITLE', 'O:P',
  'IMG', 'VIDEO', 'SVG', 'CANVAS', 'IFRAME', 'OBJECT', 'EMBED', 'INPUT', 'SELECT', 'TEXTAREA', 'BUTTON',
])
const BLOCKS = new Set([
  'ADDRESS', 'ARTICLE', 'ASIDE', 'BLOCKQUOTE', 'BODY', 'CAPTION', 'CENTER', 'DD', 'DETAILS', 'DIALOG', 'DIV', 'DL', 'DT',
  'FIELDSET', 'FIGCAPTION', 'FIGURE', 'FOOTER', 'FORM', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'HEADER', 'HGROUP', 'HR',
  'HTML', 'LEGEND', 'LI', 'MAIN', 'MENU', 'NAV', 'OL', 'P', 'PRE', 'SECTION', 'SUMMARY', 'TABLE', 'TBODY', 'TD',
  'TFOOT', 'TH', 'THEAD', 'TR', 'UL',
])
const HTML_SPACE = /[ \t\n\r\f\u00a0]+/g

/** Whether clipboard text or HTML is over the paste limit, and so must not be parsed. */
export function overPasteLimit(value: string): boolean {
  // Every UTF-16 code unit costs at least one UTF-8 byte.
  return value.length > PASTE_LIMITS.maxInputBytes || encoder.encode(value).length > PASTE_LIMITS.maxInputBytes
}

function readText(text: string): PastedBlock[] {
  const blocks: PastedBlock[] = []
  for (const line of text.replace(/\r\n?/g, '\n').split('\n')) {
    if (!line.trim()) continue
    if (blocks.length >= PASTE_LIMITS.maxBlocks) throw LIMIT
    blocks.push({ kind: 'paragraph', content: [{ kind: 'text', text: line }] })
  }
  return blocks
}

/** `font-weight` and `font-style` from an inline style attribute. Parsed here rather than through
 * `element.style`, whose handling differs between browsers and DOM shims. A later declaration wins. */
function fontStyle(style: string): { weight?: string; style?: string } {
  const result: { weight?: string; style?: string } = {}
  let start = 0
  let quote = ''
  const declare = (end: number) => {
    const declaration = style.slice(start, end)
    start = end + 1
    const colon = declaration.indexOf(':')
    if (colon < 0) return
    const name = declaration.slice(0, colon).trim().toLowerCase()
    const value = declaration.slice(colon + 1).replace(/!\s*important\s*$/i, '').trim().toLowerCase()
    if (name === 'font-weight') result.weight = value
    else if (name === 'font-style') result.style = value
  }
  for (let i = 0; i < style.length; i++) {
    const char = style[i]
    if (quote) {
      if (char === '\\') i++
      else if (char === quote) quote = ''
    } else if (char === '"' || char === "'") quote = char
    else if (char === ';') declare(i)
  }
  declare(style.length)
  return result
}

/** Strong or emphasis the element adds itself: `true` adds, `false` cancels its own tag's mark, `undefined` leaves it. */
function weightMark(value: string | undefined): boolean | undefined {
  if (value === undefined) return undefined
  if (value === 'bold') return true
  if (value === 'normal' || value === 'lighter') return false
  if (!/^\d+(\.\d+)?$/.test(value)) return undefined
  const weight = Number(value)
  return weight >= 600 ? true : weight <= 400 ? false : undefined
}

function italicMark(value: string | undefined): boolean | undefined {
  return value === 'italic' ? true : value === 'normal' ? false : undefined
}

function elementMarks(element: Element, tag: string, marks: readonly Mark[]): readonly Mark[] {
  const style = fontStyle(element.getAttribute('style') ?? '')
  const weight = weightMark(style.weight)
  const italic = italicMark(style.style)
  const strong = weight ?? (tag === 'B' || tag === 'STRONG')
  const emphasis = italic ?? (tag === 'I' || tag === 'EM')
  const href = tag === 'A' ? element.getAttribute('href') : null
  const added: Mark[] = []
  // A mark inside the same mark adds nothing; a link inside a link keeps only its text.
  if (strong && !marks.some(mark => mark.kind === 'strong')) added.push({ kind: 'strong' })
  if (emphasis && !marks.some(mark => mark.kind === 'emphasis')) added.push({ kind: 'emphasis' })
  if (href !== null && isSafeLink(href) && !marks.some(mark => mark.kind === 'link')) added.push({ kind: 'link', href })
  return added.length ? [...marks, ...added] : marks
}

function headFor(tag: string, list: boolean | null): Head {
  if (/^H[1-6]$/.test(tag)) return { kind: 'heading', level: Math.min(Number(tag[1]), 3) as 1 | 2 | 3 }
  if (tag === 'LI' && list !== null) return { kind: 'listItem', ordered: list }
  return PARAGRAPH
}

/** Collapses whitespace, trims block edges and the spaces around breaks, drops edge breaks.
 * A soft break (a paragraph edge inside a list item) becomes one break only between content. */
function normalise(segments: Segment[]): Segment[] {
  const spaced: Segment[] = []
  let afterSpace = true
  const trimEnd = () => {
    const last = spaced.at(-1)
    if (last?.kind !== 'text' || !last.text.endsWith(' ')) return
    last.text = last.text.slice(0, -1)
    if (!last.text) spaced.pop()
  }
  for (const segment of segments) {
    if (segment.kind === 'break') {
      trimEnd()
      afterSpace = true
      spaced.push(segment)
      continue
    }
    let text = segment.text.replace(HTML_SPACE, ' ')
    if (afterSpace && text.startsWith(' ')) text = text.slice(1)
    if (!text) continue
    afterSpace = text.endsWith(' ')
    spaced.push({ ...segment, text })
  }
  trimEnd()
  const result: Segment[] = []
  for (const segment of spaced) {
    const last = result.at(-1)
    if (segment.kind === 'break') {
      if (!last) continue
      if (last.kind === 'break') {
        if (segment.soft) continue
        if (last.soft) { result[result.length - 1] = segment; continue }
      }
    }
    result.push(segment)
  }
  while (result.at(-1)?.kind === 'break') result.pop()
  return result
}

function sameMark(a: Mark | undefined, b: Mark): boolean {
  return a?.kind === b.kind && (a.kind !== 'link' || (b.kind === 'link' && a.href === b.href))
}

/** Groups segments by their marks in opening order, merging adjacent text and adjacent runs of the same mark. */
function runs(segments: Segment[], level: number): InlineRun[] {
  const result: InlineRun[] = []
  for (let i = 0; i < segments.length;) {
    const segment = segments[i]!
    const mark = segment.marks[level]
    if (!mark) {
      i++
      const last = result.at(-1)
      if (segment.kind === 'break') result.push({ kind: 'break' })
      else if (last?.kind === 'text') last.text += segment.text
      else result.push({ kind: 'text', text: segment.text })
      continue
    }
    let end = i + 1
    while (end < segments.length && sameMark(segments[end]!.marks[level], mark)) end++
    const group = segments.slice(i, end)
    const children = runs(group, level + 1)
    i = end
    // A mark holding only breaks has nothing to format.
    if (!group.some(item => item.kind === 'text')) result.push(...children)
    else if (mark.kind === 'link') result.push({ kind: 'link', href: mark.href, children })
    else result.push({ kind: mark.kind, children })
  }
  return result
}

interface Item { ended: boolean }
interface Context { marks: readonly Mark[]; list: boolean | null; row: boolean; item: Item | null; depth: number }

function readHtml(html: string): PastedBlock[] {
  // Template contents are inert: no script runs and no image loads.
  const template = document.createElement('template')
  template.innerHTML = html
  const blocks: PastedBlock[] = []
  let segments: Segment[] = []
  let head: Head = PARAGRAPH

  function flush() {
    const content = runs(normalise(segments), 0)
    segments = []
    if (!content.length) return
    if (blocks.length >= PASTE_LIMITS.maxBlocks) throw LIMIT
    blocks.push({ ...head, content })
  }

  function within(next: Head, element: Element, context: Context) {
    flush()
    const saved = head
    head = next
    walk(element, context)
    flush()
    head = saved
  }

  function walk(parent: Node, context: Context) {
    for (const child of parent.childNodes) {
      if (child.nodeType === 3) {
        segments.push({ kind: 'text', text: child.textContent ?? '', marks: context.marks })
        continue
      }
      if (child.nodeType !== 1) continue
      const depth = context.depth + 1
      if (depth > MAX_DEPTH) throw LIMIT
      const element = child as Element
      const tag = element.tagName.toUpperCase()
      if (DROPPED.has(tag)) continue
      const inItem = context.item !== null && !context.item.ended
      if (tag === 'BR') {
        if (context.row) segments.push({ kind: 'text', text: ' ', marks: context.marks })
        else segments.push({ kind: 'break', soft: false, marks: context.marks })
        continue
      }
      const inner: Context = { ...context, depth, marks: elementMarks(element, tag, context.marks) }
      if (!BLOCKS.has(tag)) {
        walk(element, inner)
      } else if (context.row) {
        // A table row is one paragraph: its cells and their blocks are separated by spaces.
        segments.push({ kind: 'text', text: ' ', marks: context.marks })
        walk(element, inner)
        segments.push({ kind: 'text', text: ' ', marks: context.marks })
      } else if (inItem && (tag === 'UL' || tag === 'OL')) {
        // A nested list ends the item; its items follow, flattened.
        context.item!.ended = true
        flush()
        head = PARAGRAPH
        within(PARAGRAPH, element, { ...inner, list: tag === 'OL', item: null })
      } else if (inItem) {
        const soft = (): Segment => ({ kind: 'break', soft: true, marks: context.marks })
        segments.push(soft())
        walk(element, tag === 'TR' ? { ...inner, row: true } : inner)
        segments.push(soft())
      } else if (tag === 'TR') {
        within(PARAGRAPH, element, { ...inner, row: true })
      } else if (tag === 'LI') {
        within(headFor(tag, context.list), element, { ...inner, item: { ended: false } })
      } else if (tag === 'UL' || tag === 'OL') {
        within(PARAGRAPH, element, { ...inner, list: tag === 'OL' })
      } else {
        within(headFor(tag, context.list), element, inner)
      }
    }
  }

  walk(template.content, { marks: [], list: null, row: false, item: null, depth: 0 })
  flush()
  return blocks
}

/** Plain mode, or blank HTML, reads the text; otherwise the HTML. Oversized input is refused, never truncated
 * or swapped for the text, so formatting is never dropped without the user knowing. */
export function parseClipboardContent(input: { text: string; html: string }, mode: PasteMode): PastedBlock[] | PasteContentError {
  const useText = mode === 'plain' || !input.html.trim()
  const source = useText ? input.text : input.html
  if (overPasteLimit(source)) return { kind: 'error', code: 'limit' }
  try {
    const blocks = useText ? readText(source) : readHtml(source)
    return blocks.length ? blocks : { kind: 'error', code: 'empty' }
  } catch (error) {
    if (error === LIMIT) return { kind: 'error', code: 'limit' }
    throw error
  }
}
