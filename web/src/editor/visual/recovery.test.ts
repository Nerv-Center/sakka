import { describe, expect, it, vi } from 'vitest'
import { createRecoveryStore, fileDraftSession, mergeRecoveryRecord, restoreFileDraftSalt, validUuid, validateSaveFlight, type RecoveryKey, type RecoveryRecord, type RecoveryStorage, type RecoveryWrite } from './recovery'
import type { SaveFlight } from './save-flight'
import type { DocumentDraft } from './document-types'

const draftId = '11111111-1111-4111-8111-111111111111'
const postId = '22222222-2222-4222-8222-222222222222'
const key: RecoveryKey = { userId: 'alice', space: 'notes', target: { kind: 'draft', draftSessionId: draftId } }
const postKey: RecoveryKey = { ...key, target: { kind: 'post', postId } }
function document(body = 'a\r\n😀é\rb'): DocumentDraft {
  return { body, frontmatter: { raw: '[post]\r\nunknown = "preserve"', bodySeparator: '\r\n\r\n' },
    metadata: { title: 'Title', tags: ['tag'], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
}
const record = (revision = 7): RecoveryRecord => ({ version: 1, baseRevision: null, snapshot: { revision, document: document() } })
class Storage implements RecoveryStorage {
  records = new Map<string, unknown>()
  failure: unknown
  readGate: Promise<void> | undefined
  async read(key: string) { await this.readGate; if (this.failure) throw this.failure; return structuredClone(this.records.get(key)) }
  async write(key: string, value: RecoveryRecord, update?: RecoveryWrite) { if (this.failure) throw this.failure; const actual = mergeRecoveryRecord(this.records.get(key), value, update); this.records.set(key, structuredClone(actual)); return actual }
  async removeIfRevision(key: string, revision: number) {
    if (this.failure) throw this.failure
    const value = this.records.get(key) as RecoveryRecord | undefined
    if (value?.snapshot.revision !== revision || value.pendingSave) return false
    return this.records.delete(key)
  }
  async rekey(from: string, to: string, value: RecoveryRecord, update?: RecoveryWrite) {
    if (this.failure) throw this.failure
    const actual = mergeRecoveryRecord(this.records.get(from), value, update); this.records.set(to, structuredClone(actual)); this.records.delete(from); return actual
  }
}
function setup(storage = new Storage()) {
  const recovery = createRecoveryStore(storage)
  recovery.setScope({ userId: 'alice', space: 'notes' })
  return { recovery, storage }
}

it('accepts a creation context for a file post', () => {
  expect(() => validateSaveFlight({ requestId: postId, target: key.target, requested: record().snapshot, expectedRevision: null,
    creation: { category: 'journal', slug: 'story', file: { sourceHash: 'abc' } } })).not.toThrow()
})
it('accepts a pending save with a mode', () => {
  const base = { requestId: postId, target: key.target, requested: record().snapshot, expectedRevision: null }
  const creation = { category: 'journal' }
  for (const kind of ['automatic', 'explicit'] as const) {
    expect(() => validateSaveFlight({ ...base, mode: { kind, editSession: 'abc-DEF_123' } })).not.toThrow()
    expect(() => validateSaveFlight({ ...base, creation, mode: { kind, editSession: 'abc-DEF_123' } })).not.toThrow()
  }
})
it('accepts a known schedule version only as a version number, on a save of a stored post', () => {
  const base = { requestId: postId, target: { kind: 'post', postId }, requested: record().snapshot, expectedRevision: '4' }
  const mode = (expectedScheduleVersion: unknown) => ({ kind: 'explicit', editSession: 'abc', expectedScheduleVersion })
  expect(() => validateSaveFlight({ ...base, mode: mode('3') })).not.toThrow()
  for (const version of ['', '-1', 'soon', 3, null, undefined]) {
    expect(() => validateSaveFlight({ ...base, mode: mode(version) })).toThrow(expect.objectContaining({ code: 'invalid_record' }))
  }
  // The request that creates a post refuses the field.
  expect(() => validateSaveFlight({ ...base, target: key.target, expectedRevision: null, creation: { category: 'journal' }, mode: mode('3') }))
    .toThrow(expect.objectContaining({ code: 'invalid_record' }))
})
it('refuses an edit session with other characters', () => {
  const base = { requestId: postId, target: key.target, requested: record().snapshot, expectedRevision: null }
  for (const mode of [{ kind: 'explicit', editSession: 'a b' }, { kind: 'explicit', editSession: '' }, { kind: 'explicit', editSession: 'a'.repeat(65) },
    { kind: 'other', editSession: 'abc' }, { kind: 'explicit' }, { kind: 'explicit', editSession: 'abc', extra: 1 }]) {
    expect(() => validateSaveFlight({ ...base, mode })).toThrow(expect.objectContaining({ code: 'invalid_record' }))
  }
})
function browserStorage(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial))
  return { getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value) } }
}
it("a file post's draft session is stable in one browser and differs per user and address", async () => {
  const storage = browserStorage()
  const location = { space: 'blog', category: 'journal', slug: 'a-story' }
  const { id: first, salt } = await fileDraftSession('7', location, storage)
  expect(validUuid(storage.getItem('sakka:file-draft-salt:7'))).toBe(true)
  expect(salt).toBe(storage.getItem('sakka:file-draft-salt:7'))
  expect((await fileDraftSession('7', location, storage)).id).toBe(first)
  const changed = (await Promise.all([
    fileDraftSession('8', location, storage),
    fileDraftSession('7', { ...location, space: 'other' }, storage),
    fileDraftSession('7', { ...location, category: 'other' }, storage),
    fileDraftSession('7', { ...location, slug: 'other' }, storage),
  ])).map(session => session.id)
  for (const id of changed) expect(id).not.toBe(first)
  expect(new Set([first, ...changed]).size).toBe(5)
  for (const id of [first, ...changed]) expect(validUuid(id)).toBe(true)
})
it('another browser gets a different draft session for the same post', async () => {
  const location = { space: 'blog', category: 'journal', slug: 'a-story' }
  const first = (await fileDraftSession('7', location, browserStorage())).id
  expect((await fileDraftSession('7', location, browserStorage())).id).not.toBe(first)
})
it('the draft session depends on the salt kept in the browser', async () => {
  const salt = '00000000-0000-4000-8000-000000000000'
  const storage = browserStorage({ 'sakka:file-draft-salt:7': salt })
  expect(await fileDraftSession('7', { space: 'blog', category: 'journal', slug: 'a-story' }, storage)).toEqual({ id: '91daacce-678b-8ac6-8bac-0adbaccaf341', salt })
  expect(storage.getItem('sakka:file-draft-salt:7')).toBe(salt)
})
it('puts a removed file draft salt back, so the same draft session is derived again', async () => {
  const storage = browserStorage(), location = { space: 'blog', category: 'journal', slug: 'a-story' }
  const first = await fileDraftSession('7', location, storage)
  const cleared = browserStorage()
  expect(restoreFileDraftSalt('7', first.salt!, cleared)).toBe(true)
  expect(await fileDraftSession('7', location, cleared)).toEqual(first)
  expect(restoreFileDraftSalt('7', first.salt!, cleared)).toBe(true)
})
it('keeps another file draft salt, and replaces a stored value that is not one', () => {
  const other = '00000000-0000-4000-8000-000000000000', salt = '11111111-1111-4111-8111-111111111111'
  const replaced = browserStorage({ 'sakka:file-draft-salt:7': other })
  expect(restoreFileDraftSalt('7', salt, replaced)).toBe(false)
  expect(replaced.getItem('sakka:file-draft-salt:7')).toBe(other)
  const broken = browserStorage({ 'sakka:file-draft-salt:7': 'not a salt' })
  expect(restoreFileDraftSalt('7', salt, broken)).toBe(true)
  expect(broken.getItem('sakka:file-draft-salt:7')).toBe(salt)
  expect(restoreFileDraftSalt('7', salt, { getItem: () => { throw new Error('Storage denied') }, setItem: vi.fn() })).toBe(false)
})
it('a browser without storage still gets a valid draft session', async () => {
  const storage = { getItem: () => { throw new Error('Storage denied') }, setItem: vi.fn() }
  const location = { space: 'blog', category: 'journal', slug: 'a-story' }
  const first = await fileDraftSession('7', location, storage)
  const second = await fileDraftSession('7', location, storage)
  expect(validUuid(first.id)).toBe(true)
  expect(validUuid(second.id)).toBe(true)
  expect(second.id).not.toBe(first.id)
  expect([first.salt, second.salt]).toEqual([null, null])
  expect(storage.setItem).not.toHaveBeenCalled()
})
it('rejects a file creation context without a slug or with extra keys', () => {
  for (const creation of [
    { category: 'journal', file: { sourceHash: 'abc' } },
    { category: 'journal', slug: 'story', file: { sourceHash: 'abc', extra: true } },
    { category: 'journal', slug: 'story', file: { sourceHash: '' } },
    { category: 'journal', slug: 'story', file: { sourceHash: 'x'.repeat(129) } },
    { category: 'journal', slug: 'story', file: { sourceHash: 42 } },
    { category: 'journal', slug: 'story', file: { sourceHash: 'abc' }, extra: true },
  ]) expect(() => validateSaveFlight({ requestId: postId, target: key.target, requested: record().snapshot, expectedRevision: null, creation })).toThrow()
})

