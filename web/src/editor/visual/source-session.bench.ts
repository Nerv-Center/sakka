import { bench } from 'vitest'
import { createSourceSession } from './source-session'
import { createCoordinates } from './source-coordinates'
import type { DocumentDraft } from './document-types'

// Prepare once: the benchmarks measure editing and history work on existing articles, not setup.
const body = 'a'.repeat(100 * 1024)
const document: DocumentDraft = { frontmatter: { raw: '', bodySeparator: '' }, body,
  metadata: { title: 'Benchmark', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
    visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
const session = createSourceSession(document)
for (let i = 0; i < 100; i++) {
  const offset = body.length + i
  const result = session.transact({ baseRevision: i, origin: 'source', historyGroup: 'adjacent-inserts',
    edits: [{ range: { from: offset, to: offset }, expected: '', insert: 'x' }],
    selection: { anchor: offset, head: offset, affinity: 'after' } })
  if (result.kind !== 'applied') throw new Error('Benchmark typing setup failed')
}
const typed = body + 'x'.repeat(100)
bench('undo + redo 100 adjacent inserts in an existing 100 KiB article', () => {
  const undone = session.undo(), redone = session.redo()
  if (undone?.document.body !== body || redone?.document.body !== typed) throw new Error('History traversal lost source')
}, { time: 2000, iterations: 10, warmupTime: 200, warmupIterations: 2 })

const options = { time: 2000, iterations: 10, warmupTime: 200, warmupIterations: 2 }
const paragraph = 'The morning walk follows the harbour, passing quiet streets and familiar gardens. Take time to notice the changing light and the small details along the water. '
const largeLength = 4 * 1024 * 1024 - 1024
const largeBody = Array.from({ length: Math.ceil(largeLength / (paragraph.length + 2)) }, () => paragraph).join('\n\n').slice(0, largeLength)
if (largeBody.length !== largeLength) throw new Error('Benchmark body has the wrong size')
const largeDocument: DocumentDraft = { ...document, body: largeBody }
const middle = Math.floor(largeBody.length / 2)

const typingSession = createSourceSession(largeDocument)
let typingRevision = 0, typingInsert = true
bench('insert one character into a 4 MiB article', () => {
  const result = typingSession.transact(typingInsert
    ? { baseRevision: typingRevision, origin: 'source', historyGroup: 'benchmark-typing',
        edits: [{ range: { from: middle, to: middle }, expected: '', insert: 'x' }],
        selection: { anchor: middle, head: middle, affinity: 'after' } }
    : { baseRevision: typingRevision, origin: 'source', historyGroup: 'benchmark-typing',
        edits: [{ range: { from: middle, to: middle + 1 }, expected: 'x', insert: '' }],
        selection: { anchor: middle + 1, head: middle + 1, affinity: 'after' } })
  if (result.kind !== 'applied') throw new Error('Benchmark typing was rejected')
  typingRevision = result.revision
  typingInsert = !typingInsert
}, options)

const historySession = createSourceSession(largeDocument)
const largeEdit = historySession.transact({ baseRevision: 0, origin: 'source', historyGroup: 'benchmark-history',
  edits: [{ range: { from: middle, to: middle }, expected: '', insert: 'x' }],
  selection: { anchor: middle, head: middle, affinity: 'after' } })
if (largeEdit.kind !== 'applied') throw new Error('Benchmark history setup failed')
bench('undo + redo one edit in a 4 MiB article', () => {
  const undone = historySession.undo(), redone = historySession.redo()
  if (undone?.document.body.length !== largeBody.length || redone?.document.body.length !== largeBody.length + 1) throw new Error('History traversal lost source')
}, options)

bench('build coordinates for a 4 MiB article', () => {
  const coordinates = createCoordinates(largeBody)
  if (coordinates.rawByteToUtf16(largeBody.length) !== largeBody.length) throw new Error('Coordinates lost the end of the article')
}, options)
