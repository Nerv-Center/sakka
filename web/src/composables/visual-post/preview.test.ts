import { afterEach, expect, it, vi } from 'vitest'
import { openGate } from './session-gate'
import { createDocumentPreview } from './preview'
import { createSourceSession } from '../../editor/visual/source-session'
import { deferred, documentFixture, ids } from './test-fixtures'
import type { DocumentPreview } from '../../api/generated'
afterEach(() => vi.useRealTimers())
it('keeps last good output visibly stale and discards superseded preview replies', async () => {
  vi.useFakeTimers()
  const session = createSourceSession(documentFixture()), pending = deferred<DocumentPreview>()
  const request = vi.fn().mockImplementationOnce(async (_s, _t, body) => ({ ...body, html: '<p>A</p>', diagnostics: [], dependencyFingerprint: 'context' })).mockImplementationOnce(() => pending.promise)
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'draft', draftSessionId: ids.draft }), context: async () => ({ dependencyFingerprint: 'context' }), request })
  await preview.compile()
  expect(preview.state.value.status).toBe('current')
  session.transact({ baseRevision: 0, origin: 'metadata', edits: [], envelope: { metadata: { title: 'B' } }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'B' })
  expect(preview.state.value.status).toBe('stale')
  const next = preview.compile(); await vi.waitFor(() => expect(request).toHaveBeenCalledTimes(2))
  session.transact({ baseRevision: 1, origin: 'metadata', edits: [], envelope: { metadata: { title: 'C' } }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'C' })
  const captured = request.mock.calls[1]![2]
  pending.resolve({ ...captured, html: '<p>B</p>', diagnostics: [], dependencyFingerprint: 'context' }); await next
  expect(preview.html.value).toBe('<p>A</p>'); expect(preview.state.value.status).toBe('stale')
  preview.dispose()
})
it('does not display output compiled against changed helper dependencies', async () => {
  const session = createSourceSession(documentFixture()), context = vi.fn().mockResolvedValueOnce({ dependencyFingerprint: 'old' }).mockResolvedValue({ dependencyFingerprint: 'new' })
  const request = vi.fn().mockImplementation(async (_s, _t, body) => ({ ...body, html: '<p>New</p>', diagnostics: [], dependencyFingerprint: 'new' }))
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), context, request })
  await preview.compile()
  expect(context).toHaveBeenCalledTimes(2); expect(request).toHaveBeenCalledTimes(2)
  expect(request.mock.calls[0]![2].dependencyKey).not.toBe(request.mock.calls[1]![2].dependencyKey)
  expect(preview.state.value.status).toBe('current'); preview.dispose()
})
it('retains last good output with compile errors and waits 400ms after edits', async () => {
  vi.useFakeTimers()
  const session = createSourceSession(documentFixture()), request = vi.fn().mockImplementationOnce(async (_s, _t, body) => ({ ...body, html: 'A', diagnostics: [], dependencyFingerprint: 'context' })).mockRejectedValue(new Error('Compile failed'))
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), context: async () => ({ dependencyFingerprint: 'context' }), request })
  preview.setEnabled(true); await vi.advanceTimersByTimeAsync(400); await vi.waitFor(() => expect(preview.state.value.status).toBe('current'))
  session.transact({ baseRevision: 0, origin: 'metadata', edits: [], envelope: { metadata: { title: 'B' } }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'B' })
  await vi.advanceTimersByTimeAsync(399); expect(request).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(1); await vi.waitFor(() => expect(preview.state.value.status).toBe('error'))
  expect(preview.html.value).toBe('A'); preview.dispose()
})
const context = async () => ({ dependencyFingerprint: 'context' })
const reply = (html: string | null, pageUrl: string | null) => async (_s: unknown, _t: unknown, body: { localRevision: number; dependencyKey: string }) =>
  ({ localRevision: body.localRevision, dependencyKey: body.dependencyKey, dependencyFingerprint: 'context', html, pageUrl,
    diagnostics: html === null ? [{ message: 'Unknown function', severity: 'error' }] : [] })
