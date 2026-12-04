import { tableExtensions, type TableViewOptions } from './tiptap-table-view'
import { mediaAttributes } from './media-attributes'
import { mediaExtension, type MediaViewOptions } from './tiptap-media-view'
import { cellNode, isTable } from './table-projection'
import type { TableBindingV1 } from './document-types'
import type { MediaUploadErrorCode } from './editor-host'
import { Node, type Extensions } from '@tiptap/core'
import StarterKit from '@tiptap/starter-kit'
import type { Node as PMNode, Schema } from '@tiptap/pm/model'
import { inlineNodes } from './projection'
import { isBlankByte, rawBytes } from './raw-text'
import type { ByteRange, EditableNode, InlineMark, LiteralRun, Projection, SourceDiagnostic } from './types'

export type PreviewOutput = { revision: number; dependencyKey: string; html: string }
export type PreviewState = { status: 'idle' } | { status: 'loading' | 'current' | 'stale' | 'error'; revision: number; dependencyKey: string; lastGood?: PreviewOutput; diagnostics?: SourceDiagnostic[] }

export type VisualRun = { from: number; to: number; block: EditableNode; run: LiteralRun; table?: { block: number; cell: number } }
/** A top-level block: its ProseMirror span, its projection index and its source bytes without surrounding whitespace. */
export type VisualBlock = { from: number; to: number; node: number; source: ByteRange }
export type VisualFrame = { projection: Projection; doc: PMNode; runs: VisualRun[]; blocks: VisualBlock[] }
export type SourceLocator = { block: number; inline?: number }
/** Every visible string the node views draw; the host supplies them already translated. */
export type WritingViewLabels = {
  source: string; editSource: string
  table: string; syncedTable: string; editableTable: string; syncedTableData: string; editableTableData: string
  tableOptions: string; tableSource: string; refresh: string; refreshing: string; retry: string
  addRow: string; addRowAria: string; addColumn: string; addColumnAria: string; moreTableActions: string
  removeRow: string; removeColumn: string; addHeaderRow: string; removeHeaderRow: string; deleteTable: string
  style: string; tableStyle: string; syncedTableStyle: string; styleSimple: string; styleGrid: string; styleStriped: string
  dataFromSource: string; updatedAt: string; tableUnavailable: string; tableFailed: string
  tableSize: (rows: number, columns: number) => string; rowCount: (rows: number) => string
  youtube: string; imageNotFound: (name: string) => string; videoNotFound: (name: string) => string; youtubeVideo: (title: string) => string
  couldNotLoadImage: (name: string) => string; couldNotLoadVideo: (name: string) => string
  dropToUpload: string; uploadFailed: (reason: string) => string; uploadReason: Record<MediaUploadErrorCode, string>
  uploadRetry: string; remove: string; notAdded: (name: string) => string; notInserted: (name: string) => string
  /** An upload's progress, from 0 to 1, as a whole percentage in the editor's locale. */
  percent: (fraction: number) => string
  /** A date and time, as Unix seconds or any date string, in the editor's locale. */
  dateTime: (value: number | string) => string
}
export type PresentationOptions = TableViewOptions & MediaViewOptions & { requestSource?: (locator: SourceLocator) => void }

