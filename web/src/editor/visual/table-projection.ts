import type { ByteRange, EditableNode, InlineNode, Projection, ProjectionNode, RawEdit, TableCell, TableNode } from './types'

export const isTable = (node: ProjectionNode): node is TableNode => node.kind === 'editable' && node.role === 'table' && node.table !== undefined
/** Cells reuse the literal planner while preserving their enclosing argument brackets. */
export function cellNode(cell: TableCell): EditableNode {
  return { kind: 'editable', range: cell.range, contentRange: cell.contentRange, text: cell.text,
    ...(cell.children ? { children: cell.children } : {}), ...(cell.trivia ? { trivia: cell.trivia } : {}),
    ...(cell.structuralRevision === undefined ? {} : { structuralRevision: cell.structuralRevision }),
    capabilities: ['replace', 'break', 'inlineMark', 'link'] }
}
/** Flatten only the derived view for reuse of source-map algorithms; source never changes shape. */
export function flattenTables(projection: Projection) {
  const nodes = projection.nodes.flatMap(node => !isTable(node) ? [node] : node.table.kind === 'literal' ? node.table.cells.map(cellNode) : [])
  return { projection: { ...projection, nodes }, restore(next: Projection, edits: RawEdit[]): Projection | undefined {
    const byStart = new Map(next.nodes.map(node => [node.range.from, node])), consumed = new Set<ProjectionNode>(), tables: TableNode[] = [], map = editMapper(edits)
    for (const node of projection.nodes) {
      if (!isTable(node)) continue
      const result = mapTableNode(node, map)
      if (result.table.kind === 'literal') {
        const cells: TableCell[] = []
        for (const cell of result.table.cells) {
          const updated = byStart.get(cell.range.from)
          if (!updated || updated.kind !== 'editable' || updated.range.to !== cell.range.to) return undefined
          consumed.add(updated)
          const { children, trivia, structuralRevision, range, text } = updated
          cells.push({ range, text, contentRange: updated.contentRange ?? range, ...(cell.comma ? { comma: cell.comma } : {}),
            ...(children ? { children } : {}), ...(trivia ? { trivia } : {}), ...(structuralRevision === undefined ? {} : { structuralRevision }) })
        }
        result.table.cells = cells
      }
      if (edits.some(edit => edit.range.from >= node.range.from && edit.range.to <= node.range.to)) result.structuralRevision = node.structuralRevision ?? projection.revision
      tables.push(result)
    }
    const mapped: ProjectionNode[] = []; let tableIndex = 0
    for (const node of next.nodes) {
      if (consumed.has(node)) continue
      while (tables[tableIndex] && tables[tableIndex]!.range.from < node.range.to) mapped.push(tables[tableIndex++]!)
      mapped.push(node)
    }
    mapped.push(...tables.slice(tableIndex))
    return { ...next, nodes: mapped }
  } }
}
/** Apply ordered source edits to immutable source coordinates, with explicit boundary affinity. */
export function editMapper(edits: readonly RawEdit[]) {
  const encoded = edits.map(edit => ({ ...edit, inserted: new TextEncoder().encode(edit.insert).length }))
  const deltas = [0]
  for (const edit of encoded) deltas.push(deltas.at(-1)! + edit.inserted - edit.range.to + edit.range.from)
  const point = (position: number, association: -1 | 1): number => {
    let low = 0, high = encoded.length
    // Prefix deltas make a many-row operation O(ranges log edits), not O(ranges * edits).
    while (low < high) {
      const middle = (low+high) >>> 1, edit = encoded[middle]!
      if (edit.range.to < position || edit.range.to === position && association > 0) low = middle+1
      else high = middle
    }
    const edit = encoded[low], delta = deltas[low]!
    if (!edit || position < edit.range.from || position === edit.range.from && association < 0) return position+delta
    return edit.range.from + delta + (association < 0 ? 0 : edit.inserted)
  }
  const range = (value: ByteRange, contains = false): ByteRange => ({ from: point(value.from, contains ? -1 : 1), to: point(value.to, contains ? 1 : -1) })
  const inline = (value: InlineNode): InlineNode => value.kind !== 'text' ? { ...value, range: range(value.range) } : {
    ...value, range: range(value.range), maps: value.maps.map(map => ({ ...map, range: range(map.range) })),
    marks: value.marks.map(mark => ({ ...mark, range: range(mark.range), contentRange: range(mark.contentRange) })) }
  const cell = (value: TableCell): TableCell => ({ ...value, range: range(value.range), contentRange: range(value.contentRange),
    ...(value.comma ? { comma: range(value.comma) } : {}), ...(value.children ? { children: value.children.map(inline) } : {}), ...(value.trivia ? { trivia: value.trivia.map(value => range(value)) } : {}) })
  return { point, range, inline, cell }
}
export function mapTableNode(node: TableNode, map: ReturnType<typeof editMapper>): TableNode {
  const table = node.table
  const details = { columns: table.columns, trailingComma: table.trailingComma, columnsRange: map.range(table.columnsRange), argsRange: map.range(table.argsRange, true),
    presentation: table.presentation.map(value => ({ ...value, range: map.range(value.range), valueRange: map.range(value.valueRange), ...(value.comma ? { comma: map.range(value.comma) } : {}) })),
    trivia: table.trivia.map(value => map.range(value)) }
  return { ...node, range: map.range(node.range, true), table: table.kind === 'synced'
    ? { ...details, kind: 'synced', bindingId: table.bindingId, header: table.header, dataRange: map.range(table.dataRange) }
    : { ...details, kind: 'literal', cells: table.cells.map(map.cell), ...(table.header ? { header: { ...table.header, range: map.range(table.header.range, true), argsRange: map.range(table.header.argsRange, true), ...(table.header.comma ? { comma: map.range(table.header.comma) } : {}) } } : {}) } }
}

export function offsetInline(node: InlineNode, offset: number): InlineNode {
  const range = (value: ByteRange) => ({ from: value.from + offset, to: value.to + offset })
  return node.kind !== 'text' ? { ...node, range: range(node.range) } : { ...node, range: range(node.range),
    maps: node.maps.map(value => ({ ...value, range: range(value.range) })), marks: node.marks.map(value => ({ ...value, range: range(value.range), contentRange: range(value.contentRange) })) }
}
