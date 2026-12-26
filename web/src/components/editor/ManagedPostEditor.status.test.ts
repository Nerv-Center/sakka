/** ManagedPostEditor: the publication status, the live comparison and discarding the draft. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import { deferred, documentFixture, ids, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import { discardPostDraft, getLiveComparison } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { answers, clickSave, hoisted, located, mountEditor, notice, postKey, signedOut, waitForAutomaticSave } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

/** A published post whose saved draft matches the live post, or differs from it. */
function publishedState(draftDiffers: boolean, body = 'Draft text', revision = '1'): PostDocumentState {
  return { ...postFixture(documentFixture(body), revision), publishedRevision: '1', liveVersion: 3,
    status: { state: 'published', draftDiffers, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null } } }
}
const statusPill = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'PostStatusPill' })

it('Discard changes saves unsaved text first and reloads the live text', async () => {
  const order: string[] = [], flights: SaveFlight[] = []
  hoisted.transport = async flight => { order.push('save'); flights.push(flight); return { ...publishedState(true, '', '2'), document: flight.requested.document } }
  const live = publishedState(false, 'Live text', '3')
  vi.mocked(discardPostDraft).mockImplementation(async () => { order.push('discard'); return live })
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(true)))
  owner.editMetadata({ summary: 'Typed just now' })
  statusPill(wrapper).vm.$emit('discard')
  await flushPromises()
  expect(order).toEqual(['save', 'discard'])
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['explicit'])
  expect(flights[0]!.requested.document.metadata.summary).toBe('Typed just now')
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '2')
  expect(wrapper.emitted('restored')).toEqual([[live, false]])
})

it('Discard changes on a saved draft sends only the discard', async () => {
  hoisted.transport = vi.fn()
  const live = publishedState(false, 'Live text', '2')
  vi.mocked(discardPostDraft).mockResolvedValue(live)
  const { wrapper } = await mountEditor(markRaw(publishedState(true)))
  statusPill(wrapper).vm.$emit('discard')
  await flushPromises()
  expect(hoisted.transport).not.toHaveBeenCalled()
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '1')
  expect(wrapper.emitted('restored')).toEqual([[live, false]])
})

it('Publish changes is disabled when the published post has no changes', async () => {
  hoisted.transport = vi.fn()
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(false)))
  const primary = () => wrapper.get('.document-actions button.primary')
  expect(primary().text()).toBe('Publish changes')
  expect(primary().attributes('aria-disabled')).toBe('true')
  await primary().trigger('focus')
  expect(document.body.querySelector('[role="tooltip"]')?.textContent).toBe('No changes since the last publish')
  await primary().trigger('blur')
  owner.editMetadata({ summary: 'A new line' }); await flushPromises()
  expect(primary().attributes('aria-disabled')).toBeUndefined()
  const differing = await mountEditor(markRaw(publishedState(true)))
  expect(differing.wrapper.get('.document-actions button.primary').attributes('aria-disabled')).toBeUndefined()
})

it('shows no status for a new post, and the saved status after the first save', async () => {
  hoisted.transport = async flight => located(flight)
  const { wrapper, owner } = await mountEditor()
  expect(statusPill(wrapper).exists()).toBe(false)
  expect(wrapper.get('.document-actions button.primary').text()).toBe('Publish now')
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  expect(statusPill(wrapper).props('status')).toEqual(postFixture().status)
})

it("shows a file post's status before its first save", async () => {
  const status = publishedState(true).status
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured', status })
  const { wrapper } = await mountEditor(undefined, file)
  expect(statusPill(wrapper).props('status')).toEqual(status)
  expect(wrapper.get('.document-actions button.primary').text()).toBe('Publish changes')
})

it('View changes opens the draft compared with the live post', async () => {
  hoisted.transport = vi.fn()
  const comparison = { liveSource: 'Live', draftSource: 'Draft', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null }
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState(true)))
  statusPill(wrapper).vm.$emit('view')
  await flushPromises()
  expect(getLiveComparison).toHaveBeenCalledExactlyOnceWith(ids.post)
  const dialog = wrapper.findComponent({ name: 'LiveComparisonDialog' })
  expect(dialog.props()).toMatchObject({ comparison, mode: 'draft' })
  dialog.vm.$emit('publish'); await flushPromises()
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(false)
  expect(wrapper.find('.publish-article-title').exists()).toBe(true)
})

it('View changes first sends an edit made a second earlier, so the draft column holds the text on screen', async () => {
  const order: string[] = [], flights: SaveFlight[] = []
  hoisted.transport = async flight => { order.push('save'); flights.push(flight); return { ...publishedState(true, '', '2'), document: flight.requested.document } }
  vi.mocked(getLiveComparison).mockImplementation(async () => { order.push('compare'); return { liveSource: 'Live', draftSource: 'Typed just now', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null } })
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(true)))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Typed just now' })
  await vi.advanceTimersByTimeAsync(1_000)
  statusPill(wrapper).vm.$emit('view')
  await vi.advanceTimersByTimeAsync(0); await flushPromises()
  expect(order).toEqual(['save', 'compare'])
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic'])
  expect(flights[0]!.requested.document.metadata.summary).toBe('Typed just now')
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(true)
})

it('View changes still opens the comparison when sending the waiting edit fails', async () => {
  hoisted.transport = async () => { throw new TypeError('Failed to fetch') }
  vi.mocked(getLiveComparison).mockResolvedValue({ liveSource: 'Live', draftSource: 'Draft', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null })
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(true)))
  owner.editMetadata({ summary: 'Not sent' })
  statusPill(wrapper).vm.$emit('view')
  await flushPromises()
  expect(getLiveComparison).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(true)
})

