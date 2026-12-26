import { describe, expect, it, vi } from 'vitest'
import { openGate } from './session-gate'
import { useVisualPostDocument } from '../useVisualPostDocument'
import { createRecoveryStore } from '../../editor/visual/recovery'
import { documentFixture, postFixture, memoryStorage, deferred, ids } from './test-fixtures'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import { HttpError } from '../../api/http-error'
import { RECOVERY_PURGE_CHANNEL } from '../../editor/visual/recovery-purge'

it('opens a local new article and recovers exact source without server creation', async () => {
  const storage = memoryStorage(), transport = vi.fn()
  let owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport })
  owner.editMetadata({ title: 'Recovered title' })
  await owner.flushRecovery(); await owner.dispose()
  owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport })
  expect(owner.snapshot.value.document.metadata.title).toBe('Recovered title')
  expect(owner.recovered.value).toBe(true)
  expect(transport).not.toHaveBeenCalled()
  await owner.dispose()
})
it('acknowledges A, preserves later typing B and rekeys recovery to the created post', async () => {
  const response = deferred<PostDocumentState>(), sent = deferred<SaveFlight>(), storage = memoryStorage()
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage),
    transport: flight => { sent.resolve(flight); return response.promise } })
  const saving = owner.save({ category: 'journal', slug: 'a-story' })
  const flight = await sent.promise
  owner.editMetadata({ title: 'B stays private' })
  response.resolve(postFixture(flight.requested.document))
  const result = await saving
  expect(result?.kind).toBe('saved')
  expect(owner.snapshot.value.document.metadata.title).toBe('B stays private')
  expect(owner.saved.value?.document.metadata.title).toBe('Title')
  expect(owner.dirty.value).toBe(true)
  expect(owner.target.value).toEqual({ kind: 'post', postId: ids.post })
  await owner.flushRecovery(); await owner.dispose()
  const reopened = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport: vi.fn() })
  expect(reopened.snapshot.value.document.metadata.title).toBe('B stays private')
  await reopened.dispose()
})
it('resumes a lost create response with its original request and location after reopen', async () => {
  const storage = memoryStorage(), attempts: SaveFlight[] = []
  let owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport: async flight => { attempts.push(flight); throw new TypeError('Connection lost') } })
  await owner.save({ category: 'journal', slug: 'a-story' })
  owner.editMetadata({ title: 'Later' }); await owner.flushRecovery(); await owner.dispose()
  owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport: async flight => { attempts.push(flight); return postFixture(flight.requested.document) } })
  await owner.retry()
  expect(attempts).toHaveLength(2); expect(attempts[1]).toEqual(attempts[0])
  expect(owner.snapshot.value.document.metadata.title).toBe('Later')
  await owner.dispose()
})
it('retry resends the kind of the failed save', async () => {
  const attempts: SaveFlight[] = []
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(memoryStorage()),
    transport: async flight => { attempts.push(flight); if (attempts.length === 1) throw new TypeError('Connection lost'); return postFixture(flight.requested.document) } })
  await owner.save({ category: 'journal', slug: 'a-story' }, 'automatic')
  await owner.retry()
  expect(attempts).toHaveLength(2)
  expect(attempts[0]!.mode).toEqual({ kind: 'automatic', editSession: 'test-session' })
  expect(attempts[1]!.mode).toEqual({ kind: 'automatic', editSession: 'test-session' })
  await owner.dispose()
})
describe('the schedule a save knows', () => {
  const schedule = (version: string, savedRevision: string, state: 'waiting' | 'cancelled' = 'waiting') => ({ version, savedRevision, state, dueAt: '2030-01-01T00:00:00Z', operationId: null })
  const open = (initial: PostDocumentState | undefined, transport: (flight: SaveFlight) => Promise<PostDocumentState>, storage = memoryStorage()) => useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog',
    target: initial ? { kind: 'post', postId: ids.post } : { kind: 'draft', draftSessionId: ids.draft }, ...(initial ? { initial } : { document: documentFixture() }), recovery: createRecoveryStore(storage), transport })
  it('names the schedule it opened with or said it missed, and none for a new post', async () => {
    const attempts: SaveFlight[] = []
    const answers = [null, schedule('2', '1'), schedule('2', '3')]
    const owner = await open(undefined, async flight => { attempts.push(flight); return { ...postFixture(flight.requested.document, String(attempts.length)), schedule: answers[attempts.length - 1]! } })
    for (const summary of ['One', 'Two', 'Three']) { owner.editMetadata({ summary }); await owner.save({ category: 'journal', slug: 'a-story' }) }
    expect(attempts.map(flight => flight.mode)).toEqual([{ kind: 'explicit', editSession: 'test-session' }, { kind: 'explicit', editSession: 'test-session' },
      { kind: 'explicit', editSession: 'test-session', expectedScheduleVersion: '2' }])
    await owner.dispose()
    const loaded = await open({ ...postFixture(), schedule: schedule('7', '1') }, async flight => { attempts.push(flight); return { ...postFixture(flight.requested.document, '2'), schedule: schedule('7', '2') } })
    loaded.editMetadata({ summary: 'Four' }); await loaded.save({ category: 'journal', slug: 'a-story' })
    expect(attempts[3]!.mode?.expectedScheduleVersion).toBe('7')
    await loaded.dispose()
  })
  it('says that a save sent again did not reach the schedule the page opened with', async () => {
    const attempts: SaveFlight[] = [], storage = memoryStorage()
    const first = await open({ ...postFixture(), schedule: schedule('1', '1') }, async flight => { attempts.push(flight); throw new TypeError('Connection lost') }, storage)
    first.editMetadata({ summary: 'Mine' }); await first.save({ category: 'journal', slug: 'a-story' })
    first.updateStatus({ ...postFixture(), schedule: schedule('2', '1') })
    await first.retry(); await first.dispose()
    const again = await open({ ...postFixture(), schedule: schedule('2', '1') }, async flight => { attempts.push(flight); return { ...postFixture(flight.requested.document, '2'), schedule: schedule('2', '1') } }, storage)
    await again.retry()
    expect(attempts).toHaveLength(3)
    expect(attempts[0]!.mode).toEqual({ kind: 'explicit', editSession: 'test-session', expectedScheduleVersion: '1' })
    expect(attempts[1]).toEqual(attempts[0]); expect(attempts[2]).toEqual(attempts[0])
    expect(again.scheduleOutdated.value).toBe(true)
    await again.dispose()
  })
  it.each([
    ['an explicit save the schedule did not take', 'explicit', schedule('2', '1'), true],
    ['an explicit save the schedule took', 'explicit', schedule('2', '2'), false],
    ['an explicit save beside a cancelled schedule', 'explicit', schedule('2', '1', 'cancelled'), false],
    ['an explicit save of a post with no schedule', 'explicit', null, false],
    ['an automatic save', 'automatic', schedule('2', '1'), true],
  ] as const)('says whether the waiting schedule lacks the text after %s', async (_, kind, answered, missed) => {
    const owner = await open(postFixture(), async flight => ({ ...postFixture(flight.requested.document, '2'), schedule: answered }))
    owner.editMetadata({ summary: 'Mine' })
    await owner.save({ category: 'journal', slug: 'a-story' }, kind)
    expect(owner.scheduleOutdated.value).toBe(missed)
    await owner.dispose()
  })
  it.each([
    ['has the text of a save whose answer is not here yet', '2', false], ['lacks it', '1', true],
  ] as const)('a read of the status says whether the schedule %s', async (_, savedRevision, missed) => {
    const owner = await open({ ...postFixture(), schedule: schedule('1', '1') }, vi.fn())
    owner.updateStatus({ ...postFixture(documentFixture('Mine'), '2'), schedule: schedule('2', savedRevision) })
    expect(owner.saved.value!.draftRevision).toBe('1')
    expect(owner.scheduleOutdated.value).toBe(missed)
    await owner.dispose()
  })
  it('reads the status only once when the article closes during the read', async () => {
    const owner = await open(postFixture(), async flight => postFixture(flight.requested.document, '2')), first = deferred<PostDocumentState>()
    const read = vi.fn(() => first.promise)
    const done = owner.readStatus(read)
    owner.editMetadata({ summary: 'Mine' }); await owner.save({ category: 'journal', slug: 'a-story' })
    await owner.dispose()
    first.resolve(postFixture()); await done
    expect(read).toHaveBeenCalledOnce()
  })
})
it('blocks saving a recovered conflicting base until explicit resolution', async () => {
  const storage = memoryStorage(), transport = vi.fn()
  let owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport })
  owner.editMetadata({ summary: 'My work' }); await owner.flushRecovery(); await owner.dispose()
  owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(documentFixture('Remote'), '2'), recovery: createRecoveryStore(storage), transport })
  expect(owner.conflict.value).toBe(true)
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(transport).not.toHaveBeenCalled()
  expect(owner.snapshot.value.document.metadata.summary).toBe('My work')
  await owner.dispose()
})
it('keeps title and summary in the same history as source edits', async () => {
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  owner.editMetadata({ title: 'Changed' }); owner.session.closeHistoryGroup(); owner.editMetadata({ summary: 'Summary' })
  owner.session.undo(); expect(owner.snapshot.value.document.metadata.summary).toBe('')
  owner.session.undo(); expect(owner.snapshot.value.document.metadata.title).toBe('Title')
  expect(owner.snapshot.value.document.frontmatter.raw).toContain('custom = "untouched"')
  await owner.dispose()
})
it('does not call a previous durable revision current while newer edits wait for storage', async () => {
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  owner.editMetadata({ title: 'First' }); await owner.flushRecovery()
  expect(owner.recoveryCurrent.value).toBe(true)
  owner.editMetadata({ title: 'Later' })
  expect(owner.recoveryCurrent.value).toBe(false)
  expect(owner.storageState.value).toBeNull()
  await owner.flushRecovery(); expect(owner.recoveryCurrent.value).toBe(true)
  expect(owner.storageState.value).toBe('saved_here')
  await owner.dispose()
})
it('an explicit restore discard is not recreated during unmount', async () => {
  const storage = memoryStorage()
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport: vi.fn() })
  owner.editMetadata({ title: 'Old recovery' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(owner.snapshot.value.revision)).toBe(true); await owner.dispose()
  const reopened = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(documentFixture('Restored'), '2'), recovery: createRecoveryStore(storage), transport: vi.fn() })
  expect(reopened.recovered.value).toBe(false); expect(reopened.snapshot.value.document.body).toBe('Restored')
  await reopened.dispose()
})
it('refuses to discard a different local revision than the one approved for restore', async () => {
  const storage = memoryStorage(), remove = vi.spyOn(storage, 'removeIfRevision')
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Approved revision' }); await owner.flushRecovery()
  const captured = owner.snapshot.value.revision
  owner.editMetadata({ title: 'Later typing' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(captured)).toBe(false)
  expect(remove).not.toHaveBeenCalled()
  await owner.dispose()
  const reopened = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  expect(reopened.snapshot.value.document.metadata.title).toBe('Later typing')
  await reopened.dispose()
})
it('retains edits typed while a restore recovery deletion waits for storage', async () => {
  const storage = memoryStorage(), entered = deferred<void>(), release = deferred<void>()
  const remove = storage.removeIfRevision.bind(storage)
  storage.removeIfRevision = async (key, revision) => { entered.resolve(); await release.promise; return remove(key, revision) }
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Approved revision' }); await owner.flushRecovery()
  const discarding = owner.discardRecovery(owner.snapshot.value.revision)
  await entered.promise; owner.editMetadata({ title: 'Typed during deletion' }); release.resolve()
  expect(await discarding).toBe(false)
  await owner.dispose()
  const reopened = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  expect(reopened.snapshot.value.document.metadata.title).toBe('Typed during deletion')
  await reopened.dispose()
})
it('keeps recovery active when conditional deletion did not remove its captured record', async () => {
  const storage = memoryStorage()
  storage.removeIfRevision = async () => false
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Local work' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(owner.snapshot.value.revision)).toBe(false)
  owner.editMetadata({ title: 'Later work' }); await owner.dispose()
  const reopened = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  expect(reopened.snapshot.value.document.metadata.title).toBe('Later work')
  await reopened.dispose()
})

it('resumes recovery if typing arrives after deletion but before the restored view replaces it', async () => {
  const storage = memoryStorage()
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Approved revision' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(owner.snapshot.value.revision)).toBe(true)
  owner.editMetadata({ title: 'Last moment typing' }); await owner.dispose()
  const reopened = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  expect(reopened.snapshot.value.document.metadata.title).toBe('Last moment typing')
  await reopened.dispose()
})
it('a used address on first save does not block a later save with another slug', async () => {
  const calls: SaveFlight[] = []
  const transport = async (flight: SaveFlight) => {
    calls.push(flight)
    if (calls.length === 1) throw new HttpError('This address is already in use. Change the slug in Settings.', 409, 'address_in_use')
    return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'free' } }
  }
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
  expect(await owner.save({ category: 'journal', slug: 'taken' })).toMatchObject({ kind: 'failed', saved: false })
  expect(owner.conflict.value).toBe(false)
  expect(owner.pendingSave.value).toBeUndefined()
  expect(owner.failure.value).toEqual({ code: 'address_in_use' })
  expect(await owner.save({ category: 'journal', slug: 'free' })).toMatchObject({ kind: 'saved' })
  expect(calls.map(flight => flight.creation)).toEqual([{ category: 'journal', slug: 'taken' }, { category: 'journal', slug: 'free' }])
  expect(owner.saved.value?.location.slug).toBe('free')
  expect(owner.failure.value).toBeNull()
  await owner.dispose()
})
it('a revision conflict still blocks saving until it is resolved', async () => {
  const transport = vi.fn(async () => { throw new HttpError('Document changed. Reload before saving.', 409, 'conflict') })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
  owner.editMetadata({ summary: 'Mine' })
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(owner.conflict.value).toBe(true)
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(transport).toHaveBeenCalledTimes(1)
  await owner.dispose()
})
it.each(['foundNewer', 'updateStatus'] as const)('an answer older than the draft that %s has read since does not settle the conflict', async read => {
  let answered = false
  const transport = async (flight: SaveFlight) => { if (!answered) { answered = true; throw new TypeError('Connection lost') } return postFixture(flight.requested.document, '2') }
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
  owner.editMetadata({ summary: 'Mine' })
  await owner.save({ category: 'journal', slug: 'a-story' })
  owner[read](postFixture(documentFixture('Theirs'), '3'))
  expect(await owner.retry()).toMatchObject({ kind: 'saved' })
  expect(owner.pendingSave.value).toBeUndefined()
  expect(owner.conflict.value).toBe(true)
  expect(owner.failure.value).toEqual({ code: 'conflict' })
  expect(owner.dirty.value).toBe(true)
  await owner.dispose()
})
it('reports a 401 save as the signed_out code', async () => {
  const transport = vi.fn(async () => { throw Object.assign(new Error('Your session has ended. Sign in again.'), { status: 401 }) })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
  owner.editMetadata({ summary: 'Kept' })
  expect(await owner.save({ category: 'journal', slug: 'a-story' })).toMatchObject({ kind: 'failed', saved: false })
  expect(owner.failure.value).toEqual({ code: 'signed_out' })
  expect(owner.pendingSave.value).toBeUndefined()
  expect(owner.conflict.value).toBe(false)
  expect(owner.snapshot.value.document.metadata.summary).toBe('Kept')
  await owner.dispose()
})

