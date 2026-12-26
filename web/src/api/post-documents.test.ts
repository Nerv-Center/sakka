import { afterEach, expect, it, vi } from 'vitest'
import { saveDocumentFlight, resolvePostDocument, publishPostDocument, unpublishPostDocument, discardPostDraft, previewPostDocument, deletePostDocument, downloadLegacyPostSource } from './post-documents'
import { documentFixture, postFixture, ids } from '../composables/visual-post/test-fixtures'
import { getPostVersions, getPublishedVersionSource, getDraftSlotSource, getLiveComparison, restorePostVersion } from './post-documents'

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
it('resolve returns the file kind for a post without a record', async () => {
  const file = { kind: 'file', location: postFixture().location, document: documentFixture(), sourceHash: 'abc', status: postFixture().status }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(file))))
  await expect(resolvePostDocument('blog', 'journal', 'story')).resolves.toEqual(file)
})
it('resolve of a missing post rejects', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ code: 'missing', error: 'Document not found' }), { status: 404 })))
  await expect(resolvePostDocument('blog', 'journal', 'story')).rejects.toMatchObject({ status: 404 })
})
it('sends the first save of a file post to resolve with the source hash', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  const document = documentFixture()
  await saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'draft', draftSessionId: ids.draft },
    creation: { category: 'journal', slug: 'story', file: { sourceHash: 'abc' } }, expectedRevision: null, requested: { revision: 1, document } })
  expect(fetch.mock.calls[0]![0]).toBe('/api/spaces/blog/post-documents/resolve/journal/story')
  expect(fetch.mock.calls[0]![1].method).toBe('POST')
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ requestId: ids.request, draftSessionId: ids.draft, expectedSourceHash: 'abc', document })
})
it('sends kind and editSession with every save', async () => {
  const fetch = vi.fn().mockImplementation(async () => new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  const document = documentFixture(), mode = { kind: 'automatic' as const, editSession: 'session-1_A' }
  await saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'draft', draftSessionId: ids.draft },
    requested: { revision: 3, document }, expectedRevision: null, creation: { category: 'journal', slug: 'a-story' }, mode })
  await saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'draft', draftSessionId: ids.draft },
    creation: { category: 'journal', slug: 'story', file: { sourceHash: 'abc' } }, expectedRevision: null, requested: { revision: 1, document }, mode })
  await saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'post', postId: ids.post }, requested: { revision: 8, document }, expectedRevision: '12', mode })
  const bodies = fetch.mock.calls.map(call => JSON.parse(call[1].body))
  expect(bodies[0]).toEqual({ requestId: ids.request, draftSessionId: ids.draft, category: 'journal', slug: 'a-story', kind: 'automatic', editSession: 'session-1_A', document })
  expect(bodies[1]).toEqual({ requestId: ids.request, draftSessionId: ids.draft, expectedSourceHash: 'abc', kind: 'automatic', editSession: 'session-1_A', document })
  expect(bodies[2]).toEqual({ expectedRevision: '12', document, requestId: ids.request, kind: 'automatic', editSession: 'session-1_A' })
})
it('sends the schedule version a save knows', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  const document = documentFixture(), mode = { kind: 'explicit' as const, editSession: 'session-1_A', expectedScheduleVersion: '3' }
  await saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'post', postId: ids.post }, requested: { revision: 8, document }, expectedRevision: '12', mode })
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ expectedRevision: '12', document, requestId: ids.request, kind: 'explicit', editSession: 'session-1_A', expectedScheduleVersion: '3' })
})
it('a restore sends the schedule version only when it knows one', async () => {
  const fetch = vi.fn().mockImplementation(async () => new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  await restorePostVersion(ids.post, '4', { draftSlot: 2 }, '3')
  await restorePostVersion(ids.post, '4', { draftSlot: 2 })
  expect(fetch.mock.calls.map(call => JSON.parse(call[1].body))).toEqual([
    { expectedRevision: '4', draftSlot: 2, expectedScheduleVersion: '3' }, { expectedRevision: '4', draftSlot: 2 }])
})
it('sends neither field for a pending save recovered without a mode', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  const document = documentFixture()
  await saveDocumentFlight('blog', { requestId: ids.request, target: { kind: 'post', postId: ids.post }, requested: { revision: 8, document }, expectedRevision: '12' })
  const body = JSON.parse(fetch.mock.calls[0]![1].body)
  expect(body).not.toHaveProperty('kind')
  expect(body).not.toHaveProperty('editSession')
})
it('publishes the exact revision string and keeps errors with their stable code', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Changed', code: 'conflict' }), { status: 409 }))
  vi.stubGlobal('fetch', fetch)
  await expect(publishPostDocument(ids.post, '12', ids.request)).rejects.toMatchObject({ status: 409, code: 'conflict' })
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ expectedRevision: '12', requestId: ids.request })
})
it('previews transient drafts without creating a server document', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ localRevision: 2, dependencyKey: 'hash', dependencyFingerprint: 'context', html: '<p>A</p>', pageUrl: null, pageBusy: false, diagnostics: [] })))
  vi.stubGlobal('fetch', fetch)
  await previewPostDocument('blog', { kind: 'draft', draftSessionId: ids.draft }, { document: documentFixture(), localRevision: 2, dependencyKey: 'hash' })
  expect(fetch.mock.calls[0]![0]).toBe('/api/spaces/blog/post-documents/preview')
  expect(JSON.parse(fetch.mock.calls[0]![1].body).draftSessionId).toBe(ids.draft)
})
it('sends the category only to the new-draft preview', async () => {
  const reply = { localRevision: 2, dependencyKey: 'hash', dependencyFingerprint: 'context', html: '<p>A</p>', pageUrl: null, pageBusy: false, diagnostics: [] }
  const fetch = vi.fn().mockImplementation(async () => new Response(JSON.stringify(reply))); vi.stubGlobal('fetch', fetch)
  const body = { document: documentFixture(), localRevision: 2, dependencyKey: 'hash', page: true, category: 'journal' }
  await previewPostDocument('blog', { kind: 'post', postId: ids.post }, body)
  await previewPostDocument('blog', { kind: 'draft', draftSessionId: ids.draft }, body)
  const saved = JSON.parse(fetch.mock.calls[0]![1].body), draft = JSON.parse(fetch.mock.calls[1]![1].body)
  expect(Object.keys(saved).sort()).toEqual(['dependencyKey', 'document', 'localRevision', 'page'])
  expect(saved.page).toBe(true)
  expect(draft).toMatchObject({ page: true, category: 'journal', draftSessionId: ids.draft })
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
it('publish sends expectedLiveVersion and note only when given', async () => {
  const fetch = vi.fn().mockImplementation(() => Promise.resolve(new Response(JSON.stringify({ id: ids.request, status: 'queued', revision: 4, details: null }), { status: 202 })))
  vi.stubGlobal('fetch', fetch)
  await publishPostDocument('a/b', '4', ids.request, { expectedLiveVersion: 2, note: 'Fixed the date' })
  expect(fetch.mock.calls[0]![0]).toBe('/api/post-documents/a%2Fb/publish')
  expect(fetch.mock.calls[0]![1].method).toBe('POST')
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ expectedRevision: '4', requestId: ids.request, expectedLiveVersion: 2, note: 'Fixed the date' })
  for (const options of [undefined, {}, { expectedLiveVersion: undefined, note: undefined }]) {
    await publishPostDocument('a/b', '4', ids.request, options)
    expect(JSON.parse(fetch.mock.calls.at(-1)![1].body)).toEqual({ expectedRevision: '4', requestId: ids.request })
  }
  await publishPostDocument('a/b', '4', ids.request, { note: '' })
  expect(JSON.parse(fetch.mock.calls.at(-1)![1].body)).toEqual({ expectedRevision: '4', requestId: ids.request, note: '' })
})
it('unpublish and discard call their endpoints', async () => {
  const operation = { id: ids.request, status: 'queued', revision: 4, details: null }
  const fetch = vi.fn().mockResolvedValueOnce(new Response(JSON.stringify(operation), { status: 202 }))
    .mockResolvedValueOnce(new Response(JSON.stringify(postFixture())))
  vi.stubGlobal('fetch', fetch)
  await expect(unpublishPostDocument('a/b', ids.request, 2)).resolves.toEqual(operation)
  expect(fetch.mock.calls[0]![0]).toBe('/api/post-documents/a%2Fb/unpublish')
  expect(fetch.mock.calls[0]![1].method).toBe('POST')
  expect(JSON.parse(fetch.mock.calls[0]![1].body)).toEqual({ requestId: ids.request, expectedLiveVersion: 2 })
  await expect(discardPostDraft('a/b', '4')).resolves.toEqual(postFixture())
  expect(fetch.mock.calls[1]![0]).toBe('/api/post-documents/a%2Fb/discard')
  expect(fetch.mock.calls[1]![1].method).toBe('POST')
  expect(JSON.parse(fetch.mock.calls[1]![1].body)).toEqual({ expectedRevision: '4' })
})
it('versions client functions call their endpoints', async () => {
  const versions = { published: [{ version: 3, revision: '4', origin: 'editor', draft: false, publishedAt: 123, publishedBy: { id: 1, name: 'Owner' }, note: 'Fixed the date', live: true }], publishedTotal: 3,
    drafts: [{ slot: 2, revision: '4', kept: true, savedAt: 124, savedBy: { id: 1, name: 'Owner' }, current: true }] }
  const source = { source: 'B', previousSource: 'A' }
  const live = { draftSource: 'B', liveSource: 'A', baseSource: 'A', liveVersion: 3, baseVersion: 3, liveChanged: false }
  const fetch = vi.fn()
  for (const fixture of [versions, versions, source, source, live, postFixture(), postFixture()]) {
    fetch.mockResolvedValueOnce(new Response(JSON.stringify(fixture)))
  }
  vi.stubGlobal('fetch', fetch)
  await expect(getPostVersions('a/b')).resolves.toEqual(versions)
  await expect(getPostVersions('a/b', 7)).resolves.toEqual(versions)
  await expect(getPublishedVersionSource('a/b', 3)).resolves.toEqual(source)
  await expect(getDraftSlotSource('a/b', 2)).resolves.toEqual(source)
  await expect(getLiveComparison('a/b')).resolves.toEqual(live)
  await expect(restorePostVersion('a/b', '4', { publishedVersion: 3 })).resolves.toEqual(postFixture())
  await expect(restorePostVersion('a/b', '4', { draftSlot: 2 })).resolves.toEqual(postFixture())
  expect(fetch.mock.calls.map(call => call[0])).toEqual([
    '/api/post-documents/a%2Fb/versions?limit=50', '/api/post-documents/a%2Fb/versions?limit=50&before=7',
    '/api/post-documents/a%2Fb/versions/published/3', '/api/post-documents/a%2Fb/versions/drafts/2',
    '/api/post-documents/a%2Fb/live', '/api/post-documents/a%2Fb/restore', '/api/post-documents/a%2Fb/restore',
  ])
  for (const call of fetch.mock.calls.slice(0, 5)) expect(call[1].method ?? 'GET').toBe('GET')
  for (const [index, source] of [[5, { publishedVersion: 3 }], [6, { draftSlot: 2 }]] as const) {
    expect(fetch.mock.calls[index]![1].method).toBe('POST')
    expect(JSON.parse(fetch.mock.calls[index]![1].body)).toEqual({ expectedRevision: '4', ...source })
  }
})
