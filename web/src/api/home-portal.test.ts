import { afterEach, expect, it, vi } from 'vitest'
import { getHomePortalEditor, getHomePortalCatalog, saveHomePortalDraft, publishHomePortal, getHomePortalPublication, previewHomePortal } from './home-portal'

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

it('sends editor, catalog, save, preview and publication requests to the home Portal routes', async () => {
  const draft = { document: { version: 3, sections: [], theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false } }
  const state = { public_url: '/', draft, revision: 3, published_revision: null, publication: null }
  const catalog = { types: [], spaces: [], posts: [], categories: [], themes: [], styles: {}, snippets: [], allow_custom_js: false, theme: 'vanilla-base', name: 'Site' }
  const operation = { id: 'accepted', revision: 3, status: 'queued', details: null }
  const fetch = vi.fn().mockResolvedValueOnce(new Response(JSON.stringify(state)))
    .mockResolvedValueOnce(new Response(JSON.stringify(catalog)))
    .mockResolvedValueOnce(new Response(JSON.stringify(state)))
    .mockResolvedValueOnce(new Response(JSON.stringify({ token: 'preview-token' })))
    .mockResolvedValueOnce(new Response(JSON.stringify(operation), { status: 202 }))
    .mockResolvedValueOnce(new Response(JSON.stringify(operation)))
  vi.stubGlobal('fetch', fetch)
  expect(await getHomePortalEditor()).toEqual(state)
  await getHomePortalCatalog()
  await saveHomePortalDraft(draft, 2)
  expect(await previewHomePortal(draft)).toEqual({ token: 'preview-token' })
  await publishHomePortal(3, 'request-id')
  await getHomePortalPublication('accepted/id')
  expect(fetch.mock.calls.map(call => call[0])).toEqual([
    '/api/admin/home/portal/editor', '/api/admin/home/portal/catalog', '/api/admin/home/portal/editor',
    '/api/admin/home/portal/preview', '/api/admin/home/portal/publish',
    '/api/admin/home/portal/publications/accepted%2Fid',
  ])
  expect(fetch.mock.calls[2]![1].method).toBe('PUT')
  expect(JSON.parse(fetch.mock.calls[2]![1].body)).toEqual({ draft, expected_revision: 2 })
  expect(fetch.mock.calls[3]![1].method).toBe('POST')
  expect(JSON.parse(fetch.mock.calls[3]![1].body)).toEqual({ draft, test_scripts: false })
  expect(fetch.mock.calls[4]![1].method).toBe('POST')
  expect(JSON.parse(fetch.mock.calls[4]![1].body)).toEqual({ expected_revision: 3, request_id: 'request-id' })
})