it('reports a revision conflict and a server message as codes', async () => {
  const failures: unknown[] = []
  const attempt = async (transport: (flight: SaveFlight) => Promise<PostDocumentState>) => {
    const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
    owner.editMetadata({ summary: 'Mine' })
    await owner.save({ category: 'journal', slug: 'a-story' })
    failures.push(owner.failure.value); await owner.dispose()
  }
  await attempt(async () => { throw new HttpError('Document changed. Reload before saving.', 409, 'conflict') })
  await attempt(async () => { throw new HttpError('The title is too long.', 422, 'invalid') })
  expect(failures).toEqual([{ code: 'conflict' }, { code: 'server', detail: 'The title is too long.' }])
})
it('reports a save whose outcome is unknown as the unconfirmed code', async () => {
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: async () => { throw new TypeError('Connection lost') } })
  owner.editMetadata({ summary: 'Mine' })
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(owner.failure.value).toEqual({ code: 'unconfirmed' })
  await owner.dispose()
})
it('reports a refused metadata edit as the field code', async () => {
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  owner.editMetadata({ title: 'Changed' }, { anchor: 99, head: 99, affinity: 'after' })
  expect(owner.failure.value).toEqual({ code: 'field' })
  await owner.dispose()
})

const postKey = JSON.stringify(['7', 'blog', 'post', ids.post])
const openPost = (storage: ReturnType<typeof memoryStorage>, initial = postFixture()) =>
  useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial, recovery: createRecoveryStore(storage), transport: vi.fn() })
