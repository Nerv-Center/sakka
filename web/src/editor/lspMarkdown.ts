/**
 * Markdown to HTML for the editor's language server docs (hover and
 * completion documentation). Vite aliases the `marked` package to this
 * module, so codemirror-languageserver's `marked.parse()` calls land here.
 *
 * It covers what tinymist's docs use: fenced and indented code blocks, ATX
 * and setext headings, thematic breaks, paragraphs, bullet and numbered
 * lists nested by indentation, block quotes, inline code, emphasis, strong
 * emphasis, links and autolinks, backslash escapes and hard line breaks. The
 * HTML matches what marked produces for those.
 *
 * Everything else is shown as text, raw HTML included: docs can come from
 * other authors' Typst files, and the tooltip inserts this output as HTML.
 * Links keep only http, https and mailto targets, and images become links,
 * so a tooltip loads nothing by itself. For the same reason, and because
 * rendering runs on the editor's main thread, rendering time stays close to
 * linear in the input size, and block quotes and lists nest at most
 * MAX_DEPTH levels deep.
 */

/** Renders Markdown to HTML in which every tag and attribute comes from this module. */
export function renderMarkdown(markdown: string): string {
  const lines = markdown.replace(/\r\n?/g, '\n').replace(/\t/g, '    ').split('\n')
  return renderBlocks(lines, false, 0)
}

/** The part of the `marked` API that codemirror-languageserver and the hover patch in vite.config.ts call. */
export const marked = { parse: renderMarkdown }

/** Block quotes and lists nested deeper than this are shown as text. */
const MAX_DEPTH = 32

