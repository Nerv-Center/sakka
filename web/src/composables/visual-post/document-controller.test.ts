import { expect, it, vi } from 'vitest'
import { useVisualPostDocument } from '../useVisualPostDocument'
import { createRecoveryStore } from '../../editor/visual/recovery'
import { documentFixture, postFixture, memoryStorage, deferred, ids } from './test-fixtures'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import { HttpError } from '../../api/http-error'

it('opens a local new article and recovers exact source without server creation', async () => {
  const storage = memoryStorage(), transport = vi.fn()
  let owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport })
  owner.editMetadata({ title: 'Recovered title' })
  await owner.flushRecovery(); await owner.dispose()
  owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport })
  expect(owner.snapshot.value.document.metadata.title).toBe('Recovered title')
  expect(owner.recovered.value).toBe(true)
  expect(transport).not.toHaveBeenCalled()
  await owner.dispose()
})
it('acknowledges A, preserves later typing B and rekeys recovery to the created post', async () => {
  const response = deferred<PostDocumentState>(), sent = deferred<SaveFlight>(), storage = memoryStorage()
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage),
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
  const reopened = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport: vi.fn() })
  expect(reopened.snapshot.value.document.metadata.title).toBe('B stays private')
  await reopened.dispose()
})
it('resumes a lost create response with its original request and location after reopen', async () => {
  const storage = memoryStorage(), attempts: SaveFlight[] = []
  let owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport: async flight => { attempts.push(flight); throw new TypeError('Connection lost') } })
  await owner.save({ category: 'journal', slug: 'a-story' })
  owner.editMetadata({ title: 'Later' }); await owner.flushRecovery(); await owner.dispose()
  owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(storage), transport: async flight => { attempts.push(flight); return postFixture(flight.requested.document) } })
  await owner.retry()
  expect(attempts).toHaveLength(2); expect(attempts[1]).toEqual(attempts[0])
  expect(owner.snapshot.value.document.metadata.title).toBe('Later')
  await owner.dispose()
})
it('retry resends the kind of the failed save', async () => {
  const attempts: SaveFlight[] = []
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(memoryStorage()),
    transport: async flight => { attempts.push(flight); if (attempts.length === 1) throw new TypeError('Connection lost'); return postFixture(flight.requested.document) } })
  await owner.save({ category: 'journal', slug: 'a-story' }, 'automatic')
  await owner.retry()
  expect(attempts).toHaveLength(2)
  expect(attempts[0]!.mode).toEqual({ kind: 'automatic', editSession: 'test-session' })
  expect(attempts[1]!.mode).toEqual({ kind: 'automatic', editSession: 'test-session' })
  await owner.dispose()
})
it('blocks saving a recovered conflicting base until explicit resolution', async () => {
  const storage = memoryStorage(), transport = vi.fn()
  let owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport })
  owner.editMetadata({ summary: 'My work' }); await owner.flushRecovery(); await owner.dispose()
  owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(documentFixture('Remote'), '2'), recovery: createRecoveryStore(storage), transport })
  expect(owner.conflict.value).toBe(true)
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(transport).not.toHaveBeenCalled()
  expect(owner.snapshot.value.document.metadata.summary).toBe('My work')
  await owner.dispose()
})
it('keeps title and summary in the same history as source edits', async () => {
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  owner.editMetadata({ title: 'Changed' }); owner.session.closeHistoryGroup(); owner.editMetadata({ summary: 'Summary' })
  owner.session.undo(); expect(owner.snapshot.value.document.metadata.summary).toBe('')
  owner.session.undo(); expect(owner.snapshot.value.document.metadata.title).toBe('Title')
  expect(owner.snapshot.value.document.frontmatter.raw).toContain('custom = "untouched"')
  await owner.dispose()
})
it('does not call a previous durable revision current while newer edits wait for storage', async () => {
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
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
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage), transport: vi.fn() })
  owner.editMetadata({ title: 'Old recovery' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(owner.snapshot.value.revision)).toBe(true); await owner.dispose()
  const reopened = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(documentFixture('Restored'), '2'), recovery: createRecoveryStore(storage), transport: vi.fn() })
  expect(reopened.recovered.value).toBe(false); expect(reopened.snapshot.value.document.body).toBe('Restored')
  await reopened.dispose()
})
it('refuses to discard a different local revision than the one approved for restore', async () => {
  const storage = memoryStorage(), remove = vi.spyOn(storage, 'removeIfRevision')
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Approved revision' }); await owner.flushRecovery()
  const captured = owner.snapshot.value.revision
  owner.editMetadata({ title: 'Later typing' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(captured)).toBe(false)
  expect(remove).not.toHaveBeenCalled()
  await owner.dispose()
  const reopened = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  expect(reopened.snapshot.value.document.metadata.title).toBe('Later typing')
  await reopened.dispose()
})
it('retains edits typed while a restore recovery deletion waits for storage', async () => {
  const storage = memoryStorage(), entered = deferred<void>(), release = deferred<void>()
  const remove = storage.removeIfRevision.bind(storage)
  storage.removeIfRevision = async (key, revision) => { entered.resolve(); await release.promise; return remove(key, revision) }
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Approved revision' }); await owner.flushRecovery()
  const discarding = owner.discardRecovery(owner.snapshot.value.revision)
  await entered.promise; owner.editMetadata({ title: 'Typed during deletion' }); release.resolve()
  expect(await discarding).toBe(false)
  await owner.dispose()
  const reopened = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  expect(reopened.snapshot.value.document.metadata.title).toBe('Typed during deletion')
  await reopened.dispose()
})
it('keeps recovery active when conditional deletion did not remove its captured record', async () => {
  const storage = memoryStorage()
  storage.removeIfRevision = async () => false
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Local work' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(owner.snapshot.value.revision)).toBe(false)
  owner.editMetadata({ title: 'Later work' }); await owner.dispose()
  const reopened = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  expect(reopened.snapshot.value.document.metadata.title).toBe('Later work')
  await reopened.dispose()
})

it('resumes recovery if typing arrives after deletion but before the restored view replaces it', async () => {
  const storage = memoryStorage()
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
  owner.editMetadata({ title: 'Approved revision' }); await owner.flushRecovery()
  expect(await owner.discardRecovery(owner.snapshot.value.revision)).toBe(true)
  owner.editMetadata({ title: 'Last moment typing' }); await owner.dispose()
  const reopened = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(storage) })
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
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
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
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
  owner.editMetadata({ summary: 'Mine' })
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(owner.conflict.value).toBe(true)
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(transport).toHaveBeenCalledTimes(1)
  await owner.dispose()
})
it('reports a 401 save as the signed_out code', async () => {
  const transport = vi.fn(async () => { throw Object.assign(new Error('Your session has ended. Sign in again.'), { status: 401 }) })
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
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
    const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport })
    owner.editMetadata({ summary: 'Mine' })
    await owner.save({ category: 'journal', slug: 'a-story' })
    failures.push(owner.failure.value); await owner.dispose()
  }
  await attempt(async () => { throw new HttpError('Document changed. Reload before saving.', 409, 'conflict') })
  await attempt(async () => { throw new HttpError('The title is too long.', 422, 'invalid') })
  expect(failures).toEqual([{ code: 'conflict' }, { code: 'server', detail: 'The title is too long.' }])
})
it('reports a save whose outcome is unknown as the unconfirmed code', async () => {
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: async () => { throw new TypeError('Connection lost') } })
  owner.editMetadata({ summary: 'Mine' })
  await owner.save({ category: 'journal', slug: 'a-story' })
  expect(owner.failure.value).toEqual({ code: 'unconfirmed' })
  await owner.dispose()
})
it('reports a refused metadata edit as the field code', async () => {
  const owner = await useVisualPostDocument({ editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  owner.editMetadata({ title: 'Changed' }, { anchor: 99, head: 99, affinity: 'after' })
  expect(owner.failure.value).toEqual({ code: 'field' })
  await owner.dispose()
})
