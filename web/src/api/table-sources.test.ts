import { afterEach, expect, it, vi } from 'vitest'
import { fetchTableSnapshot, listTableSources } from './table-sources'
import { ids } from '../composables/visual-post/test-fixtures'
afterEach(() => vi.unstubAllGlobals())
it('lists only authorized source metadata through normal authenticated transport', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response('[]')); vi.stubGlobal('fetch', fetch)
  await expect(listTableSources('blog/private')).resolves.toEqual([])
  expect(fetch.mock.calls[0]![0]).toBe('/api/spaces/blog%2Fprivate/table-sources')
  expect(fetch.mock.calls[0]![1].credentials).toBe('include')
})
it('fetches a candidate with its captured target, connection revision and prior snapshot', async () => {
  const input = { target: { kind: 'post' as const, postId: ids.post }, bindingId: ids.binding, expectedConnectionRevision: '3', startingSnapshot: { id: ids.snapshot, sha256: 'a'.repeat(64) } }
  const candidate = { ...input, connectionId: ids.connection, connectionRevision: '3', snapshot: { id: ids.snapshot, sha256: 'b'.repeat(64), csvUtf8: '01\n', fetchedAt: '2026-10-27T10:00:00Z' }, expiresAt: '2026-10-27T11:00:00Z' }
  delete (candidate as Partial<typeof input>).expectedConnectionRevision
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(candidate))); vi.stubGlobal('fetch', fetch)
  const result = await fetchTableSnapshot('blog', ids.connection, input)
  expect(result.snapshot.csvUtf8).toBe('01\n')
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual(input)
})