/** A browser copy left by an earlier visit: the post at revision `1` with `document`. */
async function storeCopy(storage: ReturnType<typeof memoryStorage>, document = postFixture().document) {
  await storage.write(postKey, { version: 1, baseRevision: '1', snapshot: { revision: 3, document } })
}
it('leaves no browser copy after opening and closing a post without edits', async () => {
  const storage = memoryStorage(), write = vi.spyOn(storage, 'write')
  const owner = await openPost(storage)
  await owner.dispose()
  expect(write).not.toHaveBeenCalled()
  expect(await storage.read(postKey)).toBeUndefined()
})
it('writes nothing after stopRecovery, including on dispose', async () => {
  vi.useFakeTimers()
  try {
    const storage = memoryStorage(), write = vi.spyOn(storage, 'write')
    const owner = await openPost(storage)
    owner.editMetadata({ summary: 'Typed before signing out' })
    owner.stopRecovery()
    await vi.advanceTimersByTimeAsync(1_000)
    owner.editMetadata({ summary: 'Typed after signing out' })
    await vi.advanceTimersByTimeAsync(1_000)
    await owner.flushRecovery()
    await owner.dispose()
    expect(write).not.toHaveBeenCalled()
    expect(await storage.read(postKey)).toBeUndefined()
  } finally { vi.useRealTimers() }
})
it('removes a browser copy equal to the server draft and does not report it', async () => {
  const storage = memoryStorage()
  await storeCopy(storage)
  const owner = await openPost(storage)
  expect(owner.recovered.value).toBe(false)
  expect(owner.recoveredUntouched.value).toBe(false)
  expect(await storage.read(postKey)).toBeUndefined()
  await owner.dispose()
  expect(await storage.read(postKey)).toBeUndefined()
})
it('restores a differing browser copy and reports it', async () => {
  const storage = memoryStorage()
  await storeCopy(storage, documentFixture('Unsent'))
  const owner = await openPost(storage)
  expect(owner.recovered.value).toBe(true)
  expect(owner.recoveredUntouched.value).toBe(true)
  expect(owner.snapshot.value.document.body).toBe('Unsent')
  owner.editMetadata({ summary: 'Touched' })
  expect(owner.recoveredUntouched.value).toBe(false)
  expect(owner.recovered.value).toBe(true)
  await owner.dispose()
  expect((await storage.read(postKey) as { snapshot: { document: { metadata: { summary: string } } } }).snapshot.document.metadata.summary).toBe('Touched')
})
it('removes the browser copy when an edit is undone back to the saved text', async () => {
  const storage = memoryStorage()
  const owner = await openPost(storage)
  owner.editMetadata({ summary: 'Typed' }); await owner.flushRecovery()
  expect(await storage.read(postKey)).toBeDefined()
  owner.session.undo()
  expect(owner.dirty.value).toBe(false)
  await owner.flushRecovery()
  expect(await storage.read(postKey)).toBeUndefined()
  await owner.dispose()
  expect(await storage.read(postKey)).toBeUndefined()
})
it('discarding restored changes removes the browser copy', async () => {
  const storage = memoryStorage()
  await storeCopy(storage, documentFixture('Unsent'))
  const owner = await openPost(storage)
  expect(await owner.discardRecovery(owner.snapshot.value.revision)).toBe(true)
  await owner.dispose()
  expect(await storage.read(postKey)).toBeUndefined()
  const reopened = await openPost(storage)
  expect(reopened.recovered.value).toBe(false)
  expect(reopened.snapshot.value.document.body).toBe('Hello')
  await reopened.dispose()
})

