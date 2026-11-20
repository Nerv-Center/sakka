/**
 * The line breaks around a block call, such as a divider, that a toolbar command writes on lines of its own
 * with a blank line on each side. Spaces and tabs between breaks count as blank, and a CRLF pair is one break.
 * Nothing here edits the body.
 */
import { isBlankByte } from './raw-text'

/** The line breaks, up to two, just before raw offset `from`; the start of the body counts as two. */
export function breaksBefore(raw: Uint8Array, from: number): number {
  let index = from, breaks = 0
  while (index > 0 && breaks < 2) {
    const byte = raw[index - 1]
    if (byte === 32 || byte === 9) index--
    else if (byte === 10) { index--; if (raw[index - 1] === 13) index--; breaks++ }
    else if (byte === 13) { index--; breaks++ }
    else break
  }
  return index === 0 ? 2 : breaks
}

/** The line breaks, up to two, just after raw offset `to`, and the offset where they end. */
function scanAfter(raw: Uint8Array, to: number): { breaks: number; end: number } {
  let index = to, breaks = 0
  while (index < raw.length && breaks < 2) {
    const byte = raw[index]
    if (byte === 32 || byte === 9) index++
    else if (byte === 13) { index++; if (raw[index] === 10) index++; breaks++ }
    else if (byte === 10) { index++; breaks++ }
    else break
  }
  return { breaks, end: index }
}

/** The line breaks, up to two, just after raw offset `to`; the end of the body counts as two. */
export function breaksAfter(raw: Uint8Array, to: number): number {
  const { breaks, end } = scanAfter(raw, to)
  return end === raw.length ? 2 : breaks
}

/**
 * What to write after a block call written at raw offset `to` when the caret goes after the block, and how many
 * bytes of the body after `to` the caret then passes. When text follows, a blank line goes between them and the
 * caret goes to the start of that text. When only blanks follow, a blank line goes after the block and the caret
 * goes to the end of the body, into the empty paragraph that leaves: with no paragraph after the block, the
 * writing view could only select the block, and the next key would replace it.
 */
export function afterBlock(raw: Uint8Array, to: number, eol: string): { tail: string; skip: number } {
  const { breaks, end } = scanAfter(raw, to)
  const tail = eol.repeat(2 - breaks)
  return raw.subarray(end).every(isBlankByte) ? { tail, skip: raw.length - to } : { tail, skip: end - to }
}
