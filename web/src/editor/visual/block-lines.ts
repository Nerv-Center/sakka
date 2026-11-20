/**
 * The line breaks around a block call, such as a divider, that a toolbar command writes on lines of its own
 * with a blank line on each side. Spaces and tabs between breaks count as blank, and a CRLF pair is one break.
 * Nothing here edits the body.
 */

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

/** The line breaks, up to two, just after raw offset `to`; the end of the body counts as two. */
export function breaksAfter(raw: Uint8Array, to: number): number {
  let index = to, breaks = 0
  while (index < raw.length && breaks < 2) {
    const byte = raw[index]
    if (byte === 32 || byte === 9) index++
    else if (byte === 13) { index++; if (raw[index] === 10) index++; breaks++ }
    else if (byte === 10) { index++; breaks++ }
    else break
  }
  return index === raw.length ? 2 : breaks
}