/** Presentation-only schema: no editor-owned history or automatic source transforms. */
export function visualExtensions(options: PresentationOptions): Extensions {
  function opaque(name: string, inline: boolean) {
    return Node.create({ name, group: inline ? 'inline' : 'block', inline, atom: true, isolating: true, selectable: true,
      addAttributes: () => ({ block: { default: 0 }, inline: { default: null } }),
      parseHTML: () => [{ tag: inline ? 'span[data-source-opaque]' : 'div[data-source-opaque]' }],
      renderHTML: () => [inline ? 'span' : 'div', { 'data-source-opaque': '', contenteditable: 'false' }, options.labels.source],
      renderText: () => '\ufffc',
      addNodeView: () => ({ node }) => {
        const dom = document.createElement(inline ? 'span' : 'div')
        dom.dataset.sourceOpaque = ''; dom.contentEditable = 'false'
        dom.className = inline ? 'visual-opaque-inline' : 'visual-opaque-block'
        const label = document.createElement('span'); label.textContent = options.labels.source
        const button = document.createElement('button'); button.type = 'button'; button.textContent = options.labels.editSource
        button.addEventListener('click', () => options.requestSource?.({ block: Number(node.attrs.block), ...(node.attrs.inline === null ? {} : { inline: Number(node.attrs.inline) }) }))
        dom.append(label, button)
        return { dom, stopEvent: event => event.target instanceof Element && !!event.target.closest('button') }
      },
    })
  }
  return [StarterKit.configure({ undoRedo: false, trailingNode: false, codeBlock: false, heading: { levels: [1, 2, 3] },
    link: { autolink: false, openOnClick: false, linkOnPaste: false, HTMLAttributes: { target: null, rel: null } } }),
  opaque('sourceOpaque', false), opaque('sourceOpaqueInline', true), ...tableExtensions(options), mediaExtension(options)]
}

/** The only document builder is from proved source projection, never editor HTML. */
export function present(projection: Projection, schema: Schema, body: string, bindings: readonly TableBindingV1[] = []): VisualFrame {
  const blocks: PMNode[] = [], runs: VisualRun[] = [], spans: VisualBlock[] = []
  const raw = rawBytes(body), decoder = new TextDecoder()
  const record = (node: number, block: PMNode) => {
    const range = projection.nodes[node]!.range
    let first = range.from, last = range.to
    while (first < last && isBlankByte(raw[first])) first++
    while (last > first && isBlankByte(raw[last - 1])) last--
    spans.push({ from: position, to: position + block.nodeSize, node, source: { from: first, to: last } })
  }
  projection = { ...projection, nodes: projection.mode === 'source'
    ? [{ kind: 'opaque', range: { from: 0, to: raw.length }, reason: 'source_only' }]
    : projection.nodes.map(linkBoundaryCarets) }
  let position = 0, enumeration = 0, importHidden = false
  for (const [blockIndex, node] of projection.nodes.entries()) {
    const whitespace = decoder.decode(raw.subarray(node.range.from, node.range.to)).trim() === ''
    if (projection.mode === 'visual' && whitespace && node.range.from !== node.range.to && (node.kind === 'opaque' || projection.nodes.length > 1)) continue
    // The `sakka.typ` import the media calls use is source plumbing, not content: it stays in the
    // source and the Typst view, and the writing view neither draws it nor gives it the caret.
    if (projection.mode === 'visual' && isSakkaImport(projection, node, raw)) { importHidden = true; continue }
    if (node.kind === 'opaque') {
      const block = schema.nodes.sourceOpaque!.create({ block: blockIndex })
      record(blockIndex, block); blocks.push(block); position += block.nodeSize; enumeration = 0; continue
    }
    if (node.role === 'media' && node.media) {
      const block = schema.nodes.sourceMedia!.create(mediaAttributes(blockIndex, node.media))
      record(blockIndex, block); blocks.push(block); position += block.nodeSize; enumeration = 0; continue
    }
    if (node.role === 'rule') {
      const block = schema.nodes.horizontalRule!.create()
      record(blockIndex, block); blocks.push(block); position += block.nodeSize; enumeration = 0; continue
    }
    if (isTable(node)) {
      const table = node.table, binding = table.kind === 'synced' ? bindings.find(value => value.id === table.bindingId) : undefined
      const attributes = { block: blockIndex, columns: table.columns, rows: table.kind === 'literal' ? table.cells.length/table.columns : 0,
        header: !!table.header, structuralFresh: node.structuralRevision === undefined || node.structuralRevision === projection.revision, presentation: table.presentation.map(value => ({ name: value.name, value: value.value })),
        ...(table.kind === 'synced' ? { bindingId: table.bindingId, snapshot: binding?.snapshot ?? null, resolution: binding?.resolution ?? null } : {}) }
      let block: PMNode
      if (table.kind === 'synced') block = schema.nodes.sourceTable!.create(attributes)
      else {
        const rows: PMNode[] = []; let rowPosition = position+1
        for (let row = 0; row < table.cells.length/table.columns; row++) {
          const cells: PMNode[] = []; let cellPosition = rowPosition+1
          for (let column = 0; column < table.columns; column++) {
            const index = row * table.columns+column, cell = cellNode(table.cells[index]!)
            const content = presentInline(cell, schema, cellPosition+2, blockIndex, runs, { block: blockIndex, cell: index })
            const paragraph = schema.nodes.paragraph!.create(null, content)
            const projected = schema.nodes[table.header && !row ? 'tableHeader' : 'tableCell']!.create(null, paragraph)
            cells.push(projected); cellPosition += projected.nodeSize
          }
          const projected = schema.nodes.tableRow!.create(null, cells); rows.push(projected); rowPosition += projected.nodeSize
        }
        block = schema.nodes.table!.create(attributes, rows)
      }
      record(blockIndex, block); blocks.push(block); position += block.nodeSize; enumeration = 0; continue
    }
    const inset = node.role === 'listItem' ? 3 : node.role === 'quote' ? 2 : 1
    const content = presentInline(node, schema, position + inset, blockIndex, runs)
    let block = node.role === 'heading' ? schema.nodes.heading!.create({ level: node.level }, content) : schema.nodes.paragraph!.create(null, content)
    if (node.role === 'quote') block = schema.nodes.blockquote!.create(null, block)
    if (node.role === 'listItem') {
      enumeration = node.ordered ? node.number ?? enumeration + 1 : 0
      block = schema.nodes[node.ordered ? 'orderedList' : 'bulletList']!.create(node.ordered ? { start: enumeration } : null, schema.nodes.listItem!.create(null, block))
    } else enumeration = 0
    record(blockIndex, block); blocks.push(block); position += block.nodeSize
  }
  if (!blocks.length) {
    blocks.push(schema.nodes.paragraph!.create())
    // An empty body, or one holding only the hidden import, shows one empty paragraph at the body's end.
    if ((!body || importHidden) && projection.mode === 'visual') {
      const block: EditableNode = { kind: 'editable', range: { from: raw.length, to: raw.length }, text: '' }
      const run = inlineNodes(block)[0] as LiteralRun
      runs.push({ from: 1, to: 1, block, run })
      projection = { ...projection, nodes: body ? [...projection.nodes, block] : [block] }
      record(projection.nodes.length - 1, blocks[0]!)
    }
  }
  return { projection, doc: schema.topNodeType.create(null, blocks), runs, blocks: spans }
}

