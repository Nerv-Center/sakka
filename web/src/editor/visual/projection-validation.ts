import type { Projection } from './types'

const maxEntries = 65536
const capabilities = new Set(['replace', 'paragraph', 'break', 'heading', 'inlineMark', 'link'])
const roles = new Set(['heading', 'listItem', 'quote', 'rule'])
const formats = new Set(['strong', 'emphasis', 'code', 'link'])
function record(value: unknown): value is Record<string, unknown> { return typeof value === 'object' && value !== null && !Array.isArray(value) }
function integer(value: unknown): value is number { return Number.isSafeInteger(value) && (value as number) >= 0 }
function scalar(text: string, at: number): boolean {
  if (!integer(at) || at > text.length) return false
  const before = text.charCodeAt(at - 1), after = text.charCodeAt(at)
  return !(before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff)
}
function bytes(text: string): number | undefined {
  let size = 0
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i)
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = text.charCodeAt(++i)
      if (!(next >= 0xdc00 && next <= 0xdfff)) return undefined
      size += 4
    } else if (code >= 0xdc00 && code <= 0xdfff) return undefined
    else size += code < 128 ? 1 : code < 2048 ? 2 : 3
  }
  return size
}
function safeHref(value: unknown): boolean {
  if (typeof value !== 'string' || value.length > 4 * 1024 * 1024 || bytes(value) === undefined
    || value.includes('\\')) return false
  for (const char of value) if (char.charCodeAt(0) <= 32 || char.charCodeAt(0) === 127) return false
  try {
    const url = new URL(value)
    return ['https:', 'http:', 'mailto:'].includes(url.protocol) && !url.username && !url.password
  } catch { return false }
}

/** Validate every nested range before a worker projection can reach an editor adapter. */
export function isProjection(value: unknown): value is Projection {
  if (!record(value) || !integer(value.revision) || !integer(value.byteLength) || value.byteLength > 4 * 1024 * 1024
    || !['visual', 'source'].includes(value.mode as string) || !Array.isArray(value.nodes) || !Array.isArray(value.diagnostics)
    || value.nodes.length > maxEntries || value.diagnostics.length > 1024 || (value.mode === 'source' && value.nodes.length !== 0)) return false
  type Range = { from: number; to: number }
  const whole: Range = { from: 0, to: value.byteLength }
  let entries = 0, textBytes = 0
  const spend = (count: number) => (entries += count) <= maxEntries
  const text = (item: unknown): item is string => {
    if (typeof item !== 'string' || item.length > 4 * 1024 * 1024) return false
    const size = bytes(item)
    return size !== undefined && (textBytes += size) <= 8 * 1024 * 1024
  }
  const range = (item: unknown, parent = whole): item is Range => record(item) && integer(item.from) && integer(item.to)
    && item.from >= parent.from && item.to >= item.from && item.to <= parent.to
  function run(item: Record<string, unknown>, parent: Range): boolean {
    if (!range(item.range, parent) || !text(item.text) || !Array.isArray(item.maps) || !Array.isArray(item.marks)
      || item.marks.length > 32 || !spend(item.maps.length + item.marks.length)) return false
    const bounds = item.range, content = item.text
    if (item.maps.length === 0 && (content !== '' || bounds.from !== bounds.to)) return false
    let rawEnd = bounds.from, displayEnd = 0
    for (const map of item.maps) {
      if (!record(map) || !range(map.range, bounds) || map.range.from < rawEnd
        || !record(map.display) || !integer(map.display.from) || !integer(map.display.to)
        || map.display.from !== displayEnd || map.display.to < map.display.from || !scalar(content, map.display.from)
        || !scalar(content, map.display.to) || !['identity', 'escape', 'space'].includes(map.kind as string)) return false
      if (map.kind === 'identity' && bytes(content.slice(map.display.from, map.display.to)) !== map.range.to - map.range.from) return false
      rawEnd = map.range.to; displayEnd = map.display.to
    }
    if (rawEnd !== bounds.to || displayEnd !== content.length) return false
    for (const mark of item.marks) {
      if (!record(mark) || !formats.has(mark.kind as string) || !range(mark.range, parent) || !range(mark.contentRange, mark.range)
        || !range(bounds, mark.contentRange) || (mark.kind === 'link'
          ? (!text(mark.href) || bytes(mark.href)! > mark.range.to - mark.range.from || !safeHref(mark.href))
          : mark.href !== undefined)) return false
    }
    return true
  }
  let previousEnd = 0
  for (const node of value.nodes) {
    if (!record(node) || !spend(1) || !range(node.range) || node.range.from < previousEnd) return false
    previousEnd = node.range.to
    if (node.kind === 'opaque') { if (!text(node.reason)) return false; continue }
    if (node.kind !== 'editable' || !text(node.text) || (node.role !== undefined && !roles.has(node.role as string))
      || (node.level !== undefined && (!integer(node.level) || node.level < 1 || node.level > 3))
      || (node.role === 'heading' && node.level === undefined)
      || (node.number !== undefined && !integer(node.number)) || (node.ordered !== undefined && typeof node.ordered !== 'boolean')
      || node.structuralRevision !== undefined) return false
    if (node.contentRange !== undefined && !range(node.contentRange, node.range)) return false
    if (node.prefixRange !== undefined && !range(node.prefixRange, node.range)) return false
    if (node.capabilities !== undefined && (!Array.isArray(node.capabilities) || !spend(node.capabilities.length)
      || !node.capabilities.every(capability => capabilities.has(capability)))) return false
    if (node.trivia !== undefined && (!Array.isArray(node.trivia) || !spend(node.trivia.length)
      || !node.trivia.every(item => range(item, node.range as Range)))) return false
    if (node.children !== undefined) {
      if (!Array.isArray(node.children) || !spend(node.children.length)) return false
      let childEnd = node.range.from
      for (const child of node.children) {
        if (!record(child) || !range(child.range, node.range) || child.range.from < childEnd) return false
        childEnd = child.range.to
        if (child.kind === 'text') { if (!run(child, node.range)) return false }
        else if (child.kind === 'opaque') { if (!text(child.reason)) return false }
        else if (child.kind !== 'break') return false
      }
    }
  }
  return value.diagnostics.every(item => record(item) && range(item.range) && text(item.message))
}
