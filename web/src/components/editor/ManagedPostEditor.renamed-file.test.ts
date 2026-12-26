/** ManagedPostEditor: publishing and scheduling around the rename of a file in the post, which can write a new draft while the post is open. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState } from '../../editor/visual/save-flight'
import { deferred, documentFixture, ids, postFixture } from '../../composables/visual-post/test-fixtures'
import { getLiveComparison, getPostDocument, publishPostDocument, unpublishPostDocument } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { api, hoisted, mountEditor, notice, server } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const REFUSAL = 'A file in this post is being renamed. Try again in a moment.'
const NEWER = 'A newer saved version exists. Review it before saving.'
const renaming = () => new HttpError(REFUSAL, 409, 'file_being_renamed')
const operation = { id: 'operation', status: 'queued' as const, revision: 1, details: null }
const oldDraft = () => markRaw(postFixture(documentFixture('#media("a.png")')))
const renamedDraft = () => markRaw(postFixture(documentFixture('#media("b.png")'), '2'))
/** The same draft with a live copy at version 3. */
const published = (): PostDocumentState => markRaw({ ...oldDraft(), publishedRevision: '1', liveVersion: 3,
  status: { state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null } } })
const button = (wrapper: VueWrapper, name: string) => wrapper.findAll('.editor-notice button').find(item => item.text() === name)
async function publish(wrapper: VueWrapper, note = '') {
  await wrapper.get('.document-actions button.primary').trigger('click'); await flushPromises()
  const dialog = wrapper.findComponent({ name: 'PublishDialog' })
  if (note) await dialog.get('textarea').setValue(note)
  await dialog.findAll('.modal-actions button').find(item => item.text() === 'Publish')!.trigger('click'); await flushPromises()
}
async function retry(wrapper: VueWrapper) { await button(wrapper, 'Retry')!.trigger('click'); await flushPromises() }
/** Answers the schedule requests, which this page sends itself. */
function schedules() {
  const sent: Record<string, unknown>[] = []
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (!url.endsWith('/schedule')) return new Response('[]', { status: 200 })
    sent.push(JSON.parse(String(init?.body)))
    return new Response(JSON.stringify({ version: '1', savedRevision: '1', state: 'waiting', dueAt: '2099-01-01T09:30:00Z', operationId: null }), { status: 200 })
  }))
  return sent
}
async function schedule(wrapper: VueWrapper) {
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule'); await flushPromises()
  await wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T10:00')
  await wrapper.findAll('.modal-actions button').find(item => item.text() === 'Schedule')!.trigger('click'); await flushPromises()
}
/** An editor whose first Publish was refused. */
async function refused(initial = oldDraft(), note = '') {
  hoisted.transport = vi.fn()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(renaming()).mockResolvedValue(operation)
  const mounted = await mountEditor(initial)
  await publish(mounted.wrapper, note)
  expect(notice(mounted.wrapper)).toContain(`Article saved. ${REFUSAL}`)
  return mounted
}
const calls = () => vi.mocked(publishPostDocument).mock.calls

it('Retry publishes an unchanged draft anew, with the note', async () => {
  const { wrapper } = await refused(oldDraft(), 'New photo')
  await retry(wrapper)
  expect(calls()).toHaveLength(2)
  expect(calls()[1]).toEqual([ids.post, '1', expect.any(String), { note: 'New photo' }])
  expect(calls()[1]![2]).not.toBe(calls()[0]![2])
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(notice(wrapper)).toBe('Publication queued')
})

it('Retry after the rename wrote a new draft opens that draft, and Publish then sends its revision', async () => {
  const { wrapper } = await refused()
  server.post = renamedDraft()
  await retry(wrapper)
  expect(calls()).toHaveLength(1)
  const [[opened]] = wrapper.emitted('restored') as [[PostDocumentState]]
  // The page above mounts the editor again with the draft it is given.
  const next = await mountEditor(markRaw(opened))
  expect(next.owner.snapshot.value.document.body).toBe('#media("b.png")')
  await publish(next.wrapper)
  expect(calls()[1]!.slice(0, 2)).toEqual([ids.post, '2'])
})

it('Retry on a published post whose live copy the rename changed shows that change, and publishes over it with the note', async () => {
  const { wrapper } = await refused(published(), 'New photo')
  vi.mocked(publishPostDocument).mockReset()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(new HttpError('Live copy changed', 409, 'live_changed')).mockResolvedValue(operation)
  vi.mocked(getLiveComparison).mockResolvedValue({ liveSource: '#media("b.png")', draftSource: '#media("a.png")', liveVersion: 4, liveChanged: true, baseSource: null, baseVersion: 3 })
  await retry(wrapper)
  expect(calls()[0]![3]).toEqual({ note: 'New photo', expectedLiveVersion: 3 })
  const comparison = wrapper.findComponent({ name: 'LiveComparisonDialog' })
  expect(comparison.props('mode')).toBe('outside')
  comparison.vm.$emit('publish'); await flushPromises()
  expect(calls()[1]).toEqual([ids.post, '1', expect.any(String), { note: 'New photo', expectedLiveVersion: 4 }])
})