/** Whether `node` is the opaque block holding the projection's `sakka.typ` import and only blank space around it. */
export function isSakkaImport(projection: Projection, node: Projection['nodes'][number], raw: Uint8Array): boolean {
  const imported = projection.sakkaImport?.range
  if (!imported || node.kind !== 'opaque' || node.range.from > imported.from || node.range.to < imported.to) return false
  for (let at = node.range.from; at < imported.from; at++) if (!isBlankByte(raw[at])) return false
  for (let at = imported.to; at < node.range.to; at++) if (!isBlankByte(raw[at])) return false
  return true
}

function presentInline(node: EditableNode, schema: Schema, inside: number, blockIndex: number, runs: VisualRun[], table?: VisualRun['table']): PMNode[] {
  const content: PMNode[] = []
    const children = inlineNodes(node), following: (LiteralRun | undefined)[] = []
    let next: LiteralRun | undefined, previous: LiteralRun | undefined
    for (let index = children.length-1; index >= 0; index--) { following[index] = next; const child = children[index]!; if (child.kind === 'text') next = child }
    for (const [inlineIndex, child] of children.entries()) {
      if (child.kind === 'text') {
        runs.push({ from: inside, to: inside + child.text.length, block: node, run: child, ...(table ? { table } : {}) })
        if (child.text) {
          const marks = presentMarks(child.marks, schema)
          content.push(schema.text(child.text, marks)); inside += child.text.length
        }
        previous = child
      } else {
        const scopes = [...(previous?.marks ?? []), ...(following[inlineIndex]?.marks ?? [])].filter((mark, index, all) =>
          mark.contentRange.from <= child.range.from && mark.contentRange.to >= child.range.to && !all.slice(0, index).some(prior => prior.kind === mark.kind && prior.range.from === mark.range.from && prior.range.to === mark.range.to))
        const next = child.kind === 'break' ? schema.nodes.hardBreak!.create(null, null, presentMarks(scopes, schema)) : schema.nodes.sourceOpaqueInline!.create({ block: blockIndex, inline: inlineIndex })
        content.push(next); inside += next.nodeSize
      }
    }
  return content
}

