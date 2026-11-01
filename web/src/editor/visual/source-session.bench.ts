import { bench } from 'vitest'
import { createSourceSession } from './source-session'
import type { DocumentDraft } from './document-types'

// Prepare once: the benchmark measures shared history traversal, not setup/typing.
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
