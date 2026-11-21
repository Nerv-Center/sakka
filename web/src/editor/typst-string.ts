/** A Typst string literal that reads back as `value`: quotes and backslashes escaped, control characters as `\u{..}`. */
export function typstString(value: string): string {
  return '"' + Array.from(value, ch => {
    if (ch === '"' || ch === '\\') return '\\' + ch
    return ch.charCodeAt(0) < 32 ? '\\u{' + ch.charCodeAt(0).toString(16) + '}' : ch
  }).join('') + '"'
}
