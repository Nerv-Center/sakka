import { afterEach, expect, it, vi } from 'vitest'
import { openGate } from './session-gate'
import { createDocumentActions } from './actions'
import { useVisualPostDocument, type VisualPostDocument } from '../useVisualPostDocument'
import { createRecoveryStore } from '../../editor/visual/recovery'
import { documentFixture, postFixture, memoryStorage, deferred, ids } from './test-fixtures'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import { HttpError } from '../../api/http-error'
afterEach(() => vi.useRealTimers())
/** A server whose draft is the one the page saved last. */
const unchanged = (owner: VisualPostDocument) => async () => owner.saved.value!
it('publishes captured A while later edits B remain private', async () => {
  const response = deferred<PostDocumentState>(), sent = deferred<SaveFlight>(), publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: flight => { sent.resolve(flight); return response.promise } })
  owner.editMetadata({ title: 'A' })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish })
  const result = actions.publish(); const flight = await sent.promise
  owner.editMetadata({ title: 'B' }); response.resolve(postFixture(flight.requested.document, '2')); await result
  expect(publish.mock.calls[0]!.slice(0, 2)).toEqual([ids.post, '2'])
  expect(owner.snapshot.value.document.metadata.title).toBe('B'); expect(owner.dirty.value).toBe(true)
  actions.dispose(); await owner.dispose()
})
it('retries an uncertain publication with the same captured revision and request key', async () => {
  const publish = vi.fn().mockRejectedValueOnce(new TypeError('Network failed')).mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish })
  await actions.publish(); owner.editMetadata({ title: 'Later' }); await actions.retry()
  expect(publish.mock.calls[1]).toEqual(publish.mock.calls[0]); expect(owner.dirty.value).toBe(true)
  actions.dispose(); await owner.dispose()
})
it('schedules the selected saved revision and expected schedule version without metadata publication', async () => {
  const state = postFixture(documentFixture(), '7')
  state.schedule = { version: '3', savedRevision: '4', state: 'waiting', dueAt: '2026-11-01T12:00:00Z', operationId: null }
  const schedule = vi.fn().mockResolvedValue({ ...state.schedule, version: '4', savedRevision: '7' })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: state, recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), schedule })
  await actions.schedule('2026-11-01T12:00:00Z')
  expect(schedule.mock.calls[0]!.slice(0, 4)).toEqual([ids.post, '7', '3', '2026-11-01T12:00:00.000Z'])
  expect(owner.snapshot.value.document.metadata.publishAt).toBeNull(); actions.dispose(); await owner.dispose()
})
it('reports publication completion for A without replacing a later saved draft B', async () => {
  vi.useFakeTimers()
  const publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const status = vi.fn().mockResolvedValue({ id: 'operation', status: 'succeeded', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish, status })
  await actions.publish()
  owner.saved.value = postFixture(documentFixture('Private B'), '2')
  await vi.advanceTimersByTimeAsync(2000)
  expect(actions.notice.value).toEqual({ action: 'publish', state: 'succeeded' })
  expect(owner.saved.value.publishedRevision).toBe('1')
  expect(owner.saved.value.document.body).toBe('Private B')
  actions.dispose(); await owner.dispose(); vi.useRealTimers()
})
it('retries uncertain deletion with the same identity and reports removal only after completion', async () => {
  vi.useFakeTimers()
  const remove = vi.fn().mockRejectedValueOnce(new TypeError('Lost response')).mockResolvedValue({ id: 'delete-operation', status: 'queued', revision: 1, details: null })
  const status = vi.fn().mockResolvedValue({ id: 'delete-operation', status: 'succeeded', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, remove, status })
  await actions.remove()
  expect(actions.removed.value).toBe(false); expect(actions.pending.value?.kind).toBe('delete')
  owner.saved.value = postFixture(documentFixture('Later local state'), '2')
  await actions.retry()
  expect(remove.mock.calls[1]).toEqual(remove.mock.calls[0]); expect(remove.mock.calls[0]!.slice(0, 2)).toEqual([ids.post, '1'])
  expect(actions.removed.value).toBe(false); expect(actions.notice.value).toEqual({ action: 'delete', state: 'queued' })
  await vi.advanceTimersByTimeAsync(2000)
  expect(actions.removed.value).toBe(true); expect(actions.notice.value).toEqual({ action: 'delete', state: 'succeeded' })
  actions.dispose(); await owner.dispose()
})
it('reports a queued publication as a notice code', async () => {
  const publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish })
  await actions.publish()
  expect(actions.notice.value).toEqual({ action: 'publish', state: 'queued' })
  expect(actions.failure.value).toBeNull()
  actions.dispose(); await owner.dispose()
})
it('schedules in place of the schedule on screen, not one its own save brings', async () => {
  const theirs = { version: '9', savedRevision: '1', state: 'waiting' as const, dueAt: '2030-01-01T12:00:00Z', operationId: null }
  const schedule = vi.fn().mockRejectedValue(new HttpError('Schedule changed', 409, 'conflict'))
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()),
    transport: async flight => ({ ...postFixture(flight.requested.document, '2'), schedule: theirs }) })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), schedule })
  owner.editMetadata({ summary: 'Mine' })
  await actions.schedule('2030-02-01T12:00:00Z')
  expect(schedule.mock.calls[0]!.slice(0, 3)).toEqual([ids.post, '2', null])
  expect(owner.scheduleOutdated.value).toBe(true)
  actions.dispose(); await owner.dispose()
})
it.each(['schedule', 'cancel'] as const)('reads the schedule again after a refused %s, so the next attempt names it', async action => {
  const on = (version: string) => ({ version, savedRevision: '1', state: 'waiting' as const, dueAt: '2030-01-01T12:00:00Z', operationId: null })
  let current = on('1')
  const answer = async (version: string | null) => { if (version !== current.version) throw new HttpError('The schedule was changed in the meantime.', 409, 'conflict'); return current }
  const schedule = vi.fn(async (_post: string, _revision: string, version: string | null) => answer(version)), cancel = vi.fn(async (_post: string, version: string) => answer(version))
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: { ...postFixture(), schedule: current }, recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), schedule, cancel },
    { onSucceeded: async () => { owner.updateStatus({ ...postFixture(), schedule: current }) } })
  const attempt = async () => { await (action === 'schedule' ? actions.schedule('2030-02-01T12:00:00Z') : actions.cancelSchedule()); await vi.waitFor(() => expect(actions.busy.value).toBe(false)) }
  current = on('2')
  await attempt()
  expect(actions.failure.value).toMatchObject({ detail: 'The schedule was changed in the meantime.' })
  expect(owner.saved.value?.schedule?.version).toBe('2')
  await attempt()
  expect(actions.failure.value).toBeNull()
  actions.dispose(); await owner.dispose()
})
it('knows the schedule it set, so an automatic save after it leaves it on the older text and Save draft moves it', async () => {
  const own = { version: '1', savedRevision: '1', state: 'waiting' as const, dueAt: '2030-01-01T12:00:00Z', operationId: null }, flights: SaveFlight[] = []
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()),
    transport: async flight => { flights.push(flight); return { ...postFixture(flight.requested.document, String(flights.length + 1)), schedule: own } } })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), schedule: vi.fn().mockResolvedValue(own) })
  await actions.schedule('2030-01-01T12:00:00Z')
  owner.editMetadata({ summary: 'Typed' }); await owner.save({ category: 'journal' }, 'automatic')
  expect(owner.scheduleOutdated.value).toBe(true)
  owner.editMetadata({ summary: 'Done' }); await owner.save({ category: 'journal' })
  expect(flights[1]!.mode?.expectedScheduleVersion).toBe('1')
  actions.dispose(); await owner.dispose()
})
it('reports a scheduled publication with its due time and then its cancellation', async () => {
  const state = postFixture(documentFixture(), '7')
  state.schedule = { version: '3', savedRevision: '4', state: 'waiting', dueAt: '2026-11-01T12:00:00Z', operationId: null }
  const schedule = vi.fn().mockResolvedValue({ ...state.schedule, version: '4' })
  const cancel = vi.fn().mockResolvedValue({ ...state.schedule, version: '5', state: 'cancelled' })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: state, recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), schedule, cancel })
  await actions.schedule('2026-11-01T12:00:00Z')
  expect(actions.notice.value).toEqual({ action: 'schedule', state: 'scheduled', dueAt: '2026-11-01T12:00:00Z' })
  await actions.cancelSchedule()
  expect(actions.notice.value).toEqual({ action: 'schedule', state: 'cancelled' })
  actions.dispose(); await owner.dispose()
})
it('reports a lost status check and an interrupted publication as notice codes', async () => {
  vi.useFakeTimers()
  const publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const status = vi.fn().mockRejectedValueOnce(new TypeError('offline')).mockResolvedValueOnce({ id: 'operation', status: 'interrupted', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish, status })
  await actions.publish()
  await vi.advanceTimersByTimeAsync(2000)
  expect(actions.notice.value).toEqual({ action: 'publish', state: 'status_retrying' })
  await vi.advanceTimersByTimeAsync(2000)
  expect(actions.notice.value).toEqual({ action: 'publish', state: 'interrupted' })
  actions.dispose(); await owner.dispose()
})
it('reports a server message after the article was saved and then a pending request as failure codes', async () => {
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const publish = vi.fn().mockRejectedValue(new TypeError('Network failed'))
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish })
  await actions.publish()
  expect(actions.failure.value).toEqual({ code: 'saved_server', detail: 'Network failed' })
  await actions.publish()
  expect(actions.failure.value).toEqual({ code: 'request_pending' })
  actions.dispose(); await owner.dispose()
})
it('reports a pending save as a failure code', async () => {
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'draft', draftSessionId: ids.draft }, document: documentFixture(), recovery: createRecoveryStore(memoryStorage()), transport: async () => { throw new TypeError('Connection lost') } })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish: vi.fn() })
  await owner.save({ category: 'journal', slug: 'a-story' })
  await actions.publish()
  expect(actions.failure.value).toEqual({ code: 'pending_save' })
  actions.dispose(); await owner.dispose()
})
/** A published post whose live copy is at version 3. */
function publishedFixture(): PostDocumentState {
  return { ...postFixture(), publishedRevision: '1', liveVersion: 3,
    status: { state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null } } }
}
it('publish sends the note and the live version it was based on', async () => {
  const publish = vi.fn().mockRejectedValueOnce(new TypeError('Lost response')).mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: publishedFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish })
  await actions.publish({ note: 'Fixed the night shift times', expectedLiveVersion: 3 })
  expect(publish.mock.calls[0]).toEqual([ids.post, '1', expect.any(String), { note: 'Fixed the night shift times', expectedLiveVersion: 3 }])
  await actions.retry()
  expect(publish.mock.calls[1]).toEqual(publish.mock.calls[0])
  actions.dispose(); await owner.dispose()
})
it('unpublish sends the live version', async () => {
  const unpublish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: publishedFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, unpublish })
  await actions.unpublish(3)
  expect(unpublish).toHaveBeenCalledExactlyOnceWith(ids.post, expect.any(String), 3)
  expect(actions.notice.value).toEqual({ action: 'unpublish', state: 'queued' })
  actions.dispose(); await owner.dispose()
})
it('refreshes the status after a publication succeeds', async () => {
  vi.useFakeTimers()
  const publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const status = vi.fn().mockResolvedValue({ id: 'operation', status: 'succeeded', revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: publishedFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const refreshed = { ...publishedFixture(), document: documentFixture('Server text'), draftRevision: '9', liveVersion: 4,
    status: { ...publishedFixture().status, draftDiffers: false, live: { version: 4, publishedAt: 200, publishedBy: null } } }
  const onSucceeded = vi.fn(async () => owner.updateStatus(refreshed))
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish, status }, { onSucceeded })
  await actions.publish({ expectedLiveVersion: 3 })
  expect(onSucceeded).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(2000)
  expect(onSucceeded).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(owner.saved.value?.status).toEqual(refreshed.status)
  expect(owner.saved.value?.liveVersion).toBe(4)
  expect(owner.saved.value?.draftRevision).toBe('1')
  expect(owner.saved.value?.document.body).toBe('Hello')
  await vi.advanceTimersByTimeAsync(4000)
  expect(onSucceeded).toHaveBeenCalledOnce()
  actions.dispose(); await owner.dispose()
})
it('reads the status again after a new time, a cancelled time and a publish that end a blocked schedule', async () => {
  vi.useFakeTimers()
  const blocked = postFixture()
  blocked.schedule = { version: '3', savedRevision: '1', state: 'blocked', dueAt: '2026-11-01T12:00:00Z', operationId: null }
  blocked.status = { ...blocked.status, state: 'scheduleBlocked', scheduledFor: '2026-11-01T12:00:00Z' }
  const publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null }), status = vi.fn().mockResolvedValue({ id: 'operation', status: 'succeeded', revision: 1, details: null })
  const schedule = vi.fn().mockResolvedValue({ ...blocked.schedule, version: '4', state: 'waiting' }), cancel = vi.fn().mockResolvedValue({ ...blocked.schedule, version: '4', state: 'cancelled' })
  for (const [run, state] of [['schedule', 'scheduled'], ['cancelSchedule', 'draft'], ['publish', 'draft']] as const) {
    const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: blocked, recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
    const onSucceeded = vi.fn(async () => owner.updateStatus({ ...owner.saved.value!, status: { ...blocked.status, state, scheduledFor: null } }))
    const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish, status, schedule, cancel }, { onSucceeded })
    await (run === 'schedule' ? actions.schedule('2026-12-01T12:00:00Z') : actions[run]())
    await vi.advanceTimersByTimeAsync(0)
    if (run === 'publish') {
      expect(onSucceeded).not.toHaveBeenCalled()
      expect(owner.saved.value?.status?.state).toBe('scheduleBlocked')
      await vi.advanceTimersByTimeAsync(2000)
    }
    expect(onSucceeded, run).toHaveBeenCalledExactlyOnceWith(ids.post)
    expect(owner.saved.value?.status?.state).toBe(state)
    expect(actions.failure.value).toBeNull()
    actions.dispose(); await owner.dispose()
  }
})
it.each([['succeeded', 'cancelled', 'published'], ['failed', 'waiting', 'scheduled'], ['interrupted', 'waiting', 'scheduled']] as const)('shows the schedule until a publish succeeds: %s', async (outcome, schedule, state) => {
  vi.useFakeTimers()
  const waiting = postFixture()
  waiting.schedule = { version: '3', savedRevision: '1', state: 'waiting', dueAt: '2030-01-01T12:00:00Z', operationId: null }
  waiting.status = { ...waiting.status, state: 'scheduled', scheduledFor: '2030-01-01T12:00:00Z' }
  const ended = { ...waiting, schedule: { ...waiting.schedule, state: 'cancelled' as const }, status: { ...postFixture().status, state: 'published' as const } }
  const publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null }), status = vi.fn().mockResolvedValue({ id: 'operation', status: outcome, revision: 1, details: null })
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: waiting, recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const onSucceeded = vi.fn(async () => owner.updateStatus(ended))
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish, status }, { onSucceeded })
  await actions.publish()
  await vi.advanceTimersByTimeAsync(0)
  expect(onSucceeded).not.toHaveBeenCalled()
  expect(owner.saved.value?.schedule?.state).toBe('waiting')
  await vi.advanceTimersByTimeAsync(2000)
  expect(actions.notice.value).toEqual({ action: 'publish', state: outcome })
  expect(owner.saved.value?.schedule?.state).toBe(schedule)
  expect(owner.saved.value?.status.state).toBe(state)
  actions.dispose(); await owner.dispose()
})
it('reports a live_changed refusal as its own failure code', async () => {
  const conflict = new HttpError('Live copy changed', 409, 'live_changed')
  const publish = vi.fn().mockRejectedValue(conflict), unpublish = vi.fn().mockRejectedValue(conflict)
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: publishedFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, document: unchanged(owner), publish, unpublish })
  await actions.publish({ expectedLiveVersion: 3 })
  expect(actions.failure.value).toEqual({ code: 'live_changed' }); expect(actions.pending.value).toBeUndefined()
  await actions.unpublish(3)
  expect(actions.failure.value).toEqual({ code: 'live_changed' }); expect(actions.pending.value).toBeUndefined()
  actions.dispose(); await owner.dispose()
})
it('a failed or refused unpublish reports its own failure code, never a saved article', async () => {
  const unpublish = vi.fn().mockRejectedValueOnce(new TypeError('Failed to fetch')).mockRejectedValueOnce(new HttpError('Not allowed', 403))
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: publishedFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { gate: openGate, unpublish })
  await actions.unpublish(3)
  expect(actions.failure.value).toEqual({ code: 'unpublish_unconfirmed', detail: 'Failed to fetch' })
  expect(actions.pending.value?.kind).toBe('unpublish')
  await actions.retry()
  expect(unpublish.mock.calls[1]).toEqual(unpublish.mock.calls[0])
  expect(actions.failure.value).toEqual({ code: 'unpublish_unconfirmed', detail: 'Not allowed' })
  expect(actions.pending.value).toBeUndefined()
  actions.dispose(); await owner.dispose()
})
