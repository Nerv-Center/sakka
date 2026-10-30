/** Source-mode insertion preserves the user's exact caret even inside opaque Typst. */
import { authorTable } from '../../editor/visual/table-authoring'
import { encodeTableInput } from '../../editor/visual/table-content'
import { createCoordinates } from '../../editor/visual/source-coordinates'
import type { ParsedTable } from '../../editor/visual/clipboard'
import type { ImportProvenance } from '../../editor/visual/types'
import type { EditRejected, RawSelection, SourceSession } from '../../editor/visual/document-types'
export function insertSourceTable(session: SourceSession, selection: RawSelection, input: ParsedTable, provenance?: ImportProvenance) {
  const snapshot = session.snapshot(), at = Math.min(selection.anchor, selection.head), coordinates = createCoordinates(snapshot.document.body)
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (typeof coordinates.rawByteToUtf16(selection.anchor) !== 'number' || typeof coordinates.rawByteToUtf16(selection.head) !== 'number') return reject('invalid_boundary')
  const encoded = encodeTableInput(input)
  if ('code' in encoded) return reject(encoded.code)
  const eol = coordinates.paragraphSeparator(at)
  if (typeof eol !== 'string') return reject('invalid_boundary')
  const authored = authorTable(encoded, eol, at, provenance)
  session.closeHistoryGroup()
  const result = session.transact({ baseRevision: snapshot.revision, origin: 'toolbar', edits: [{ range: { from: at, to: at }, expected: '', insert: authored.raw }],
    selection, selectionAfter: { anchor: authored.node.range.to, head: authored.node.range.to, affinity: 'after' }, historyGroup: `table:${snapshot.revision}` })
  session.closeHistoryGroup()
  return result
}