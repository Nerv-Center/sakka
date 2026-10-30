import { afterEach, expect, it, vi } from 'vitest'
import { saveDocumentFlight, resolvePostDocument, publishPostDocument, previewPostDocument, deletePostDocument, downloadLegacyPostSource, getDocumentHistory } from './post-documents'
import { documentFixture, postFixture, ids } from '../composables/visual-post/test-fixtures'

afterEach(() => vi.unstubAllGlobals())
it('uses frozen creation coordinates and preserves the exact document and idempotency key', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  const document = documentFixture('A\r\n\rB\n🙂')
  await saveDocumentFlight('a/b', { requestId: ids.request, target: { kind: 'draft', draftSessionId: ids.draft },
    requested: { revision: 3, document }, expectedRevision: null, creation: { category: 'journal', slug: 'a-story' } })
  const [url, options] = fetch.mock.calls[0]!
  expect(url).toBe('/api/spaces/a%2Fb/post-documents')
  expect(options.credentials).toBe('include')
  expect(options.method).toBe('POST')
  expect(JSON.parse(options.body)).toEqual({ requestId: ids.request, draftSessionId: ids.draft, category: 'journal', slug: 'a-story', document })
})
it('refuses a recovered create without frozen location before dispatch', async () => {
  const fetch = vi.fn(); vi.stubGlobal('fetch', fetch)
  await expect(saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'draft', draftSessionId: ids.draft }, requested: { revision: 0, document: documentFixture() }, expectedRevision: null })).rejects.toThrow(/location/i)
  expect(fetch).not.toHaveBeenCalled()
})
it('updates only the captured saved revision with no editable-form reconstruction', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  const document = documentFixture()
  await saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'post', postId: ids.post }, requested: { revision: 8, document }, expectedRevision: '9007199254740993' })
  expect(fetch.mock.calls[0]![0]).toBe(`/api/post-documents/${ids.post}`)
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ expectedRevision: '9007199254740993', document, requestId: ids.request })
})
it('resolves unadopted documents without treating null as a missing transport response', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('null')))
  await expect(resolvePostDocument('blog', 'journal', 'story')).resolves.toBeNull()
})
it('publishes the exact revision string and keeps errors with their stable code', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Changed', code: 'conflict' }), { status: 409 }))
  vi.stubGlobal('fetch', fetch)
  await expect(publishPostDocument(ids.post, '12', ids.request)).rejects.toMatchObject({ status: 409, code: 'conflict' })
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ expectedRevision: '12', requestId: ids.request })
})
it('previews transient drafts without creating a server document', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ localRevision: 2, dependencyKey: 'hash', dependencyFingerprint: 'context', html: '<p>A</p>', diagnostics: [] })))
  vi.stubGlobal('fetch', fetch)
  await previewPostDocument('blog', { kind: 'draft', draftSessionId: ids.draft }, { document: documentFixture(), localRevision: 2, dependencyKey: 'hash' })
  expect(fetch.mock.calls[0]![0]).toBe('/api/spaces/blog/post-documents/preview')
  expect(JSON.parse(fetch.mock.calls[0]![1].body).draftSessionId).toBe(ids.draft)
})
it('sends the captured deletion request ID and parses its asynchronous operation', async () => {
  const operation = { id: ids.request, status: 'queued', revision: 4, details: null }
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(operation), { status: 202 })); vi.stubGlobal('fetch', fetch)
  await expect(deletePostDocument(ids.post, '4', ids.request)).resolves.toEqual(operation)
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ expectedRevision: '4', requestId: ids.request })
})
it('downloads invalid legacy source unchanged through the authenticated location route', async () => {
  const raw = '---\r\n[post\r\ninvalid = [\n---\r\nBody\rkept'
  const fetch = vi.fn().mockResolvedValue(new Response(raw)); vi.stubGlobal('fetch', fetch)
  expect(await (await downloadLegacyPostSource('a/b', 'journal', 'broken file')).text()).toBe(raw)
  expect(fetch.mock.calls[0]![0]).toBe('/api/spaces/a%2Fb/post-documents/resolve/journal/broken%20file/source')
  expect(fetch.mock.calls[0]![1].credentials).toBe('include')
  expect(fetch.mock.calls[0]![1].method ?? 'GET').toBe('GET')
})
it('requests a bounded older history page without narrowing the revision number', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response('[]')); vi.stubGlobal('fetch', fetch)
  await getDocumentHistory(ids.post, '9007199254740993')
  expect(fetch.mock.calls[0]![0]).toBe(`/api/post-documents/${ids.post}/history?limit=50&before=9007199254740993`)
})