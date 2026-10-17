import { parser } from './typst-parser.js'

/**
 * Parsed parameters of a #media() call.
 */
export interface MediaParams {
  filename: string
  width?: string    // e.g. "100%", "60%", "300pt"
  height?: string   // e.g. "auto", "200pt"
  fit?: string      // "cover", "contain", "stretch"
  scaling?: string  // "smooth", "pixelated"
  align?: string    // "left", "center", "right"
  alt?: string
  caption?: string
}

/**
 * Parse a #media() call from a source line.
 * Returns null if the line doesn't contain a #media() call.
 */
export function parseMediaCall(line: string): MediaParams | null {
  return mediaCall(line)?.params ?? null
}

const keys = ['align', 'width', 'height', 'fit', 'scaling', 'alt', 'caption'] as const
type ParamKey = typeof keys[number]
const nativeSize = /^(?:auto|(?:\d+(?:\.\d*)?|\.\d+)(?:%|pt|mm|cm|in|em))$/

function quote(value: string): string {
  return '"' + Array.from(value, ch => {
    if (ch === '"' || ch === '\\') return '\\' + ch
    return ch.charCodeAt(0) < 32 ? '\\u{' + ch.charCodeAt(0).toString(16) + '}' : ch
  }).join('') + '"'
}

function literal(source: string): string | null {
  if (!/^"(?:[^"\\\r\n]|\\(?:["\\nrt]|u\{[0-9a-fA-F]{1,6}\}))*"$/.test(source)) return null
  let invalid = false
  const result = source.slice(1, -1).replace(/\\(u\{([0-9a-fA-F]+)\}|["\\nrt])/g, (_, escape: string, hex?: string) => {
    if (hex) {
      const code = parseInt(hex, 16)
      if (code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff)) { invalid = true; return '' }
      return String.fromCodePoint(code)
    }
    return ({ n: '\n', r: '\r', t: '\t' } as Record<string, string>)[escape] ?? escape
  })
  return invalid ? null : result
}

/** Only literal, single-line calls are editable. Other Typst stays in source mode. */
function mediaCall(source: string) {
  const starts: number[] = []
  parser.parse(source).iterate({ enter(node) {
    if (node.name !== 'CodeExpr' || source.slice(node.from, node.to) !== '#media') return
    let escapes = 0
    for (let i = node.from - 1; i >= 0 && source[i] === '\\'; i--) escapes++
    if (escapes % 2 === 0) starts.push(node.from)
  } })
  if (starts.length !== 1) return null
  const from = starts[0]!
  const opening = /^#media\s*\(/.exec(source.slice(from))
  if (!opening) return null
  let start = from + opening[0].length
  const stack = [')']
  const args: string[] = []
  let quoted = false
  let escaped = false
  let to = -1
  for (let i = start; i < source.length; i++) {
    const ch = source[i]!
    if (quoted) {
      if (escaped) escaped = false
      else if (ch === '\\') escaped = true
      else if (ch === '"') quoted = false
      continue
    }
    if (ch === '"') { quoted = true; continue }
    // Comments and raw code need a full Typst expression parser; leave them alone.
    if (ch === '`' || source.startsWith('//', i) || source.startsWith('/*', i)) return null
    if ('([{'.includes(ch)) { stack.push(({ '(': ')', '[': ']', '{': '}' } as Record<string, string>)[ch]!); continue }
    if (')]}'.includes(ch)) {
      if (stack.pop() !== ch) return null
      if (!stack.length) { args.push(source.slice(start, i).trim()); to = i + 1; break }
    }
    if (ch === ',' && stack.length === 1) { args.push(source.slice(start, i).trim()); start = i + 1 }
  }
  if (to < 0) return null
  if (args.at(-1) === '') args.pop()
  const filename = literal(args[0] ?? '')
  if (filename === null) return null
  const params: MediaParams = { filename }
  const named = new Map<string, { raw: string; value: string }>()
  for (const raw of args.slice(1)) {
    const match = /^([\w-]+)\s*:\s*([\s\S]+)$/.exec(raw)
    if (!match || named.has(match[1]!)) return null
    const key = match[1]!
    const value = match[2]!
    named.set(key, { raw, value })
    if (!keys.includes(key as ParamKey)) continue
    const decoded = literal(value)
    if (key === 'caption') {
      if (decoded !== null) params.caption = decoded
      continue // Content captions are retained verbatim, not interpreted as strings.
    }
    const scalar = key === 'align' ? /^(left|center|right)$/.test(value) :
      (key === 'width' || key === 'height') && nativeSize.test(value)
    if (decoded === null && !scalar) return null
    params[key as Exclude<ParamKey, 'caption'>] = decoded ?? value
  }
  return { from, to, params, named }
}

function argument(key: ParamKey, value: string | undefined): string | null {
  if (value === undefined) return null
  if ((key === 'width' && value === '100%') || (key === 'height' && value === 'auto') ||
    (key === 'align' && value === 'left') || (key === 'fit' && value === 'cover') ||
    (key === 'scaling' && value === 'smooth') || (key === 'alt' && value === '')) return null
  const native = key === 'align' ? /^(left|center|right)$/.test(value) :
    (key === 'width' || key === 'height') && nativeSize.test(value)
  return key + ': ' + (native ? value : quote(value))
}

/**
 * Build a #media() call string from parameters.
 * Only includes non-default parameters.
 */
export function buildMediaCall(params: MediaParams): string {
  const args = [quote(params.filename), ...keys.map(key => argument(key, params[key])).filter(value => value !== null)]
  return `#media(${args.join(', ')})`
}

/**
 * Replace the #media() call on a source line with updated parameters.
 */
export function replaceMediaOnLine(line: string, params: MediaParams): string {
  const call = mediaCall(line)
  if (!call || call.params.filename !== params.filename) return line
  const args = [quote(params.filename)]
  for (const [key, old] of call.named) {
    if (!keys.includes(key as ParamKey) || !Object.hasOwn(params, key) || params[key as ParamKey] === call.params[key as ParamKey]) {
      args.push(old.raw)
    } else {
      const updated = argument(key as ParamKey, params[key as ParamKey])
      if (updated !== null) args.push(updated)
    }
  }
  for (const key of keys) {
    if (call.named.has(key)) continue
    const added = argument(key, params[key])
    if (added !== null) args.push(added)
  }
  return line.slice(0, call.from) + `#media(${args.join(', ')})` + line.slice(call.to)
}
