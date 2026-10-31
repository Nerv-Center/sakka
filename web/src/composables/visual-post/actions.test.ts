import { afterEach, expect, it, vi } from 'vitest'
import { createDocumentActions } from './actions'
import { useVisualPostDocument } from '../useVisualPostDocument'
import { createRecoveryStore } from '../../editor/visual/recovery'
import { documentFixture, postFixture, memoryStorage, deferred, ids } from './test-fixtures'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
afterEach(() => vi.useRealTimers())
it('publishes captured A while later edits B remain private', async () => {
  const response = deferred<PostDocumentState>(), sent = deferred<SaveFlight>(), publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const owner = await useVisualPostDocument({ userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: flight => { sent.resolve(flight); return response.promise } })
  owner.editMetadata({ title: 'A' })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { publish })
  const result = actions.publish(); const flight = await sent.promise
  owner.editMetadata({ title: 'B' }); response.resolve(postFixture(flight.requested.document, '2')); await result
  expect(publish.mock.calls[0]!.slice(0, 2)).toEqual([ids.post, '2'])
  expect(owner.snapshot.value.document.metadata.title).toBe('B'); expect(owner.dirty.value).toBe(true)
  actions.dispose(); await owner.dispose()
})
it('retries an uncertain publication with the same captured revision and request key', async () => {
  const publish = vi.fn().mockRejectedValueOnce(new TypeError('Network failed')).mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const owner = await useVisualPostDocument({ userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { publish })
  await actions.publish(); owner.editMetadata({ title: 'Later' }); await actions.retry()
  expect(publish.mock.calls[1]).toEqual(publish.mock.calls[0]); expect(owner.dirty.value).toBe(true)
  actions.dispose(); await owner.dispose()
})
it('schedules the selected saved revision and expected schedule version without metadata publication', async () => {
  const state = postFixture(documentFixture(), '7')
  state.schedule = { version: '3', savedRevision: '4', state: 'waiting', dueAt: '2026-11-01T12:00:00Z', operationId: null }
  const schedule = vi.fn().mockResolvedValue({ ...state.schedule, version: '4', savedRevision: '7' })
  const owner = await useVisualPostDocument({ userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: state, recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { schedule })
  await actions.schedule('2026-11-01T12:00:00Z')
  expect(schedule.mock.calls[0]!.slice(0, 4)).toEqual([ids.post, '7', '3', '2026-11-01T12:00:00.000Z'])
  expect(owner.snapshot.value.document.metadata.publishAt).toBeNull(); actions.dispose(); await owner.dispose()
})
it('reports publication completion for A without replacing a later saved draft B', async () => {
  vi.useFakeTimers()
  const publish = vi.fn().mockResolvedValue({ id: 'operation', status: 'queued', revision: 1, details: null })
  const status = vi.fn().mockResolvedValue({ id: 'operation', status: 'succeeded', revision: 1, details: null })
  const owner = await useVisualPostDocument({ userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { publish, status })
  await actions.publish()
  owner.saved.value = postFixture(documentFixture('Private B'), '2')
  await vi.advanceTimersByTimeAsync(2000)
  expect(actions.message.value).toBe('Article published')
  expect(owner.saved.value.publishedRevision).toBe('1')
  expect(owner.saved.value.document.body).toBe('Private B')
  actions.dispose(); await owner.dispose(); vi.useRealTimers()
})
it('retries uncertain deletion with the same identity and reports removal only after completion', async () => {
  vi.useFakeTimers()
  const remove = vi.fn().mockRejectedValueOnce(new TypeError('Lost response')).mockResolvedValue({ id: 'delete-operation', status: 'queued', revision: 1, details: null })
  const status = vi.fn().mockResolvedValue({ id: 'delete-operation', status: 'succeeded', revision: 1, details: null })
  const owner = await useVisualPostDocument({ userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(), recovery: createRecoveryStore(memoryStorage()), transport: vi.fn() })
  const actions = createDocumentActions(owner, () => ({ category: 'journal', slug: 'a-story' }), { remove, status })
  await actions.remove()
  expect(actions.removed.value).toBe(false); expect(actions.pending.value?.kind).toBe('delete')
  owner.saved.value = postFixture(documentFixture('Later local state'), '2')
  await actions.retry()
  expect(remove.mock.calls[1]).toEqual(remove.mock.calls[0]); expect(remove.mock.calls[0]!.slice(0, 2)).toEqual([ids.post, '1'])
  expect(actions.removed.value).toBe(false); expect(actions.message.value).toBe('Deletion queued')
  await vi.advanceTimersByTimeAsync(2000)
  expect(actions.removed.value).toBe(true); expect(actions.message.value).toBe('Article deleted')
  actions.dispose(); await owner.dispose()
})