const rebased = (document: PostDocumentState['document']) => ({ ...document, frontmatter: { ...document.frontmatter, raw: document.frontmatter.raw.replace('---\n[post]', '---\n[post]\nupdated = "2"') } })
it.each([['the server keeps the frontmatter', false], ['the server rewrites the frontmatter', true]])('removes the browser copy once a save reaches the server: %s', async (_, rewrite) => {
  const storage = memoryStorage()
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage),
    transport: async flight => postFixture(rewrite ? rebased(flight.requested.document) : flight.requested.document, '2') })
  owner.editMetadata({ summary: 'Sent' }); await owner.flushRecovery()
  expect(await owner.save({ category: 'journal', slug: 'a-story' })).toMatchObject({ kind: 'saved' })
  expect(owner.dirty.value).toBe(false)
  expect(await storage.read(postKey)).toBeUndefined()
  await owner.dispose()
})
it('removes the browser copy once a save reaches the server after an edit made and undone during the save', async () => {
  const storage = memoryStorage(), sent = deferred<SaveFlight>(), response = deferred<PostDocumentState>()
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage),
    transport: flight => { sent.resolve(flight); return response.promise } })
  owner.editMetadata({ summary: 'Sent' }); await owner.flushRecovery()
  const saving = owner.save({ category: 'journal', slug: 'a-story' })
  const flight = await sent.promise
  owner.editMetadata({ summary: 'Sent and more' }); owner.session.undo()
  response.resolve(postFixture(flight.requested.document, '2'))
  expect(await saving).toMatchObject({ kind: 'saved' })
  expect(owner.dirty.value).toBe(false)
  expect(await storage.read(postKey)).toBeUndefined()
  await owner.dispose()
})
it('a copy dropped as equal on open does not set the revision the next save expects', async () => {
  const storage = memoryStorage(), flights: SaveFlight[] = []
  await storeCopy(storage)
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(documentFixture(), '2'), recovery: createRecoveryStore(storage),
    transport: async flight => { flights.push(flight); return postFixture(flight.requested.document, '3') } })
  expect(owner.conflict.value).toBe(false)
  owner.editMetadata({ summary: 'Mine' })
  expect(await owner.save({ category: 'journal', slug: 'a-story' })).toMatchObject({ kind: 'saved' })
  expect(flights[0]!.expectedRevision).toBe('2')
  await owner.dispose()
})
describe('a post opened from a file and never saved as a record', () => {
  const fileKey = JSON.stringify(['7', 'blog', 'draft', ids.draft])
  const openFile = (storage: ReturnType<typeof memoryStorage>) =>
    useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture('From the file'), recovery: createRecoveryStore(storage), transport: vi.fn() })
  it('does not report a copy equal to the file', async () => {
    const storage = memoryStorage()
    await storage.write(fileKey, { version: 1, baseRevision: null, snapshot: { revision: 2, document: documentFixture('From the file') } })
    const owner = await openFile(storage)
    expect(owner.recovered.value).toBe(false)
    expect(owner.dirty.value).toBe(false)
    expect(await storage.read(fileKey)).toBeUndefined()
    await owner.dispose()
  })
  it('removes the copy when an edit is undone back to the file', async () => {
    const storage = memoryStorage()
    const owner = await openFile(storage)
    owner.editMetadata({ summary: 'Typed' }); await owner.flushRecovery()
    expect(await storage.read(fileKey)).toBeDefined()
    owner.session.undo(); await owner.flushRecovery()
    expect(owner.dirty.value).toBe(false)
    expect(await storage.read(fileKey)).toBeUndefined()
    await owner.dispose()
  })
})
it('removes an older browser copy when the text returns to the saved draft after a failed write', async () => {
  const storage = memoryStorage(), write = storage.write.bind(storage)
  let failing = false
  storage.write = async (key, value, update) => { if (failing) throw new Error('Quota exceeded'); return write(key, value, update) }
  const owner = await openPost(storage)
  owner.editMetadata({ summary: 'One' }); await owner.flushRecovery()
  expect(await storage.read(postKey)).toBeDefined()
  failing = true
  owner.editMetadata({ summary: 'Two' }); await owner.flushRecovery()
  failing = false
  owner.editMetadata({ summary: '' })
  expect(owner.dirty.value).toBe(false)
  await owner.flushRecovery()
  expect(await storage.read(postKey)).toBeUndefined()
  await owner.dispose()
  const reopened = await openPost(storage)
  expect(reopened.recovered.value).toBe(false)
  await reopened.dispose()
})