it('has no Attachments button', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  expect(wrapper.findAll('.managed-rail button').map(button => button.attributes('aria-label'))).toEqual(['Posts', 'Editor', 'Article settings', 'Change theme'])
})

it('an open publish dialog cannot publish while signed out', async () => {
  const { wrapper, flights } = await signedOut(answers('lost', 'signed_out'), async wrapper => {
    await wrapper.get('.document-actions button.primary').trigger('click')
    await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  })
  const publish = wrapper.findAll('.stub-dialog .modal-actions button').find(button => button.text() === 'Publish')!
  expect(publish.attributes('disabled')).toBeDefined()
  await publish.trigger('click'); await flushPromises()
  expect(flights).toHaveLength(2)
})

const comparison = { liveSource: 'Live', draftSource: 'Draft', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null }

it('text typed while the discard runs is dropped too: the page reopens on the live text with no browser copy', async () => {
  hoisted.transport = vi.fn()
  const storage = memoryStorage(); hoisted.storage = () => storage
  const live = publishedState(false, 'Live text', '2'), held = deferred<PostDocumentState>()
  vi.mocked(discardPostDraft).mockReturnValue(held.promise)
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(true)))
  statusPill(wrapper).vm.$emit('discard')
  await flushPromises()
  expect(discardPostDraft).toHaveBeenCalledOnce()
  owner.editMetadata({ summary: 'Typed during the discard' }); await owner.flushRecovery()
  expect(await storage.read(postKey)).toBeDefined()
  held.resolve(live); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[live, false]])
  expect(await storage.read(postKey)).toBeUndefined()
  expect(hoisted.transport).not.toHaveBeenCalled()
})

/** Starts an automatic save of a summary edit and holds its answer. */
async function saveInFlight() {
  const order: string[] = [], answer = deferred<PostDocumentState>()
  hoisted.transport = async flight => { order.push('save'); const state = await answer.promise; return { ...state, document: flight.requested.document } }
  const mounted = await mountEditor(markRaw(publishedState(true)))
  vi.useFakeTimers()
  mounted.owner.editMetadata({ summary: 'Saving now' })
  await waitForAutomaticSave()
  expect(order).toEqual(['save'])
  expect(mounted.owner.busy.value).toBe(true)
  return { ...mounted, order, answer }
}

it('Discard changes waits for an automatic save in flight, then discards', async () => {
  const { wrapper, order, answer } = await saveInFlight()
  const live = publishedState(false, 'Live text', '3')
  vi.mocked(discardPostDraft).mockImplementation(async () => { order.push('discard'); return live })
  expect(statusPill(wrapper).props('busy')).toBe(false)
  statusPill(wrapper).vm.$emit('discard')
  await flushPromises()
  expect(order).toEqual(['save'])
  answer.resolve(publishedState(true, '', '2')); await vi.advanceTimersByTimeAsync(0); await flushPromises()
  expect(order).toEqual(['save', 'discard'])
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '2')
  expect(wrapper.emitted('restored')).toEqual([[live, false]])
})

it('View changes waits for an automatic save in flight, then compares', async () => {
  const { wrapper, order, answer } = await saveInFlight()
  vi.mocked(getLiveComparison).mockImplementation(async () => { order.push('compare'); return comparison })
  statusPill(wrapper).vm.$emit('view')
  await flushPromises()
  expect(order).toEqual(['save'])
  answer.resolve(publishedState(true, '', '2')); await vi.advanceTimersByTimeAsync(0); await flushPromises()
  expect(order).toEqual(['save', 'compare'])
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(true)
})

it('the status actions are disabled while another operation runs or the author is signed out', async () => {
  hoisted.transport = vi.fn()
  const held = deferred<PostDocumentState>()
  vi.mocked(discardPostDraft).mockReturnValue(held.promise)
  const { wrapper } = await mountEditor(markRaw(publishedState(true)))
  expect(statusPill(wrapper).props('busy')).toBe(false)
  statusPill(wrapper).vm.$emit('discard'); await flushPromises()
  expect(statusPill(wrapper).props('busy')).toBe(true)
  held.resolve(publishedState(false, 'Live text', '2')); await flushPromises()
  const signed = await signedOut(answers('lost', 'signed_out'), async () => { await vi.advanceTimersByTimeAsync(10_000); await flushPromises() })
  expect(signed.wrapper.findComponent({ name: 'PostPageHeader' }).props('statusBusy')).toBe(true)
})

it.each([
  ['a conflict', new HttpError('Conflict', 409, 'conflict'), 'Review the newer saved version first.'],
  ['a publication that runs', new HttpError('This post is being published. Try again in a moment.', 409, 'publishing_in_progress'), 'This post is being published. Try again in a moment.'],
  ['another failure', new Error('offline'), 'offline'],
])('a discard refused with %s closes the comparison and shows why', async (_, reason, text) => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(discardPostDraft).mockRejectedValue(reason)
  const { wrapper } = await mountEditor(markRaw(publishedState(true)))
  statusPill(wrapper).vm.$emit('view'); await flushPromises()
  wrapper.findComponent({ name: 'LiveComparisonDialog' }).vm.$emit('discard'); await flushPromises()
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(false)
  expect(notice(wrapper)).toContain(text)
  expect(wrapper.emitted('restored')).toBeUndefined()
})

it('shows in the footer while the writing view holds input for a parse', async () => {
  const { wrapper } = await mountEditor(markRaw(publishedState(false)))
  const status = () => wrapper.get('footer.editor-status').findComponent({ name: 'ApplyingEditsStatus' })
  expect(status().props('held')).toBe(false)
  wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('held', true); await flushPromises()
  expect(status().props('held')).toBe(true)
  wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('held', false); await flushPromises()
  expect(status().props('held')).toBe(false)
})
