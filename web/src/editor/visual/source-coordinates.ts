import type { InvalidBoundary, SourceCoordinates } from './document-types'

/** Checked boundaries in one exact immutable body; CRLF is an indivisible separator. */
export function createCoordinates(body: string): SourceCoordinates {
  const bytes = [0], utf16 = [0], view = [0]
  const separators: { end: number; text: string }[] = []
  let byte = 0, visible = 0
  for (let at = 0; at < body.length;) {
    const code = body.charCodeAt(at)
    let size = 1, width = 1
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = body.charCodeAt(at + 1)
      if (!(next >= 0xdc00 && next <= 0xdfff)) throw new TypeError('Invalid Unicode boundary')
      size = 2; width = 2
    } else if (code >= 0xdc00 && code <= 0xdfff) throw new TypeError('Invalid Unicode boundary')
    else if (code === 13 && body.charCodeAt(at + 1) === 10) size = 2
    const text = body.slice(at, at + size)
    byte += code === 13 && size === 2 ? 2 : code < 0x80 ? 1 : code < 0x800 ? 2 : size === 2 ? 4 : 3
    visible += width
    if (code === 13 || code === 10) separators.push({ end: byte, text })
    at += size
    bytes.push(byte); utf16.push(at); view.push(visible)
  }
  function convert(from: number[], to: number[], offset: number): number | InvalidBoundary {
    const index = find(from, offset)
    return index < 0 ? { code: 'invalid_boundary' } : to[index]!
  }
  return {
    rawByteToUtf16: offset => convert(bytes, utf16, offset),
    rawUtf16ToByte: offset => convert(utf16, bytes, offset),
    rawByteToView: offset => convert(bytes, view, offset),
    viewToRawByte: offset => convert(view, bytes, offset),
    paragraphSeparator(offset) {
      if (find(bytes, offset) < 0) return { code: 'invalid_boundary' }
      let low = 0, high = separators.length
      while (low < high) { const mid = (low + high) >>> 1; if (separators[mid]!.end <= offset) low = mid + 1; else high = mid }
      return separators[Math.max(0, low - 1)]?.text ?? '\n'
    },
  }
}
function find(values: number[], offset: number): number {
  if (!Number.isSafeInteger(offset) || offset < 0) return -1
  let low = 0, high = values.length - 1
  while (low <= high) {
    const mid = (low + high) >>> 1, value = values[mid]!
    if (value === offset) return mid
    if (value < offset) low = mid + 1; else high = mid - 1
  }
  return -1
}
