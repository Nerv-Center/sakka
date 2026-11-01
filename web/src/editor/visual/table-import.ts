import { authorTable, tableInsertionPadding } from './table-authoring'
import { encodeTableInput } from './table-content'
import { planImportTable } from './table-commands'
import { inlineNodes, planVisualEdit, rawToDisplay } from './projection'
import { advanceCommandProjection } from './tiptap-projection'
import type { ParsedTable } from './clipboard'
import type { EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { EditableNode, ImportProvenance, LiteralRun, Projection, VisualIntent } from './types'
import type { TableEditPreview } from './table-preview'

/** Insert only at the selected, independently proved top-level paragraph boundary. */
export function prepareTableImport(projection: Projection, input: ParsedTable, provenance: ImportProvenance | undefined, snapshot: SourceSnapshot, selection: RawSelection): TableEditPreview | EditRejected {
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision || projection.mode !== 'visual') return reject('stale_revision')
  const at = selection.head
  if (selection.anchor !== at || snapshot.document.body && (projection.tableInsertionEnd === undefined || at > projection.tableInsertionEnd)) return reject('unsupported_edit')
  const active = projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && node.role === undefined && node.range.from <= at && node.range.to >= at)
  const run = active && inlineNodes(active).find((run): run is LiteralRun => run.kind === 'text' && !run.marks.length && rawToDisplay(run, at) !== undefined)
  if (!active || !run) return reject('unsupported_edit')
  const display = rawToDisplay(run, at)!
  const intent: VisualIntent = { kind: 'paragraph', nodeRange: active.range, selection: { runRange: run.range, anchor: display, head: display, affinity: selection.affinity } }
  const proved = planVisualEdit(projection, intent, snapshot)
  if ('kind' in proved) return proved
  const transaction = planImportTable(input, provenance, snapshot, selection)
  if ('kind' in transaction) return transaction
  const data = encodeTableInput(input), padding = tableInsertionPadding(snapshot.document.body, at)
  if ('code' in data) return reject(data.code)
  if (!padding) return reject('invalid_boundary')
  const size = (text: string) => new TextEncoder().encode(text).length, { prefix, suffix, eol } = padding
  const authored = authorTable(data, eol, at + size(prefix), provenance), insert = transaction.edits[0]!.insert
  if (insert !== prefix + authored.raw + suffix) return reject('source_mismatch')
  const advanced = advanceCommandProjection(projection, intent, transaction.edits, snapshot.revision+1)
  if (!advanced) return reject('unsupported_edit')
  authored.node.structuralRevision = projection.revision
  const end = at + size(insert)
  const nodes = advanced.nodes.flatMap(node => {
    if (node.kind === 'opaque' && node.range.from === at && node.range.to === end) return [
      ...(prefix ? [{ kind: 'opaque' as const, range: { from: at, to: authored.node.range.from }, reason: 'paragraph_separator' }] : []),
      authored.node,
      ...(suffix ? [{ kind: 'opaque' as const, range: { from: authored.node.range.to, to: end }, reason: 'paragraph_separator' }] : []),
    ]
    if (node.kind === 'editable' && node.range.from === node.range.to && !node.text
      && (!prefix && node.range.from === at || !suffix && node.range.from === end)) return []
    return [node]
  })
  return { transaction, projection: { ...advanced, nodes } }
}