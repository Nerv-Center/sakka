/** ManagedPostEditor: publishing with a version note, unpublishing, and a live copy changed outside the editor. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState } from '../../editor/visual/save-flight'
import { documentFixture, ids, postFixture } from '../../composables/visual-post/test-fixtures'
import { discardPostDraft, getLiveComparison, getPostDocument, publishPostDocument, unpublishPostDocument } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { hoisted, mountEditor, notice } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)

/** A published post at live version 3 whose saved draft differs from it, or whose live copy changed outside the editor. */
function publishedState(overrides: Partial<PostDocumentState['status']> = {}): PostDocumentState {
  return { ...postFixture(documentFixture('Draft text')), publishedRevision: '1', liveVersion: 3,
    status: { state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null }, ...overrides } }
}
const comparison = { liveSource: 'Changed elsewhere', draftSource: 'Draft text', liveVersion: 4, liveChanged: true, baseSource: 'Live', baseVersion: 3 }
const liveChanged = () => new HttpError('Live copy changed', 409, 'live_changed')
const publishDialog = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'PublishDialog' })
const comparisonDialog = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'LiveComparisonDialog' })
async function openPublish(wrapper: VueWrapper) { await wrapper.get('.document-actions button.primary').trigger('click'); await flushPromises() }
async function publishWith(wrapper: VueWrapper, note: string) {
  await publishDialog(wrapper).get('textarea').setValue(note)
  await publishDialog(wrapper).findAll('.modal-actions button').find(button => button.text() === 'Publish')!.trigger('click')
  await flushPromises()
}

it('publishing changes sends the note and the live version, then shows the refreshed status', async () => {
  hoisted.transport = vi.fn()
  const live = { ...publishedState({ draftDiffers: false, live: { version: 4, publishedAt: 200, publishedBy: null } }), liveVersion: 4 }
  vi.mocked(getPostDocument).mockResolvedValueOnce(live)
  const { wrapper, owner } = await mountEditor(markRaw(publishedState()))
  await openPublish(wrapper)
  expect(publishDialog(wrapper).props()).toMatchObject({ title: 'Publish changes', postTitle: 'Title' })
  expect(publishDialog(wrapper).props('audience')).toBeUndefined()
  await publishWith(wrapper, 'Fixed the night shift times')
  expect(publishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', expect.any(String), { note: 'Fixed the night shift times', expectedLiveVersion: 3 })
  expect(getPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(wrapper.findComponent({ name: 'PostStatusPill' }).props('status')).toEqual(live.status)
  expect(owner.saved.value?.liveVersion).toBe(4)
})

it('publishing a post that was never published sends no live version and no empty note', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await openPublish(wrapper)
  expect(publishDialog(wrapper).props('title')).toBe('Publish article')
  expect(publishDialog(wrapper).props('audience')).toEqual({ space: 'Blog', visibility: 'public' })
  await publishWith(wrapper, '')
  expect(publishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', expect.any(String), {})
})

it('a live_changed refusal opens the published-copy comparison', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(liveChanged())
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  await openPublish(wrapper)
  await publishWith(wrapper, 'Fixed the night shift times')
  expect(getLiveComparison).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(comparisonDialog(wrapper).props()).toMatchObject({ comparison, mode: 'outside' })
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(notice(wrapper)).toBe('')
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(vi.mocked(publishPostDocument).mock.calls[1]).toEqual([ids.post, '1', expect.any(String), { note: 'Fixed the night shift times', expectedLiveVersion: 4 }])
  expect(comparisonDialog(wrapper).exists()).toBe(false)
})

it('publishing a post whose live copy changed shows the comparison first', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(discardPostDraft).mockResolvedValue(publishedState({ draftDiffers: false }))
  const { wrapper } = await mountEditor(markRaw(publishedState({ liveChanged: true })))
  await openPublish(wrapper)
  expect(publishPostDocument).not.toHaveBeenCalled()
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(comparisonDialog(wrapper).props()).toMatchObject({ comparison, mode: 'outside' })
  comparisonDialog(wrapper).vm.$emit('discard'); await flushPromises()
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '1')
})

it('Publish my draft after the comparison sends the live version it showed', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState({ liveChanged: true })))
  await openPublish(wrapper)
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(publishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', expect.any(String), { expectedLiveVersion: 4 })
})

it('Unpublish asks first and sends the live version', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  const confirm = () => wrapper.findComponent({ name: 'ConfirmModal' })
  ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
  expect(confirm().props()).toMatchObject({ title: 'Unpublish this post?', message: 'Readers will no longer see it.', confirmLabel: 'Unpublish', cancelLabel: 'Cancel', variant: 'danger' })
  confirm().vm.$emit('cancel'); await flushPromises()
  expect(confirm().exists()).toBe(false)
  expect(unpublishPostDocument).not.toHaveBeenCalled()
  ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
  confirm().vm.$emit('confirm'); await flushPromises()
  expect(unpublishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, expect.any(String), 3)
  expect(confirm().exists()).toBe(false)
  expect(getPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(notice(wrapper)).toBe('Post unpublished')
})

it('a live_changed refusal of Unpublish opens the published-copy comparison', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(unpublishPostDocument).mockRejectedValueOnce(liveChanged())
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
  wrapper.findComponent({ name: 'ConfirmModal' }).vm.$emit('confirm'); await flushPromises()
  expect(comparisonDialog(wrapper).props()).toMatchObject({ comparison, mode: 'outside' })
  expect(notice(wrapper)).toBe('')
})
