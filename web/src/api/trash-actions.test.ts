import { afterEach, expect, it, vi } from 'vitest'
import { destroyTrashedPost, restoreTrashedPost, trashedPostKey } from './trash-actions'
import type { TrashedPost } from './types'
import { ids, postFixture } from '../composables/visual-post/test-fixtures'
afterEach(() => vi.unstubAllGlobals())
const legacy: TrashedPost = { space: 'news', category: 'general', slug: 'same', title: 'Retained', date: '2026-10-27', tags: [], summary: '', draft: true, deleted_at: '2026-10-27T00:00:00Z' }
const managed = { ...legacy, managedPostId: ids.post, revision: '9007199254740993' }
it('restores a managed row with its durable ID and exact captured revision', async () => {
 const fetch = vi.fn().mockImplementation(async (url: string) => new Response(JSON.stringify(url.includes('/post-documents/') ? postFixture() : managed)))
 vi.stubGlobal('fetch', fetch)
 await restoreTrashedPost(managed)
 expect(fetch.mock.calls[0]?.[0]).toBe(`/api/post-documents/${ids.post}/restore`)
 expect(JSON.parse(fetch.mock.calls[0]?.[1].body)).toEqual({ expectedRevision: managed.revision, revision: managed.revision })
})
it('keeps retained identities distinct after a location is reused', () => {
 expect(trashedPostKey(managed)).not.toBe(trashedPostKey({ ...managed, managedPostId: '33333333-3333-4333-8333-333333333333' }))
})
it('keeps the existing legacy Trash endpoint', async () => {
 const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(legacy)));vi.stubGlobal('fetch', fetch)
 await restoreTrashedPost(legacy)
 expect(fetch.mock.calls[0]?.[0]).toBe('/api/trash/news/general/same')
})
it('purges a managed row with its exact durable identity and revision', async () => {
 const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ deleted: managed.slug })))
 vi.stubGlobal('fetch', fetch)
 await destroyTrashedPost(managed)
 expect(fetch.mock.calls[0]?.[0]).toBe(`/api/trash/news/general/same?managedPostId=${ids.post}&revision=${managed.revision}`)
 expect(fetch.mock.calls[0]?.[1].method).toBe('DELETE')
})