describe('whole-document recovery', () => {
  it('persists one exact versioned snapshot with no mutation leaks', async () => {
    const { recovery, storage } = setup()
    const input = record()
    expect(await recovery.saveRecovery(key, input)).toMatchObject({ operation: 'save', saved: true })
    input.snapshot.document.body = 'caller mutation'
    const first = await recovery.readRecovery(key)
    expect(first.record).toEqual(record())
    first.record!.snapshot.document.metadata.tags.push('reader mutation')
    expect((await recovery.readRecovery(key)).record).toEqual(record())
    expect(storage.records.size).toBe(1)
  })

  it('exposes the original storage error, memory fallback and actual unsaved result', async () => {
    const { recovery, storage } = setup()
    const error = new DOMException('Quota full', 'QuotaExceededError'); storage.failure = error
    const outcome = await recovery.saveRecovery(key, record())
    expect(outcome).toMatchObject({ operation: 'save', saved: false, error, fallback: { saved: true, storage: 'memory' } })
    expect(outcome.error).toBe(error)
    expect((await recovery.readRecovery(key)).record).toEqual(record())
    expect(storage.records.size).toBe(0)
  })

  it('does not expose cached documents across logout, users, spaces or target kinds', async () => {
    const { recovery } = setup()
    await recovery.saveRecovery(key, record())
    recovery.setScope(null)
    await expect(recovery.readRecovery(key)).rejects.toMatchObject({ code: 'scope' })
    recovery.setScope({ userId: 'bob', space: 'notes' })
    await expect(recovery.readRecovery(key)).rejects.toMatchObject({ code: 'scope' })
    expect((await recovery.readRecovery({ ...key, userId: 'bob' })).record).toBeUndefined()
    recovery.setScope({ userId: 'alice', space: 'other' })
    await expect(recovery.readRecovery(key)).rejects.toMatchObject({ code: 'scope' })
    recovery.setScope({ userId: 'alice', space: 'notes' })
    expect((await recovery.readRecovery({ ...key, target: { kind: 'post', postId: draftId } })).record).toBeUndefined()
    expect((await recovery.readRecovery(key)).record).toEqual(record())
  })

  it('blocks a pending storage read when the account changes before completion', async () => {
    const { recovery, storage } = setup()
    await recovery.saveRecovery(key, record())
    const fresh = setup(storage).recovery
    let release!: () => void; storage.readGate = new Promise(resolve => { release = resolve })
    const pending = fresh.readRecovery(key)
    const rejected = expect(pending).rejects.toMatchObject({ code: 'scope' })
    fresh.setScope({ userId: 'bob', space: 'notes' }); release()
    await rejected
  })

  it('retains memory recovery when conditional removal fails', async () => {
    const { recovery, storage } = setup()
    await recovery.saveRecovery(key, record())
    const error = new DOMException('Read only', 'ReadOnlyError'); storage.failure = error
    const result = await recovery.removeRecovery(key, 7)
    expect(result).toMatchObject({ operation: 'clear', saved: false, removed: false, fallback: { saved: true, storage: 'memory' } })
    expect(result.error).toBe(error)
    expect((await recovery.readRecovery(key)).record).toEqual(record())
  })
  it('clears only the exact acknowledged local revision', async () => {
    const { recovery, storage } = setup()
    await recovery.saveRecovery(key, record(8))
    expect(await recovery.removeRecovery(key, 7)).toMatchObject({ saved: true, removed: false })
    expect((await recovery.readRecovery(key)).record?.snapshot.revision).toBe(8)
    expect(await recovery.removeRecovery(key, 8)).toMatchObject({ saved: true, removed: true })
    expect((await recovery.readRecovery(key)).record).toBeUndefined()
    expect(storage.records.size).toBe(0)
  })

  it('rekeys draft recovery atomically and routes later writes to the adopted post', async () => {
    const { recovery, storage } = setup()
    await recovery.saveRecovery(key, record(7))
    expect(await recovery.rekeyRecovery(key, postKey, { ...record(8), baseRevision: '12' })).toMatchObject({ saved: true })
    await recovery.saveRecovery(key, { ...record(9), baseRevision: '12' })
    expect((await recovery.readRecovery(postKey)).record?.snapshot.revision).toBe(9)
    expect(storage.records.size).toBe(1)
  })

  it('keeps the base of a save made after a newer draft was taken over', async () => {
    const { recovery } = setup(), base = (revision: number, baseRevision: string): RecoveryRecord => ({ ...record(revision), baseRevision })
    const flight = (requestId: string, value: RecoveryRecord): SaveFlight => ({ requestId, target: postKey.target, requested: value.snapshot, expectedRevision: value.baseRevision })
    const first = flight(draftId, base(7, '1')), second = flight(postId, base(8, '3'))
    await recovery.beginSave(postKey, first, base(7, '1'))
    await recovery.acknowledgeRecovery(postKey, first, base(7, '2'))
    expect(await recovery.beginSave(postKey, second, base(8, '3'))).toMatchObject({ saved: true })
    expect((await recovery.readRecovery(postKey)).record).toEqual({ ...base(8, '3'), pendingSave: second })
  })

  it('takes a save up again whose request could not be stored at first', async () => {
    const { recovery, storage } = setup(), later = { ...record(8), baseRevision: '1' }
    const flight: SaveFlight = { requestId: draftId, target: postKey.target, requested: later.snapshot, expectedRevision: '1' }
    await recovery.saveRecovery(postKey, { ...record(7), baseRevision: '1' })
    storage.failure = new Error('Transaction aborted')
    expect(await recovery.beginSave(postKey, flight, later)).toMatchObject({ saved: false })
    storage.failure = undefined
    expect((await recovery.readRecovery(postKey)).record).toEqual({ ...later, pendingSave: flight })
    const typed = { ...later, snapshot: { revision: 9, document: document('Typed since') } }
    expect(await recovery.saveRecovery(postKey, typed)).toMatchObject({ saved: true })
    expect([...storage.records.values()]).toEqual([{ ...typed, pendingSave: flight }])
    expect(await recovery.beginSave(postKey, flight, typed)).toMatchObject({ saved: true })
    expect([...storage.records.values()]).toEqual([{ ...typed, pendingSave: flight }])
  })

  it('retains exact bytes in memory when atomic rekey fails', async () => {
    const { recovery, storage } = setup()
    await recovery.saveRecovery(key, record())
    const error = new Error('Transaction aborted'); storage.failure = error
    expect(await recovery.rekeyRecovery(key, postKey, { ...record(8), baseRevision: '12' }))
      .toMatchObject({ operation: 'rekey', saved: false, error, fallback: { saved: true } })
    expect((await recovery.readRecovery(postKey)).record).toEqual({ ...record(8), baseRevision: '12' })
    expect(storage.records.size).toBe(1)
  })

  it('rejects malformed, oversized or nonserializable recovery without replacing valid bytes', async () => {
    const { recovery } = setup()
    await recovery.saveRecovery(key, record())
    const bad = [ { ...record(), version: 2 }, { ...record(), baseRevision: 'not a revision' },
      { ...record(), snapshot: { revision: -1, document: document() } },
      { ...record(), snapshot: { revision: 8, document: document('a'.repeat(4 * 1024 * 1024 + 1)) } },
      { ...record(), snapshot: { revision: 8, document: { ...document(), frontmatter: { raw: '\u0000'.repeat(2 * 1024 * 1024), bodySeparator: '' } } } },
      { ...record(), extra: () => true } ]
    for (const value of bad) await expect(recovery.saveRecovery(key, value as RecoveryRecord)).rejects.toMatchObject({ code: expect.stringMatching(/invalid_record|limit/) })
    expect((await recovery.readRecovery(key)).record).toEqual(record())
  })

  it('never overwrites an unsupported stored version while reading it', async () => {
    const { recovery, storage } = setup()
    await recovery.saveRecovery(key, record())
    for (const stored of storage.records.keys()) storage.records.set(stored, { ...record(), version: 99 })
    const fresh = setup(storage).recovery
    await expect(fresh.readRecovery(key)).rejects.toMatchObject({ code: 'invalid_record' })
    expect([...storage.records.values()]).toEqual([{ ...record(), version: 99 }])
  })

  it('retries a failed rekey without deleting the adopted post or losing newer bytes', async () => {
    const { recovery, storage } = setup()
    await recovery.saveRecovery(key, record(7))
    storage.failure = new Error('First rekey failed')
    await recovery.rekeyRecovery(key, postKey, { ...record(8), baseRevision: '12' })
    await recovery.saveRecovery(key, { ...record(9), baseRevision: '12' })
    storage.failure = undefined
    await recovery.rekeyRecovery(key, postKey, { ...record(8), baseRevision: '12' })
    const fresh = setup(storage).recovery
    expect((await fresh.readRecovery(postKey)).record?.snapshot.revision).toBe(9)
    expect((await fresh.readRecovery(key)).record).toBeUndefined()
    expect(storage.records.size).toBe(1)
  })


  it('reports the real native-storage unavailability and keeps the exact memory record', async () => {
    vi.stubGlobal('indexedDB', undefined)
    try {
      const recovery = createRecoveryStore(); recovery.setScope({ userId: 'alice', space: 'notes' })
      const result = await recovery.saveRecovery(key, record())
      expect(result).toMatchObject({ operation: 'save', saved: false, fallback: { saved: true, storage: 'memory' } })
      expect(result.error).toBeInstanceOf(Error)
      expect((await recovery.readRecovery(key)).record).toEqual(record())
    } finally { vi.unstubAllGlobals() }
  })


  it('preserves an unresolved flight through later writes and rejects replacement or target relabelling', async () => {
    const { recovery, storage } = setup()
    const flight: SaveFlight = { requestId: postId, target: key.target, requested: record(7).snapshot, expectedRevision: null }
    await recovery.beginSave(key, flight, record(7))
    await recovery.saveRecovery(key, record(8))
    expect((await recovery.readRecovery(key)).record?.pendingSave).toEqual(flight)
    const changed = { ...flight, requested: { ...flight.requested, document: document('tampered request') } }
    await expect(recovery.saveRecovery(key, { ...record(9), pendingSave: changed })).rejects.toMatchObject({ code: 'invalid_record' })
    expect((await recovery.readRecovery(key)).record?.pendingSave).toEqual(flight)
    const reopened = setup(storage).recovery
    expect((await reopened.readRecovery(key)).record?.pendingSave).toEqual(flight)
    await expect(reopened.beginSave(postKey, flight, record(9))).rejects.toMatchObject({ code: 'invalid_record' })
    reopened.setScope({ userId: 'bob', space: 'notes' })
    await expect(reopened.readRecovery(key)).rejects.toMatchObject({ code: 'scope' })
  })

  it('does not clear an unresolved request merely because its source revision matches', async () => {
    const { recovery } = setup()
    const flight: SaveFlight = { requestId: postId, target: key.target, requested: record(7).snapshot, expectedRevision: null }
    await recovery.beginSave(key, flight, record(7))
    expect(await recovery.removeRecovery(key, 7)).toMatchObject({ saved: true, removed: false })
    expect((await recovery.readRecovery(key)).record?.pendingSave).toEqual(flight)
    await expect(recovery.acknowledgeRecovery(key, { ...flight, requestId: draftId }, { ...record(8), baseRevision: '12' }, postKey))
      .rejects.toMatchObject({ code: 'invalid_record' })
    expect((await recovery.readRecovery(key)).record?.pendingSave).toEqual(flight)
    expect(await recovery.acknowledgeRecovery(key, flight, { ...record(8), baseRevision: '12' }, postKey)).toMatchObject({ saved: true })
    const after = (await recovery.readRecovery(postKey)).record!
    expect(after.pendingSave).toBeUndefined()
    expect(after.snapshot.revision).toBe(8)
  })

  it('bounds both snapshots and validates the entire immutable pending payload', async () => {
    const { recovery } = setup()
    const flight: SaveFlight = { requestId: postId, target: key.target, requested: record(7).snapshot, expectedRevision: null }
    for (const invalid of [ { ...flight, requestId: 'invalid' }, { ...flight, target: { kind: 'post', postId: 'invalid' } },
      { ...flight, requested: { ...flight.requested, document: document('😀'.repeat(1024 * 1024 + 1)) } } ]) {
      await expect(recovery.beginSave(key, invalid as SaveFlight, record(7))).rejects.toMatchObject({ code: expect.stringMatching(/invalid_record|limit/) })
    }
    expect((await recovery.readRecovery(key)).record).toBeUndefined()
  })


  it('admits two individually bounded source snapshots without accepting an unbounded retry payload', async () => {
    const { recovery } = setup()
    const full = record(7); full.snapshot.document = document('a'.repeat(4 * 1024 * 1024))
    const flight: SaveFlight = { requestId: postId, target: key.target, requested: full.snapshot, expectedRevision: null }
    expect(await recovery.beginSave(key, flight, full)).toMatchObject({ saved: true })
    const stored = (await recovery.readRecovery(key)).record!
    expect(stored.snapshot.document.body.length).toBe(4 * 1024 * 1024)
    expect(stored.pendingSave?.requested.document.body.length).toBe(4 * 1024 * 1024)
  })

})