it('requests a page when asked and exposes its address', async () => {
  const session = createSourceSession(documentFixture()), request = vi.fn().mockImplementation(reply('<p>A</p>', '/api/preview/html/t1'))
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), page: true, context, request })
  expect(preview.frame.value).toBe('')
  preview.setEnabled(true); await preview.compile()
  const body = request.mock.calls[0]![2]
  expect(body.page).toBe(true); expect(body).not.toHaveProperty('category')
  expect(preview.frame.value).toBe('/api/preview/html/t1'); preview.dispose()
})
it('keeps the page address when a compile fails and clears it when only the body came back', async () => {
  const session = createSourceSession(documentFixture())
  const request = vi.fn().mockImplementationOnce(reply('<p>A</p>', '/api/preview/html/t1')).mockImplementationOnce(reply(null, null))
    .mockRejectedValueOnce(new Error('Compile failed')).mockImplementationOnce(reply('<p>B</p>', null))
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), page: true, context, request })
  preview.setEnabled(true); await preview.compile(); expect(preview.frame.value).toBe('/api/preview/html/t1')
  await preview.compile(); expect(preview.state.value.status).toBe('error'); expect(preview.frame.value).toBe('/api/preview/html/t1')
  await preview.compile(); expect(preview.state.value.status).toBe('error'); expect(preview.frame.value).toBe('/api/preview/html/t1')
  await preview.compile(); expect(preview.state.value.status).toBe('current'); expect(preview.html.value).toBe('<p>B</p>'); expect(preview.frame.value).toBe('')
  preview.dispose()
})
it('clears the page address when the preview is turned off', async () => {
  const session = createSourceSession(documentFixture()), request = vi.fn().mockImplementation(reply('<p>A</p>', '/api/preview/html/t1'))
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), page: true, context, request })
  preview.setEnabled(true); await preview.compile(); expect(preview.frame.value).toBe('/api/preview/html/t1')
  preview.setEnabled(false); expect(preview.frame.value).toBe('')
  preview.setEnabled(true); await preview.compile(); expect(preview.frame.value).toBe('/api/preview/html/t1')
  preview.dispose(); expect(preview.frame.value).toBe('')
})
it('previews the body alone when a new draft has no category', async () => {
  const session = createSourceSession(documentFixture()), request = vi.fn().mockImplementation(reply('<p>A</p>', null))
  let category = ''
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'draft', draftSessionId: ids.draft }), page: true, category: () => category, context, request })
  await preview.compile()
  expect(request.mock.calls[0]![2]).not.toHaveProperty('page'); expect(request.mock.calls[0]![2]).not.toHaveProperty('category')
  category = 'journal'; await preview.compile()
  expect(request.mock.calls[1]![2]).toMatchObject({ page: true, category: 'journal' }); preview.dispose()
})
it('a page address that arrives after the preview closes is not kept', async () => {
  vi.useFakeTimers()
  const session = createSourceSession(documentFixture()), pending = deferred<DocumentPreview>()
  const request = vi.fn().mockImplementation(() => pending.promise)
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), page: true, context, request })
  preview.setEnabled(true); await vi.advanceTimersByTimeAsync(400); await vi.waitFor(() => expect(request).toHaveBeenCalledTimes(1))
  preview.setEnabled(false)
  const body = request.mock.calls[0]![2]
  pending.resolve({ localRevision: body.localRevision, dependencyKey: body.dependencyKey, dependencyFingerprint: 'context', html: '<p>A</p>', pageUrl: '/api/preview/html/t1', diagnostics: [] })
  await vi.waitFor(() => expect(preview.state.value.status).toBe('current'))
  expect(preview.html.value).toBe('<p>A</p>'); expect(preview.frame.value).toBe('')
  preview.dispose()
})
it('sends nothing while requests are not allowed, and compiles again once they are', async () => {
  const session = createSourceSession(documentFixture()), context = vi.fn(async () => ({ dependencyFingerprint: 'context' }))
  const request = vi.fn(async (_s, _t, body) => ({ ...body, html: '<p>A</p>', diagnostics: [], dependencyFingerprint: 'context' }))
  let allowed = false
  const preview = createDocumentPreview({ gate: openGate, session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), allowed: () => allowed, context, request })
  await preview.compile()
  expect(context).not.toHaveBeenCalled(); expect(request).not.toHaveBeenCalled()
  expect(preview.state.value.status).toBe('idle')
  allowed = true
  await preview.compile()
  expect(request).toHaveBeenCalledTimes(1); expect(preview.state.value.status).toBe('current')
  preview.dispose()
})
