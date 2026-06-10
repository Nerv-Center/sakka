/**
 * Parses Typst source into top-level content blocks and annotates
 * compiled HTML with source block indices for drag-to-reorder.
 *
 * Same pattern as mediaLineMap.ts — source-side scanning with
 * order-based HTML element matching.
 */

export type BlockType =
  | 'heading'
  | 'function-call'
  | 'paragraph'
  | 'raw-block'
  | 'list'
  | 'hr'

export interface SourceBlock {
  index: number     // sequential index in the block array
  startLine: number // 1-based inclusive
  endLine: number   // 1-based inclusive
  type: BlockType
  /** For function-call blocks, the function name (e.g. "spoiler", "carousel") */
  funcName?: string
}

/** Lines that are preamble/config — never draggable, always pinned at top. */
const PREAMBLE_RE = /^#(import|let|set|show)\b/

/** Heading: starts with one or more `=` followed by a space. */
const HEADING_RE = /^=+\s/

/** Function call: starts with `#identifier(` or `#identifier[`. */
const FUNC_CALL_RE = /^#([a-zA-Z_][\w-]*)\s*[(\[]/

/** Raw block: starts with triple backtick. */
const RAW_BLOCK_RE = /^```/

/** List item: starts with `- `, `+ `, or `1. ` etc. */
const LIST_RE = /^(\s*[-+]\s|\s*\d+\.\s)/

/** Horizontal rule: `---` on its own line (3+ dashes). */
const HR_RE = /^-{3,}\s*$/

/**
 * Parse Typst source into an ordered array of top-level content blocks.
 * Skips preamble lines (#import, #let, #set, #show).
 */
export function buildBlockMap(source: string): SourceBlock[] {
  const lines = source.split('\n')
  const blocks: SourceBlock[] = []
  let i = 0

  // Skip preamble at the top
  while (i < lines.length) {
    const trimmed = lines[i]!.trimStart()
    if (trimmed === '' || PREAMBLE_RE.test(trimmed)) {
      i++
    } else {
      break
    }
  }

  while (i < lines.length) {
    const line = lines[i]!
    const trimmed = line.trimStart()

    // Skip blank lines between blocks
    if (trimmed === '') {
      i++
      continue
    }

    // Skip inline preamble that appears after content (e.g. mid-file #let)
    if (PREAMBLE_RE.test(trimmed)) {
      i++
      continue
    }

    // Horizontal rule
    if (HR_RE.test(trimmed)) {
      blocks.push({ index: blocks.length, startLine: i + 1, endLine: i + 1, type: 'hr' })
      i++
      continue
    }

    // Heading (single line — content on the same line)
    if (HEADING_RE.test(trimmed)) {
      blocks.push({ index: blocks.length, startLine: i + 1, endLine: i + 1, type: 'heading' })
      i++
      continue
    }

    // Raw block (``` ... ```)
    if (RAW_BLOCK_RE.test(trimmed)) {
      const start = i
      i++ // skip opening fence
      while (i < lines.length && !RAW_BLOCK_RE.test(lines[i]!.trimStart())) {
        i++
      }
      if (i < lines.length) i++ // skip closing fence
      blocks.push({ index: blocks.length, startLine: start + 1, endLine: i, type: 'raw-block' })
      continue
    }

    // Function call — bracket/paren depth matching for multi-line
    const funcMatch = FUNC_CALL_RE.exec(trimmed)
    if (funcMatch) {
      const start = i
      const endLine = scanFunctionCall(lines, i)
      blocks.push({ index: blocks.length, startLine: start + 1, endLine: endLine + 1, type: 'function-call', funcName: funcMatch[1] })
      i = endLine + 1
      continue
    }

    // List
    if (LIST_RE.test(line)) {
      const start = i
      i++
      while (i < lines.length) {
        const nextLine = lines[i]!
        // Continue list: another list item, or indented continuation line
        if (LIST_RE.test(nextLine) || (nextLine.match(/^\s/) && nextLine.trim() !== '')) {
          i++
        } else {
          break
        }
      }
      blocks.push({ index: blocks.length, startLine: start + 1, endLine: i, type: 'list' })
      continue
    }

    // Paragraph — runs until blank line or start of another block type
    const start = i
    i++
    while (i < lines.length) {
      const nextTrimmed = lines[i]!.trimStart()
      if (
        nextTrimmed === '' ||
        HEADING_RE.test(nextTrimmed) ||
        FUNC_CALL_RE.test(nextTrimmed) ||
        RAW_BLOCK_RE.test(nextTrimmed) ||
        LIST_RE.test(lines[i]!) ||
        HR_RE.test(nextTrimmed) ||
        PREAMBLE_RE.test(nextTrimmed)
      ) {
        break
      }
      i++
    }
    blocks.push({ index: blocks.length, startLine: start + 1, endLine: i, type: 'paragraph' })
  }

  return blocks
}

/**
 * Scan forward from a function call start line, tracking bracket/paren depth,
 * to find the line where all brackets close. Returns 0-based end line index.
 */
function scanFunctionCall(lines: string[], startIdx: number): number {
  let depthRound = 0
  let depthSquare = 0
  let inString = false
  let stringChar = ''

  for (let i = startIdx; i < lines.length; i++) {
    const line = lines[i]!
    for (let j = 0; j < line.length; j++) {
      const ch = line[j]!
      const prev = j > 0 ? line[j - 1]! : ''

      // Track string boundaries
      if (inString) {
        if (ch === stringChar && prev !== '\\') inString = false
        continue
      }
      if (ch === '"') {
        inString = true
        stringChar = '"'
        continue
      }

      if (ch === '(') depthRound++
      else if (ch === ')') depthRound--
      else if (ch === '[') depthSquare++
      else if (ch === ']') depthSquare--
    }

    // If all brackets/parens are closed (and we opened at least one), this line ends the call
    if (i > startIdx || (depthRound <= 0 && depthSquare <= 0)) {
      if (depthRound <= 0 && depthSquare <= 0) return i
    }
  }

  // Unclosed — return last line
  return lines.length - 1
}

/** Block-level HTML element selectors. */
const BLOCK_SELECTORS = 'h1, h2, h3, h4, h5, h6, p, figure, div, table, pre, ul, ol, blockquote, hr, details, section, img, video'

/** Map a source block to the expected HTML element type for matching. */
function blockExpectedTag(block: SourceBlock): string | null {
  switch (block.type) {
    case 'heading': return 'h'  // h1-h6
    case 'paragraph': return 'p'
    case 'hr': return 'hr'
    case 'raw-block': return 'pre'
    case 'list': return 'ul'  // could be ol too
    case 'function-call': {
      const fn = block.funcName
      if (!fn) return 'div'
      if (fn === 'spoiler') return 'div.sakka-spoiler'
      if (fn === 'carousel') return 'div.sakka-carousel'
      if (fn === 'compare') return 'div.sakka-compare'
      if (fn === 'accordion') return 'details'
      if (fn === 'sort-table') return 'table'
      if (fn === 'figure') return 'figure'
      if (fn === 'media' || fn === 'web-img') return 'img'
      if (fn === 'youtube') return 'div.video-embed'
      if (fn === 'grid') return 'div'  // typst grids render as divs
      if (fn === 'align') return null  // align may not produce a block element
      return 'div'
    }
  }
  return null
}

/** Check if an HTML element matches the expected type from a source block. */
function elementMatchesBlock(el: HTMLElement, block: SourceBlock): boolean {
  const expected = blockExpectedTag(block)
  if (!expected) return false

  const tag = el.tagName.toLowerCase()

  // Heading match: h1-h6
  if (expected === 'h') return /^h[1-6]$/.test(tag)

  // Class-qualified match: "div.sakka-spoiler"
  if (expected.includes('.')) {
    const [expTag, expClass] = expected.split('.')
    return tag === expTag && expClass !== undefined && el.classList.contains(expClass)
  }

  // img: could be img or video
  if (expected === 'img') return tag === 'img' || tag === 'video'

  // ul could also be ol
  if (expected === 'ul') return tag === 'ul' || tag === 'ol'

  return tag === expected
}

/**
 * Inject data-src-block attributes onto top-level HTML block elements,
 * using type-aware matching to handle mismatches between source blocks
 * and HTML output.
 */
export function injectBlockAttrs(container: HTMLElement, blocks: SourceBlock[]): void {
  if (blocks.length === 0) return

  // Collect direct-child block elements
  const elements: HTMLElement[] = []
  for (const child of container.children) {
    if (child instanceof HTMLElement && child.matches(BLOCK_SELECTORS)) {
      elements.push(child)
    }
  }

  // Type-aware matching: walk both lists, advancing each independently
  let ei = 0
  for (const block of blocks) {
    if (ei >= elements.length) break

    // Try to find a matching HTML element starting from current position
    // Look ahead up to 3 positions to handle minor ordering differences
    let matched = false
    for (let lookahead = 0; lookahead < 3 && ei + lookahead < elements.length; lookahead++) {
      if (elementMatchesBlock(elements[ei + lookahead]!, block)) {
        elements[ei + lookahead]!.setAttribute('data-src-block', String(block.index))
        ei = ei + lookahead + 1
        matched = true
        break
      }
    }

    // If no match found within lookahead, skip this source block
    // (it produced no HTML element or something unexpected)
    if (!matched) continue
  }
}
