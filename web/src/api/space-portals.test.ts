import { afterEach, expect, it, vi } from 'vitest'
import { getPortalEditor, savePortalDraft, publishPortal, getPortalPublication, previewPortal } from './space-portals'

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

it('keeps editor, save, preview and publication requests under the immutable space owner', async () => {
  const draft = { document: { version: 2, sections: [], theme: null, space: null, css: '', css_enabled: false, script: null, script_enabled: false } }
  const state = { space: 'news', public_url: '/blogs/news/', draft, revision: 3, published_revision: null, publication: null }
  const operation = { id: 'accepted', revision: 3, status: 'queued', details: null }
  const fetch = vi.fn().mockResolvedValueOnce(new Response(JSON.stringify(state)))
    .mockResolvedValueOnce(new Response(JSON.stringify(state)))
    .mockResolvedValueOnce(new Response(JSON.stringify({ token: 'preview-token' })))
    .mockResolvedValueOnce(new Response(JSON.stringify(operation)))
    .mockResolvedValueOnce(new Response(JSON.stringify(operation)))
  vi.stubGlobal('fetch', fetch)
  await getPortalEditor('news/name')
  await savePortalDraft('news/name', draft, 2)
  await previewPortal('news/name', draft)
  await publishPortal('news/name', 3, 'request-id')
  await getPortalPublication('news/name', 'accepted/id')
  expect(fetch.mock.calls.map(call => call[0])).toEqual([
    '/api/spaces/news%2Fname/portal/editor', '/api/spaces/news%2Fname/portal/editor',
    '/api/spaces/news%2Fname/portal/preview', '/api/spaces/news%2Fname/portal/publish',
    '/api/spaces/news%2Fname/portal/publications/accepted%2Fid',
  ])
  expect(JSON.parse(fetch.mock.calls[1]![1].body)).toEqual({ draft, expected_revision: 2 })
  expect(JSON.parse(fetch.mock.calls[2]![1].body).test_scripts).toBe(false)
  expect(JSON.parse(fetch.mock.calls[3]![1].body)).toEqual({ expected_revision: 3, request_id: 'request-id' })
})