/** Memory storage whose writes can be made to fail, with hooks that run once inside the next read or write. */
function failingStorage() {
  const storage = memoryStorage(), read = storage.read.bind(storage), write = storage.write.bind(storage)
  const control = { failing: false, onRead: undefined as undefined | (() => void), onWrite: undefined as undefined | (() => void) }
  storage.read = async key => { const hook = control.onRead; control.onRead = undefined; hook?.(); return read(key) }
  storage.write = async (key, value, update) => {
    if (control.failing) throw new Error('Quota exceeded')
    const hook = control.onWrite; control.onWrite = undefined; hook?.()
    return write(key, value, update)
  }
  return { storage, control, write }
}
const summaryIn = async (storage: ReturnType<typeof memoryStorage>) => ((await storage.read(postKey)) as { snapshot: { document: { metadata: { summary: string } } } } | undefined)?.snapshot.document.metadata.summary ?? null
it('an edit made while a clean flush reads storage after a failed write keeps its browser copy', async () => {
  const { storage, control } = failingStorage()
  const owner = await openPost(storage)
  owner.editMetadata({ summary: 'One' }); await owner.flushRecovery()
  control.failing = true
  owner.editMetadata({ summary: 'Two' }); await owner.flushRecovery()
  control.failing = false
  owner.editMetadata({ summary: '' })
  let timerFlush: Promise<unknown> | undefined
  control.onRead = () => { owner.editMetadata({ summary: 'Three' }) }
  // The edit's own flush, which the 200 ms timer would start, lands at the first write after the edit.
  control.onWrite = () => { timerFlush = owner.flushRecovery() }
  await owner.flushRecovery()
  await (timerFlush ?? owner.flushRecovery())
  await timerFlush
  expect(owner.dirty.value).toBe(true)
  expect(owner.storageState.value).toBe('saved_here')
  expect(await summaryIn(storage)).toBe('Three')
  await owner.dispose()
})
it('with every later write failing, an edit back to the saved text still removes the older copy', async () => {
  const { storage, control } = failingStorage()
  const owner = await openPost(storage)
  owner.editMetadata({ summary: 'One' }); await owner.flushRecovery()
  control.failing = true
  owner.editMetadata({ summary: 'Two' }); await owner.flushRecovery()
  owner.editMetadata({ summary: '' }); await owner.flushRecovery()
  expect(await storage.read(postKey)).toBeUndefined()
  await owner.dispose()
  const reopened = await openPost(storage)
  expect(reopened.recovered.value).toBe(false)
  await reopened.dispose()
})
it('after a failed write, a copy another tab stored at another revision is neither overwritten nor removed', async () => {
  const { storage, control, write } = failingStorage()
  const owner = await openPost(storage)
  owner.editMetadata({ summary: 'One' }); await owner.flushRecovery()
  control.failing = true
  owner.editMetadata({ summary: 'Two' }); await owner.flushRecovery()
  control.failing = false
  const other = { version: 1 as const, baseRevision: '1', snapshot: { revision: 2, document: { ...postFixture().document, metadata: { ...postFixture().document.metadata, summary: 'Other tab' } } } }
  await storage.removeIfRevision(postKey, (await storage.read(postKey) as { snapshot: { revision: number } }).snapshot.revision)
  await write(postKey, other)
  owner.editMetadata({ summary: '' }); await owner.flushRecovery()
  expect(await storage.read(postKey)).toEqual(other)
  await owner.dispose()
})

