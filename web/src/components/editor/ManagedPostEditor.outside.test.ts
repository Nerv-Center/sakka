/** ManagedPostEditor: the notice that the published post changed outside the editor, and the comparison it opens. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState } from '../../editor/visual/save-flight'
import { documentFixture, ids, postFixture } from '../../composables/visual-post/test-fixtures'
import { discardPostDraft, getLiveComparison, getPostDocument, publishPostDocument } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { formatDate, formatTime } from '../../utils/time-format'
import { hoisted, mountEditor, notice } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const changedAt = 1_794_492_240
/** A published post whose live copy, now at `version`, was changed outside the editor. */
function changedState(version = 4, liveChanged = true): PostDocumentState {
  return { ...postFixture(documentFixture('Draft text')), publishedRevision: '1', liveVersion: version,
    status: { state: 'published', draftDiffers: true, liveChanged, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: { version, publishedAt: changedAt, publishedBy: null } } }
}
const comparison = { liveSource: 'Changed elsewhere', draftSource: 'Draft text', liveVersion: 4, liveChanged: true, baseSource: 'Live', baseVersion: 3 }
const sentence = `The published post was changed outside the editor on ${formatDate(changedAt, 'en')} at ${formatTime(changedAt, 'en')}.`
const outsideNotice = (wrapper: VueWrapper) => wrapper.findAll('.editor-notice').find(item => item.text().startsWith('The published post was changed outside the editor'))
const comparisonDialog = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'LiveComparisonDialog' })
async function click(wrapper: VueWrapper, name: string) {
  await outsideNotice(wrapper)!.findAll('button').find(button => button.text() === name)!.trigger('click')
  await flushPromises()
}

it('shows the outside change notice with its date and time', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(changedState()))
  const notice = outsideNotice(wrapper)!
  expect(notice.attributes('role')).toBe('status')
  expect(notice.find('span').text()).toBe(sentence)
  expect(notice.findAll('button').map(button => button.text())).toEqual(['Show changes', 'Dismiss'])
})

it('shows no notice when the live copy did not change outside the editor', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(changedState(4, false)))
  expect(outsideNotice(wrapper)).toBeUndefined()
})

it('Dismiss hides the notice until the live copy changes again', async () => {
  hoisted.transport = vi.fn()
  const { wrapper, owner } = await mountEditor(markRaw(changedState()))
  await click(wrapper, 'Dismiss')
  expect(outsideNotice(wrapper)).toBeUndefined()
  // A status reload naming the same live version keeps it hidden.
  owner.updateStatus(changedState()); await flushPromises()
  expect(outsideNotice(wrapper)).toBeUndefined()
})

it('the notice comes back when the live copy changes again after Dismiss', async () => {
  hoisted.transport = vi.fn()
  const { wrapper, owner } = await mountEditor(markRaw(changedState()))
  await click(wrapper, 'Dismiss')
  owner.updateStatus(changedState(5)); await flushPromises()
  expect(outsideNotice(wrapper)?.find('span').text()).toBe(sentence)
})

it('Publish my draft sends the live version it showed', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(changedState()))
  await click(wrapper, 'Show changes')
  expect(getLiveComparison).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(comparisonDialog(wrapper).props()).toMatchObject({ comparison, mode: 'outside' })
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(publishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', expect.any(String), { expectedLiveVersion: 4 })
  expect(comparisonDialog(wrapper).exists()).toBe(false)
})

it('Use the published version discards the draft, and Cancel changes nothing', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(discardPostDraft).mockResolvedValue(changedState(4, false))
  const { wrapper } = await mountEditor(markRaw(changedState()))
  await click(wrapper, 'Show changes')
  comparisonDialog(wrapper).vm.$emit('close'); await flushPromises()
  expect(comparisonDialog(wrapper).exists()).toBe(false)
  expect(outsideNotice(wrapper)).toBeDefined()
  expect(discardPostDraft).not.toHaveBeenCalled()
  expect(publishPostDocument).not.toHaveBeenCalled()
  await click(wrapper, 'Show changes')
  comparisonDialog(wrapper).vm.$emit('discard'); await flushPromises()
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '1')
  expect(wrapper.emitted('restored')).toEqual([[changedState(4, false), false]])
})

/** Publishes from the Publish dialog with `note`; the publish is refused because the live copy changed. */
async function refusedPublish(wrapper: VueWrapper, note: string) {
  await wrapper.get('.document-actions button.primary').trigger('click'); await flushPromises()
  const publish = wrapper.findComponent({ name: 'PublishDialog' })
  await publish.get('textarea').setValue(note)
  await publish.findAll('.modal-actions button').find(button => button.text() === 'Publish')!.trigger('click'); await flushPromises()
}

it('Publish my draft from the Publish button sends no note from an earlier refused publish', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(new HttpError('Live copy changed', 409, 'live_changed'))
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(getPostDocument).mockResolvedValueOnce(changedState(3, false)).mockResolvedValueOnce(changedState())
  const { wrapper } = await mountEditor(markRaw(changedState(3, false)))
  await refusedPublish(wrapper, 'Fixed the night shift times')
  comparisonDialog(wrapper).vm.$emit('close'); await flushPromises()
  // The live post is now known to have changed, so Publish opens the comparison again, this time with no note.
  await wrapper.get('.document-actions button.primary').trigger('click'); await flushPromises()
  expect(comparisonDialog(wrapper).props('mode')).toBe('outside')
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(vi.mocked(publishPostDocument).mock.calls.map(call => call[3])).toEqual([{ note: 'Fixed the night shift times', expectedLiveVersion: 3 }, { expectedLiveVersion: 4 }])
})

it('the page notice reads apart from the outside change notice', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(publishPostDocument).mockRejectedValueOnce(new HttpError('Not allowed', 403))
  const { wrapper } = await mountEditor(markRaw(changedState()))
  expect(outsideNotice(wrapper)).toBeDefined()
  expect(notice(wrapper)).toBe('')
  await click(wrapper, 'Show changes')
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(outsideNotice(wrapper)).toBeDefined()
  expect(notice(wrapper)).toContain('Not allowed')
})

it('a note from a refused publish does not reach a later comparison', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(new HttpError('Live copy changed', 409, 'live_changed'))
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(getPostDocument).mockResolvedValueOnce(changedState(3, false)).mockResolvedValueOnce(changedState())
  const { wrapper } = await mountEditor(markRaw(changedState(3, false)))
  await refusedPublish(wrapper, 'Fixed the night shift times')
  expect(comparisonDialog(wrapper).props('mode')).toBe('outside')
  comparisonDialog(wrapper).vm.$emit('close'); await flushPromises()
  await click(wrapper, 'Show changes')
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(vi.mocked(publishPostDocument).mock.calls.map(call => call[3])).toEqual([{ note: 'Fixed the night shift times', expectedLiveVersion: 3 }, { expectedLiveVersion: 4 }])
})
