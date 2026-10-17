import { afterEach, expect, it, vi } from 'vitest'
import { getSpacePageEditor, saveSpacePage, publishSpacePage, listSpacePages } from './space-pages'
import { getSpaceNavigation, searchDestinations } from './space-navigation'

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })
it('keeps encoded owners and stable page keys in all supporting-page requests', async () => {
  const draft = { title: 'Cast', slug: 'cast', sidebar: 'inherit' as const, document: { version: 3, sections: [], theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false } }
  const state = { key: 'key', space: 'news', public_url: '/blogs/news/cast/', draft, revision: 3, published_revision: null, publication: null }
  const fetch = vi.fn().mockResolvedValueOnce(new Response(JSON.stringify(state))).mockResolvedValueOnce(new Response(JSON.stringify(state)))
    .mockResolvedValueOnce(new Response(JSON.stringify({ id: 'accepted', revision: 3, status: 'queued', details: null })))
    .mockResolvedValueOnce(new Response(JSON.stringify({ items: [], total: 0 })))
  vi.stubGlobal('fetch', fetch)
  await getSpacePageEditor('news/name', 'page/key')
  await saveSpacePage('news/name', 'page/key', draft, 2)
  await publishSpacePage('news/name', 'page/key', 3, 'request')
  const signal = new AbortController().signal
  await listSpacePages('news/name', { q: 'cast & crew', limit: 25, offset: 50 }, signal)
  expect(fetch.mock.calls.map(call => call[0])).toEqual([
    '/api/spaces/news%2Fname/pages/page%2Fkey/editor', '/api/spaces/news%2Fname/pages/page%2Fkey/editor',
    '/api/spaces/news%2Fname/pages/page%2Fkey/publish', '/api/spaces/news%2Fname/pages?q=cast+%26+crew&limit=25&offset=50',
  ])
  expect(fetch.mock.calls[3]![1].signal).toBe(signal)
  expect(JSON.parse(fetch.mock.calls[1]![1].body)).toEqual({ draft, expected_revision: 2 })
})
it('validates navigation responses and keeps destination requests bounded and abortable', async () => {
  const fetch = vi.fn().mockResolvedValueOnce(new Response(JSON.stringify({ space: 'news', draft: { version: 1, menus: {} }, revision: 0, published_revision: null, publication: null })))
    .mockResolvedValueOnce(new Response(JSON.stringify({ items: [], next_cursor: null })))
  vi.stubGlobal('fetch', fetch)
  expect((await getSpaceNavigation('news')).revision).toBe(0)
  const signal = new AbortController().signal
  await searchDestinations('news', { q: 'Cast', owner: 'owner', cursor: 'next', limit: 25 }, signal)
  expect(fetch.mock.calls[1]![0]).toBe('/api/spaces/news/destinations?q=Cast&owner=owner&cursor=next&limit=25')
  expect(fetch.mock.calls[1]![1].signal).toBe(signal)
})
