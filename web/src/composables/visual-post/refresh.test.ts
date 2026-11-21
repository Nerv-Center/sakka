import { expect, it, vi } from 'vitest'
import { openGate } from './session-gate'
import { createTableRefresh } from './refresh'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture, deferred, ids } from './test-fixtures'
import type { SnapshotCandidate } from '../../editor/visual/table-bindings'
async function fixture() {
  const hash = async (value: string) => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value))), byte => byte.toString(16).padStart(2, '0')).join('')
  const document = documentFixture(), snapshot = { id: ids.snapshot, csvUtf8: 'A\n', sha256: await hash('A\n'), fetchedAt: '2020-10-27T10:00:00Z' }
  document.tableSources = [{ version: 1, id: ids.binding, connectionId: ids.connection, connectionRevision: '1', resolution: 'linked', snapshot }]
  const candidate: SnapshotCandidate = { target: { kind: 'post', postId: ids.post }, bindingId: ids.binding, connectionId: ids.connection, connectionRevision: '1', startingSnapshot: { id: snapshot.id, sha256: snapshot.sha256 }, snapshot: { ...snapshot, id: ids.request, csvUtf8: 'B\n', sha256: await hash('B\n') }, expiresAt: '2099-10-27T10:00:00Z' }
  return { session: createSourceSession(document), candidate }
}
it('holds a stale refresh until an explicit retry and preserves newer prose metadata', async () => {
  const { session, candidate } = await fixture(), wait = deferred<SnapshotCandidate>(), fetch = vi.fn().mockReturnValue(wait.promise)
  const refresh = createTableRefresh({ gate: openGate, session, space: 'blog', target: () => candidate.target, composing: () => false, selection: () => ({ anchor: 2, head: 2, affinity: 'after' }), fetch })
  const loading = refresh.refresh(ids.binding)
  session.transact({ baseRevision: 0, origin: 'metadata', edits: [], envelope: { metadata: { title: 'Later' } }, selection: { anchor: 2, head: 2, affinity: 'after' }, historyGroup: 'later' })
  wait.resolve(candidate); await loading
  expect(session.snapshot().document.tableSources[0]!.snapshot.csvUtf8).toBe('A\n')
  expect(refresh.states.value[ids.binding]?.status).toBe('error')
  await refresh.refresh(ids.binding)
  expect(fetch).toHaveBeenCalledTimes(1)
  expect(session.snapshot().document.tableSources[0]!.snapshot.csvUtf8).toBe('B\n')
  expect(session.snapshot().document.metadata.title).toBe('Later'); refresh.dispose()
})
it('does not accept a response into another target or during composition', async () => {
  const { session, candidate } = await fixture(), wait = deferred<SnapshotCandidate>()
  let composing = false
  const refresh = createTableRefresh({ gate: openGate, session, space: 'blog', target: () => candidate.target, composing: () => composing, selection: () => ({ anchor: 0, head: 0, affinity: 'after' }), fetch: () => wait.promise })
  const loading = refresh.refresh(ids.binding); composing = true; wait.resolve(candidate); await loading
  expect(session.snapshot().document.tableSources[0]!.snapshot.csvUtf8).toBe('A\n')
  composing = false; await refresh.refresh(ids.binding)
  expect(session.snapshot().document.tableSources[0]!.snapshot.csvUtf8).toBe('B\n'); refresh.dispose()
})