import { describe, expect, it } from 'vitest'
import { createSaveFlightHandler, type PostDocumentState, type SaveFlight } from './save-flight'
import { createRecoveryStore, mergeRecoveryRecord, type RecoveryStorage, type RecoveryRecord, type RecoveryKey, type RecoveryWrite } from './recovery'
import { HttpError } from '../../api/http-error'
import { createSourceSession } from './source-session'
import type { DocumentDraft } from './document-types'
const draftId = '11111111-1111-4111-8111-111111111111', postId = '22222222-2222-4222-8222-222222222222'
const binding = { version: 1 as const, id: postId, connectionId: draftId, connectionRevision: '1', resolution: 'linked' as const, snapshot: { id: postId, csvUtf8: 'a,b\n', sha256: 'abc', fetchedAt: '2026-10-27T00:00:00Z' } }
const firstId = '33333333-3333-4333-8333-333333333333', secondId = '44444444-4444-4444-8444-444444444444'
function document(): DocumentDraft { return { body: 'a\r\n😀b', frontmatter: { raw: '[post]\nunknown = "keep"', bodySeparator: '\n\n' },
  metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
    visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] } }
class Storage implements RecoveryStorage {
  values = new Map<string, unknown>()
  async read(key: string) { return structuredClone(this.values.get(key)) }
  async write(key: string, value: RecoveryRecord, update?: RecoveryWrite) { const actual = mergeRecoveryRecord(this.values.get(key), value, update); this.values.set(key, structuredClone(actual)); return actual }
  async removeIfRevision(key: string, revision: number) { const value = this.values.get(key) as RecoveryRecord | undefined; return value?.snapshot.revision === revision && !value.pendingSave ? this.values.delete(key) : false }
  async rekey(from: string, to: string, value: RecoveryRecord, update?: RecoveryWrite) { const actual = mergeRecoveryRecord(this.values.get(from), value, update); this.values.set(to, structuredClone(actual)); this.values.delete(from); return actual }
}
function deferred<T>() { let resolve!: (value: T) => void, reject!: (error: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no }); return { promise, resolve, reject } }
function response(flight: SaveFlight): PostDocumentState { return { postId, location: { space: 'notes', category: flight.creation?.category ?? 'blog', slug: flight.creation?.slug ?? 'article' },
  draftRevision: '12', publishedRevision: null, schedule: null,
  status: { state: 'draft', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: false,
  document: { ...structuredClone(flight.requested.document), frontmatter: { raw: '[post]\nunknown = "server retained"\ntitle = "Title"', bodySeparator: '\n\n' } } } }
function setup(kind: 'draft' | 'post' = 'post') {
  const session = createSourceSession(document()), storage = new Storage(), recovery = createRecoveryStore(storage)
  recovery.setScope({ userId: 'alice', space: 'notes' })
  const key: RecoveryKey = { userId: 'alice', space: 'notes', target: kind === 'post' ? { kind, postId } : { kind, draftSessionId: draftId } }
  const next = deferred<PostDocumentState>(), calls: SaveFlight[] = []
  const options = { session, recovery, key, baseRevision: kind === 'post' ? '11' : null,
    transport: async (flight: SaveFlight) => { calls.push(structuredClone(flight)); return next.promise } }
  const handler = createSaveFlightHandler(options)
  return { session, recovery, storage, key, next, calls, handler, options }
}
async function posted(calls: SaveFlight[]) { for (let i = 0; i < 100 && calls.length === 0; i++) await Promise.resolve(); expect(calls).toHaveLength(1); return calls[0]! }
function edit(session: ReturnType<typeof createSourceSession>) {
  return session.transact({ baseRevision: session.snapshot().revision, origin: 'source', historyGroup: 'later',
    edits: [{ range: { from: 8, to: 8 }, expected: '', insert: '!' }], envelope: { metadata: { title: 'Later', tags: ['later'] }, tableSources: [binding] },
    selection: { anchor: 8, head: 8, affinity: 'after' } })
}

describe('save flight', () => {
  it('does not create a server post until an explicit save and rejects concurrent requests', async () => {
    const { handler, calls, next } = setup('draft')
    expect(calls).toEqual([])
    const pending = handler.save(firstId), flight = await posted(calls)
    expect(flight).toMatchObject({ requestId: firstId, expectedRevision: null, target: { kind: 'draft', draftSessionId: draftId } })
    expect(await handler.save(secondId)).toMatchObject({ kind: 'failed', code: 'busy', saved: false })
    next.resolve(response(flight)); expect(await pending).toMatchObject({ kind: 'saved', ack: { dirty: false } })
  })

  it('acknowledges the persistence header without overwriting later metadata/body/bindings or semantic history', async () => {
    const { handler, session, calls, next, recovery, key } = setup()
    const pending = handler.save(firstId), flight = await posted(calls)
    expect(edit(session)).toMatchObject({ revision: 1 })
    next.resolve(response(flight))
    expect(await pending).toMatchObject({ kind: 'saved', ack: { serverRevision: '12', localRevision: 0, dirty: true } })
    expect(session.snapshot()).toMatchObject({ revision: 1, document: { body: 'a\r\n😀b!', metadata: { title: 'Later', tags: ['later'] }, tableSources: [binding],
      frontmatter: { raw: response(flight).document.frontmatter.raw } } })
    expect((await recovery.readRecovery(key)).record).toMatchObject({ version: 1, baseRevision: '12', snapshot: session.snapshot() })
    expect(session.undo()).toMatchObject({ revision: 2, document: { body: 'a\r\n😀b', metadata: { title: 'Title' }, frontmatter: response(flight).document.frontmatter } })
  })

  it('rekeys only a successful create and retains edits made during the request', async () => {
    const { handler, calls, next, session, recovery } = setup('draft')
    const pending = handler.save(firstId), flight = await posted(calls)
    edit(session); next.resolve(response(flight)); await pending
    const state = handler.state()
    expect(state.key.target).toEqual({ kind: 'post', postId })
    expect((await recovery.readRecovery(state.key)).record?.snapshot.document.body).toBe('a\r\n😀b!')
    expect(state.baseRevision).toBe('12')
  })

  it('clears only the exact clean recovery revision it acknowledges', async () => {
    const { handler, calls, next, recovery, key } = setup()
    const pending = handler.save(firstId), flight = await posted(calls)
    next.resolve(response(flight)); expect(await pending).toMatchObject({ kind: 'saved', ack: { dirty: false, localRevision: 0 } })
    expect((await recovery.readRecovery(key)).record).toBeUndefined()
  })

  it.each(['transport'] as const)('retains recovery and the original frozen flight after %s failure', async code => {
    const { handler, calls, next, recovery, key, session } = setup('draft')
    const pending = handler.save(firstId); await posted(calls); edit(session)
    const error = Object.assign(new Error('Save failed'), { code }); next.reject(error)
    expect(await pending).toMatchObject({ kind: 'failed', code, error, saved: code === 'transport' ? 'unknown' : false })
    expect((await recovery.readRecovery(key)).record?.snapshot.document.body).toBe('a\r\n😀b!')
    expect(handler.state().key.target.kind).toBe('draft')
    expect(await handler.save(secondId)).toMatchObject({ kind: 'failed', code: 'unresolved' })
    await handler.retry()
    expect(calls).toHaveLength(2)
    expect(calls[1]).toEqual(calls[0])
  })

  it.each(['post', 'space', 'body', 'metadata', 'bindings', 'revision'] as const)('rejects a mismatched %s response without rebasing or clearing recovery', async field => {
    const { handler, calls, next, recovery, key, session } = setup()
    const before = session.snapshot(), pending = handler.save(firstId), flight = await posted(calls)
    const result = response(flight)
    if (field === 'post') result.postId = draftId
    if (field === 'space') result.location.space = 'other'
    if (field === 'body') result.document.body = 'different'
    if (field === 'metadata') result.document.metadata.title = 'different'
    if (field === 'bindings') result.document.tableSources = [binding]
    if (field === 'revision') result.draftRevision = '10'
    next.resolve(result)
    expect(await pending).toMatchObject({ kind: 'failed', code: 'invalid_response', saved: 'unknown' })
    expect(session.snapshot()).toEqual(before)
    expect((await recovery.readRecovery(key)).record).toMatchObject({ snapshot: before, baseRevision: '11' })
  })

  it('rejects acknowledgement replay without resetting a later persistence base', async () => {
    const { handler, calls, next, session } = setup()
    const pending = handler.save(firstId), flight = await posted(calls), result = response(flight)
    next.resolve(result); await pending
    const after = session.snapshot()
    expect(await handler.acknowledgeSave(flight, result)).toMatchObject({ kind: 'failed', code: 'replay' })
    expect(session.snapshot()).toEqual(after)
    expect(handler.state().baseRevision).toBe('12')
  })

  it('does not adopt a response after logout or an account/space change', async () => {
    const { handler, calls, next, recovery, session } = setup()
    const pending = handler.save(firstId), flight = await posted(calls), before = session.snapshot()
    recovery.setScope(null); next.resolve(response(flight))
    expect(await pending).toMatchObject({ kind: 'failed', code: 'scope', saved: 'unknown' })
    expect(session.snapshot()).toEqual(before)
    expect(() => handler.state()).toThrowError(expect.objectContaining({ code: 'scope' }))
  })

  it('keeps dirty true and retains typing that arrives during acknowledgement cleanup', async () => {
    const { handler, calls, next, storage, session, recovery, key } = setup()
    const pending = handler.save(firstId), flight = await posted(calls)
    const gate = deferred<void>(), originalWrite = storage.write.bind(storage)
    let entered = false
    storage.write = async (name, value, update) => { entered = true; await gate.promise; return originalWrite(name, value, update) }
    next.resolve(response(flight))
    for (let i = 0; i < 100 && !entered; i++) await Promise.resolve()
    expect(entered).toBe(true)
    edit(session); gate.resolve()
    expect(await pending).toMatchObject({ kind: 'saved', ack: { dirty: true, localRevision: 0 } })
    expect((await recovery.readRecovery(key)).record?.snapshot.document.body).toBe('a\r\n😀b!')
  })


  it('does not apply an old owner response after disposal', async () => {
    const { handler, calls, next, session } = setup()
    const pending = handler.save(firstId), flight = await posted(calls), before = session.snapshot()
    handler.dispose(); next.resolve(response(flight))
    expect(await pending).toMatchObject({ kind: 'failed', code: 'scope', saved: 'unknown' })
    expect(session.snapshot()).toEqual(before)
    expect(() => handler.state()).toThrowError(expect.objectContaining({ code: 'scope' }))
  })


  it('maps the existing HTTP 409 contract to a known unsaved conflict', async () => {
    const { handler, calls, next } = setup()
    const pending = handler.save(firstId); await posted(calls)
    const error = new HttpError('Draft changed', 409); next.reject(error)
    expect(await pending).toMatchObject({ kind: 'failed', code: 'conflict', saved: false, error })
  })

  it('maps a used address on first save to a state that lets a later save with another slug through', async () => {
    const { options, session, recovery, key } = setup('draft'), calls: SaveFlight[] = []
    const error = new HttpError('This address is already in use. Change the slug in Settings.', 409, 'address_in_use')
    const handler = createSaveFlightHandler({ ...options, requireCreationContext: true,
      transport: async flight => { calls.push(structuredClone(flight)); if (calls.length === 1) throw error; return response(flight) } })
    expect(await handler.save(firstId, { category: 'blog', slug: 'taken' })).toMatchObject({ kind: 'failed', code: 'address_in_use', saved: false, error })
    expect(handler.state().pending).toBeUndefined()
    expect((await recovery.readRecovery(key)).record).toEqual({ version: 1, baseRevision: null, snapshot: session.snapshot() })
    expect(await handler.save(secondId, { category: 'blog', slug: 'free' })).toMatchObject({ kind: 'saved' })
    expect(calls).toHaveLength(2)
    expect(calls[1]).toMatchObject({ requestId: secondId, creation: { category: 'blog', slug: 'free' } })
  })

  it('keeps a revision conflict with the conflict code distinct from a used address', async () => {
    const { handler, calls, next } = setup()
    const pending = handler.save(firstId); await posted(calls)
    const error = new HttpError('Document changed. Reload before saving.', 409, 'conflict'); next.reject(error)
    expect(await pending).toMatchObject({ kind: 'failed', code: 'conflict', saved: false, error })
  })

  it('reports server save success separately from original local recovery failure and final fallback state', async () => {
    const { handler, storage, calls, next, recovery, key } = setup()
    const error = new DOMException('Quota full', 'QuotaExceededError')
    const write = storage.write.bind(storage); let writes = 0
    storage.write = async (name, value, update) => { if (++writes > 1) throw error; return write(name, value, update) }
    const pending = handler.save(firstId), flight = await posted(calls)
    next.resolve(response(flight))
    const result = await pending
    expect(result).toMatchObject({ kind: 'saved', saved: true, recovery: { operation: 'ack', saved: false, error, fallback: { saved: true, storage: 'memory' } } })
    expect((await recovery.readRecovery(key)).record?.pendingSave?.requestId).toBe(firstId)
  })

  it('retains a newer persistence header when local acknowledgement conflicts after server success', async () => {
    const { handler, calls, next, session, recovery, key } = setup()
    const pending = handler.save(firstId), flight = await posted(calls)
    session.rebaseFrontmatter(document().frontmatter.raw, { raw: '[post]\nunknown = "newer acknowledgement"', bodySeparator: '\n\n' })
    const current = session.snapshot()
    next.resolve(response(flight))
    expect(await pending).toMatchObject({ kind: 'failed', code: 'ack_conflict', saved: true })
    expect(session.snapshot()).toEqual(current)
    expect((await recovery.readRecovery(key)).record?.snapshot).toEqual(current)
  })


  it('keeps an original storage cleanup failure visible in operation diagnostics', async () => {
    const { handler, storage, calls, next } = setup()
    const error = new DOMException('Cleanup failed', 'QuotaExceededError')
    storage.removeIfRevision = async () => { throw error }
    const pending = handler.save(firstId), flight = await posted(calls)
    next.resolve(response(flight))
    const result = await pending
    expect(result).toMatchObject({ kind: 'saved', saved: true })
    expect(result.recoveryOperations?.at(-1)).toMatchObject({ operation: 'clear', saved: false, error })
    expect(result.recoveryOperations?.at(-1)?.error).toBe(error)
  })

  it('keeps the captured owner when the caller later reuses its options object', async () => {
    const { handler, options, calls, next, session } = setup()
    const pending = handler.save(firstId), flight = await posted(calls)
    const other = createSourceSession({ ...document(), body: 'another owner' })
    options.session = other
    const before = other.snapshot()
    next.resolve(response(flight)); await pending
    expect(other.snapshot()).toEqual(before)
    expect(session.snapshot().document.frontmatter).toEqual(response(flight).document.frontmatter)
  })


  it('persists and resumes an exact unresolved create across a new owner and recovery store', async () => {
    const { handler, session, storage, recovery, key, calls, next } = setup('draft')
    const pending = handler.save(firstId), first = await posted(calls)
    const beforeDispatch = await recovery.readRecovery(key)
    expect(beforeDispatch.record?.pendingSave).toEqual(first)
    edit(session)
    await recovery.saveRecovery(key, { version: 1, baseRevision: null, snapshot: session.snapshot() })
    next.reject(new Error('Response lost after create'))
    expect(await pending).toMatchObject({ kind: 'failed', code: 'transport', saved: 'unknown' })
    handler.dispose()
    const reopened = createRecoveryStore(storage); reopened.setScope({ userId: 'alice', space: 'notes' })
    const recovered = (await reopened.readRecovery(key)).record!
    expect(recovered.pendingSave).toEqual(first)
    const resumedSession = createSourceSession(recovered.snapshot.document, recovered.snapshot.revision)
    const replayed: SaveFlight[] = []
    const resumed = createSaveFlightHandler({ session: resumedSession, recovery: reopened, key, baseRevision: recovered.baseRevision,
      transport: async flight => { replayed.push(structuredClone(flight)); return response(flight) } })
    expect(await resumed.save(secondId)).toMatchObject({ kind: 'failed', code: 'unresolved' })
    expect(replayed).toEqual([])
    expect(await resumed.resume()).toMatchObject({ kind: 'saved', ack: { dirty: true, localRevision: 0, serverRevision: '12' } })
    expect(replayed).toEqual([first])
    expect(resumedSession.snapshot()).toMatchObject({ revision: 1, document: { body: 'a\r\n😀b!', metadata: { title: 'Later' }, tableSources: [binding],
      frontmatter: response(first).document.frontmatter } })
    const adopted = (await reopened.readRecovery(resumed.state().key)).record!
    expect(adopted.pendingSave).toBeUndefined()
    expect(adopted.snapshot).toEqual(resumedSession.snapshot())
    expect(adopted.baseRevision).toBe('12')
  })

  it('does not dispatch when the immutable retry payload cannot be stored durably', async () => {
    const { handler, storage, calls } = setup('draft')
    const error = new DOMException('Storage unavailable', 'QuotaExceededError')
    storage.write = async () => { throw error }
    const result = await handler.save(firstId)
    expect(result).toMatchObject({ kind: 'failed', code: 'recovery', saved: false, recovery: { saved: false, error, fallback: { saved: true } } })
    expect(calls).toEqual([])
    expect(handler.state().pending?.requestId).toBe(firstId)
  })

  it('refuses to resume a scoped pending flight into a relabelled document', async () => {
    const { handler, calls, next, storage, key } = setup('draft')
    const pending = handler.save(firstId); await posted(calls); next.reject(new Error('Response lost')); await pending; handler.dispose()
    const reopened = createRecoveryStore(storage); reopened.setScope({ userId: 'alice', space: 'notes' })
    const wrong = createSourceSession({ ...document(), body: 'relabelled payload' })
    let sent = false
    const resumed = createSaveFlightHandler({ session: wrong, recovery: reopened, key, baseRevision: null,
      transport: async flight => { sent = true; return response(flight) } })
    expect(await resumed.resume()).toMatchObject({ kind: 'failed', code: 'invalid_request', saved: false })
    expect(sent).toBe(false)
  })


  it('cannot bypass restored-owner validation through save followed by retry', async () => {
    const { handler, calls, next, storage, key } = setup('draft')
    const pending = handler.save(firstId); await posted(calls); next.reject(new Error('Response lost')); await pending; handler.dispose()
    const reopened = createRecoveryStore(storage); reopened.setScope({ userId: 'alice', space: 'notes' })
    let sent = false
    const wrong = createSaveFlightHandler({ session: createSourceSession({ ...document(), body: 'wrong owner' }), recovery: reopened, key, baseRevision: null,
      transport: async flight => { sent = true; return response(flight) } })
    expect(await wrong.save(secondId)).toMatchObject({ kind: 'failed', code: 'unresolved' })
    await wrong.retry()
    expect(sent).toBe(false)
  })


  it('retries a failed local ACK after reopen without reinstalling the old persistence header', async () => {
    const { handler, calls, next, session, recovery, storage, key } = setup('draft')
    const pending = handler.save(firstId), flight = await posted(calls), rekey = storage.rekey.bind(storage)
    storage.rekey = async () => { throw new DOMException('ACK unavailable', 'QuotaExceededError') }
    edit(session); next.resolve(response(flight))
    expect(await pending).toMatchObject({ kind: 'saved', saved: true, recovery: { operation: 'ack', saved: false } })
    expect(handler.state().pending).toEqual(flight)
    expect(handler.state().key).toEqual(key)
    await recovery.saveRecovery(key, { version: 1, baseRevision: null, snapshot: session.snapshot() })
    handler.dispose(); storage.rekey = rekey
    const reopened = createRecoveryStore(storage); reopened.setScope({ userId: 'alice', space: 'notes' })
    const stored = (await reopened.readRecovery(key)).record!
    expect(stored.pendingSave).toEqual(flight)
    expect(stored.snapshot.document.frontmatter).toEqual(response(flight).document.frontmatter)
    const restored = createSourceSession(stored.snapshot.document, stored.snapshot.revision)
    const resumed = createSaveFlightHandler({ session: restored, recovery: reopened, key, baseRevision: stored.baseRevision,
      transport: async request => { expect(request).toEqual(flight); return response(request) } })
    expect(await resumed.resume()).toMatchObject({ kind: 'saved', ack: { dirty: true } })
    expect(restored.snapshot().document.frontmatter).toEqual(stored.snapshot.document.frontmatter)
    expect(restored.snapshot().document.body).toBe('a\r\n😀b!')
    expect((await reopened.readRecovery(resumed.state().key)).record?.pendingSave).toBeUndefined()
  })


  it('does not deliver an old-owner acknowledgement when logout races the local ACK transaction', async () => {
    const { handler, calls, next, storage, recovery } = setup()
    const pending = handler.save(firstId), flight = await posted(calls), write = storage.write.bind(storage), gate = deferred<void>()
    let entered = false
    storage.write = async (name, value, update) => { entered = true; await gate.promise; return write(name, value, update) }
    next.resolve(response(flight))
    for (let i = 0; i < 100 && !entered; i++) await Promise.resolve()
    expect(entered).toBe(true)
    recovery.setScope({ userId: 'bob', space: 'notes' }); gate.resolve()
    expect(await pending).toMatchObject({ kind: 'failed', code: 'scope', saved: true })
  })

  it('does not expose an old-account transport error after the active account changes', async () => {
    const { handler, calls, next, recovery } = setup()
    const pending = handler.save(firstId); await posted(calls)
    recovery.setScope({ userId: 'bob', space: 'notes' })
    const privateError = new Error('Old account error details'); next.reject(privateError)
    const result = await pending
    expect(result).toMatchObject({ kind: 'failed', code: 'scope', saved: 'unknown', error: { code: 'scope' } })
    if (result.kind === 'failed') expect(result.error).not.toBe(privateError)
    expect(result.recoveryOperations).toEqual([])
  })

})

  it('durably freezes creation context across reload and rejects legacy create replay without it', async () => {
    const { options, storage, key, session, next, calls } = setup('draft')
    const handler = createSaveFlightHandler({ ...options, requireCreationContext: true })
    const creation = { category: 'blog', slug: 'original' }
    const pending = handler.save(firstId, creation); await posted(calls)
    creation.slug = 'changed'; next.reject(new Error('lost response')); await pending
    const stored = (await options.recovery.readRecovery(key)).record!
    expect(stored.pendingSave?.creation).toEqual({ category: 'blog', slug: 'original' })
    await options.recovery.close()
    const recovery = createRecoveryStore(storage); recovery.setScope({ userId: 'alice', space: 'notes' })
    const replayed: SaveFlight[] = []
    const resumed = createSaveFlightHandler({ ...options, session, recovery, requireCreationContext: true,
      transport: async flight => { replayed.push(flight); return response(flight) } })
    expect(await resumed.resume()).toMatchObject({ kind: 'saved' })
    expect(replayed[0]).toEqual(stored.pendingSave)
    const legacy = setup('draft'), legacyPending = legacy.handler.save(firstId); await posted(legacy.calls)
    legacy.next.reject(new Error('lost')); await legacyPending
    const required = createSaveFlightHandler({ ...legacy.options, requireCreationContext: true })
    expect(await required.resume()).toMatchObject({ code: 'invalid_request', saved: false })
    expect(legacy.calls).toHaveLength(1)
  })

  it('rejects missing, oversized and post-target creation context before transport', async () => {
    const draft = setup('draft'), post = setup()
    const required = createSaveFlightHandler({ ...draft.options, requireCreationContext: true })
    expect(await required.save(firstId)).toMatchObject({ code: 'invalid_request', saved: false })
    expect(await required.save(firstId, { category: 'blog', slug: 'x'.repeat(4096) })).toMatchObject({ code: 'invalid_request', saved: false })
    expect(await post.handler.save(firstId, { category: 'blog', slug: 'article' })).toMatchObject({ code: 'invalid_request', saved: false })
    expect(draft.calls).toHaveLength(0); expect(post.calls).toHaveLength(0)
  })

  it.each([400, 403, 404, 409, 413, 422])('releases definitive HTTP %s rejection while preserving current raw source', async status => {
    const { handler, calls, next, session, recovery, key, options } = setup()
    const pending = handler.save(firstId); await posted(calls); edit(session)
    const snapshot = session.snapshot(); next.reject(new HttpError('Rejected', status))
    expect(await pending).toMatchObject({ kind: 'failed', saved: false })
    expect(handler.state().pending).toBeUndefined()
    expect((await recovery.readRecovery(key)).record).toEqual({ version: 1, baseRevision: '11', snapshot })
    const nextCalls: SaveFlight[] = []
    const corrected = createSaveFlightHandler({ ...options, transport: async flight => { nextCalls.push(flight); return response(flight) } })
    expect(await corrected.rebaseRevision('12')).toBe(true)
    expect(await corrected.save(secondId)).toMatchObject({ kind: 'saved' })
    expect(nextCalls[0]?.requested).toEqual(snapshot)
  })

  it('keeps pending after definitive rejection when clearing durable metadata fails', async () => {
    const { handler, calls, next, storage, recovery, key } = setup()
    const pending = handler.save(firstId); await posted(calls)
    storage.write = async () => { throw new DOMException('Full', 'QuotaExceededError') }
    next.reject(new HttpError('Rejected', 422)); expect(await pending).toMatchObject({ saved: false, recovery: { saved: false } })
    expect(handler.state().pending?.requestId).toBe(firstId)
    expect((await recovery.readRecovery(key)).record?.pendingSave?.requestId).toBe(firstId)
    expect(await handler.rebaseRevision('12')).toBe(false)
  })

it('retains typing during definitive rejection cleanup and never resurrects the rejected flight', async () => {
  const { handler, calls, next, storage, session, recovery, key } = setup()
  const pending = handler.save(firstId); await posted(calls)
  const gate = deferred<void>(), original = storage.write.bind(storage); let entered = false
  storage.write = async (name, value, update) => { if (update?.kind === 'reject') { entered = true; await gate.promise }; return original(name, value, update) }
  next.reject(new HttpError('Rejected', 422))
  for (let i = 0; i < 100 && !entered; i++) await Promise.resolve()
  expect(entered).toBe(true); edit(session)
  const autosave = recovery.saveRecovery(key, { version: 1, baseRevision: '11', snapshot: session.snapshot() })
  for (let i = 0; i < 10; i++) await Promise.resolve()
  gate.resolve(); expect(await pending).toMatchObject({ saved: false })
  expect(await autosave).toMatchObject({ saved: true })
  expect((await recovery.readRecovery(key)).record).toEqual({ version: 1, baseRevision: '11', snapshot: session.snapshot() })
})

it('returns scoped failure if logout races definitive rejection cleanup', async () => {
  const { handler, calls, next, storage, recovery } = setup()
  const pending = handler.save(firstId); await posted(calls)
  const gate = deferred<void>(), original = storage.write.bind(storage); let entered = false
  storage.write = async (name, value, update) => { if (update?.kind === 'reject') { entered = true; await gate.promise }; return original(name, value, update) }
  next.reject(new HttpError('Private rejected', 422))
  for (let i = 0; i < 100 && !entered; i++) await Promise.resolve()
  expect(entered).toBe(true); recovery.setScope(null); gate.resolve()
  expect(await pending).toMatchObject({ code: 'scope', saved: false, recoveryOperations: [] })
})

it.each([500, 502, 503])('keeps HTTP %s outcomes unresolved with their exact immutable request', async status => {
  const { handler, calls, next, recovery, key } = setup()
  const pending = handler.save(firstId); const flight = await posted(calls)
  next.reject(new HttpError('Unknown server outcome', status))
  expect(await pending).toMatchObject({ code: 'transport', saved: 'unknown' })
  expect((await recovery.readRecovery(key)).record?.pendingSave).toEqual(flight)
  expect(await handler.save(secondId)).toMatchObject({ code: 'unresolved' })
})

it('refuses an explicit rebase while a durable flight awaits resume', async () => {
  const { handler, calls, next, options } = setup()
  const pending = handler.save(firstId); await posted(calls); next.reject(new Error('Lost')); await pending
  const reopened = createSaveFlightHandler(options)
  expect(await reopened.rebaseRevision('12')).toBe(false)
})

it('rejects a create acknowledgement with a different frozen location', async () => {
  const { options, calls, next, session } = setup('draft')
  const handler = createSaveFlightHandler({ ...options, requireCreationContext: true })
  const pending = handler.save(firstId, { category: 'blog', slug: 'original' }), flight = await posted(calls)
  const result = response(flight); result.location.slug = 'other'
  next.resolve(result)
  expect(await pending).toMatchObject({ code: 'invalid_response', saved: 'unknown' })
  expect(session.snapshot().revision).toBe(0)
  expect(handler.state().pending).toEqual(flight)
})

it('sends a first save without a slug and accepts the slug the server derived', async () => {
  const { options, calls, next, recovery, key } = setup('draft')
  const handler = createSaveFlightHandler({ ...options, requireCreationContext: true })
  const pending = handler.save(firstId, { category: 'blog' }), flight = await posted(calls)
  expect(flight.creation).toEqual({ category: 'blog' })
  expect((await recovery.readRecovery(key)).record?.pendingSave?.creation).toEqual({ category: 'blog' })
  const result = response(flight); result.location.slug = 'dong-jing-noye-shi'
  next.resolve(result)
  expect(await pending).toMatchObject({ kind: 'saved' })
})

it('rejects a slugless create acknowledgement in another category or without a slug', async () => {
  for (const location of [{ category: 'other', slug: 'derived' }, { category: 'blog', slug: '' }]) {
    const { options, calls, next } = setup('draft')
    const handler = createSaveFlightHandler({ ...options, requireCreationContext: true })
    const pending = handler.save(firstId, { category: 'blog' }), flight = await posted(calls)
    next.resolve({ ...response(flight), location: { space: 'notes', ...location } })
    expect(await pending).toMatchObject({ code: 'invalid_response', saved: 'unknown' })
  }
})

it('maps an ended session to signed_out, not an unknown transport outcome, and keeps the draft', async () => {
  const { handler, calls, next, session, recovery, key } = setup()
  const pending = handler.save(firstId); await posted(calls); edit(session)
  const error = Object.assign(new Error('Your session has ended. Sign in again.'), { status: 401 }); next.reject(error)
  expect(await pending).toMatchObject({ kind: 'failed', code: 'signed_out', saved: false, error })
  expect(handler.state().pending).toBeUndefined()
  expect((await recovery.readRecovery(key)).record).toEqual({ version: 1, baseRevision: '11', snapshot: session.snapshot() })
})

/** A server that answers each attempt in turn: `lost` gives no answer, `ended` finds the session ended, `stored` confirms. */
function answering(options: ReturnType<typeof setup>['options'], ...replies: ('lost' | 'ended' | 'stored')[]) {
  const sent: string[] = []
  const transport = async (flight: SaveFlight) => {
    const reply = replies[sent.push(flight.requestId) - 1]
    if (reply === 'lost') throw new TypeError('Failed to fetch')
    if (reply === 'ended') throw Object.assign(new Error('Your session has ended. Sign in again.'), { status: 401 })
    return response(flight)
  }
  return { sent, options: { ...options, transport } }
}

it('keeps a request that may have been stored when its retry finds the session ended', async () => {
  const { sent, options } = answering(setup().options, 'lost', 'ended', 'stored')
  const handler = createSaveFlightHandler(options)
  expect(await handler.save(firstId)).toMatchObject({ code: 'transport', saved: 'unknown' })
  expect(await handler.retry()).toMatchObject({ code: 'signed_out', saved: 'unknown' })
  expect(handler.state().pending?.requestId).toBe(firstId)
  expect(await handler.retry()).toMatchObject({ kind: 'saved' })
  expect(sent).toEqual([firstId, firstId, firstId])
})

it('keeps a request left by an earlier visit when the session has ended', async () => {
  const { sent, options } = answering(setup().options, 'lost', 'ended', 'stored')
  await createSaveFlightHandler(options).save(firstId)
  const later = createSaveFlightHandler(options)
  expect(await later.resume()).toMatchObject({ code: 'signed_out', saved: 'unknown' })
  expect(await later.retry()).toMatchObject({ kind: 'saved' })
  expect(sent).toEqual([firstId, firstId, firstId])
})

it('releases a new request that finds the session ended after an earlier one was stored', async () => {
  const { options } = answering(setup().options, 'lost', 'stored', 'ended')
  const handler = createSaveFlightHandler(options)
  await handler.save(firstId); await handler.retry(); edit(options.session)
  expect(await handler.save(secondId)).toMatchObject({ code: 'signed_out', saved: false })
  expect(handler.state().pending).toBeUndefined()
})

it('sends the text of the moment of the save, not text typed while it reads the browser copy', async () => {
  const { handler, calls, next, session } = setup()
  const pending = handler.save(firstId); edit(session)
  const flight = await posted(calls)
  expect(flight.requested).toMatchObject({ revision: 0, document: { body: 'a\r\n😀b' } })
  next.resolve(response(flight))
  expect(await pending).toMatchObject({ kind: 'saved', ack: { localRevision: 0, dirty: true } })
})
