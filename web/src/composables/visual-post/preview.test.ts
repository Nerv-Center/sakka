import { afterEach, expect, it, vi } from 'vitest'
import { createDocumentPreview } from './preview'
import { createSourceSession } from '../../editor/visual/source-session'
import { deferred, documentFixture, ids } from './test-fixtures'
import type { DocumentPreview } from '../../api/generated'
afterEach(() => vi.useRealTimers())
it('keeps last good output visibly stale and discards superseded preview replies', async () => {
  vi.useFakeTimers()
  const session = createSourceSession(documentFixture()), pending = deferred<DocumentPreview>()
  const request = vi.fn().mockImplementationOnce(async (_s, _t, body) => ({ ...body, html: '<p>A</p>', diagnostics: [], dependencyFingerprint: 'context' })).mockImplementationOnce(() => pending.promise)
  const preview = createDocumentPreview({ session, space: 'blog', target: () => ({ kind: 'draft', draftSessionId: ids.draft }), context: async () => ({ dependencyFingerprint: 'context' }), request })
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
  const preview = createDocumentPreview({ session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), context, request })
  await preview.compile()
  expect(context).toHaveBeenCalledTimes(2); expect(request).toHaveBeenCalledTimes(2)
  expect(request.mock.calls[0]![2].dependencyKey).not.toBe(request.mock.calls[1]![2].dependencyKey)
  expect(preview.state.value.status).toBe('current'); preview.dispose()
})
it('retains last good output with compile errors and waits 400ms after edits', async () => {
  vi.useFakeTimers()
  const session = createSourceSession(documentFixture()), request = vi.fn().mockImplementationOnce(async (_s, _t, body) => ({ ...body, html: 'A', diagnostics: [], dependencyFingerprint: 'context' })).mockRejectedValue(new Error('Compile failed'))
  const preview = createDocumentPreview({ session, space: 'blog', target: () => ({ kind: 'post', postId: ids.post }), context: async () => ({ dependencyFingerprint: 'context' }), request })
  preview.setEnabled(true); await vi.advanceTimersByTimeAsync(400); await vi.waitFor(() => expect(preview.state.value.status).toBe('current'))
  session.transact({ baseRevision: 0, origin: 'metadata', edits: [], envelope: { metadata: { title: 'B' } }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'B' })
  await vi.advanceTimersByTimeAsync(399); expect(request).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(1); await vi.waitFor(() => expect(preview.state.value.status).toBe('error'))
  expect(preview.html.value).toBe('A'); preview.dispose()
})