const FENCE = /^( {0,3})(`{3,}|~{3,})([\s\S]*)$/
const HEADING = /^ {0,3}(#{1,6})(?:[ ]+([\s\S]*))?$/
const RULE = /^ {0,3}([-*_])(?:[ ]*\1){2,}[ ]*$/
const SETEXT = /^ {0,3}(=+|-+)[ ]*$/
const QUOTE = /^ {0,3}> ?([\s\S]*)$/
const ITEM = /^( {0,3})([-*+]|\d{1,9}[.)])(?:( {1,4})([\s\S]*))?$/

function renderBlocks(lines: string[], tight: boolean, depth: number): string {
  if (depth > MAX_DEPTH) {
    const text = escapeHtml(lines.join('\n'))
    return tight ? text : `<p>${text}</p>\n`
  }
  const out: string[] = []
  let i = 0
  while (i < lines.length) {
    const line = lines[i]!
    if (isBlank(line)) {
      i++
      continue
    }

    const fence = FENCE.exec(line)
    if (fence && !(fence[2]![0] === '`' && fence[3]!.includes('`'))) {
      const indent = fence[1]!.length
      const marker = fence[2]!
      const closing = new RegExp(`^ {0,3}${marker[0] === '`' ? '`' : '~'}{${marker.length},}[ ]*$`)
      const body: string[] = []
      i++
      while (i < lines.length && !closing.test(lines[i]!)) {
        body.push(stripIndent(lines[i]!, indent))
        i++
      }
      i++
      const language = fence[3]!.trim().split(/\s+/)[0]
      const attribute = language ? ` class="language-${escapeHtml(unescapeMarkdown(language))}"` : ''
      out.push(`<pre><code${attribute}>${codeBlock(body)}</code></pre>\n`)
      continue
    }

    if (line.startsWith('    ')) {
      const body: string[] = []
      while (i < lines.length && (lines[i]!.startsWith('    ') || isBlank(lines[i]!))) {
        body.push(lines[i]!.slice(4))
        i++
      }
      while (body.length && isBlank(body[body.length - 1]!)) body.pop()
      out.push(`<pre><code>${codeBlock(body)}</code></pre>\n`)
      continue
    }

    const heading = HEADING.exec(line)
    if (heading) {
      const level = heading[1]!.length
      out.push(`<h${level}>${renderInline(headingText(heading[2] ?? ''), true)}</h${level}>\n`)
      i++
      continue
    }

    if (RULE.test(line)) {
      out.push('<hr>\n')
      i++
      continue
    }

    if (QUOTE.test(line)) {
      const body: string[] = []
      while (i < lines.length && QUOTE.test(lines[i]!)) {
        body.push(QUOTE.exec(lines[i]!)![1]!)
        i++
      }
      out.push(`<blockquote>\n${renderBlocks(body, false, depth + 1)}</blockquote>\n`)
      continue
    }

    if (ITEM.test(line)) {
      i = renderList(lines, i, out, depth)
      continue
    }

    const paragraph: string[] = []
    while (
      i < lines.length
      && !isBlank(lines[i]!)
      && (paragraph.length === 0 || (!interruptsParagraph(lines[i]!) && !SETEXT.test(lines[i]!)))
    ) {
      paragraph.push(lines[i]!.trimStart())
      i++
    }
    const underline = i < lines.length ? SETEXT.exec(lines[i]!) : null
    if (underline) {
      const level = underline[1]![0] === '=' ? 1 : 2
      out.push(`<h${level}>${renderInline(paragraph.join('\n'), true)}</h${level}>\n`)
      i++
      continue
    }
    const text = renderInline(paragraph.join('\n'), true)
    out.push(tight ? text : `<p>${text}</p>\n`)
  }
  return out.join('')
}

/** A heading's text without the optional closing sequence of `#` characters and the spaces around it. */
function headingText(raw: string): string {
  let end = trimmedEnd(raw, raw.length)
  let hashes = end
  while (hashes > 0 && raw[hashes - 1] === '#') hashes--
  if (hashes < end && (hashes === 0 || raw[hashes - 1] === ' ')) end = trimmedEnd(raw, hashes)
  return raw.slice(0, end)
}

/** Renders the list that starts at lines[start] and returns the index after it. */
function renderList(lines: string[], start: number, out: string[], depth: number): number {
  const first = ITEM.exec(lines[start]!)!
  const ordered = /\d/.test(first[2]!)
  const delimiter = first[2]!.slice(-1)
  const items: string[][] = []
  let loose = false
  let i = start
  while (i < lines.length) {
    const item = ITEM.exec(lines[i]!)
    if (!item || /\d/.test(item[2]!) !== ordered || item[2]!.slice(-1) !== delimiter) break
    const contentIndent = item[1]!.length + item[2]!.length + (item[3]?.length ?? 1)
    const body = [item[4] ?? '']
    i++
    let blankBefore = false
    while (i < lines.length) {
      const next = lines[i]!
      if (isBlank(next)) {
        blankBefore = true
        body.push('')
        i++
        continue
      }
      if (indentOf(next) >= contentIndent) {
        body.push(next.slice(contentIndent))
        blankBefore = false
        i++
        continue
      }
      // A non-indented line continues the item's last paragraph unless a blank line or a new block came first.
      if (!blankBefore && !interruptsParagraph(next) && !ITEM.test(next)) {
        body.push(next.trim())
        i++
        continue
      }
      break
    }
    while (body.length && isBlank(body[body.length - 1]!)) body.pop()
    if (body.some((text, index) => isBlank(text) && index > 0 && index < body.length - 1 && indentOf(body[index + 1]!) === 0)) {
      loose = true
    }
    items.push(body)
    if (i < lines.length && isBlank(lines[i - 1]!)) {
      // After a blank line, another item makes the list loose and anything else ends it.
      if (!ITEM.test(lines[i]!)) break
      loose = true
    }
  }
  const tag = ordered ? 'ol' : 'ul'
  const number = ordered ? Number.parseInt(first[2]!, 10) : 1
  const startAttribute = ordered && number !== 1 ? ` start="${number}"` : ''
  out.push(`<${tag}${startAttribute}>\n`)
  for (const body of items) {
    out.push(`<li>${renderBlocks(body, !loose, depth + 1)}</li>\n`)
  }
  out.push(`</${tag}>\n`)
  return i
}

/** Whether a line ends a paragraph without a blank line before it. */
function interruptsParagraph(line: string): boolean {
  if (FENCE.test(line) || HEADING.test(line) || RULE.test(line) || QUOTE.test(line)) return true
  const item = ITEM.exec(line)
  // Only a non-empty bullet item, or a numbered item starting at 1, can interrupt a paragraph.
  return !!item && !!item[4]?.trim() && (!/\d/.test(item[2]!) || Number.parseInt(item[2]!, 10) === 1)
}

const ESCAPABLE = new Set('!"#$%&\'()*+,-./:;<=>?@[\\]^_`{|}~')
const AUTOLINK = /<((?:https?:\/\/|mailto:)[^\s<>]+)>/iy

/**
 * Inline Markdown to HTML. Code spans, links, autolinks and escaped
 * characters are rendered first and held in placeholders, so emphasis
 * markers inside them stay literal; the rest is HTML-escaped before
 * emphasis is applied, so no input text can form a tag. Link text is
 * rendered with `links` off, as a link cannot contain another.
 */
function renderInline(source: string, links: boolean): string {
  const held: string[] = []
  const hold = (html: string) => `\uE000${held.push(html) - 1}\uE001`
  const text = source.replace(/[\uE000\uE001]/g, '\uFFFD')
  const runs = backtickRuns(text)
  const brackets = links ? matchBrackets(text, runs) : undefined

  let plain = ''
  let i = 0
  while (i < text.length) {
    const char = text[i]!
    if (char === '\\') {
      const next = text[i + 1]
      if (next === '\n') {
        plain += hold('<br>')
        i += 2
        continue
      }
      if (next !== undefined && ESCAPABLE.has(next)) {
        plain += hold(escapeHtml(next))
        i += 2
        continue
      }
    }
    if (char === '`') {
      const runEnd = endOfRun(text, i)
      const close = closingRun(runs, runEnd - i, runEnd)
      if (close < 0) {
        plain += text.slice(i, runEnd)
      } else {
        plain += hold(`<code>${escapeHtml(codeSpanContent(text.slice(runEnd, close)))}</code>`)
      }
      i = close < 0 ? runEnd : close + runEnd - i
      continue
    }
    if (char === '<' && links) {
      AUTOLINK.lastIndex = i
      const autolink = AUTOLINK.exec(text)
      if (autolink) {
        plain += hold(`<a href="${escapeHtml(autolink[1]!)}">${escapeHtml(autolink[1]!)}</a>`)
        i = AUTOLINK.lastIndex
        continue
      }
    }
    if (brackets && (char === '[' || (char === '!' && text[i + 1] === '['))) {
      const open = char === '!' ? i + 1 : i
      const close = brackets.get(open)
      const target = close === undefined ? undefined : parseTarget(text, close + 1)
      if (target) {
        const label = renderInline(text.slice(open + 1, close), false)
        const href = safeHref(target.destination)
        const title = target.title === undefined ? '' : ` title="${escapeHtml(target.title)}"`
        plain += hold(href === undefined ? label : `<a href="${escapeHtml(href)}"${title}>${label}</a>`)
        i = target.end
        continue
      }
    }
    plain += char
    i++
  }

  // Two or more spaces before a line end make a hard line break; spaces at the very end are dropped.
  const lines = plain.split('\n')
  let broken = ''
  lines.forEach((line, index) => {
    const end = trimmedEnd(line, line.length)
    if (index === lines.length - 1) broken += line.slice(0, end)
    else if (line.length - end >= 2) broken += line.slice(0, end) + hold('<br>')
    else broken += `${line}\n`
  })

  return applyEmphasis(escapeText(broken)).replace(/\uE000(\d+)\uE001/g, (_, index: string) => held[Number(index)]!)
}

/** The index after the run of backticks that starts at `start`. */
function endOfRun(text: string, start: number): number {
  let end = start
  while (text[end] === '`') end++
  return end
}

/** Start positions of the backtick runs in `text` that no backtick precedes or follows, grouped by run length, ascending. */
function backtickRuns(text: string): Map<number, number[]> {
  const runs = new Map<number, number[]>()
  for (let start = text.indexOf('`'); start >= 0;) {
    const end = endOfRun(text, start)
    const starts = runs.get(end - start)
    if (starts) starts.push(start)
    else runs.set(end - start, [start])
    start = text.indexOf('`', end)
  }
  return runs
}

/** Start of the first backtick run of exactly `length` at or after `from`, which closes a code span, or -1. */
function closingRun(runs: Map<number, number[]>, length: number, from: number): number {
  const starts = runs.get(length)
  if (!starts) return -1
  let low = 0
  let high = starts.length
  while (low < high) {
    const middle = (low + high) >>> 1
    if (starts[middle]! < from) low = middle + 1
    else high = middle
  }
  return low < starts.length ? starts[low]! : -1
}

/**
 * Maps the index of each `[` to the index of the `]` that closes it. Escaped
 * brackets and brackets in code spans and autolinks do not count, as in renderInline.
 */
function matchBrackets(text: string, runs: Map<number, number[]>): Map<number, number> {
  const matches = new Map<number, number>()
  const open: number[] = []
  let i = 0
  while (i < text.length) {
    const char = text[i]!
    if (char === '\\' && ESCAPABLE.has(text[i + 1] ?? '')) {
      i += 2
      continue
    }
    if (char === '`') {
      const runEnd = endOfRun(text, i)
      const close = closingRun(runs, runEnd - i, runEnd)
      i = close < 0 ? runEnd : close + runEnd - i
      continue
    }
    if (char === '<') {
      AUTOLINK.lastIndex = i
      if (AUTOLINK.test(text)) {
        i = AUTOLINK.lastIndex
        continue
      }
    }
    if (char === '[') open.push(i)
    else if (char === ']' && open.length) matches.set(open.pop()!, i)
    i++
  }
  return matches
}

/** Parentheses in a link destination nest at most this deep. */
const MAX_PARENTHESES = 32

interface Target {
  destination: string
  title: string | undefined
  end: number
}

/**
 * Parses a link target, `(destination "title")`, starting at the `(`.
 * Returns undefined when there is none. Each scan stops at a character that
 * also ends any later target's scan, so parsing every target in a text
 * takes time linear in its length.
 */
function parseTarget(text: string, open: number): Target | undefined {
  if (text[open] !== '(') return undefined
  let i = skipSpaces(text, open + 1)
  let destination: string
  if (text[i] === '<') {
    const start = i + 1
    for (i = start; i < text.length && text[i] !== '>'; i++) {
      if (text[i] === '<' || text[i] === '\n') return undefined
      if (text[i] === '\\' && ESCAPABLE.has(text[i + 1] ?? '')) i++
    }
    if (i >= text.length) return undefined
    destination = text.slice(start, i)
    i++
  } else {
    const start = i
    let depth = 0
    for (; i < text.length && text[i]! > ' '; i++) {
      const char = text[i]!
      if (char === '\\' && ESCAPABLE.has(text[i + 1] ?? '')) {
        i++
      } else if (char === '(') {
        if (++depth > MAX_PARENTHESES) return undefined
      } else if (char === ')') {
        if (depth === 0) break
        depth--
      }
    }
    if (depth > 0) return undefined
    destination = text.slice(start, i)
  }

  const afterDestination = i
  i = skipSpaces(text, i)
  let title: string | undefined
  const quote = text[i]
  if (i > afterDestination && (quote === '"' || quote === "'" || quote === '(')) {
    const closer = quote === '(' ? ')' : quote
    const start = i + 1
    for (i = start; i < text.length && text[i] !== closer; i++) {
      if (quote === '(' && text[i] === '(') return undefined
      if (text[i] === '\\' && ESCAPABLE.has(text[i + 1] ?? '')) i++
    }
    if (i >= text.length) return undefined
    title = decodeLinkText(text.slice(start, i))
    i = skipSpaces(text, i + 1)
  }
  if (text[i] !== ')') return undefined
  return { destination: decodeLinkText(destination), title, end: i + 1 }
}

function skipSpaces(text: string, from: number): number {
  let i = from
  while (text[i] === ' ' || text[i] === '\n') i++
  return i
}

const SAFE_SCHEMES = new Set(['http', 'https', 'mailto'])

/** The link target, percent-encoded as marked does, if it is http, https, mailto or has no scheme; else undefined. */
function safeHref(destination: string): string | undefined {
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(destination)
  if (scheme && !SAFE_SCHEMES.has(scheme[1]!.toLowerCase())) return undefined
  try {
    return encodeURI(destination).replace(/%25/g, '%')
  } catch {
    // encodeURI throws on a lone surrogate.
    return undefined
  }
}

const NAMED_REFERENCES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" }

/** Resolves backslash escapes and character references in a link destination or title. */
function decodeLinkText(text: string): string {
  return text.replace(
    /\\([!"#$%&'()*+,\-./:;<=>?@[\\\]^_`{|}~])|&(?:#([0-9]{1,7})|#[xX]([0-9a-fA-F]{1,6})|(amp|lt|gt|quot|apos));/g,
    (_, escaped?: string, decimal?: string, hex?: string, name?: string) => {
      if (escaped !== undefined) return escaped
      if (name !== undefined) return NAMED_REFERENCES[name]!
      const code = decimal === undefined ? Number.parseInt(hex!, 16) : Number.parseInt(decimal, 10)
      return code === 0 || code > 0x10FFFF || (code >= 0xD800 && code <= 0xDFFF) ? '\uFFFD' : String.fromCodePoint(code)
    },
  )
}

function unescapeMarkdown(text: string): string {
  return text.replace(/\\([!"#$%&'()*+,\-./:;<=>?@[\\\]^_`{|}~])/g, '$1')
}

/** A code span's text: newlines become spaces, and one space is stripped from each end when both ends have one. */
function codeSpanContent(content: string): string {
  const flat = content.replace(/\n/g, ' ')
  const padded = flat.length >= 2 && flat[0] === ' ' && flat[flat.length - 1] === ' ' && /[^ ]/.test(flat)
  return padded ? flat.slice(1, -1) : flat
}

interface DelimiterRun {
  char: string
  /** Delimiters in the run not used for emphasis, shown as text. */
  remaining: number
  /** Index of the run in the output pieces, which orders runs by position. */
  index: number
  /** Opening tags, innermost first. */
  opens: string[]
  /** Closing tags, innermost first. */
  closes: string[]
}

const WHITESPACE = /\s/
const WORD = /[\p{L}\p{N}]/u

/**
 * Turns runs of `*` and `_` in escaped HTML into em and strong tags, pairing
 * each closing run with the nearest open run of the same character, as
 * CommonMark does. `_` does not open or close inside a word. Each run is
 * pushed and popped at most once, so this takes time linear in the input.
 */
function applyEmphasis(html: string): string {
  const pieces: (string | DelimiterRun)[] = []
  const open: Record<string, DelimiterRun[]> = { '*': [], '_': [] }
  let textStart = 0
  let i = 0
  while (i < html.length) {
    const char = html[i]!
    if (char !== '*' && char !== '_') {
      i++
      continue
    }
    const end = i + runLength(html, i, char)
    if (textStart < i) pieces.push(html.slice(textStart, i))
    const run: DelimiterRun = { char, remaining: end - i, index: pieces.length, opens: [], closes: [] }
    pieces.push(run)
    const before = html[i - 1]
    const after = html[end]
    const canOpen = after !== undefined && !WHITESPACE.test(after) && (char === '*' || before === undefined || !WORD.test(before))
    const canClose = before !== undefined && !WHITESPACE.test(before) && (char === '*' || after === undefined || !WORD.test(after))

    const stack = open[char]!
    if (canClose) {
      while (run.remaining > 0 && stack.length > 0) {
        const opener = stack[stack.length - 1]!
        // Runs of the other character opened after this opener cannot close any more.
        const other = open[char === '*' ? '_' : '*']!
        while (other.length && other[other.length - 1]!.index > opener.index) other.pop()
        const tag = opener.remaining >= 2 && run.remaining >= 2 ? 'strong' : 'em'
        const used = tag === 'strong' ? 2 : 1
        opener.opens.push(`<${tag}>`)
        run.closes.push(`</${tag}>`)
        opener.remaining -= used
        run.remaining -= used
        if (opener.remaining === 0) stack.pop()
      }
    }
    if (canOpen && run.remaining > 0) stack.push(run)
    i = end
    textStart = end
  }
  pieces.push(html.slice(textStart))
  // Closing tags use a run's first characters and opening tags its last, so unused ones sit in between.
  return pieces.map(piece => typeof piece === 'string'
    ? piece
    : piece.closes.join('') + piece.char.repeat(piece.remaining) + piece.opens.reverse().join('')).join('')
}

function runLength(text: string, start: number, char: string): number {
  let end = start
  while (text[end] === char) end++
  return end - start
}

/** A code block's lines as HTML text, ending in one newline as marked's do. */
function codeBlock(lines: string[]): string {
  return escapeHtml(`${lines.join('\n').replace(/\n$/, '')}\n`)
}

/** Escapes text for HTML but keeps character references such as `&amp;` and `&#169;`, which cannot form a tag. */
function escapeText(text: string): string {
  return text
    .replace(/&(?!#[0-9]{1,7};|#[xX][0-9a-fA-F]{1,6};|[a-zA-Z][a-zA-Z0-9]{1,31};)/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

/** The index after the last character of text[0, end) that is not a space. */
function trimmedEnd(text: string, end: number): number {
  let i = end
  while (i > 0 && text[i - 1] === ' ') i--
  return i
}

function stripIndent(line: string, amount: number): string {
  const indent = Math.min(indentOf(line), amount)
  return line.slice(indent)
}

function indentOf(line: string): number {
  return /^ */.exec(line)![0].length
}

function isBlank(line: string): boolean {
  return line.trim() === ''
}
