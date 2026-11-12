import { bench } from 'vitest'
import { createRecoveryStore, mergeRecoveryRecord, type RecoveryKey, type RecoveryRecord, type RecoveryStorage } from './recovery'
import type { SaveFlight } from './save-flight'

// The largest record recovery keeps: a 4 MiB source and the same source waiting to be saved.
const key: RecoveryKey = { userId: 'alice', space: 'notes', target: { kind: 'post', postId: '22222222-2222-4222-8222-222222222222' } }
const record: RecoveryRecord = { version: 1, baseRevision: null, snapshot: { revision: 7, document: { body: 'a'.repeat(4 * 1024 * 1024),
  frontmatter: { raw: '[post]', bodySeparator: '\n\n' }, tableSources: [],
  metadata: { title: 'Benchmark', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
    visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } } } }
const flight: SaveFlight = { requestId: '33333333-3333-4333-8333-333333333333', target: key.target, requested: record.snapshot, expectedRevision: null }
function memoryStorage(): RecoveryStorage {
  const records = new Map<string, unknown>()
  return {
    async read(name) { return structuredClone(records.get(name)) },
    async write(name, value, update) { const actual = mergeRecoveryRecord(records.get(name), value, update); records.set(name, structuredClone(actual)); return actual },
    async removeIfRevision() { return false },
    async rekey(_from, _to, value) { return value },
  }
}
bench('begin saving a 4 MiB source and read it back', async () => {
  const recovery = createRecoveryStore(memoryStorage())
  recovery.setScope({ userId: 'alice', space: 'notes' })
  if (!(await recovery.beginSave(key, flight, record)).saved) throw new Error('Recovery was not saved')
  if (!(await recovery.readRecovery(key)).record?.pendingSave) throw new Error('The pending save was lost')
}, { time: 2000, iterations: 10, warmupTime: 200, warmupIterations: 2 })