it('Retry publishes the draft saved since the refusal, not the refused one', async () => {
  const { wrapper, owner } = await refused()
  hoisted.transport = async flight => server.post = postFixture(flight.requested.document, '2')
  owner.editMetadata({ title: 'Without the image' })
  await owner.save({ category: 'journal' }); await flushPromises()
  await retry(wrapper)
  expect(calls()).toHaveLength(2)
  expect(calls()[1]!.slice(0, 2)).toEqual([ids.post, '2'])
})

it.each([
  ['Schedule', async (wrapper: VueWrapper) => { const sent = schedules(); await schedule(wrapper); expect(sent).toHaveLength(1) }],
  ['Unpublish', async (wrapper: VueWrapper) => {
    vi.mocked(unpublishPostDocument).mockResolvedValue(operation)
    ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
    wrapper.findComponent({ name: 'ConfirmModal' }).vm.$emit('confirm'); await flushPromises()
    expect(unpublishPostDocument).toHaveBeenCalledOnce()
  }],
  ['Delete', async (wrapper: VueWrapper) => {
    vi.stubGlobal('confirm', () => true)
    api.deletePostDocument.mockClear()
    await wrapper.find('button[aria-label="Article settings"]').trigger('click')
    wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('delete'); await flushPromises()
    expect(api.deletePostDocument).toHaveBeenCalledOnce()
  }],
])('%s works after a refused publish', async (_, run) => {
  const { wrapper } = await refused(published())
  await run(wrapper)
})

it.each([new HttpError('Not allowed', 403), new HttpError('Not found', 404), new Error('offline')])('a Retry that cannot read the post says so (%s), publishes nothing and blocks nothing', async reason => {
  const { wrapper } = await refused()
  vi.mocked(getPostDocument).mockRejectedValueOnce(reason)
  await retry(wrapper)
  expect(calls()).toHaveLength(1)
  expect(notice(wrapper)).toContain(reason.message)
  await publish(wrapper)
  expect(calls()).toHaveLength(2)
})

it.each([['Publish', publish], ['Schedule', schedule]] as const)('%s in an editor that was open during the whole rename opens the new draft and sends nothing', async (_, run) => {
  hoisted.transport = vi.fn()
  const sent = schedules()
  const { wrapper } = await mountEditor(oldDraft())
  server.post = renamedDraft()
  await run(wrapper)
  expect(calls()).toHaveLength(0); expect(sent).toHaveLength(0)
  expect(wrapper.emitted('restored')).toEqual([[renamedDraft(), false]])
})

it('Publish with unsaved text over a changed draft shows the conflict choice and keeps the text', async () => {
  const { wrapper, owner } = await refused()
  server.post = renamedDraft()
  hoisted.transport = vi.fn().mockRejectedValue(new HttpError('Document changed', 409, 'conflict'))
  owner.editMetadata({ title: 'Typed since' }); await flushPromises()
  await retry(wrapper)
  expect(calls()).toHaveLength(1)
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(notice(wrapper)).toContain(NEWER)
  expect(button(wrapper, 'Retry')).toBeUndefined()
  expect(owner.dirty.value).toBe(true)
  expect(owner.snapshot.value.document.metadata.title).toBe('Typed since')
})

it('text typed while Publish reads a changed draft is kept, with the conflict choice', async () => {
  hoisted.transport = vi.fn()
  const { wrapper, owner } = await mountEditor(oldDraft())
  const read = deferred<PostDocumentState>()
  vi.mocked(getPostDocument).mockReturnValueOnce(read.promise)
  await publish(wrapper)
  owner.editMetadata({ title: 'Typed meanwhile' })
  read.resolve(renamedDraft()); await flushPromises()
  expect(calls()).toHaveLength(0)
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(notice(wrapper)).toContain(NEWER)
  expect(owner.snapshot.value.document.metadata.title).toBe('Typed meanwhile')
})

it('a save from here while Publish reads the post is not taken for a changed draft', async () => {
  const { wrapper, owner } = await mountEditor(oldDraft())
  vi.mocked(publishPostDocument).mockResolvedValue(operation)
  const read = deferred<PostDocumentState>(), saving = deferred<PostDocumentState>()
  vi.mocked(getPostDocument).mockReturnValueOnce(read.promise)
  hoisted.transport = () => saving.promise
  await publish(wrapper)
  owner.editMetadata({ title: 'Typed meanwhile' })
  const saved = owner.save({ category: 'journal' }), answer = postFixture(owner.snapshot.value.document, '2')
  read.resolve(answer); await flushPromises()
  expect(calls()).toHaveLength(0)
  saving.resolve(answer); await saved; await flushPromises()
  expect(calls().map(call => call[1])).toEqual(['1'])
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(owner.conflict.value).toBe(false)
})

it('a refusal does not say that text typed since is saved', async () => {
  hoisted.transport = vi.fn()
  const { wrapper, owner } = await mountEditor(oldDraft())
  vi.mocked(publishPostDocument).mockImplementationOnce(async () => { owner.editMetadata({ title: 'Typed since' }); throw renaming() })
  await publish(wrapper)
  expect(notice(wrapper)).toContain(REFUSAL)
  expect(notice(wrapper)).not.toContain('Article saved.')
})