describe('the browser copy after a sign-out in another tab', () => {
  const open = (storage: ReturnType<typeof memoryStorage>) => useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog',
    target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport: vi.fn() })
  function announcePurge() { const channel = new BroadcastChannel(RECOVERY_PURGE_CHANNEL); channel.postMessage('purged'); channel.close() }
  const titles = (storage: ReturnType<typeof memoryStorage>) => storage.records().map(record => record.snapshot.document.metadata.title)

  it('writes the copy of unsaved text again at once and records when', async () => {
    const storage = memoryStorage(), owner = await open(storage)
    expect(owner.copiedAt.value).toBeNull()
    owner.editMetadata({ title: 'Unsaved' }); await owner.flushRecovery()
    const first = owner.copiedAt.value
    expect(first).toEqual(expect.any(Number))
    storage.clear()
    announcePurge()
    await vi.waitFor(() => expect(titles(storage)).toEqual(['Unsaved']))
    expect(owner.copiedAt.value).toBeGreaterThanOrEqual(first!)
    await owner.dispose()
  })

  it('writes the copy again with the request of a save that got no answer', async () => {
    const storage = memoryStorage(), sent = vi.fn(async (): Promise<never> => { throw new TypeError('Connection lost') })
    const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog',
      target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport: sent })
    owner.editMetadata({ title: 'Unsaved' }); await owner.save({ category: 'journal' })
    const pendingSave = owner.pendingSave.value
    expect(storage.records()).toMatchObject([{ pendingSave }])
    storage.clear()
    announcePurge()
    await vi.waitFor(() => expect(storage.records()).toMatchObject([{ baseRevision: '1', pendingSave }]))
    owner.editMetadata({ title: 'Typed since' }); await owner.flushRecovery()
    expect(titles(storage)).toEqual(['Typed since'])
    expect(owner.recoveryOutcome.value).toMatchObject({ saved: true })
    await owner.dispose()
  })

  it('writes nothing for a post with nothing unsaved, or after its copies were stopped for sign-out', async () => {
    const clean = memoryStorage(), unchanged = await open(clean)
    const stopping = memoryStorage(), stopped = await open(stopping)
    stopped.editMetadata({ title: 'Signing out' }); await stopped.flushRecovery()
    stopped.stopRecovery(); stopping.clear()
    announcePurge()
    await new Promise(resolve => setTimeout(resolve, 50))
    expect([clean.records(), stopping.records()]).toEqual([[], []])
    expect(unchanged.copiedAt.value).toBeNull()
    await unchanged.dispose(); await stopped.dispose()
  })

  it('forgets the write time once the copy is removed after a save', async () => {
    const storage = memoryStorage(), sent = vi.fn(async (flight: SaveFlight) => postFixture(flight.requested.document, '2'))
    const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog',
      target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport: sent })
    owner.editMetadata({ title: 'Saved soon' }); await owner.flushRecovery()
    expect(owner.copiedAt.value).toEqual(expect.any(Number))
    expect((await owner.save({ category: 'journal' }))?.kind).toBe('saved')
    expect([storage.records(), owner.copiedAt.value]).toEqual([[], null])
    await owner.dispose()
  })
})
