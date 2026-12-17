import type { Projection } from './types'

const maxEntries = 65536
const capabilities = new Set(['replace', 'paragraph', 'break', 'heading', 'inlineMark', 'link'])
const tableCapabilities = new Set(['tablePaste', 'tableRow', 'tableColumn', 'tableHeader', 'tableStyle', 'tableDelete'])
const roles = new Set(['heading', 'listItem', 'quote', 'rule'])
const formats = new Set(['strong', 'emphasis', 'code', 'link'])
const mediaArguments: Record<string, Set<unknown>> = {
  media: new Set(['alt', 'caption', 'width', 'height', 'fit', 'scaling', 'align', 'decorative']),
  youtube: new Set(['width', 'height']),
}
const identifier = /^[\p{XID_Start}_][\p{XID_Continue}-]*$/u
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
  if (record(value) && value.canAppendTable !== undefined
    && (typeof value.canAppendTable !== 'boolean' || (value.mode === 'source' && value.canAppendTable))) return false
  if (!record(value) || !integer(value.revision) || !integer(value.byteLength) || value.byteLength > 4 * 1024 * 1024
    || !['visual', 'source'].includes(value.mode as string) || !Array.isArray(value.nodes) || !Array.isArray(value.diagnostics)
    || value.nodes.length > maxEntries + 2 || value.diagnostics.length > 1024 || (value.mode === 'source' && value.nodes.length !== 0)) return false
  if (value.tableInsertionEnd !== undefined && (value.mode !== 'visual' || !integer(value.tableInsertionEnd) || value.tableInsertionEnd > value.byteLength)) return false
  if (value.mediaInsertionEnd !== undefined && (value.mode !== 'visual' || !integer(value.mediaInsertionEnd) || value.mediaInsertionEnd > value.byteLength)) return false
  type Range = { from: number; to: number }
  const whole: Range = { from: 0, to: value.byteLength }
  let entries = 0, textBytes = 0, cells = 0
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
  function trivia(items: unknown, parent: Range): boolean {
    return Array.isArray(items) && spend(items.length) && items.every(item => range(item, parent))
  }
  function children(items: unknown, parent: Range, cell = false): boolean {
    if (!Array.isArray(items) || !spend(items.length)) return false
    let end = parent.from
    for (const child of items) {
      if (!record(child) || !range(child.range, parent) || child.range.from < end) return false
      end = child.range.to
      if (child.kind === 'text') { if (!run(child, parent)) return false }
      else if (child.kind === 'opaque' && !cell) { if (!text(child.reason)) return false }
      else if (child.kind !== 'break') return false
    }
    return true
  }
  function comma(item: unknown, owner: Range, parent: Range): boolean {
    return item === undefined || (range(item, parent) && item.from >= owner.to && item.to - item.from === 1)
  }
  function style(name: unknown, item: unknown): boolean {
    if (!record(item)) return false
    const numeric = (max: number) => typeof item.value === 'string' && item.value.length <= 1024
      && /^(?:0|[1-9][0-9]*)(?:\.[0-9]*[1-9])?$/.test(item.value)
      && Number.isFinite(Number(item.value)) && Number(item.value) <= max
    if (item.kind === 'length') return ['stroke', 'inset', 'gutter', 'column-gutter', 'row-gutter'].includes(name as string)
      && numeric(1000) && ['pt', 'mm', 'cm', 'in', 'em'].includes(item.unit as string)
    if (item.kind === 'none') return name === 'stroke' || name === 'fill'
    if (item.kind === 'gridStroke') return name === 'stroke'
    if (item.kind === 'striped') return name === 'fill'
    if (item.kind === 'luma') return name === 'fill' && numeric(100)
    if (item.kind === 'color') return name === 'fill' && typeof item.value === 'string' && /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/.test(item.value)
    return item.kind === 'align' && name === 'align' && ['left', 'center', 'right'].includes(item.value as string)
  }
  function mediaValue(name: unknown, item: unknown): boolean {
    if (!record(item)) return false
    const size = name === 'width' || name === 'height'
    const amount = (number: unknown) => typeof number === 'number' && Number.isFinite(number) && number >= 0
    if (item.kind === 'string') return text(item.value)
    if (item.kind === 'ratio') return size && amount(item.percent)
    if (item.kind === 'length') return size && amount(item.value) && ['pt', 'mm', 'cm', 'in', 'em'].includes(item.unit as string)
    if (item.kind === 'auto') return size
    if (item.kind === 'none') return name === 'caption' || name === 'scaling'
    if (item.kind === 'content') return name === 'caption' && text(item.text)
    if (item.kind === 'bool') return name === 'decorative' && typeof item.value === 'boolean'
    return item.kind === 'align' && name === 'align' && ['left', 'center', 'right'].includes(item.value as string)
  }
  // A media block has no text to edit; its arguments follow the source in order, each removable with the comma before it.
  // Every range stays strictly inside the call, so an edit can never reach the callee or the closing parenthesis.
  function media(node: Record<string, unknown>, parent: Range): boolean {
    const item = node.media
    if (node.text !== '' || node.children !== undefined || node.prefixRange !== undefined || node.level !== undefined
      || node.number !== undefined || node.ordered !== undefined || node.trivia !== undefined || node.table !== undefined
      || !Array.isArray(node.capabilities) || node.capabilities.length !== 0
      || (node.contentRange !== undefined && !(range(node.contentRange, parent) && node.contentRange.from === parent.to))
      || !record(item) || !['media', 'youtube'].includes(item.call as string) || !['image', 'video', 'youtube'].includes(item.kind as string)
      || (item.call === 'youtube') !== (item.kind === 'youtube') || !record(item.source) || !text(item.source.value)
      || !range(item.source.valueRange, parent) || item.source.valueRange.from <= parent.from || item.source.valueRange.to >= parent.to
      || item.source.valueRange.to - item.source.valueRange.from < 2
      || !Array.isArray(item.arguments) || item.arguments.length > mediaArguments.media!.size || !spend(item.arguments.length)) return false
    const allowed = mediaArguments[item.call as string]!, names = new Set<unknown>()
    let end = item.source.valueRange.to
    for (const argument of item.arguments) {
      if (!record(argument) || !allowed.has(argument.name) || names.has(argument.name)
        || !range(argument.range, parent) || argument.range.from <= end || argument.range.to >= parent.to
        || !range(argument.valueRange, argument.range)
        || argument.valueRange.from === argument.valueRange.to || !range(argument.removeRange, parent)
        || argument.removeRange.from !== end || argument.removeRange.to !== argument.range.to
        || !mediaValue(argument.name, argument.value)) return false
      names.add(argument.name)
      end = argument.range.to
    }
    return item.appendAt === end && end < parent.to
  }
  function table(node: Record<string, unknown>, parent: Range): boolean {
    const item = node.table
    if (node.text !== '' || node.children !== undefined || node.contentRange !== undefined || node.prefixRange !== undefined
      || node.level !== undefined || node.number !== undefined || node.ordered !== undefined || node.trivia !== undefined
      || !record(item) || !['literal', 'synced'].includes(item.kind as string)
      || !integer(item.columns) || item.columns < 1 || item.columns > 64
      || !range(item.argsRange, parent) || item.argsRange.from <= parent.from || item.argsRange.to >= parent.to
      || !range(item.columnsRange, item.argsRange) || item.columnsRange.from === item.columnsRange.to
      || typeof item.trailingComma !== 'boolean' || !Array.isArray(item.presentation) || !spend(item.presentation.length)
      || !trivia(item.trivia, item.argsRange) || item.structuralRevision !== undefined) return false
    if (node.capabilities !== undefined && (!Array.isArray(node.capabilities) || !spend(node.capabilities.length)
      || !node.capabilities.every(capability => item.kind === 'synced' ? capability === 'tableStyle' : tableCapabilities.has(capability)))) return false
    const args = item.argsRange
    const outer: { range: Range; comma?: Range }[] = [{ range: item.columnsRange }]
    const names = new Set<unknown>()
    for (const entry of item.presentation) {
      if (!record(entry) || names.has(entry.name) || !range(entry.range, args) || !range(entry.valueRange, entry.range)
        || entry.valueRange.from === entry.valueRange.to || !style(entry.name, entry.value) || !comma(entry.comma, entry.range, args)) return false
      names.add(entry.name)
      outer.push({ range: entry.range, comma: entry.comma as Range | undefined })
    }
    if (item.kind === 'synced') {
      if (typeof item.bindingId !== 'string' || !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(item.bindingId)
        || typeof item.header !== 'boolean' || !range(item.dataRange, args) || item.dataRange.from === item.dataRange.to || item.cells !== undefined) return false
      // The spread's comma is not serialized, so its trailing flag cannot be derived here.
      outer.push({ range: item.dataRange })
    } else {
      if (item.bindingId !== undefined || item.dataRange !== undefined || !Array.isArray(item.cells) || item.cells.length === 0
        || item.cells.length % item.columns !== 0 || item.cells.length / item.columns > 1000
        || (cells += item.cells.length) > 20000) return false
      const header = item.header
      if (header !== undefined) {
        if (!record(header) || !range(header.range, args) || !range(header.argsRange, header.range)
          || header.argsRange.from <= header.range.from || header.argsRange.to !== header.range.to - 1
          || typeof header.trailingComma !== 'boolean' || !comma(header.comma, header.range, args) || header.cells !== undefined) return false
        outer.push({ range: header.range, comma: header.comma as Range | undefined })
      }
      let end = args.from
      for (const [index, entry] of item.cells.entries()) {
        const inHeader = header !== undefined && index < item.columns
        const owner = inHeader ? (header as { argsRange: Range }).argsRange : args
        if (!record(entry) || !range(entry.range, owner) || entry.range.from < end
          || !range(entry.contentRange, entry.range) || entry.contentRange.from !== entry.range.from + 1 || entry.contentRange.to !== entry.range.to - 1
          || !text(entry.text) || bytes(entry.text)! > 16384 || entry.structuralRevision !== undefined
          || !comma(entry.comma, entry.range, owner) || (entry.trivia !== undefined && !trivia(entry.trivia, entry.contentRange))) return false
        if (!inHeader && header !== undefined && entry.range.from < (header as { range: Range }).range.to) return false
        if (entry.children === undefined || (Array.isArray(entry.children) && entry.children.length === 0)) {
          if (bytes(entry.text) !== entry.contentRange.to - entry.contentRange.from) return false
        } else {
          if (!children(entry.children, entry.contentRange, true)) return false
          let display = ''
          for (const child of entry.children as Record<string, unknown>[]) display += child.kind === 'break' ? '\n' : child.text
          if (display !== entry.text) return false
        }
        if (inHeader && index < item.columns - 1 && entry.comma === undefined) return false
        end = entry.comma === undefined ? entry.range.to : (entry.comma as Range).to
        if (!inHeader) outer.push({ range: entry.range, comma: entry.comma as Range | undefined })
        else if (index === item.columns - 1 && (header as { trailingComma: boolean }).trailingComma !== (entry.comma !== undefined)) return false
      }
    }
    outer.sort((a, b) => a.range.from - b.range.from)
    let end = args.from
    for (const [index, argument] of outer.entries()) {
      if (argument.range.from < end || (index < outer.length - 1 && argument.range !== item.columnsRange
        && argument.range !== item.dataRange && argument.comma === undefined)) return false
      end = argument.comma?.to ?? argument.range.to
    }
    const last = outer.at(-1)!
    // The columns argument retains only its value token, without its comma.
    return last.range === item.dataRange || last.range === item.columnsRange || item.trailingComma === (last.comma !== undefined)
  }
  const imported = value.sakkaImport
  if (imported !== undefined && (value.mode !== 'visual' || !record(imported) || !range(imported.range)
    || !integer(imported.itemsEnd) || imported.itemsEnd <= imported.range.from || imported.itemsEnd > imported.range.to
    || typeof imported.wildcard !== 'boolean' || !Array.isArray(imported.names) || !spend(imported.names.length)
    || (imported.wildcard && imported.names.length !== 0)
    || !imported.names.every(name => typeof name === 'string' && name.length <= 1024 && identifier.test(name)))) return false
  let previousEnd = 0
  for (const [index, node] of value.nodes.entries()) {
    if (!record(node) || !range(node.range) || node.range.from < previousEnd) return false
    // A top-level CST paragraph break can add one empty caret at each document edge.
    const boundaryCaret = node.kind === 'editable' && node.text === '' && node.range.from === node.range.to
      && ((index === 0 && node.range.from === 0) || (index === value.nodes.length - 1 && node.range.to === whole.to))
    if (!spend(boundaryCaret ? 0 : 1)) return false
    previousEnd = node.range.to
    if (node.kind === 'opaque') {
      if (node.table !== undefined || node.role === 'table' || node.media !== undefined || !text(node.reason)) return false
      continue
    }
    if (node.kind === 'editable' && node.role === 'table') {
      if (node.structuralRevision !== undefined || !table(node, node.range)) return false
      continue
    }
    if (node.kind === 'editable' && node.role === 'media') {
      if (node.structuralRevision !== undefined || !media(node, node.range)) return false
      continue
    }
    if (node.table !== undefined || node.media !== undefined) return false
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
    if (node.children !== undefined && !children(node.children, node.range)) return false
  }
  return value.diagnostics.every(item => record(item) && range(item.range) && text(item.message))
}