/** Non-inclusive links have a proved caret outside their literal wrapper. */
function linkBoundaryCarets(node: Projection['nodes'][number]): Projection['nodes'][number] {
  if (node.kind !== 'editable') return node
  if (isTable(node)) {
    if (node.table.kind === 'synced') return node
    return { ...node, table: { ...node.table, cells: node.table.cells.map(cell => {
      const projected = linkBoundaryCarets(cellNode(cell)) as EditableNode
      return projected.children ? { ...cell, children: projected.children } : cell
    }) } }
  }
  const children = inlineNodes(node), first = children[0], last = children.at(-1)
  const content = node.contentRange ?? node.range
  const empty = (at: number): LiteralRun => ({ kind: 'text', text: '', range: { from: at, to: at }, marks: [],
    maps: [{ kind: 'identity', range: { from: at, to: at }, display: { from: 0, to: 0 } }] })
  const start = first?.kind === 'text' && first.marks.length === 1 ? first.marks[0] : undefined
  const end = last?.kind === 'text' && last.marks.length === 1 ? last.marks[0] : undefined
  const before = start?.kind === 'link' && start.range.from === content.from
  const after = end?.kind === 'link' && end.range.to === content.to
  return before || after ? { ...node, children: [...(before ? [empty(content.from)] : []), ...children, ...(after ? [empty(content.to)] : [])] } : node
}

/** Translate only source-proved marks to the presentation schema. */
export function presentMarks(marks: InlineMark[], schema: Schema) {
  return marks.map(mark => schema.marks[{ strong: 'bold', emphasis: 'italic', code: 'code', link: 'link' }[mark.kind]]!.create(mark.href ? { href: mark.href } : undefined))
}

/** Opaque locator indices may change when a known command splits its preceding run. */
export function samePresentation(source: PMNode, proposed: PMNode): boolean {
  if (source.type !== proposed.type) return false
  if (source.type.name === 'sourceOpaque' || source.type.name === 'sourceOpaqueInline') return true
  if (source.type.name === 'sourceMedia') {
    const { block: _sourceBlock, ...sourceAttrs } = source.attrs, { block: _proposedBlock, ...proposedAttrs } = proposed.attrs
    return JSON.stringify(sourceAttrs) === JSON.stringify(proposedAttrs)
  }
  const table = source.type.name === 'table'
  if (table) {
    const { block: _sourceBlock, structuralFresh: _sourceFresh, ...sourceAttrs } = source.attrs
    const { block: _proposedBlock, structuralFresh: _proposedFresh, ...proposedAttrs } = proposed.attrs
    if (JSON.stringify(sourceAttrs) !== JSON.stringify(proposedAttrs)) return false
  }
  if ((!table && !source.sameMarkup(proposed)) || source.text !== proposed.text || source.childCount !== proposed.childCount) return false
  for (let index = 0; index < source.childCount; index++) if (!samePresentation(source.child(index), proposed.child(index))) return false
  return true
}
